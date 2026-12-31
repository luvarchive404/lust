#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    /// `use name` lines, with the line each is on.
    pub uses: Vec<(String, usize)>,
    pub forms: Vec<Form>,
    pub functions: Vec<Function>,
}

/// `form Name`, then one `field: type` per line, then `end`.
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    /// Marked `hide`: only its own file can use it.
    pub hidden: bool,
    /// Which file it came from: 0 is the one being built.
    pub file: usize,
    pub line: usize,
    pub name: String,
    pub fields: Vec<Param>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    /// Marked `hide`: only its own file can use it.
    pub hidden: bool,
    /// Which file it came from: 0 is the one being built.
    pub file: usize,
    pub line: usize,
    pub name: String,
    pub params: Vec<Param>,
    pub return_type: Option<String>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub type_name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stmt {
    pub line: usize,
    pub kind: StmtKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StmtKind {
    Declare { name: String, mutable: bool, type_name: Option<String>, value: Expr },
    Assign { name: String, value: Expr },
    /// `list[1] = x`, `player.hp = 1`, or any chain of those.
    AssignPlace { target: Expr, value: Expr },
    Give(Option<Expr>),
    Break,
    Continue,
    When { branches: Vec<Branch>, otherwise: Vec<Stmt> },
    While { condition: Expr, body: Vec<Stmt> },
    Each { name: String, from: Expr, to: Expr, body: Vec<Stmt> },
    EachItem { name: String, list: Expr, body: Vec<Stmt> },
    /// `pool ... end`, everything made inside is freed at `end`.
    Pool(Vec<Stmt>),
    Expr(Expr),
}

/// One `when` or `orwhen`, with the line its condition is on.
#[derive(Debug, Clone, PartialEq)]
pub struct Branch {
    pub line: usize,
    pub condition: Expr,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Int(i64),
    Str(String),
    Bool(bool),
    Name(String),
    List(Vec<Expr>),
    Index { list: Box<Expr>, index: Box<Expr> },
    Field { value: Box<Expr>, field: String },
    Call { name: String, args: Vec<Expr> },
    Unary { op: UnaryOp, value: Box<Expr> },
    Binary { op: BinaryOp, left: Box<Expr>, right: Box<Expr> },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UnaryOp {
    Negate,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BinaryOp {
    Or, And,
    Eq, NotEq, Less, LessEq, Greater, GreaterEq,
    Add, Sub, Mul, Div, Rem,
}
