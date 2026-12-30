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
}

fn type_of_name(name: &str) -> Type {
    match name {
        "int" => Type::Int,
        "str" => Type::Str,
        _ => Type::Bool,
    }
}

struct Generator {
    returns: HashMap<String, Type>,
    strings: Vec<String>,
    labels: usize,
    // state of the function being generated
    code: String,
    scopes: Vec<HashMap<String, (usize, Type)>>,
    used: usize,
    most_used: usize,
    most_args: usize,
    exit_label: usize,
}

/// `program` must already have passed `sema::check`.
pub fn generate(program: &[Function]) -> String {
    let returns = program
        .iter()
        .map(|f| {
            let ty = f.return_type.as_deref().map_or(Type::Nothing, type_of_name);
            (f.name.clone(), ty)
        })
        .collect();
    let mut generator = Generator {
        returns,
        strings: Vec::new(),
        labels: 0,
        code: String::new(),
        scopes: Vec::new(),
        used: 0,
        most_used: 0,
        most_args: 4,
        exit_label: 0,
    };

    let functions: String = program.iter().map(|f| generator.function(f)).collect();

    let mut data = String::new();
    let fixed = ["true", "false", "lust: number overflow", "lust: divided by zero", "lust: out of memory"];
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
         extern HeapReAlloc:PROC\n\n\
         .data\n\
         newline BYTE 10\n\
         {data}\n\
         .code\n\
         {RUNTIME}\n\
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
        self.scopes.last_mut().unwrap().insert(name.to_string(), (index, ty));
        index
    }

    fn lookup(&self, name: &str) -> (usize, Type) {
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

    fn jump_if_false(&mut self, condition: &Expr, target: usize) {
        self.expr(condition);
        self.line("test rax, rax");
        self.line(&format!("jz L{target}"));
    }

    fn statement(&mut self, statement: &Stmt) {
        match &statement.kind {
            StmtKind::Declare { name, value, .. } => {
                let ty = self.expr(value);
                let index = self.declare(name, ty);
                self.line(&format!("mov {}, rax", slot(index)));
            }
            StmtKind::Assign { name, value } => {
                self.expr(value);
                let (index, _) = self.lookup(name);
                self.line(&format!("mov {}, rax", slot(index)));
            }
            StmtKind::Give(value) => {
                if let Some(value) = value {
                    self.expr(value);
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
                self.block(body);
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
                self.block(body);
                // Stop before adding 1, so the largest int can't overflow.
                self.line(&format!("mov rax, {}", slot(counter)));
                self.line(&format!("cmp rax, {}", slot(limit)));
                self.line(&format!("jge L{done}"));
                self.line(&format!("inc {}", slot(counter)));
                self.line(&format!("jmp L{top}"));
                self.place(done);
                self.scopes.pop();
            }
            StmtKind::Expr(expr) => {
                self.expr(expr);
            }
        }
    }

    fn expr(&mut self, expr: &Expr) -> Type {
        match expr {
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
                let (index, ty) = self.lookup(name);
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
            Expr::Call { name, args } => self.call(name, args),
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

        if name == "consume" {
            self.line("call lust_consume");
            return Type::Str;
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
    call lf_main
    xor ecx, ecx
    call ExitProcess
lust_start ENDP

; rcx = bytes, rdx = length
lust_write PROC
    sub rsp, 72
    mov [rsp+48], rcx
    mov [rsp+56], rdx
    mov ecx, -11
    call GetStdHandle
    mov rcx, rax
    mov rdx, [rsp+48]
    mov r8, [rsp+56]
    lea r9, [rsp+40]
    mov QWORD PTR [rsp+32], 0
    call WriteFile
    add rsp, 72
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

; rcx = size, gives a new block. Windows frees them all when the program ends.
lust_alloc PROC
    sub rsp, 40
    mov [rsp+32], rcx
    call GetProcessHeap
    mov rcx, rax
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

; Reads one line, one byte at a time so nothing after it is taken.
; rbx = string, rsi = length, rdi = room, r12 = input
lust_consume PROC
    push rbx
    push rsi
    push rdi
    push r12
    sub rsp, 56
    mov ecx, -10
    call GetStdHandle
    mov r12, rax
    mov edi, 64
    mov ecx, 72
    call lust_alloc
    mov rbx, rax
    xor esi, esi
consume_next:
    mov rcx, r12
    lea rdx, [rsp+48]
    mov r8d, 1
    lea r9, [rsp+40]
    mov QWORD PTR [rsp+32], 0
    mov QWORD PTR [rsp+40], 0
    call ReadFile
    test eax, eax
    jz consume_end
    cmp DWORD PTR [rsp+40], 0
    je consume_end
    cmp BYTE PTR [rsp+48], 10
    je consume_end
    cmp rsi, rdi
    jb consume_store
    add rdi, rdi
    call GetProcessHeap
    mov rcx, rax
    xor edx, edx
    mov r8, rbx
    lea r9, [rdi+8]
    call HeapReAlloc
    test rax, rax
    jz lust_no_memory
    mov rbx, rax
consume_store:
    mov al, [rsp+48]
    mov [rbx+rsi+8], al
    inc rsi
    jmp consume_next
consume_end:
    ; Windows ends lines with 13 10, so drop the 13
    test rsi, rsi
    jz consume_done
    cmp BYTE PTR [rbx+rsi+7], 13
    jne consume_done
    dec rsi
consume_done:
    mov [rbx], rsi
    mov rax, rbx
    add rsp, 56
    pop r12
    pop rdi
    pop rsi
    pop rbx
    ret
lust_consume ENDP
"#;
