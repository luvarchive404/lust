use crate::ast::*;
use crate::lexer::{Token, TokenKind};

#[derive(Debug, PartialEq)]
pub struct ParseError {
    pub message: String,
    pub line: usize,
    pub col: usize,
}

type Result<T> = std::result::Result<T, ParseError>;

/// `tokens` must come from `lex`, so it always ends with `Eof`.
pub fn parse(tokens: Vec<Token>) -> Result<Vec<Function>> {
    let mut parser = Parser { tokens, pos: 0 };
    let mut functions = Vec::new();
    parser.eat(&TokenKind::Newline);
    while *parser.peek() != TokenKind::Eof {
        functions.push(parser.function()?);
        parser.line_end()?;
    }
    Ok(functions)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &TokenKind {
        &self.tokens[self.pos].kind
    }

    fn line(&self) -> usize {
        self.tokens[self.pos].line
    }

    fn advance(&mut self) -> TokenKind {
        let kind = self.peek().clone();
        if kind != TokenKind::Eof {
            self.pos += 1;
        }
        kind
    }

    fn eat(&mut self, kind: &TokenKind) -> bool {
        let found = self.peek() == kind;
        if found {
            self.advance();
        }
        found
    }

    fn error(&self, expected: &str) -> ParseError {
        let token = &self.tokens[self.pos];
        ParseError {
            message: format!("expected {expected}, found {:?}", token.kind),
            line: token.line,
            col: token.col,
        }
    }

    fn expect(&mut self, kind: TokenKind, what: &str) -> Result<()> {
        if self.eat(&kind) { Ok(()) } else { Err(self.error(what)) }
    }

    fn name(&mut self) -> Result<String> {
        match self.peek().clone() {
            TokenKind::Ident(name) => {
                self.advance();
                Ok(name)
            }
            _ => Err(self.error("a name")),
        }
    }

    fn line_end(&mut self) -> Result<()> {
        if *self.peek() == TokenKind::Eof || self.eat(&TokenKind::Newline) {
            Ok(())
        } else {
            Err(self.error("a new line"))
        }
    }

    fn function(&mut self) -> Result<Function> {
        let line = self.line();
        self.expect(TokenKind::Lf, "'lf'")?;
        let name = self.name()?;
        self.expect(TokenKind::LParen, "'('")?;
        let mut params = Vec::new();
        while !self.eat(&TokenKind::RParen) {
            let name = self.name()?;
            self.expect(TokenKind::Colon, "':'")?;
            let type_name = self.name()?;
            params.push(Param { name, type_name });
            if !self.eat(&TokenKind::Comma) {
                self.expect(TokenKind::RParen, "')' or ','")?;
                break;
            }
        }
        let return_type = if self.eat(&TokenKind::Arrow) { Some(self.name()?) } else { None };
        self.line_end()?;
        let body = self.block()?;
        self.expect(TokenKind::End, "'end'")?;
        Ok(Function { line, name, params, return_type, body })
    }

    fn block(&mut self) -> Result<Vec<Stmt>> {
        use TokenKind::*;
        let mut statements = Vec::new();
        while !matches!(self.peek(), End | OrWhen | Otherwise | Eof) {
            statements.push(self.statement()?);
            self.line_end()?;
        }
        Ok(statements)
    }

    fn statement(&mut self) -> Result<Stmt> {
        let line = self.line();
        Ok(Stmt { line, kind: self.statement_kind()? })
    }

    fn statement_kind(&mut self) -> Result<StmtKind> {
        match self.peek() {
            TokenKind::Keep => self.declare(false),
            TokenKind::Shift => self.declare(true),
            TokenKind::Give => {
                self.advance();
                if matches!(self.peek(), TokenKind::Newline | TokenKind::Eof) {
                    Ok(StmtKind::Give(None))
                } else {
                    Ok(StmtKind::Give(Some(self.expr()?)))
                }
            }
            TokenKind::When => self.when(),
            TokenKind::While => {
                self.advance();
                let condition = self.expr()?;
                self.line_end()?;
                let body = self.block()?;
                self.expect(TokenKind::End, "'end'")?;
                Ok(StmtKind::While { condition, body })
            }
            TokenKind::Each => {
                self.advance();
                let name = self.name()?;
                self.expect(TokenKind::In, "'in'")?;
                let from = self.expr()?;
                self.expect(TokenKind::To, "'to'")?;
                let to = self.expr()?;
                self.line_end()?;
                let body = self.block()?;
                self.expect(TokenKind::End, "'end'")?;
                Ok(StmtKind::Each { name, from, to, body })
            }
            TokenKind::Ident(_) if self.tokens[self.pos + 1].kind == TokenKind::Assign => {
                let name = self.name()?;
                self.advance(); // '='
                Ok(StmtKind::Assign { name, value: self.expr()? })
            }
            _ => Ok(StmtKind::Expr(self.expr()?)),
        }
    }

    fn declare(&mut self, mutable: bool) -> Result<StmtKind> {
        self.advance();
        let name = self.name()?;
        let type_name = if self.eat(&TokenKind::Colon) { Some(self.name()?) } else { None };
        self.expect(TokenKind::Assign, "'='")?;
        let value = self.expr()?;
        Ok(StmtKind::Declare { name, mutable, type_name, value })
    }

    fn when(&mut self) -> Result<StmtKind> {
        self.advance();
        let mut branches = Vec::new();
        let mut otherwise = Vec::new();
        loop {
            let line = self.line();
            let condition = self.expr()?;
            self.line_end()?;
            branches.push(Branch { line, condition, body: self.block()? });
            if !self.eat(&TokenKind::OrWhen) {
                break;
            }
        }
        if self.eat(&TokenKind::Otherwise) {
            self.line_end()?;
            otherwise = self.block()?;
        }
        self.expect(TokenKind::End, "'end'")?;
        Ok(StmtKind::When { branches, otherwise })
    }

    fn expr(&mut self) -> Result<Expr> {
        self.binary(1)
    }

    /// Precedence climbing: only operators at `min` level or tighter are taken.
    fn binary(&mut self, min: u8) -> Result<Expr> {
        let mut left = if min <= 3 && self.eat(&TokenKind::Not) {
            Expr::Unary { op: UnaryOp::Not, value: Box::new(self.binary(3)?) }
        } else {
            self.unary()?
        };
        let mut compared = false;
        while let Some((op, level)) = operator(self.peek()) {
            if level < min {
                break;
            }
            // `a < b < c` is rejected instead of meaning something surprising.
            if level == 4 {
                if compared {
                    return Err(self.error("'and' between comparisons"));
                }
                compared = true;
            }
            self.advance();
            let right = self.binary(level + 1)?;
            left = Expr::Binary { op, left: Box::new(left), right: Box::new(right) };
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr> {
        if self.eat(&TokenKind::Minus) {
            let value = Box::new(self.unary()?);
            return Ok(Expr::Unary { op: UnaryOp::Negate, value });
        }
        match self.peek().clone() {
            TokenKind::Int(n) => {
                self.advance();
                Ok(Expr::Int(n))
            }
            TokenKind::Str(s) => {
                self.advance();
                Ok(Expr::Str(s))
            }
            TokenKind::True | TokenKind::False => Ok(Expr::Bool(self.advance() == TokenKind::True)),
            TokenKind::LParen => {
                self.advance();
                let inner = self.expr()?;
                self.expect(TokenKind::RParen, "')'")?;
                Ok(inner)
            }
            TokenKind::Ident(name) => {
                self.advance();
                if !self.eat(&TokenKind::LParen) {
                    return Ok(Expr::Name(name));
                }
                let mut args = Vec::new();
                while !self.eat(&TokenKind::RParen) {
                    args.push(self.expr()?);
                    if !self.eat(&TokenKind::Comma) {
                        self.expect(TokenKind::RParen, "')' or ','")?;
                        break;
                    }
                }
                Ok(Expr::Call { name, args })
            }
            _ => Err(self.error("a value")),
        }
    }
}

fn operator(kind: &TokenKind) -> Option<(BinaryOp, u8)> {
    use TokenKind as T;
    Some(match kind {
        T::Or => (BinaryOp::Or, 1),
        T::And => (BinaryOp::And, 2),
        T::Eq => (BinaryOp::Eq, 4),
        T::NotEq => (BinaryOp::NotEq, 4),
        T::Less => (BinaryOp::Less, 4),
        T::LessEq => (BinaryOp::LessEq, 4),
        T::Greater => (BinaryOp::Greater, 4),
        T::GreaterEq => (BinaryOp::GreaterEq, 4),
        T::Plus => (BinaryOp::Add, 5),
        T::Minus => (BinaryOp::Sub, 5),
        T::Star => (BinaryOp::Mul, 6),
        T::Slash => (BinaryOp::Div, 6),
        T::Percent => (BinaryOp::Rem, 6),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;

    fn program(source: &str) -> Result<Vec<Function>> {
        parse(lex(source).unwrap())
    }

    #[test]
    fn multiplication_binds_tighter() {
        let functions = program("lf f()\n give 1 + 2 * 3\nend").unwrap();
        let product = Expr::Binary {
            op: BinaryOp::Mul,
            left: Box::new(Expr::Int(2)),
            right: Box::new(Expr::Int(3)),
        };
        let sum = Expr::Binary {
            op: BinaryOp::Add,
            left: Box::new(Expr::Int(1)),
            right: Box::new(product),
        };
        assert_eq!(functions[0].body, vec![Stmt { line: 2, kind: StmtKind::Give(Some(sum)) }]);
    }

    #[test]
    fn when_chain() {
        let source = "lf f()\n when a\n pour(1)\n orwhen b\n pour(2)\n otherwise\n pour(3)\n end\nend";
        let functions = program(source).unwrap();
        assert!(matches!(&functions[0].body[0].kind,
            StmtKind::When { branches, otherwise } if branches.len() == 2 && otherwise.len() == 1));
    }

    #[test]
    fn missing_end_is_an_error() {
        assert!(program("lf f()\n pour(1)\n").is_err());
    }
}
