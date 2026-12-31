//! Semantic analysis: checks names, types and mutability.

use std::collections::{HashMap, HashSet};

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

impl Type {
    fn list_of(item: Type) -> Type {
        // Lives as long as the compiler runs, which keeps `Type` easy to copy.
        Type::List(Box::leak(Box::new(item)))
    }

    fn name(self) -> &'static str {
        match self {
            Type::Int => "int",
            Type::Str => "str",
            Type::Bool => "bool",
            Type::Nothing => "nothing",
            Type::List(item) => Box::leak(format!("[{}]", item.name()).into_boxed_str()),
            Type::Form(name) => name,
        }
    }
}

const BUILT_IN: [&str; 8] = ["pour", "consume", "number", "put", "take", "count", "text", "random"];

struct Signature {
    params: Vec<Type>,
    returns: Type,
}

#[derive(Clone, Copy)]
struct Variable {
    ty: Type,
    mutable: bool,
}

/// What is wrong, and where. A missing `main` has no line.
#[derive(Debug, PartialEq)]
pub struct SemaError {
    pub message: String,
    pub line: Option<usize>,
    /// Which file the line is in.
    pub file: usize,
}

struct Checker {
    /// Line being checked, used to place an error.
    line: Option<usize>,
    file: usize,
    functions: HashMap<String, Signature>,
    forms: HashMap<&'static str, Vec<(String, Type)>>,
    scopes: Vec<HashMap<String, Variable>>,
    returns: Type,
    /// How many loops we are inside.
    loops: usize,
}

pub fn check(program: &Program) -> Result<(), SemaError> {
    let mut checker = Checker {
        line: None,
        file: 0,
        functions: HashMap::new(),
        forms: HashMap::new(),
        scopes: Vec::new(),
        returns: Type::Nothing,
        loops: 0,
    };
    checker
        .program(program)
        .map_err(|message| SemaError { message, line: checker.line, file: checker.file })
}

impl Checker {
    fn type_of(&self, name: &str) -> Result<Type, String> {
        if let Some(item) = name.strip_prefix('[').and_then(|n| n.strip_suffix(']')) {
            return Ok(Type::list_of(self.type_of(item)?));
        }
        match name {
            "int" => Ok(Type::Int),
            "str" => Ok(Type::Str),
            "bool" => Ok(Type::Bool),
            _ => match self.forms.get_key_value(name) {
                Some((&form, _)) => Ok(Type::Form(form)),
                None => Err(format!("unknown type '{name}'")),
            },
        }
    }

    /// Notes the form's name first, so fields can use forms written later.
    fn name_form(&mut self, form: &Form) -> Result<(), String> {
        let name = &form.name;
        if BUILT_IN.contains(&name.as_str()) || ["int", "str", "bool"].contains(&name.as_str()) {
            return Err(format!("'{name}' is built in, pick another name"));
        }
        if form.fields.is_empty() {
            return Err(format!("form '{name}' needs at least one field"));
        }
        let key: &'static str = Box::leak(name.clone().into_boxed_str());
        if self.forms.insert(key, Vec::new()).is_some() {
            return Err(format!("'{name}' is defined twice"));
        }
        Ok(())
    }

    fn add_fields(&mut self, form: &Form) -> Result<(), String> {
        let name = &form.name;
        let mut fields: Vec<(String, Type)> = Vec::new();
        for field in &form.fields {
            if fields.iter().any(|(other, _)| *other == field.name) {
                return Err(format!("'{}' is in form '{name}' twice", field.name));
            }
            fields.push((field.name.clone(), self.type_of(&field.type_name)?));
        }
        *self.forms.get_mut(name.as_str()).expect("named already") = fields;
        Ok(())
    }

    /// Whether a value of type `ty` can have the form `target` somewhere inside.
    fn holds(&self, ty: Type, target: &str, seen: &mut HashSet<&'static str>) -> bool {
        match ty {
            Type::List(item) => self.holds(*item, target, seen),
            Type::Form(form) => {
                form == target
                    || (seen.insert(form)
                        && self.forms[form].iter().any(|(_, ty)| self.holds(*ty, target, seen)))
            }
            _ => false,
        }
    }

    /// Where `field` sits in the form, and its type.
    fn field(&self, ty: Type, field: &str) -> Result<Type, String> {
        let Type::Form(form) = ty else {
            return Err(format!("'.{field}' needs a form, got {}", ty.name()));
        };
        self.forms[form]
            .iter()
            .find(|(name, _)| name == field)
            .map(|(_, ty)| *ty)
            .ok_or_else(|| format!("form '{form}' has no field '{field}'"))
    }

    fn program(&mut self, program: &Program) -> Result<(), String> {
        for form in &program.forms {
            self.file = form.file;
            self.line = Some(form.line);
            self.name_form(form)?;
        }
        for form in &program.forms {
            self.file = form.file;
            self.line = Some(form.line);
            self.add_fields(form)?;
        }
        for form in &program.forms {
            self.file = form.file;
            self.line = Some(form.line);
            let name = form.name.as_str();
            let mut seen = HashSet::new();
            if self.forms[name].iter().any(|(_, ty)| self.holds(*ty, name, &mut seen)) {
                return Err(format!("form '{name}' can't contain itself"));
            }
        }
        let program = &program.functions;
        // Collect signatures first, so functions can be called before they are written.
        for function in program {
            self.file = function.file;
            self.line = Some(function.line);
            let name = &function.name;
            let params = function
                .params
                .iter()
                .map(|p| self.type_of(&p.type_name))
                .collect::<Result<Vec<_>, _>>()?;
            let returns = match &function.return_type {
                Some(type_name) => self.type_of(type_name)?,
                None => Type::Nothing,
            };
            if BUILT_IN.contains(&name.as_str()) {
                return Err(format!("'{name}' is built in, pick another name"));
            }
            if self.forms.contains_key(name.as_str()) {
                return Err(format!("'{name}' is already a form"));
            }
            if self.functions.insert(name.clone(), Signature { params, returns }).is_some() {
                return Err(format!("'{name}' is defined twice"));
            }
        }

        let main = program.iter().find(|f| f.name == "main");
        self.file = main.map_or(0, |f| f.file);
        self.line = main.map(|f| f.line);
        match self.functions.get("main") {
            Some(main) if main.params.is_empty() && main.returns == Type::Nothing => {}
            Some(_) => return Err("'main' takes nothing and gives nothing".to_string()),
            None => return Err("there is no 'lf main()'".to_string()),
        }

        for function in program {
            self
                .function(function)
                .map_err(|message| format!("in lf {}: {message}", function.name))?;
        }
        Ok(())
    }
}

fn always_gives(body: &[Stmt]) -> bool {
    body.iter().any(|statement| match &statement.kind {
        StmtKind::Give(_) => true,
        StmtKind::When { branches, otherwise } => {
            branches.iter().all(|b| always_gives(&b.body)) && always_gives(otherwise)
        }
        StmtKind::Pool(body) => always_gives(body),
        _ => false,
    })
}

fn expect(wanted: Type, found: Type, what: &str) -> Result<(), String> {
    if wanted == found {
        Ok(())
    } else {
        Err(format!("{what} needs {}, got {}", wanted.name(), found.name()))
    }
}

impl Checker {
    fn function(&mut self, function: &Function) -> Result<(), String> {
        self.file = function.file;
        self.line = Some(function.line);
        self.returns = self.functions[&function.name].returns;
        self.scopes = vec![HashMap::new()];
        for param in &function.params {
            let ty = self.type_of(&param.type_name)?;
            self.declare(&param.name, ty, false)?;
        }
        for statement in &function.body {
            self.statement(statement)?;
        }
        if self.returns != Type::Nothing && !always_gives(&function.body) {
            self.file = function.file;
            self.line = Some(function.line);
            return Err(format!("not every path gives a {}", self.returns.name()));
        }
        Ok(())
    }

    fn declare(&mut self, name: &str, ty: Type, mutable: bool) -> Result<(), String> {
        let scope = self.scopes.last_mut().expect("inside a function");
        if scope.insert(name.to_string(), Variable { ty, mutable }).is_some() {
            return Err(format!("'{name}' already exists here"));
        }
        Ok(())
    }

    fn lookup(&self, name: &str) -> Result<Variable, String> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).copied())
            .ok_or_else(|| format!("'{name}' doesn't exist"))
    }

    fn block(&mut self, body: &[Stmt]) -> Result<(), String> {
        self.scopes.push(HashMap::new());
        let result = body.iter().try_for_each(|s| self.statement(s));
        self.scopes.pop();
        result
    }

    /// Like `block`, but `break` and `continue` are allowed inside.
    fn loop_block(&mut self, body: &[Stmt]) -> Result<(), String> {
        self.loops += 1;
        let result = self.block(body);
        self.loops -= 1;
        result
    }

    fn statement(&mut self, statement: &Stmt) -> Result<(), String> {
        self.line = Some(statement.line);
        match &statement.kind {
            StmtKind::Declare { name, mutable, type_name, value } => {
                let ty = match type_name {
                    Some(type_name) => {
                        let wanted = self.type_of(type_name)?;
                        let found = self.wanted(value, wanted)?;
                        expect(wanted, found, &format!("'{name}'"))?;
                        wanted
                    }
                    None => self.value(value)?,
                };
                self.declare(name, ty, *mutable)
            }
            StmtKind::Assign { name, value } => {
                let variable = self.lookup(name)?;
                if !variable.mutable {
                    return Err(format!("'{name}' can't change, declare it with 'shift'"));
                }
                let ty = self.wanted(value, variable.ty)?;
                expect(variable.ty, ty, &format!("'{name}'"))
            }
            StmtKind::AssignPlace { target, value } => {
                let wanted = self.place(target)?;
                let ty = self.wanted(value, wanted)?;
                expect(wanted, ty, "that spot")
            }
            StmtKind::EachItem { name, list, body } => {
                let item = match self.value(list)? {
                    Type::List(item) => *item,
                    other => return Err(format!("'each' needs a list, got {}", other.name())),
                };
                self.scopes.push(HashMap::new());
                let result = self.declare(name, item, false).and_then(|()| self.loop_block(body));
                self.scopes.pop();
                result
            }
            StmtKind::Give(value) => {
                let ty = match value {
                    Some(value) => self.wanted(value, self.returns)?,
                    None => Type::Nothing,
                };
                expect(self.returns, ty, "'give'")
            }
            StmtKind::When { branches, otherwise } => {
                for Branch { line, condition, body } in branches {
                    self.line = Some(*line);
                    let ty = self.value(condition)?;
                    expect(Type::Bool, ty, "'when'")?;
                    self.block(body)?;
                }
                self.block(otherwise)
            }
            StmtKind::While { condition, body } => {
                let ty = self.value(condition)?;
                expect(Type::Bool, ty, "'while'")?;
                self.loop_block(body)
            }
            StmtKind::Each { name, from, to, body } => {
                for bound in [from, to] {
                    let ty = self.value(bound)?;
                    expect(Type::Int, ty, "'each'")?;
                }
                self.scopes.push(HashMap::new());
                let result = self.declare(name, Type::Int, false).and_then(|()| self.loop_block(body));
                self.scopes.pop();
                result
            }
            StmtKind::Break if self.loops == 0 => Err("'break' only works inside a loop".to_string()),
            StmtKind::Continue if self.loops == 0 => {
                Err("'continue' only works inside a loop".to_string())
            }
            StmtKind::Break | StmtKind::Continue => Ok(()),
            StmtKind::Pool(body) => self.block(body),
            StmtKind::Expr(expr) => self.expr(expr).map(|_| ()),
        }
    }

    /// An expression whose result gets used, so it must produce something.
    fn value(&mut self, expr: &Expr) -> Result<Type, String> {
        match self.expr(expr)? {
            Type::Nothing => Err("that call gives nothing back".to_string()),
            ty => Ok(ty),
        }
    }

    /// Like `value`, but `[]` can take its type from where it is going.
    fn wanted(&mut self, expr: &Expr, wanted: Type) -> Result<Type, String> {
        match (expr, wanted) {
            (Expr::List(items), Type::List(item)) => {
                for value in items {
                    let ty = self.wanted(value, *item)?;
                    expect(*item, ty, "every item in this list")?;
                }
                Ok(wanted)
            }
            _ => self.value(expr),
        }
    }

    /// The type of something that is about to change. It has to start at a
    /// `shift` variable, like `team` in `team[1].hp`.
    fn place(&mut self, expr: &Expr) -> Result<Type, String> {
        match expr {
            Expr::Name(name) => {
                let variable = self.lookup(name)?;
                if !variable.mutable {
                    return Err(format!("'{name}' can't change, declare it with 'shift'"));
                }
                Ok(variable.ty)
            }
            Expr::Index { list, index } => {
                let item = match self.place(list)? {
                    Type::List(item) => *item,
                    other => return Err(format!("only a list's items can change, got {}", other.name())),
                };
                let ty = self.value(index)?;
                expect(Type::Int, ty, "a position")?;
                Ok(item)
            }
            Expr::Field { value, field } => {
                let ty = self.place(value)?;
                self.field(ty, field)
            }
            _ => Err("only something kept in a variable can change".to_string()),
        }
    }

    fn expr(&mut self, expr: &Expr) -> Result<Type, String> {
        match expr {
            Expr::List(items) => {
                let Some((first, rest)) = items.split_first() else {
                    return Err("an empty list needs a type, like 'shift x: [int] = []'".to_string());
                };
                let item = self.value(first)?;
                for other in rest {
                    let ty = self.wanted(other, item)?;
                    expect(item, ty, "every item in this list")?;
                }
                Ok(Type::list_of(item))
            }
            Expr::Index { list, index } => {
                let list = self.value(list)?;
                // A character of a str is itself a str.
                let item = match list {
                    Type::List(item) => *item,
                    Type::Str => Type::Str,
                    other => {
                        return Err(format!("'[ ]' needs a list or str, got {}", other.name()))
                    }
                };
                let ty = self.value(index)?;
                expect(Type::Int, ty, "a position")?;
                Ok(item)
            }
            Expr::Field { value, field } => {
                let ty = self.value(value)?;
                self.field(ty, field)
            }
            Expr::Int(_) => Ok(Type::Int),
            Expr::Str(_) => Ok(Type::Str),
            Expr::Bool(_) => Ok(Type::Bool),
            Expr::Name(name) => Ok(self.lookup(name)?.ty),
            Expr::Call { name, args } => {
                // `Player("Ana", 100)` makes a form, one value per field.
                if let Some((&form, fields)) = self.forms.get_key_value(name.as_str()) {
                    let fields = fields.clone();
                    if fields.len() != args.len() {
                        return Err(format!("'{form}' has {} fields, got {}", fields.len(), args.len()));
                    }
                    for ((field, wanted), value) in fields.iter().zip(args) {
                        let ty = self.wanted(value, *wanted)?;
                        expect(*wanted, ty, &format!("'{form}.{field}'"))?;
                    }
                    return Ok(Type::Form(form));
                }
                if name == "put" {
                    let [list, value] = args.as_slice() else {
                        return Err("'put' takes a list and what to add".to_string());
                    };
                    let Type::List(item) = self.place(list)? else {
                        return Err("'put' needs a list".to_string());
                    };
                    let ty = self.wanted(value, *item)?;
                    expect(*item, ty, "an item of that list")?;
                    return Ok(Type::Nothing);
                }
                if name == "take" {
                    let [list, position] = args.as_slice() else {
                        return Err("'take' takes a list and a position".to_string());
                    };
                    let Type::List(item) = self.place(list)? else {
                        return Err("'take' needs a list".to_string());
                    };
                    let ty = self.value(position)?;
                    expect(Type::Int, ty, "a position")?;
                    return Ok(*item);
                }
                let params = self.functions.get(name).map(|s| s.params.clone()).unwrap_or_default();
                let types = args
                    .iter()
                    .enumerate()
                    .map(|(i, a)| match params.get(i) {
                        Some(&param) => self.wanted(a, param),
                        None => self.value(a),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if name == "count" {
                    return match types.as_slice() {
                        [Type::List(_) | Type::Str] => Ok(Type::Int),
                        _ => Err("'count' takes one list or str".to_string()),
                    };
                }
                if name == "text" {
                    return match types.as_slice() {
                        [Type::Int] => Ok(Type::Str),
                        _ => Err("'text' takes one int".to_string()),
                    };
                }
                if name == "random" {
                    return match types.as_slice() {
                        [Type::Int, Type::Int] => Ok(Type::Int),
                        _ => Err("'random' takes two ints, the lowest and the highest".to_string()),
                    };
                }
                if name == "pour" {
                    if let [Type::Form(_)] = types.as_slice() {
                        return Err("'pour' can't print a whole form, pick a field".to_string());
                    }
                    if let [Type::List(_)] = types.as_slice() {
                        return Err("'pour' can't print a whole list, use 'each'".to_string());
                    }
                    return if types.len() == 1 {
                        Ok(Type::Nothing)
                    } else {
                        Err("'pour' takes exactly one thing".to_string())
                    };
                }
                if name == "consume" {
                    return if types.is_empty() {
                        Ok(Type::Str)
                    } else {
                        Err("'consume' takes nothing".to_string())
                    };
                }
                if name == "number" {
                    // The text, and optionally what to give if it isn't a number.
                    let Some((&text, fallback)) = types.split_first() else {
                        return Err("'number' needs some text".to_string());
                    };
                    if fallback.len() > 1 {
                        return Err("'number' takes a text and at most one fallback".to_string());
                    }
                    expect(Type::Str, text, "'number'")?;
                    if let Some(&fallback) = fallback.first() {
                        expect(Type::Int, fallback, "the fallback of 'number'")?;
                    }
                    return Ok(Type::Int);
                }
                let signature = self
                    .functions
                    .get(name)
                    .ok_or_else(|| format!("there is no lf called '{name}'"))?;
                if signature.params.len() != types.len() {
                    return Err(format!(
                        "'{name}' takes {} arguments, got {}",
                        signature.params.len(),
                        types.len()
                    ));
                }
                for (wanted, found) in signature.params.iter().zip(types) {
                    expect(*wanted, found, &format!("'{name}'"))?;
                }
                Ok(signature.returns)
            }
            Expr::Unary { op, value } => {
                let ty = self.value(value)?;
                let wanted = match op {
                    UnaryOp::Negate => Type::Int,
                    UnaryOp::Not => Type::Bool,
                };
                expect(wanted, ty, "that operator")?;
                Ok(wanted)
            }
            Expr::Binary { op, left, right } => {
                use BinaryOp::*;
                let left = self.value(left)?;
                let right = self.value(right)?;
                let (wanted, result) = match op {
                    Or | And => (Type::Bool, Type::Bool),
                    Eq | NotEq => (left, Type::Bool),
                    // `+` also joins two strings.
                    Add if left == Type::Str => (Type::Str, Type::Str),
                    Less | LessEq | Greater | GreaterEq => (Type::Int, Type::Bool),
                    Add | Sub | Mul | Div | Rem => (Type::Int, Type::Int),
                };
                if matches!(left, Type::List(_)) {
                    return Err("that operator doesn't work on lists".to_string());
                }
                if matches!(left, Type::Form(_)) {
                    return Err("that operator doesn't work on forms".to_string());
                }
                expect(wanted, left, "that operator")?;
                expect(wanted, right, "that operator")?;
                Ok(result)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{lexer::lex, parser::parse};

    fn run(source: &str) -> Result<(), SemaError> {
        check(&parse(lex(source).unwrap()).unwrap())
    }

    #[test]
    fn accepts_a_good_program() {
        assert_eq!(run("lf main()\n shift x = 1\n x = x + 1\n pour(x)\nend"), Ok(()));
    }

    #[test]
    fn keep_cannot_change() {
        assert!(run("lf main()\n keep x = 1\n x = 2\nend").unwrap_err().message.contains("can't change"));
    }

    #[test]
    fn rejects_mixed_types() {
        assert!(run("lf main()\n pour(1 + \"a\")\nend").is_err());
    }

    #[test]
    fn rejects_unknown_names_and_wrong_arguments() {
        assert!(run("lf main()\n pour(nope)\nend").is_err());
        assert!(run("lf f(a: int)\nend\nlf main()\n f()\nend").is_err());
    }

    fn line_of(source: &str) -> Option<usize> {
        run(source).unwrap_err().line
    }

    #[test]
    fn errors_point_at_the_right_line() {
        // a plain statement
        assert_eq!(line_of("lf main()\n keep x = 1\n\n x = 2\nend"), Some(4));
        // inside a block, with a comment above
        assert_eq!(line_of("lf main()\n while true\n -- hi\n pour(nope)\n end\nend"), Some(4));
        // an orwhen condition, not the first 'when'
        assert_eq!(line_of("lf main()\n when true\n pour(1)\n orwhen 5\n end\nend"), Some(4));
        // problems with a whole function point at its 'lf'
        assert_eq!(line_of("lf main()\nend\nlf f() -> int\n pour(1)\nend"), Some(3));
        assert_eq!(line_of("lf main()\nend\nlf main()\nend"), Some(3));
        // nothing to point at
        assert_eq!(line_of("lf f()\nend"), None);
    }

    #[test]
    fn strings_join_only_with_strings() {
        assert_eq!(run("lf main()\n keep a = consume() + \"!\"\n pour(a)\nend"), Ok(()));
        assert!(run("lf main()\n pour(\"a\" + 1)\nend").is_err());
        assert!(run("lf main()\n pour(\"a\" - \"b\")\nend").is_err());
        assert!(run("lf main()\n pour(consume(\"a\"))\nend").is_err());
        assert!(run("lf consume()\nend\nlf main()\nend").is_err());
    }

    #[test]
    fn number_takes_text_and_an_int_fallback() {
        assert_eq!(run("lf main()\n pour(number(\"1\") + number(consume(), 0))\nend"), Ok(()));
        assert!(run("lf main()\n pour(number())\nend").is_err());
        assert!(run("lf main()\n pour(number(1))\nend").is_err());
        assert!(run("lf main()\n pour(number(\"1\", \"2\"))\nend").is_err());
        assert!(run("lf main()\n pour(number(\"1\", 2, 3))\nend").is_err());
    }

    #[test]
    fn take_is_checked() {
        let main = |body: &str| run(&format!("lf main()\n {body}\nend"));
        assert_eq!(main("shift x = [\"a\"]\n keep y = take(x, 1)\n pour(y + \"b\")"), Ok(()));
        assert!(main("keep x = [1]\n take(x, 1)").is_err());
        assert!(main("shift x = [1]\n take(x)").is_err());
        assert!(main("shift x = [1]\n take(x, \"a\")").is_err());
        assert!(main("take([1], 1)").is_err());
    }

    #[test]
    fn nesting_is_checked() {
        let with = |body: &str| run(&format!(
            "form Team\n players: [Player]\nend\nform Player\n hp: int\nend\nlf main()\n {body}\nend"
        ));
        assert_eq!(with("shift t = Team([])\n put(t.players, Player(1))\n t.players[1].hp = 2"), Ok(()));
        assert_eq!(with("keep g: [[int]] = [[], [1]]"), Ok(()));
        assert!(with("keep t = Team([])\n put(t.players, Player(1))").is_err());
        assert!(with("shift g = [[1]]\n g[1][1] = \"a\"").is_err());
        assert!(with("shift s = [\"ab\"]\n s[1][1] = \"c\"").is_err());
        assert!(with("keep g = [[1]]\n each row in g\n  put(row, 2)\n end").is_err());
        assert!(with("put([1], 2)").is_err());
        assert!(run("form A\n a: [A]\nend\nlf main()\nend").is_err());
        assert!(run("form A\n b: B\nend\nform B\n a: [A]\nend\nlf main()\nend").is_err());
    }

    #[test]
    fn lists_are_checked() {
        let main = |body: &str| run(&format!("lf main()\n {body}\nend"));
        assert_eq!(main("shift x: [int] = []\n put(x, 1)\n x[1] = count(x)\n x = []"), Ok(()));
        assert!(main("keep x = [1]\n put(x, 2)").is_err());
        assert!(main("keep x = [1]\n x[1] = 2").is_err());
        assert!(main("shift x = [1]\n put(x, \"a\")").is_err());
        assert!(main("keep x = [1, \"a\"]").is_err());
        assert!(main("keep x = []").is_err());
        assert!(main("pour([1])").is_err());
        assert!(main("pour([1] == [1])").is_err());
        assert!(run("lf put()\nend\nlf main()\nend").is_err());
    }

    #[test]
    fn break_and_continue_need_a_loop() {
        let main = |body: &str| run(&format!("lf main()\n {body}\nend"));
        assert_eq!(main("while true\n when true\n break\n end\n continue\n end"), Ok(()));
        assert!(main("break").is_err());
        assert!(main("when true\n continue\n end").is_err());
        assert!(main("each i in 1 to 2\n end\n break").is_err());
    }

    #[test]
    fn small_built_ins_are_checked() {
        let main = |body: &str| run(&format!("lf main()\n {body}\nend"));
        assert_eq!(main("pour(\"n: \" + text(5))\n pour(count(\"hi\"))\n pour(\"hi\"[1] + \"!\")\n pour(random(1, 6))"), Ok(()));
        assert!(main("pour(text(\"a\"))").is_err());
        assert!(main("pour(random(6))").is_err());
        assert!(main("pour(count(5))").is_err());
        assert!(main("shift s = \"hi\"\n s[1] = \"a\"").is_err());
        assert!(run("lf text()\nend\nlf main()\nend").is_err());
    }

    #[test]
    fn forms_are_checked() {
        let main = |body: &str| {
            run(&format!("form P\n hp: int\nend\nlf main()\n {body}\nend"))
        };
        assert_eq!(main("shift p = P(1)\n p.hp = p.hp + 1\n pour(p.hp)"), Ok(()));
        assert!(main("keep p = P(1)\n p.hp = 2").is_err());
        assert!(main("keep p = P(\"a\")").is_err());
        assert!(main("keep p = P(1)\n pour(p.mp)").is_err());
        assert!(main("pour(P(1))").is_err());
        assert!(main("pour(P(1) == P(1))").is_err());
    }

    #[test]
    fn every_path_must_give() {
        assert!(run("lf f() -> int\n when true\n give 1\n end\nend\nlf main()\nend").is_err());
    }
}
