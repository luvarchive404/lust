//! Semantic analysis: checks names, types and mutability.

use std::collections::HashMap;

use crate::ast::*;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Type {
    Int,
    Str,
    Bool,
    Nothing,
    List(Item),
    Form(&'static str),
}

/// What a list can hold.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Item {
    Int,
    Str,
    Bool,
}

impl Item {
    fn ty(self) -> Type {
        match self {
            Item::Int => Type::Int,
            Item::Str => Type::Str,
            Item::Bool => Type::Bool,
        }
    }
}

impl Type {
    fn list_of(item: Type) -> Result<Type, String> {
        match item {
            Type::Int => Ok(Type::List(Item::Int)),
            Type::Str => Ok(Type::List(Item::Str)),
            Type::Bool => Ok(Type::List(Item::Bool)),
            _ => Err("a list can only hold int, str or bool".to_string()),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Type::Int => "int",
            Type::Str => "str",
            Type::Bool => "bool",
            Type::Nothing => "nothing",
            Type::List(Item::Int) => "[int]",
            Type::List(Item::Str) => "[str]",
            Type::List(Item::Bool) => "[bool]",
            Type::Form(name) => name,
        }
    }

    fn from_name(name: &str) -> Result<Type, String> {
        if let Some(item) = name.strip_prefix('[').and_then(|n| n.strip_suffix(']')) {
            return Type::list_of(Type::from_name(item)?);
        }
        match name {
            "int" => Ok(Type::Int),
            "str" => Ok(Type::Str),
            "bool" => Ok(Type::Bool),
            _ => Err(format!("unknown type '{name}'")),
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
}

struct Checker {
    /// Line being checked, used to place an error.
    line: Option<usize>,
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
        functions: HashMap::new(),
        forms: HashMap::new(),
        scopes: Vec::new(),
        returns: Type::Nothing,
        loops: 0,
    };
    checker
        .program(program)
        .map_err(|message| SemaError { message, line: checker.line })
}

impl Checker {
    fn type_of(&self, name: &str) -> Result<Type, String> {
        match self.forms.get_key_value(name) {
            Some((&form, _)) => Ok(Type::Form(form)),
            None => Type::from_name(name),
        }
    }

    fn add_form(&mut self, form: &Form) -> Result<(), String> {
        let name = &form.name;
        if BUILT_IN.contains(&name.as_str()) || ["int", "str", "bool"].contains(&name.as_str()) {
            return Err(format!("'{name}' is built in, pick another name"));
        }
        if form.fields.is_empty() {
            return Err(format!("form '{name}' needs at least one field"));
        }
        let mut fields: Vec<(String, Type)> = Vec::new();
        for field in &form.fields {
            if fields.iter().any(|(other, _)| *other == field.name) {
                return Err(format!("'{}' is in form '{name}' twice", field.name));
            }
            let ty = Type::from_name(&field.type_name)
                .ok()
                .filter(|ty| matches!(ty, Type::Int | Type::Str | Type::Bool))
                .ok_or_else(|| "a form field can only be int, str or bool".to_string())?;
            fields.push((field.name.clone(), ty));
        }
        // Lives as long as the compiler runs, which keeps `Type` easy to copy.
        let key: &'static str = Box::leak(name.clone().into_boxed_str());
        if self.forms.insert(key, fields).is_some() {
            return Err(format!("'{name}' is defined twice"));
        }
        Ok(())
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
            self.line = Some(form.line);
            self.add_form(form)?;
        }
        let program = &program.functions;
        // Collect signatures first, so functions can be called before they are written.
        for function in program {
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

        self.line = program.iter().find(|f| f.name == "main").map(|f| f.line);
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
            StmtKind::AssignItem { name, index, value } => {
                let item = self.changeable_list(name)?;
                let ty = self.value(index)?;
                expect(Type::Int, ty, "a position")?;
                let ty = self.value(value)?;
                expect(item.ty(), ty, &format!("an item of '{name}'"))
            }
            StmtKind::AssignField { name, field, value } => {
                let variable = self.lookup(name)?;
                let wanted = self.field(variable.ty, field)?;
                if !variable.mutable {
                    return Err(format!("'{name}' can't change, declare it with 'shift'"));
                }
                let ty = self.value(value)?;
                expect(wanted, ty, &format!("'{name}.{field}'"))
            }
            StmtKind::EachItem { name, list, body } => {
                let item = match self.value(list)? {
                    Type::List(item) => item,
                    other => return Err(format!("'each' needs a list, got {}", other.name())),
                };
                self.scopes.push(HashMap::new());
                let result = self.declare(name, item.ty(), false).and_then(|()| self.loop_block(body));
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
            (Expr::List(items), Type::List(_)) if items.is_empty() => Ok(wanted),
            _ => self.value(expr),
        }
    }

    /// The list called `name`, which must be a `shift` variable.
    fn changeable_list(&self, name: &str) -> Result<Item, String> {
        let variable = self.lookup(name)?;
        let Type::List(item) = variable.ty else {
            return Err(format!("'{name}' is not a list"));
        };
        if !variable.mutable {
            return Err(format!("'{name}' can't change, declare it with 'shift'"));
        }
        Ok(item)
    }

    fn expr(&mut self, expr: &Expr) -> Result<Type, String> {
        match expr {
            Expr::List(items) => {
                let Some((first, rest)) = items.split_first() else {
                    return Err("an empty list needs a type, like 'shift x: [int] = []'".to_string());
                };
                let item = self.value(first)?;
                for other in rest {
                    let ty = self.value(other)?;
                    expect(item, ty, "every item in this list")?;
                }
                Type::list_of(item)
            }
            Expr::Index { list, index } => {
                let list = self.value(list)?;
                // A character of a str is itself a str.
                let item = match list {
                    Type::List(item) => item.ty(),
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
                        let ty = self.value(value)?;
                        expect(*wanted, ty, &format!("'{form}.{field}'"))?;
                    }
                    return Ok(Type::Form(form));
                }
                if name == "put" {
                    let [Expr::Name(list), value] = args.as_slice() else {
                        return Err("'put' takes a list's name and what to add".to_string());
                    };
                    let item = self.changeable_list(list)?;
                    let ty = self.value(value)?;
                    expect(item.ty(), ty, &format!("an item of '{list}'"))?;
                    return Ok(Type::Nothing);
                }
                if name == "take" {
                    let [Expr::Name(list), position] = args.as_slice() else {
                        return Err("'take' takes a list's name and a position".to_string());
                    };
                    let item = self.changeable_list(list)?;
                    let ty = self.value(position)?;
                    expect(Type::Int, ty, "a position")?;
                    return Ok(item.ty());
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
    fn lists_are_checked() {
        let main = |body: &str| run(&format!("lf main()\n {body}\nend"));
        assert_eq!(main("shift x: [int] = []\n put(x, 1)\n x[1] = count(x)\n x = []"), Ok(()));
        assert!(main("keep x = [1]\n put(x, 2)").is_err());
        assert!(main("keep x = [1]\n x[1] = 2").is_err());
        assert!(main("shift x = [1]\n put(x, \"a\")").is_err());
        assert!(main("keep x = [1, \"a\"]").is_err());
        assert!(main("keep x = []").is_err());
        assert!(main("keep x = [[1]]").is_err());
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
        assert!(main("keep x = [P(1)]").is_err());
    }

    #[test]
    fn every_path_must_give() {
        assert!(run("lf f() -> int\n when true\n give 1\n end\nend\nlf main()\nend").is_err());
    }
}
