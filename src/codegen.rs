//! Turns a checked program into x86-64 MASM assembly for Windows.
//! Every value is 8 bytes. Expressions leave their result in rax.

use std::collections::HashMap;
use std::fmt::Write;

use crate::ast::*;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Type {
    Int,
    Str,
    Bool,
    Nothing,
    List(&'static Type),
    Form(&'static str),
}

fn type_of_name(name: &str) -> Type {
    if let Some(item) = name.strip_prefix('[').and_then(|n| n.strip_suffix(']')) {
        return Type::List(Box::leak(Box::new(type_of_name(item))));
    }
    match name {
        "int" => Type::Int,
        "str" => Type::Str,
        "bool" => Type::Bool,
        _ => Type::Form(Box::leak(name.to_string().into_boxed_str())),
    }
}

struct Generator {
    returns: HashMap<String, Type>,
    forms: HashMap<String, Vec<(String, Type)>>,
    strings: Vec<String>,
    /// Types that need their own deep copy routine, numbered by position.
    copies: Vec<(Type, bool)>,
    labels: usize,
    // state of the function being generated
    code: String,
    scopes: Vec<HashMap<String, (usize, Type, usize)>>,
    /// One slot per open `pool`, holding the heap that was in use before it.
    /// A variable's depth is how many were open where it was declared.
    pools: Vec<usize>,
    /// What the function being generated gives.
    giving: Type,
    used: usize,
    most_used: usize,
    most_args: usize,
    exit_label: usize,
    /// Where `continue` and `break` jump, innermost loop last.
    loops: Vec<(usize, usize, usize)>,
}

/// `program` must already have passed `sema::check`.
pub fn generate(program: &Program) -> String {
    let forms = program
        .forms
        .iter()
        .map(|form| {
            let fields = form.fields.iter().map(|f| (f.name.clone(), type_of_name(&f.type_name)));
            (form.name.clone(), fields.collect())
        })
        .collect();
    let returns = program
        .functions
        .iter()
        .map(|f| {
            let ty = f.return_type.as_deref().map_or(Type::Nothing, type_of_name);
            (f.name.clone(), ty)
        })
        .collect();
    let mut generator = Generator {
        returns,
        forms,
        strings: Vec::new(),
        copies: Vec::new(),
        labels: 0,
        code: String::new(),
        scopes: Vec::new(),
        pools: Vec::new(),
        giving: Type::Nothing,
        used: 0,
        most_used: 0,
        most_args: 4,
        exit_label: 0,
        loops: Vec::new(),
    };

    let functions: String = program.functions.iter().map(|f| generator.function(f)).collect();

    let copies = generator.copy_routines();

    let mut data = String::new();
    let fixed = ["true", "false", "lust: number overflow", "lust: divided by zero", "lust: out of memory", "lust: not a number", "lust: no item at that position", "lust: random needs the lowest number first"];
    for (i, text) in fixed.iter().enumerate() {
        emit_string(&mut data, &format!("fixed{i}"), text);
    }
    for (i, text) in generator.strings.iter().enumerate() {
        emit_string(&mut data, &format!("s{i}"), text);
    }

    format!(
        "option casemap:none\n\
         extern GetStdHandle:PROC\n\
         extern WriteFile:PROC\n\
         extern ExitProcess:PROC\n\
         extern ReadFile:PROC\n\
         extern GetProcessHeap:PROC\n\
         extern HeapAlloc:PROC\n\
         extern HeapReAlloc:PROC\n\
         extern HeapFree:PROC\n\
         extern HeapCreate:PROC\n\
         extern HeapDestroy:PROC\n\
         extern GetConsoleMode:PROC\n\
         extern ReadConsoleW:PROC\n\
         extern WriteConsoleW:PROC\n\
         extern MultiByteToWideChar:PROC\n\
         extern WideCharToMultiByte:PROC\n\
         extern QueryPerformanceCounter:PROC\n\n\
         .data\n\
         newline BYTE 10\n\
         random_state QWORD 0\n\
         current_heap QWORD 0\n\
         {data}\n\
         .code\n\
         {RUNTIME}\n\
         {copies}\
         {functions}\
         END\n"
    )
}

fn emit_string(out: &mut String, label: &str, text: &str) {
    writeln!(out, "{label} QWORD {}", text.len()).unwrap();
    for chunk in text.as_bytes().chunks(16) {
        let bytes: Vec<String> = chunk.iter().map(u8::to_string).collect();
        writeln!(out, "    BYTE {}", bytes.join(",")).unwrap();
    }
}

fn slot(index: usize) -> String {
    format!("QWORD PTR [rbp-{}]", 8 * (index + 1))
}

impl Generator {
    fn line(&mut self, text: &str) {
        writeln!(self.code, "    {text}").unwrap();
    }

    fn label(&mut self) -> usize {
        self.labels += 1;
        self.labels
    }

    fn place(&mut self, label: usize) {
        writeln!(self.code, "L{label}:").unwrap();
    }

    fn reserve(&mut self) -> usize {
        self.used += 1;
        self.most_used = self.most_used.max(self.used);
        self.used - 1
    }

    fn declare(&mut self, name: &str, ty: Type) -> usize {
        let index = self.reserve();
        self.scopes.last_mut().unwrap().insert(name.to_string(), (index, ty, self.pools.len()));
        index
    }

    fn lookup(&self, name: &str) -> (usize, Type, usize) {
        self.scopes
            .iter()
            .rev()
            .find_map(|s| s.get(name).copied())
            .expect("checked by sema")
    }

    fn function(&mut self, function: &Function) -> String {
        self.code.clear();
        self.scopes = vec![HashMap::new()];
        self.used = 0;
        self.most_used = 0;
        self.most_args = 4;
        self.exit_label = self.label();
        self.giving = self.returns[&function.name];

        for (i, param) in function.params.iter().enumerate() {
            let index = self.declare(&param.name, type_of_name(&param.type_name));
            match ["rcx", "rdx", "r8", "r9"].get(i) {
                Some(register) => self.line(&format!("mov {}, {register}", slot(index))),
                None => {
                    self.line(&format!("mov rax, QWORD PTR [rbp+{}]", 16 + 8 * i));
                    self.line(&format!("mov {}, rax", slot(index)));
                }
            }
        }
        for statement in &function.body {
            self.statement(statement);
        }

        // Locals plus room for outgoing arguments, kept 16-byte aligned.
        let frame = (8 * (self.most_used + self.most_args) + 15) / 16 * 16;
        let name = &function.name;
        let mut out = format!("lf_{name} PROC\n    push rbp\n    mov rbp, rsp\n");
        // Windows needs large frames touched one page at a time.
        for page in 1..=frame / 4096 {
            writeln!(out, "    test BYTE PTR [rsp-{}], al", page * 4096).unwrap();
        }
        writeln!(out, "    sub rsp, {frame}").unwrap();
        out.push_str(&self.code);
        writeln!(out, "L{}:\n    leave\n    ret\nlf_{name} ENDP\n", self.exit_label).unwrap();
        out
    }

    fn block(&mut self, body: &[Stmt]) {
        self.scopes.push(HashMap::new());
        for statement in body {
            self.statement(statement);
        }
        self.scopes.pop();
    }

    fn loop_block(&mut self, body: &[Stmt], next: usize, done: usize) {
        self.loops.push((next, done, self.pools.len()));
        self.block(body);
        self.loops.pop();
    }

    fn jump_if_false(&mut self, condition: &Expr, target: usize) {
        self.expr(condition);
        self.line("test rax, rax");
        self.line(&format!("jz L{target}"));
    }

    fn statement(&mut self, statement: &Stmt) {
        match &statement.kind {
            StmtKind::Declare { name, value, type_name, .. } => {
                let found = self.expr(value);
                // `[]` alone doesn't say what it holds, the written type does.
                let ty = type_name.as_deref().map_or(found, type_of_name);
                self.own_copy(ty);
                let index = self.declare(name, ty);
                self.line(&format!("mov {}, rax", slot(index)));
            }
            StmtKind::Assign { name, value } => {
                self.expr(value);
                let (index, ty, depth) = self.lookup(name);
                if depth < self.pools.len() {
                    self.move_out(ty, depth);
                } else {
                    self.own_copy(ty);
                }
                self.line(&format!("mov {}, rax", slot(index)));
            }
            StmtKind::Give(value) => {
                if let Some(value) = value {
                    self.expr(value);
                    if !self.pools.is_empty() {
                        // Out of every pool this function opened, before they go.
                        self.move_out(self.giving, 0);
                        let before = self.used;
                        let result = self.keep_rax();
                        self.close_pools(0);
                        self.line(&format!("mov rax, {}", slot(result)));
                        self.used = before;
                    }
                } else {
                    self.close_pools(0);
                }
                self.line(&format!("jmp L{}", self.exit_label));
            }
            StmtKind::When { branches, otherwise } => {
                let done = self.label();
                for Branch { condition, body, .. } in branches {
                    let next = self.label();
                    self.jump_if_false(condition, next);
                    self.block(body);
                    self.line(&format!("jmp L{done}"));
                    self.place(next);
                }
                self.block(otherwise);
                self.place(done);
            }
            StmtKind::While { condition, body } => {
                let top = self.label();
                let done = self.label();
                self.place(top);
                self.jump_if_false(condition, done);
                self.loop_block(body, top, done);
                self.line(&format!("jmp L{top}"));
                self.place(done);
            }
            StmtKind::Each { name, from, to, body } => {
                let top = self.label();
                let done = self.label();
                self.expr(from);
                let start = self.reserve();
                self.line(&format!("mov {}, rax", slot(start)));
                self.expr(to);
                let limit = self.reserve();
                self.line(&format!("mov {}, rax", slot(limit)));

                self.scopes.push(HashMap::new());
                let counter = self.declare(name, Type::Int);
                self.line(&format!("mov rax, {}", slot(start)));
                self.line(&format!("mov {}, rax", slot(counter)));
                self.line(&format!("cmp rax, {}", slot(limit)));
                self.line(&format!("jg L{done}"));
                self.place(top);
                let next = self.label();
                self.loop_block(body, next, done);
                self.place(next);
                // Stop before adding 1, so the largest int can't overflow.
                self.line(&format!("mov rax, {}", slot(counter)));
                self.line(&format!("cmp rax, {}", slot(limit)));
                self.line(&format!("jge L{done}"));
                self.line(&format!("inc {}", slot(counter)));
                self.line(&format!("jmp L{top}"));
                self.place(done);
                self.scopes.pop();
            }
            StmtKind::AssignPlace { target, value } => {
                let before = self.used;
                let ty = self.expr(value);
                let depth = self.depth_of(target);
                if depth < self.pools.len() {
                    let wanted = self.type_at(target);
                    self.move_out(wanted, depth);
                } else {
                    self.copy_if_shared(value, ty);
                }
                let item = self.keep_rax();
                self.address(target);
                self.line(&format!("mov r10, {}", slot(item)));
                self.line("mov [rax], r10");
                self.used = before;
            }
            StmtKind::EachItem { name, list, body } => {
                let top = self.label();
                let done = self.label();
                let Type::List(item) = self.expr(list) else { unreachable!("checked by sema") };
                // Walk a copy, so adding to the list inside the loop is safe.
                self.own_copy(Type::List(item));
                let items = self.keep_rax();
                self.line("xor eax, eax");
                let position = self.keep_rax();

                self.scopes.push(HashMap::new());
                let variable = self.declare(name, *item);
                self.place(top);
                self.line(&format!("mov rax, {}", slot(position)));
                self.line(&format!("mov rcx, {}", slot(items)));
                self.line("cmp rax, [rcx]");
                self.line(&format!("jge L{done}"));
                self.line("mov r10, [rcx+16]");
                self.line("mov rax, [r10+rax*8]");
                self.line(&format!("mov {}, rax", slot(variable)));
                let next = self.label();
                self.loop_block(body, next, done);
                self.place(next);
                self.line(&format!("inc {}", slot(position)));
                self.line(&format!("jmp L{top}"));
                self.place(done);
                self.scopes.pop();
            }
            StmtKind::Break => {
                let (_, done, open) = *self.loops.last().expect("checked by sema");
                self.close_pools(open);
                self.line(&format!("jmp L{done}"));
            }
            StmtKind::Continue => {
                let (next, _, open) = *self.loops.last().expect("checked by sema");
                self.close_pools(open);
                self.line(&format!("jmp L{next}"));
            }
            StmtKind::Pool(body) => {
                let before = self.used;
                self.line("mov rax, current_heap");
                let outer = self.keep_rax();
                self.line("call lust_pool_open");
                self.pools.push(outer);
                self.block(body);
                self.close_pools(self.pools.len() - 1);
                self.pools.pop();
                self.used = before;
            }
            StmtKind::Expr(expr) => {
                self.expr(expr);
            }
        }
    }

    /// A form is stored like a list, one item per field. Returns the field's
    /// position (from 1) and type.
    fn field(&self, ty: Type, field: &str) -> (usize, Type) {
        let Type::Form(form) = ty else { unreachable!("checked by sema") };
        let fields = &self.forms[form];
        let index = fields.iter().position(|(name, _)| name == field).expect("checked by sema");
        (index + 1, fields[index].1)
    }

    /// Saves rax in a fresh slot.
    fn keep_rax(&mut self) -> usize {
        let index = self.reserve();
        self.line(&format!("mov {}, rax", slot(index)));
        index
    }

    /// Every variable has its own list or form, so storing one copies it,
    /// along with every list and form inside it.
    fn own_copy(&mut self, ty: Type) {
        if matches!(ty, Type::List(_) | Type::Form(_)) {
            self.copy_rax(ty, false);
        }
    }

    fn copy_rax(&mut self, ty: Type, strings: bool) {
        self.line("mov rcx, rax");
        let routine = self.copier(ty, strings);
        self.line(&format!("call {routine}"));
    }

    /// Copies the value in rax, text and all, into memory that lasts as long
    /// as a variable declared `depth` pools deep.
    fn move_out(&mut self, ty: Type, depth: usize) {
        if !matches!(ty, Type::Str | Type::List(_) | Type::Form(_)) {
            return;
        }
        let before = self.used;
        let value = self.keep_rax();
        self.line("mov rax, current_heap");
        let inside = self.keep_rax();
        self.line(&format!("mov rax, {}", slot(self.pools[depth])));
        self.line("mov current_heap, rax");
        self.line(&format!("mov rax, {}", slot(value)));
        self.copy_rax(ty, true);
        self.line(&format!("mov r10, {}", slot(inside)));
        self.line("mov current_heap, r10");
        self.used = before;
    }

    /// Frees the pools opened after the first `keep` of them, newest first.
    fn close_pools(&mut self, keep: usize) {
        for i in (keep..self.pools.len()).rev() {
            self.line(&format!("mov rcx, {}", slot(self.pools[i])));
            self.line("call lust_pool_close");
        }
    }

    /// The depth of the variable a place like `team[1].hp` starts at.
    fn depth_of(&self, place: &Expr) -> usize {
        match place {
            Expr::Name(name) => self.lookup(name).2,
            Expr::Index { list, .. } => self.depth_of(list),
            Expr::Field { value, .. } => self.depth_of(value),
            _ => unreachable!("checked by sema"),
        }
    }

    /// The type of a place, without generating any code.
    fn type_at(&self, place: &Expr) -> Type {
        match place {
            Expr::Name(name) => self.lookup(name).1,
            Expr::Index { list, .. } => {
                let Type::List(item) = self.type_at(list) else { unreachable!("checked by sema") };
                *item
            }
            Expr::Field { value, field } => self.field(self.type_at(value), field).1,
            _ => unreachable!("checked by sema"),
        }
    }

    /// Like `own_copy`, but a list written right there is already new.
    fn copy_if_shared(&mut self, value: &Expr, ty: Type) {
        if !matches!(value, Expr::List(_)) {
            self.own_copy(ty);
        }
    }

    /// What has to be copied too inside a `ty`, as (position, type). That is
    /// lists and forms, and text when `strings` is set. A list's items all
    /// share one type, so it has no positions.
    fn inner(&self, ty: Type, strings: bool) -> Vec<(Option<usize>, Type)> {
        let nested = |ty: &Type| {
            matches!(ty, Type::List(_) | Type::Form(_)) || (strings && *ty == Type::Str)
        };
        match ty {
            Type::List(item) if nested(item) => vec![(None, *item)],
            Type::Form(form) => self.forms[form]
                .iter()
                .enumerate()
                .filter(|(_, (_, ty))| nested(ty))
                .map(|(i, (_, ty))| (Some(i), *ty))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The routine that copies a `ty`.
    fn copier(&mut self, ty: Type, strings: bool) -> String {
        if ty == Type::Str {
            return "lust_str_copy".to_string();
        }
        if self.inner(ty, strings).is_empty() {
            return "lust_list_copy".to_string();
        }
        let wanted = (ty, strings);
        let index = self.copies.iter().position(|&other| other == wanted).unwrap_or_else(|| {
            self.copies.push(wanted);
            self.copies.len() - 1
        });
        format!("copy_{index}")
    }

    /// Copies the outer layer, then swaps each thing inside for a copy of it.
    fn copy_routines(&mut self) -> String {
        let mut out = String::new();
        let mut index = 0;
        // Writing one routine can ask for more, so the list grows as we go.
        while index < self.copies.len() {
            self.code.clear();
            let (outer, strings) = self.copies[index];
            for (position, ty) in self.inner(outer, strings) {
                let routine = self.copier(ty, strings);
                match position {
                    Some(position) => {
                        let offset = 8 * position;
                        self.line("mov r10, [rbx+16]");
                        self.line(&format!("mov rcx, [r10+{offset}]"));
                        self.line(&format!("call {routine}"));
                        self.line("mov r10, [rbx+16]");
                        self.line(&format!("mov [r10+{offset}], rax"));
                    }
                    None => {
                        let top = self.label();
                        let done = self.label();
                        self.line("xor esi, esi");
                        self.place(top);
                        self.line("cmp rsi, [rbx]");
                        self.line(&format!("jge L{done}"));
                        self.line("mov r10, [rbx+16]");
                        self.line("mov rcx, [r10+rsi*8]");
                        self.line(&format!("call {routine}"));
                        self.line("mov r10, [rbx+16]");
                        self.line("mov [r10+rsi*8], rax");
                        self.line("inc rsi");
                        self.line(&format!("jmp L{top}"));
                        self.place(done);
                    }
                }
            }
            writeln!(
                out,
                "copy_{index} PROC\n    push rbx\n    push rsi\n    sub rsp, 40\n    call lust_list_copy\n    mov rbx, rax\n{}    mov rax, rbx\n    add rsp, 40\n    pop rsi\n    pop rbx\n    ret\ncopy_{index} ENDP\n",
                self.code
            )
            .unwrap();
            index += 1;
        }
        out
    }

    /// Leaves in rax where an item or field is kept, and gives its type.
    fn address(&mut self, place: &Expr) -> Type {
        match place {
            Expr::Index { list, index } => {
                let before = self.used;
                let Type::List(item) = self.expr(list) else { unreachable!("checked by sema") };
                let saved = self.keep_rax();
                self.expr(index);
                self.line("mov rdx, rax");
                self.line(&format!("mov rcx, {}", slot(saved)));
                self.line("call lust_list_at");
                self.used = before;
                *item
            }
            Expr::Field { value, field } => {
                let ty = self.expr(value);
                let (position, ty) = self.field(ty, field);
                self.line("mov rcx, rax");
                self.line(&format!("mov rdx, {position}"));
                self.line("call lust_list_at");
                ty
            }
            _ => unreachable!("checked by sema"),
        }
    }

    fn expr(&mut self, expr: &Expr) -> Type {
        match expr {
            Expr::List(items) => {
                let before = self.used;
                self.line(&format!("mov rcx, {}", items.len()));
                self.line("call lust_list_new");
                let list = self.keep_rax();
                let mut first = None;
                for value in items {
                    let ty = self.expr(value);
                    first.get_or_insert(ty);
                    self.copy_if_shared(value, ty);
                    self.line("mov rdx, rax");
                    self.line(&format!("mov rcx, {}", slot(list)));
                    self.line("call lust_list_put");
                }
                self.line(&format!("mov rax, {}", slot(list)));
                self.used = before;
                // `[]` gets its real type from where it is going.
                Type::List(Box::leak(Box::new(first.unwrap_or(Type::Int))))
            }
            Expr::Index { list, index } => {
                // A character of a str is made fresh, a list item is looked up.
                let before = self.used;
                let kind = self.expr(list);
                let saved = self.keep_rax();
                self.expr(index);
                self.line("mov rdx, rax");
                self.line(&format!("mov rcx, {}", slot(saved)));
                self.used = before;
                match kind {
                    Type::List(item) => {
                        self.line("call lust_list_at");
                        self.line("mov rax, [rax]");
                        *item
                    }
                    _ => {
                        self.line("call lust_str_at");
                        Type::Str
                    }
                }
            }
            Expr::Field { .. } => {
                let ty = self.address(expr);
                self.line("mov rax, [rax]");
                ty
            }
            Expr::Int(n) => {
                self.line(&format!("mov rax, {n}"));
                Type::Int
            }
            Expr::Bool(b) => {
                self.line(&format!("mov rax, {}", u8::from(*b)));
                Type::Bool
            }
            Expr::Str(text) => {
                self.line(&format!("lea rax, s{}", self.strings.len()));
                self.strings.push(text.clone());
                Type::Str
            }
            Expr::Name(name) => {
                let (index, ty, _) = self.lookup(name);
                self.line(&format!("mov rax, {}", slot(index)));
                ty
            }
            Expr::Unary { op, value } => {
                let ty = self.expr(value);
                match op {
                    UnaryOp::Negate => {
                        self.line("neg rax");
                        self.line("jo lust_overflow");
                    }
                    UnaryOp::Not => self.line("xor rax, 1"),
                }
                ty
            }
            Expr::Binary { op, left, right } => self.binary(*op, left, right),
            Expr::Call { name, args } => {
                if !self.forms.contains_key(name) {
                    return self.call(name, args);
                }
                self.expr(&Expr::List(args.clone()));
                type_of_name(name)
            }
        }
    }

    fn binary(&mut self, op: BinaryOp, left: &Expr, right: &Expr) -> Type {
        use BinaryOp::*;
        if matches!(op, And | Or) {
            // Short circuit: skip the right side when the left one decides.
            let done = self.label();
            self.expr(left);
            self.line("test rax, rax");
            self.line(&format!("{} L{done}", if op == And { "jz" } else { "jnz" }));
            self.expr(right);
            self.place(done);
            return Type::Bool;
        }

        let kind = self.expr(left);
        let saved = self.reserve();
        self.line(&format!("mov {}, rax", slot(saved)));
        self.expr(right);
        self.line("mov r10, rax");
        self.line(&format!("mov rax, {}", slot(saved)));
        self.used -= 1;

        if op == Add && kind == Type::Str {
            self.line("mov rcx, rax");
            self.line("mov rdx, r10");
            self.line("call lust_join");
            return Type::Str;
        }

        let condition = match op {
            Eq => "e",
            NotEq => "ne",
            Less => "l",
            LessEq => "le",
            Greater => "g",
            GreaterEq => "ge",
            Add | Sub | Mul => {
                let instruction = match op {
                    Add => "add",
                    Sub => "sub",
                    _ => "imul",
                };
                self.line(&format!("{instruction} rax, r10"));
                self.line("jo lust_overflow");
                return Type::Int;
            }
            Div | Rem => {
                let safe = self.label();
                self.line("test r10, r10");
                self.line("jz lust_div_zero");
                // smallest int / -1 would crash the CPU
                self.line("cmp r10, -1");
                self.line(&format!("jne L{safe}"));
                self.line("mov r11, rax");
                self.line("neg r11");
                self.line("jo lust_overflow");
                self.place(safe);
                self.line("cqo");
                self.line("idiv r10");
                if op == Rem {
                    self.line("mov rax, rdx");
                }
                return Type::Int;
            }
            And | Or => unreachable!(),
        };
        if kind == Type::Str {
            self.line("mov rcx, rax");
            self.line("mov rdx, r10");
            self.line("call lust_str_eq");
            if op == NotEq {
                self.line("xor rax, 1");
            }
        } else {
            self.line("cmp rax, r10");
            self.line(&format!("set{condition} al"));
            self.line("movzx eax, al");
        }
        Type::Bool
    }

    fn call(&mut self, name: &str, args: &[Expr]) -> Type {
        // Work out every argument first, so inner calls can't clobber registers.
        let before = self.used;
        if name == "put" {
            // The new item first, in case working it out changes the list.
            let ty = self.expr(&args[1]);
            let depth = self.depth_of(&args[0]);
            if depth < self.pools.len() {
                let Type::List(item) = self.type_at(&args[0]) else { unreachable!("checked by sema") };
                self.move_out(*item, depth);
            } else {
                self.copy_if_shared(&args[1], ty);
            }
            let item = self.keep_rax();
            self.expr(&args[0]);
            self.line("mov rcx, rax");
            self.line(&format!("mov rdx, {}", slot(item)));
            self.line("call lust_list_put");
            self.used = before;
            return Type::Nothing;
        }
        let mut saved = Vec::new();
        let mut kinds = Vec::new();
        for arg in args {
            kinds.push(self.expr(arg));
            let index = self.reserve();
            self.line(&format!("mov {}, rax", slot(index)));
            saved.push(index);
        }
        self.most_args = self.most_args.max(args.len());
        for (i, index) in saved.iter().enumerate() {
            match ["rcx", "rdx", "r8", "r9"].get(i) {
                Some(register) => self.line(&format!("mov {register}, {}", slot(*index))),
                None => {
                    self.line(&format!("mov rax, {}", slot(*index)));
                    self.line(&format!("mov QWORD PTR [rsp+{}], rax", 8 * i));
                }
            }
        }
        self.used = before;

        if name == "take" {
            self.line("call lust_list_take");
            let Type::List(item) = kinds[0] else { unreachable!("checked by sema") };
            return *item;
        }
        if name == "text" {
            self.line("call lust_text");
            return Type::Str;
        }
        if name == "random" {
            self.line("call lust_random");
            return Type::Int;
        }
        if name == "count" {
            // A list starts with its item count, a str with its byte count.
            if kinds[0] == Type::Str {
                self.line("call lust_str_count");
                return Type::Int;
            }
            self.line("mov rax, [rcx]");
            return Type::Int;
        }
        if name == "consume" {
            self.line("call lust_consume");
            return Type::Str;
        }
        if name == "number" {
            self.line("call lust_number");
            // lust_number leaves rdx = 0 when the text isn't a number.
            self.line("test rdx, rdx");
            match saved.get(1) {
                Some(fallback) => self.line(&format!("cmovz rax, {}", slot(*fallback))),
                None => self.line("jz lust_bad_number"),
            }
            return Type::Int;
        }
        if name != "pour" {
            self.line(&format!("call lf_{name}"));
            return self.returns[name];
        }
        match kinds[0] {
            Type::Int => self.line("call lust_pour_int"),
            Type::Str => self.line("call lust_pour_str"),
            _ => {
                self.line("lea rax, fixed0");
                self.line("lea rdx, fixed1");
                self.line("test rcx, rcx");
                self.line("cmovz rax, rdx");
                self.line("mov rcx, rax");
                self.line("call lust_pour_str");
            }
        }
        Type::Nothing
    }
}

/// The tiny runtime every program carries. It only uses kernel32.
const RUNTIME: &str = r#"lust_start PROC
    sub rsp, 40
    call GetProcessHeap
    mov current_heap, rax
    call lf_main
    xor ecx, ecx
    call ExitProcess
lust_start ENDP

; rcx = bytes (UTF-8), rdx = length
; A console needs UTF-16, or it garbles anything that isn't English.
; Files and pipes get the bytes as they are.
; rbx = bytes, rsi = length, rdi = output, r12 = UTF-16 copy
lust_write PROC
    push rbx
    push rsi
    push rdi
    push r12
    sub rsp, 72
    mov rbx, rcx
    mov rsi, rdx
    mov ecx, -11
    call GetStdHandle
    mov rdi, rax
    mov rcx, rdi
    lea rdx, [rsp+48]
    call GetConsoleMode
    test eax, eax
    jz write_bytes
    test rsi, rsi
    jz write_done
    call GetProcessHeap
    mov rcx, rax
    xor edx, edx
    lea r8, [rsi+rsi]
    call HeapAlloc
    test rax, rax
    jz write_bytes
    mov r12, rax
    mov ecx, 65001
    xor edx, edx
    mov r8, rbx
    mov r9, rsi
    mov [rsp+32], r12
    mov [rsp+40], rsi
    call MultiByteToWideChar
    mov rcx, rdi
    mov rdx, r12
    mov r8d, eax
    lea r9, [rsp+56]
    mov QWORD PTR [rsp+32], 0
    call WriteConsoleW
    call GetProcessHeap
    mov rcx, rax
    xor edx, edx
    mov r8, r12
    call HeapFree
    jmp write_done
write_bytes:
    mov rcx, rdi
    mov rdx, rbx
    mov r8, rsi
    lea r9, [rsp+56]
    mov QWORD PTR [rsp+32], 0
    call WriteFile
write_done:
    add rsp, 72
    pop r12
    pop rdi
    pop rsi
    pop rbx
    ret
lust_write ENDP

lust_pour_str PROC
    sub rsp, 40
    mov rdx, [rcx]
    add rcx, 8
    call lust_write
    lea rcx, newline
    mov rdx, 1
    call lust_write
    add rsp, 40
    ret
lust_pour_str ENDP

lust_pour_int PROC
    sub rsp, 88
    mov rax, rcx
    lea r8, [rsp+72]
    mov BYTE PTR [r8], 10
    mov r10, 10
    test rax, rax
    jns digit
    neg rax
digit:
    xor edx, edx
    div r10
    add dl, 48
    dec r8
    mov [r8], dl
    test rax, rax
    jnz digit
    test rcx, rcx
    jns show
    dec r8
    mov BYTE PTR [r8], 45
show:
    mov rcx, r8
    lea rdx, [rsp+73]
    sub rdx, r8
    call lust_write
    add rsp, 88
    ret
lust_pour_int ENDP

lust_str_eq PROC
    mov r8, [rcx]
    cmp r8, [rdx]
    jne differ
compare:
    test r8, r8
    jz same
    mov al, [rcx+r8+7]
    cmp al, [rdx+r8+7]
    jne differ
    dec r8
    jmp compare
same:
    mov eax, 1
    ret
differ:
    xor eax, eax
    ret
lust_str_eq ENDP

lust_overflow PROC
    lea rcx, fixed2
    and rsp, -16
    sub rsp, 32
    call lust_pour_str
    mov ecx, 1
    call ExitProcess
lust_overflow ENDP

lust_div_zero PROC
    lea rcx, fixed3
    and rsp, -16
    sub rsp, 32
    call lust_pour_str
    mov ecx, 1
    call ExitProcess
lust_div_zero ENDP

lust_no_memory PROC
    lea rcx, fixed4
    and rsp, -16
    sub rsp, 32
    call lust_pour_str
    mov ecx, 1
    call ExitProcess
lust_no_memory ENDP

lust_bad_number PROC
    lea rcx, fixed5
    and rsp, -16
    sub rsp, 32
    call lust_pour_str
    mov ecx, 1
    call ExitProcess
lust_bad_number ENDP

; rcx = int, gives it as a string
lust_text PROC
    sub rsp, 88
    mov rax, rcx
    lea r8, [rsp+72]
    mov r10, 10
    test rax, rax
    jns text_digit
    neg rax
text_digit:
    ; unsigned, so the smallest int works too
    xor edx, edx
    div r10
    add dl, 48
    dec r8
    mov [r8], dl
    test rax, rax
    jnz text_digit
    test rcx, rcx
    jns text_make
    dec r8
    mov BYTE PTR [r8], 45
text_make:
    lea r9, [rsp+72]
    sub r9, r8
    mov [rsp+32], r8
    mov [rsp+40], r9
    lea rcx, [r9+8]
    call lust_alloc
    mov r8, [rsp+32]
    mov r9, [rsp+40]
    mov [rax], r9
    xor ecx, ecx
text_copy:
    mov dl, [r8+rcx]
    mov [rax+rcx+8], dl
    inc rcx
    cmp rcx, r9
    jb text_copy
    add rsp, 88
    ret
lust_text ENDP

; rcx = string, gives how many characters it has
; A UTF-8 character is one first byte plus any number of 10xxxxxx bytes.
lust_str_count PROC
    mov r8, [rcx]
    xor eax, eax
str_count_next:
    test r8, r8
    jz str_count_done
    mov dl, [rcx+r8+7]
    and dl, 192
    cmp dl, 128
    je str_count_skip
    inc rax
str_count_skip:
    dec r8
    jmp str_count_next
str_count_done:
    ret
lust_str_count ENDP

; rcx = string, rdx = position counting from 1, gives that character
; r8 = byte being looked at, r9 = length, r10 = where the character starts
lust_str_at PROC
    push rbx
    push rsi
    sub rsp, 40
    mov rbx, rcx
    cmp rdx, 1
    jl lust_bad_position
    mov r9, [rbx]
    xor r8d, r8d
str_at_find:
    cmp r8, r9
    jae lust_bad_position
    mov al, [rbx+r8+8]
    and al, 192
    cmp al, 128
    je str_at_next
    dec rdx
    jz str_at_found
str_at_next:
    inc r8
    jmp str_at_find
str_at_found:
    mov r10, r8
str_at_end:
    inc r8
    cmp r8, r9
    jae str_at_make
    mov al, [rbx+r8+8]
    and al, 192
    cmp al, 128
    je str_at_end
str_at_make:
    sub r8, r10
    lea rsi, [rbx+r10+8]
    mov rbx, r8
    lea rcx, [r8+8]
    call lust_alloc
    mov [rax], rbx
    xor ecx, ecx
str_at_copy:
    mov dl, [rsi+rcx]
    mov [rax+rcx+8], dl
    inc rcx
    cmp rcx, rbx
    jb str_at_copy
    add rsp, 40
    pop rsi
    pop rbx
    ret
lust_str_at ENDP

; rcx = lowest, rdx = highest, gives a number between them, both included
; The generator is splitmix64, seeded from the clock on first use.
; Good for games, not for passwords.
lust_random PROC
    push rbx
    push rsi
    sub rsp, 40
    mov rbx, rcx
    mov rsi, rdx
    cmp rbx, rsi
    jg lust_bad_range
    cmp random_state, 0
    jne random_next
    lea rcx, [rsp+32]
    call QueryPerformanceCounter
    mov rax, [rsp+32]
    mov random_state, rax
random_next:
    mov rax, 9E3779B97F4A7C15h
    add rax, random_state
    mov random_state, rax
    mov rdx, rax
    shr rdx, 30
    xor rax, rdx
    mov rdx, 0BF58476D1CE4E5B9h
    imul rax, rdx
    mov rdx, rax
    shr rdx, 27
    xor rax, rdx
    mov rdx, 094D049BB133111EBh
    imul rax, rdx
    mov rdx, rax
    shr rdx, 31
    xor rax, rdx
    ; how many numbers are possible, 0 means every int
    sub rsi, rbx
    inc rsi
    jz random_done
    xor edx, edx
    div rsi
    mov rax, rdx
    add rax, rbx
random_done:
    add rsp, 40
    pop rsi
    pop rbx
    ret
lust_random ENDP

lust_bad_range PROC
    lea rcx, fixed7
    and rsp, -16
    sub rsp, 32
    call lust_pour_str
    mov ecx, 1
    call ExitProcess
lust_bad_range ENDP

; rcx = string. Gives the int in rax and rdx = 1, or rdx = 0 if it isn't one.
; Spaces around it and a leading minus are fine.
; rcx = next byte, r9 = end, r10 = minus seen
lust_number PROC
    mov r8, [rcx]
    add rcx, 8
    lea r9, [rcx+r8]
number_front:
    cmp rcx, r9
    jae number_bad
    cmp BYTE PTR [rcx], 32
    je number_skip
    cmp BYTE PTR [rcx], 9
    jne number_back
number_skip:
    inc rcx
    jmp number_front
number_back:
    cmp BYTE PTR [r9-1], 32
    je number_trim
    cmp BYTE PTR [r9-1], 9
    jne number_sign
number_trim:
    dec r9
    jmp number_back
number_sign:
    xor r10d, r10d
    cmp BYTE PTR [rcx], 45
    jne number_start
    mov r10d, 1
    inc rcx
    cmp rcx, r9
    jae number_bad
number_start:
    xor eax, eax
number_digit:
    ; count downwards, so the smallest int fits
    movzx r11d, BYTE PTR [rcx]
    sub r11, 48
    cmp r11, 9
    ja number_bad
    imul rax, rax, 10
    jo number_bad
    sub rax, r11
    jo number_bad
    inc rcx
    cmp rcx, r9
    jb number_digit
    test r10d, r10d
    jnz number_good
    neg rax
    jo number_bad
number_good:
    mov edx, 1
    ret
number_bad:
    xor eax, eax
    xor edx, edx
    ret
lust_number ENDP

lust_bad_position PROC
    lea rcx, fixed6
    and rsp, -16
    sub rsp, 32
    call lust_pour_str
    mov ecx, 1
    call ExitProcess
lust_bad_position ENDP

; A list is three numbers: how many items, how much room, where they are.
; rcx = room wanted, gives an empty list
lust_list_new PROC
    push rbx
    push rsi
    sub rsp, 40
    mov rsi, rcx
    cmp rsi, 4
    jae list_new_sized
    mov rsi, 4
list_new_sized:
    mov ecx, 32
    call lust_alloc
    mov rbx, rax
    lea rcx, [rsi*8]
    call lust_alloc
    mov QWORD PTR [rbx], 0
    mov [rbx+8], rsi
    mov [rbx+16], rax
    mov rax, current_heap
    mov [rbx+24], rax
    mov rax, rbx
    add rsp, 40
    pop rsi
    pop rbx
    ret
lust_list_new ENDP

; rcx = list, rdx = item to add at the end
lust_list_put PROC
    push rbx
    push rsi
    sub rsp, 40
    mov rbx, rcx
    mov rsi, rdx
    mov rax, [rbx]
    cmp rax, [rbx+8]
    jb list_put_store
    shl QWORD PTR [rbx+8], 1
    mov rcx, [rbx+24]
    xor edx, edx
    mov r8, [rbx+16]
    mov r9, [rbx+8]
    shl r9, 3
    call HeapReAlloc
    test rax, rax
    jz lust_no_memory
    mov [rbx+16], rax
list_put_store:
    mov rax, [rbx]
    mov r10, [rbx+16]
    mov [r10+rax*8], rsi
    inc QWORD PTR [rbx]
    add rsp, 40
    pop rsi
    pop rbx
    ret
lust_list_put ENDP

; rcx = list, rdx = position counting from 1, gives where that item is
lust_list_at PROC
    dec rdx
    ; unsigned, so 0 and below are out of range too
    cmp rdx, [rcx]
    jae lust_bad_position
    mov rax, [rcx+16]
    lea rax, [rax+rdx*8]
    ret
lust_list_at ENDP

; rcx = list, rdx = position counting from 1, removes that item and gives it
lust_list_take PROC
    dec rdx
    cmp rdx, [rcx]
    jae lust_bad_position
    mov r10, [rcx+16]
    mov rax, [r10+rdx*8]
    dec QWORD PTR [rcx]
list_take_shift:
    ; move everything after it one step back
    cmp rdx, [rcx]
    jae list_take_done
    mov r11, [r10+rdx*8+8]
    mov [r10+rdx*8], r11
    inc rdx
    jmp list_take_shift
list_take_done:
    ret
lust_list_take ENDP

; rcx = list, gives a copy
lust_list_copy PROC
    push rbx
    push rsi
    push rdi
    sub rsp, 32
    mov rbx, rcx
    mov rcx, [rbx]
    call lust_list_new
    mov rcx, [rbx]
    mov [rax], rcx
    mov rsi, [rbx+16]
    mov rdi, [rax+16]
    rep movsq
    add rsp, 32
    pop rdi
    pop rsi
    pop rbx
    ret
lust_list_copy ENDP

; rcx = size, gives a new block. Windows frees them all when the program ends.
lust_pool_open PROC
    sub rsp, 40
    xor ecx, ecx
    xor edx, edx
    xor r8d, r8d
    call HeapCreate
    test rax, rax
    jz lust_no_memory
    mov current_heap, rax
    add rsp, 40
    ret
lust_pool_open ENDP

; rcx = the heap to go back to, everything in the current one is freed
lust_pool_close PROC
    push rbx
    sub rsp, 32
    mov rbx, rcx
    mov rcx, current_heap
    call HeapDestroy
    mov current_heap, rbx
    add rsp, 32
    pop rbx
    ret
lust_pool_close ENDP

; rcx = string, gives a copy
lust_str_copy PROC
    push rsi
    push rdi
    sub rsp, 40
    mov rsi, rcx
    mov rcx, [rsi]
    add rcx, 8
    call lust_alloc
    mov rdi, rax
    mov rcx, [rsi]
    add rcx, 8
    rep movsb
    add rsp, 40
    pop rdi
    pop rsi
    ret
lust_str_copy ENDP

lust_alloc PROC
    sub rsp, 40
    mov [rsp+32], rcx
    mov rcx, current_heap
    xor edx, edx
    mov r8, [rsp+32]
    call HeapAlloc
    test rax, rax
    jz lust_no_memory
    add rsp, 40
    ret
lust_alloc ENDP

; rcx, rdx = strings, gives them joined
lust_join PROC
    push rbx
    push rsi
    push rdi
    push r12
    sub rsp, 40
    mov rbx, rcx
    mov r12, rdx
    mov rcx, [rbx]
    add rcx, [r12]
    add rcx, 8
    call lust_alloc
    mov rcx, [rbx]
    add rcx, [r12]
    mov [rax], rcx
    lea rdi, [rax+8]
    lea rsi, [rbx+8]
    mov rcx, [rbx]
    rep movsb
    lea rsi, [r12+8]
    mov rcx, [r12]
    rep movsb
    add rsp, 40
    pop r12
    pop rdi
    pop rsi
    pop rbx
    ret
lust_join ENDP

; Reads one line and gives it as UTF-8. A console is read as UTF-16 and
; converted, a file or pipe already holds UTF-8. One unit is read at a
; time, so nothing after the line is taken.
; rbx = string, rsi = bytes so far, rdi = room, r12 = input,
; r13 = unit size: 2 for a console, 1 otherwise
lust_consume PROC
    push rbx
    push rsi
    push rdi
    push r12
    push r13
    sub rsp, 96
    mov ecx, -10
    call GetStdHandle
    mov r12, rax
    mov r13d, 1
    mov rcx, r12
    lea rdx, [rsp+80]
    call GetConsoleMode
    test eax, eax
    jz consume_start
    mov r13d, 2
consume_start:
    mov edi, 64
    mov ecx, 80
    call lust_alloc
    mov rbx, rax
    xor esi, esi
consume_next:
    mov rcx, r12
    lea rdx, [rsp+72]
    mov r8d, 1
    lea r9, [rsp+64]
    mov QWORD PTR [rsp+32], 0
    mov QWORD PTR [rsp+64], 0
    mov QWORD PTR [rsp+72], 0
    cmp r13, 2
    je consume_wide
    call ReadFile
    jmp consume_got
consume_wide:
    call ReadConsoleW
consume_got:
    test eax, eax
    jz consume_end
    cmp DWORD PTR [rsp+64], 0
    je consume_end
    cmp WORD PTR [rsp+72], 10
    je consume_end
    cmp rsi, rdi
    jb consume_store
    add rdi, rdi
    mov rcx, current_heap
    xor edx, edx
    mov r8, rbx
    lea r9, [rdi+16]
    call HeapReAlloc
    test rax, rax
    jz lust_no_memory
    mov rbx, rax
consume_store:
    mov ax, [rsp+72]
    mov [rbx+rsi+8], ax
    add rsi, r13
    jmp consume_next
consume_end:
    cmp r13, 2
    je consume_console
    ; Windows ends lines with 13 10, so drop the 13
    test rsi, rsi
    jz consume_done
    cmp BYTE PTR [rbx+rsi+7], 13
    jne consume_done
    dec rsi
    jmp consume_done
consume_console:
    test rsi, rsi
    jz consume_done
    cmp WORD PTR [rbx+rsi+6], 13
    jne consume_eof
    sub rsi, 2
    jz consume_done
consume_eof:
    ; Ctrl+Z means there is no more input
    cmp WORD PTR [rbx+8], 26
    jne consume_convert
    xor esi, esi
    jmp consume_done
consume_convert:
    ; a UTF-16 unit is at most 3 bytes of UTF-8
    shr rsi, 1
    lea rcx, [rsi+rsi*2+8]
    call lust_alloc
    mov rdi, rax
    mov ecx, 65001
    xor edx, edx
    lea r8, [rbx+8]
    mov r9, rsi
    lea rax, [rdi+8]
    mov [rsp+32], rax
    lea rax, [rsi+rsi*2]
    mov [rsp+40], rax
    mov QWORD PTR [rsp+48], 0
    mov QWORD PTR [rsp+56], 0
    call WideCharToMultiByte
    mov esi, eax
    mov rbx, rdi
consume_done:
    mov [rbx], rsi
    mov rax, rbx
    add rsp, 96
    pop r13
    pop r12
    pop rdi
    pop rsi
    pop rbx
    ret
lust_consume ENDP
"#;
