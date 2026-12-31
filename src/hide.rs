//! `hide` keeps a name inside its file. Each hidden `lf` or `form` gets a
//! private name such as `helper?2`, so the rest of the compiler sees no clash.
//! `?` can't be typed in Lust, but the assembler accepts it in names.

use std::collections::HashSet;

use crate::ast::*;

/// Names that stay as they are, so the checker can still reject them.
const BUILT_IN: [&str; 11] =
    ["pour", "consume", "number", "put", "take", "count", "text", "random", "int", "str", "bool"];

/// Renames everything one file hides, everywhere that file mentions it.
pub fn apply(program: &mut Program, file: usize) {
    let forms = program.forms.iter().map(|f| (&f.name, f.hidden));
    let functions = program.functions.iter().map(|f| (&f.name, f.hidden));
    let all: Vec<(&String, bool)> = forms.chain(functions).collect();
    // A name both hidden and shared in one file is left for the checker to reject.
    let shared: HashSet<&String> = all.iter().filter(|(_, hidden)| !hidden).map(|(n, _)| *n).collect();
    let hidden: HashSet<String> = all
        .iter()
        .filter(|(name, hidden)| *hidden && !shared.contains(name) && !BUILT_IN.contains(&name.as_str()))
        .map(|(name, _)| (*name).clone())
        .collect();
    let names = Names { hidden, file };

    for form in &mut program.forms {
        names.name(&mut form.name);
        form.fields.iter_mut().for_each(|f| names.type_name(&mut f.type_name));
    }
    for function in &mut program.functions {
        names.name(&mut function.name);
        function.params.iter_mut().for_each(|p| names.type_name(&mut p.type_name));
        if let Some(returns) = &mut function.return_type {
            names.type_name(returns);
        }
        names.block(&mut function.body);
    }
}

/// Takes the private numbers back out of an error message.
pub fn readable(message: &str) -> String {
    let mut parts = message.split('?');
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        out.push_str(part.trim_start_matches(|c: char| c.is_ascii_digit()));
    }
    out
}

struct Names {
    hidden: HashSet<String>,
    file: usize,
}

impl Names {
    fn name(&self, name: &mut String) {
        if self.hidden.contains(name.as_str()) {
            *name = format!("{name}?{}", self.file);
        }
    }

    /// A type may be wrapped in any number of list brackets.
    fn type_name(&self, type_name: &mut String) {
        let inner = type_name.trim_matches(|c| c == '[' || c == ']').to_string();
        let mut renamed = inner.clone();
        self.name(&mut renamed);
        if renamed != inner {
            *type_name = type_name.replace(&inner, &renamed);
        }
    }

    fn block(&self, body: &mut [Stmt]) {
        for statement in body {
            match &mut statement.kind {
                StmtKind::Declare { type_name, value, .. } => {
                    if let Some(type_name) = type_name {
                        self.type_name(type_name);
                    }
                    self.expr(value);
                }
                StmtKind::Assign { value, .. } => self.expr(value),
                StmtKind::AssignPlace { target, value } => {
                    self.expr(target);
                    self.expr(value);
                }
                StmtKind::Give(value) => value.iter_mut().for_each(|v| self.expr(v)),
                StmtKind::Break | StmtKind::Continue => {}
                StmtKind::When { branches, otherwise } => {
                    for branch in branches {
                        self.expr(&mut branch.condition);
                        self.block(&mut branch.body);
                    }
                    self.block(otherwise);
                }
                StmtKind::While { condition, body } => {
                    self.expr(condition);
                    self.block(body);
                }
                StmtKind::Each { from, to, body, .. } => {
                    self.expr(from);
                    self.expr(to);
                    self.block(body);
                }
                StmtKind::EachItem { list, body, .. } => {
                    self.expr(list);
                    self.block(body);
                }
                StmtKind::Pool(body) => self.block(body),
                StmtKind::Expr(expr) => self.expr(expr),
            }
        }
    }

    /// Only calls can name a function or form, variables are left alone.
    fn expr(&self, expr: &mut Expr) {
        match expr {
            Expr::Int(_) | Expr::Str(_) | Expr::Bool(_) | Expr::Name(_) => {}
            Expr::List(items) => items.iter_mut().for_each(|i| self.expr(i)),
            Expr::Index { list, index } => {
                self.expr(list);
                self.expr(index);
            }
            Expr::Field { value, .. } | Expr::Unary { value, .. } => self.expr(value),
            Expr::Call { name, args } => {
                self.name(name);
                args.iter_mut().for_each(|a| self.expr(a));
            }
            Expr::Binary { left, right, .. } => {
                self.expr(left);
                self.expr(right);
            }
        }
    }
}
