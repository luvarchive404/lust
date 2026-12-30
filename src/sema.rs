//! Semantic analysis: checks names, types and mutability.

use std::collections::HashMap;

use crate::ast::*;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Type {
    Int,
    Str,
    Bool,
    Nothing,
}

impl Type {
    fn name(self) -> &'static str {
        match self {
            Type::Int => "int",
            Type::Str => "str",
            Type::Bool => "bool",
            Type::Nothing => "nothing",
        }
    }

    fn from_name(name: &str) -> Result<Type, String> {
        match name {
            "int" => Ok(Type::Int),
            "str" => Ok(Type::Str),
            "bool" => Ok(Type::Bool),
            _ => Err(format!("unknown type '{name}'")),
        }
    }
}

struct Signature {
    params: Vec<Type>,
    returns: Type,
}

#[derive(Clone, Copy)]
struct Variable {
    ty: Type,
    mutable: bool,
}

struct Checker {
    functions: HashMap<String, Signature>,
    scopes: Vec<HashMap<String, Variable>>,
    returns: Type,
}

pub fn check(program: &[Function]) -> Result<(), String> {
    let mut checker = Checker { functions: HashMap::new(), scopes: Vec::new(), returns: Type::Nothing };

    // Collect signatures first, so functions can be called before they are written.
    for function in program {
        let name = &function.name;
        let params = function
            .params
            .iter()
            .map(|p| Type::from_name(&p.type_name))
            .collect::<Result<Vec<_>, _>>()?;
        let returns = match &function.return_type {
            Some(type_name) => Type::from_name(type_name)?,
            None => Type::Nothing,
        };
        if name == "pour" {
            return Err("'pour' is built in, pick another name".to_string());
        }
        if checker.functions.insert(name.clone(), Signature { params, returns }).is_some() {
            return Err(format!("'{name}' is defined twice"));
        }
    }

    match checker.functions.get("main") {
        Some(main) if main.params.is_empty() && main.returns == Type::Nothing => {}
        Some(_) => return Err("'main' takes nothing and gives nothing".to_string()),
        None => return Err("there is no 'lf main()'".to_string()),
    }

    for function in program {
        checker
            .function(function)
            .map_err(|message| format!("in lf {}: {message}", function.name))?;
    }
    Ok(())
}

fn always_gives(body: &[Stmt]) -> bool {
    body.iter().any(|statement| match statement {
        Stmt::Give(_) => true,
        Stmt::When { branches, otherwise } => {
            branches.iter().all(|(_, b)| always_gives(b)) && always_gives(otherwise)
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
        self.returns = self.functions[&function.name].returns;
        self.scopes = vec![HashMap::new()];
        for param in &function.params {
            self.declare(&param.name, Type::from_name(&param.type_name)?, false)?;
        }
        for statement in &function.body {
            self.statement(statement)?;
        }
        if self.returns != Type::Nothing && !always_gives(&function.body) {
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

    fn statement(&mut self, statement: &Stmt) -> Result<(), String> {
        match statement {
            Stmt::Declare { name, mutable, type_name, value } => {
                let ty = self.value(value)?;
                if let Some(type_name) = type_name {
                    expect(Type::from_name(type_name)?, ty, &format!("'{name}'"))?;
                }
                self.declare(name, ty, *mutable)
            }
            Stmt::Assign { name, value } => {
                let variable = self.lookup(name)?;
                if !variable.mutable {
                    return Err(format!("'{name}' can't change, declare it with 'shift'"));
                }
                let ty = self.value(value)?;
                expect(variable.ty, ty, &format!("'{name}'"))
            }
            Stmt::Give(value) => {
                let ty = match value {
                    Some(value) => self.value(value)?,
                    None => Type::Nothing,
                };
                expect(self.returns, ty, "'give'")
            }
            Stmt::When { branches, otherwise } => {
                for (condition, body) in branches {
                    let ty = self.value(condition)?;
                    expect(Type::Bool, ty, "'when'")?;
                    self.block(body)?;
                }
                self.block(otherwise)
            }
            Stmt::While { condition, body } => {
                let ty = self.value(condition)?;
                expect(Type::Bool, ty, "'while'")?;
                self.block(body)
            }
            Stmt::Each { name, from, to, body } => {
                for bound in [from, to] {
                    let ty = self.value(bound)?;
                    expect(Type::Int, ty, "'each'")?;
                }
                self.scopes.push(HashMap::new());
                let result = self.declare(name, Type::Int, false).and_then(|()| self.block(body));
                self.scopes.pop();
                result
            }
            Stmt::Expr(expr) => self.expr(expr).map(|_| ()),
        }
    }

    /// An expression whose result gets used, so it must produce something.
    fn value(&mut self, expr: &Expr) -> Result<Type, String> {
        match self.expr(expr)? {
            Type::Nothing => Err("that call gives nothing back".to_string()),
            ty => Ok(ty),
        }
    }

    fn expr(&mut self, expr: &Expr) -> Result<Type, String> {
        match expr {
            Expr::Int(_) => Ok(Type::Int),
            Expr::Str(_) => Ok(Type::Str),
            Expr::Bool(_) => Ok(Type::Bool),
            Expr::Name(name) => Ok(self.lookup(name)?.ty),
            Expr::Call { name, args } => {
                let types = args
                    .iter()
                    .map(|a| self.value(a))
                    .collect::<Result<Vec<_>, _>>()?;
                if name == "pour" {
                    return if types.len() == 1 {
                        Ok(Type::Nothing)
                    } else {
                        Err("'pour' takes exactly one thing".to_string())
                    };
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
                    Less | LessEq | Greater | GreaterEq => (Type::Int, Type::Bool),
                    Add | Sub | Mul | Div | Rem => (Type::Int, Type::Int),
                };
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

    fn run(source: &str) -> Result<(), String> {
        check(&parse(lex(source).unwrap()).unwrap())
    }

    #[test]
    fn accepts_a_good_program() {
        assert_eq!(run("lf main()\n shift x = 1\n x = x + 1\n pour(x)\nend"), Ok(()));
    }

    #[test]
    fn keep_cannot_change() {
        assert!(run("lf main()\n keep x = 1\n x = 2\nend").unwrap_err().contains("can't change"));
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

    #[test]
    fn every_path_must_give() {
        assert!(run("lf f() -> int\n when true\n give 1\n end\nend\nlf main()\nend").is_err());
    }
}
