#[derive(Debug, Clone, PartialEq)]
pub enum InterpSegment {
    Lit(String),
    Expr(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // Literals
    Int(i64),
    Float(f64),
    Str(String),
    InterpStr(Vec<InterpSegment>),
    Symbol(String),
    True,
    False,
    Nil,

    // Identifiers & Variables
    Ident(String),
    Label(String), // `key:` hash symbol-key shorthand
    IVar(String),  // @field

    // Keywords
    Def,
    Class,
    End,
    If,
    Elsif,
    Else,
    Unless,
    Case,
    When,
    While,
    Until,
    For,
    In,
    Do,
    Return,
    Break,
    Next,
    And,
    Or,
    Not,
    SelfKw,
    AttrAccessor,
    AttrReader,

    // Arithmetic & Bitwise Operators
    Plus,
    Minus,
    Star,
    StarStar,
    Slash,
    Percent,
    Amp,
    Pipe,
    Caret,
    Shl,
    Shr,

    // Logical & Comparison
    AmpAmp,
    PipePipe,
    Bang,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,

    // Assignment
    Eq,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,

    // Ranges & Punctuation
    Dot,
    DotDot,
    DotDotDot,
    ColonColon,
    Colon,
    Comma,
    Semi,
    Question,
    FatArrow,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,

    Newline,
    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokenKind,
    pub line: usize,
    pub col: usize,
    /// True if there was whitespace immediately before this token on the same line.
    pub space_before: bool,
}

impl Token {
    pub fn new(kind: TokenKind, line: usize, col: usize, space_before: bool) -> Self {
        Self {
            kind,
            line,
            col,
            space_before,
        }
    }
}
