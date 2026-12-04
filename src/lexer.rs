use crate::token::{InterpSegment, Token, TokenKind};

pub struct Lexer {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    col: usize,
}

impl Lexer {
    pub fn new(src: &str) -> Self {
        Self {
            chars: src.chars().collect(),
            pos: 0,
            line: 1,
            col: 1,
        }
    }

    pub fn tokenize(&mut self) -> Result<Vec<Token>, String> {
        let mut tokens: Vec<Token> = Vec::new();
        let mut paren_depth: usize = 0;

        while !self.is_eof() {
            let mut space_before = false;
            while let Some(c) = self.peek() {
                if c == ' ' || c == '\t' || c == '\r' {
                    space_before = true;
                    self.advance();
                } else if c == '\\' && self.peek_next() == Some('\n') {
                    space_before = true;
                    self.advance();
                    self.advance_newline();
                } else {
                    break;
                }
            }

            if self.is_eof() {
                break;
            }

            let line = self.line;
            let col = self.col;
            let c = self.peek().unwrap();

            // Line comment
            if c == '#' {
                while let Some(ch) = self.peek() {
                    if ch == '\n' {
                        break;
                    }
                    self.advance();
                }
                continue;
            }

            // Newline handling
            if c == '\n' {
                self.advance_newline();
                if paren_depth > 0 {
                    continue;
                }
                if let Some(last) = tokens.last() {
                    if is_continuation_token(&last.kind) || last.kind == TokenKind::Newline {
                        continue;
                    }
                } else {
                    continue;
                }
                tokens.push(Token::new(TokenKind::Newline, line, col, space_before));
                continue;
            }

            // Numbers
            if c.is_ascii_digit() {
                let tok = self.lex_number(line, col, space_before)?;
                tokens.push(tok);
                continue;
            }

            // Strings
            if c == '"' {
                let tok = self.lex_double_string(line, col, space_before)?;
                tokens.push(tok);
                continue;
            }
            if c == '\'' {
                let tok = self.lex_single_string(line, col, space_before)?;
                tokens.push(tok);
                continue;
            }

            // Instance variable @name
            if c == '@' {
                self.advance();
                let mut name = String::new();
                while let Some(ch) = self.peek() {
                    if ch.is_ascii_alphanumeric() || ch == '_' {
                        name.push(ch);
                        self.advance();
                    } else {
                        break;
                    }
                }
                if name.is_empty() {
                    return Err(format!(
                        "Line {}:{}: Expected identifier after '@'",
                        line, col
                    ));
                }
                tokens.push(Token::new(TokenKind::IVar(name), line, col, space_before));
                continue;
            }

            // Symbol :name or :: or :
            if c == ':' {
                if self.peek_next() == Some(':') {
                    self.advance();
                    self.advance();
                    tokens.push(Token::new(TokenKind::ColonColon, line, col, space_before));
                    continue;
                }
                if let Some(nc) = self.peek_next() {
                    if (nc.is_ascii_alphabetic() || nc == '_')
                        && !matches!(tokens.last().map(|t| &t.kind), Some(TokenKind::Question))
                    {
                        self.advance();
                        let mut sym = String::new();
                        while let Some(ch) = self.peek() {
                            if ch.is_ascii_alphanumeric() || ch == '_' {
                                sym.push(ch);
                                self.advance();
                            } else {
                                break;
                            }
                        }
                        tokens.push(Token::new(TokenKind::Symbol(sym), line, col, space_before));
                        continue;
                    }
                }
                self.advance();
                tokens.push(Token::new(TokenKind::Colon, line, col, space_before));
                continue;
            }

            // Identifiers & Keywords
            if c.is_ascii_alphabetic() || c == '_' {
                let mut ident = String::new();
                while let Some(ch) = self.peek() {
                    if ch.is_ascii_alphanumeric() || ch == '_' {
                        ident.push(ch);
                        self.advance();
                    } else {
                        break;
                    }
                }
                // Trailing ? or ! in Ruby method/predicate names (e.g., empty?, include?)
                if let Some(ch) = self.peek() {
                    if (ch == '?' || ch == '!') && self.peek_next() != Some('=') {
                        ident.push(ch);
                        self.advance();
                    }
                }
                // Hash symbol-key label `key:` (when immediately followed by single `:` and not inside ternary `? ... :`)
                if self.peek() == Some(':') && self.peek_next() != Some(':') {
                    let in_ternary = tokens
                        .iter()
                        .rev()
                        .take_while(|t| {
                            !matches!(
                                t.kind,
                                TokenKind::Newline
                                    | TokenKind::Semi
                                    | TokenKind::LBrace
                                    | TokenKind::Comma
                            )
                        })
                        .any(|t| t.kind == TokenKind::Question);
                    if !in_ternary {
                        self.advance(); // consume `:`
                        tokens.push(Token::new(TokenKind::Label(ident), line, col, space_before));
                        continue;
                    }
                }
                let kind = match ident.as_str() {
                    "def" => TokenKind::Def,
                    "class" => TokenKind::Class,
                    "end" => TokenKind::End,
                    "if" => TokenKind::If,
                    "elsif" => TokenKind::Elsif,
                    "else" => TokenKind::Else,
                    "unless" => TokenKind::Unless,
                    "case" => TokenKind::Case,
                    "when" => TokenKind::When,
                    "while" => TokenKind::While,
                    "until" => TokenKind::Until,
                    "for" => TokenKind::For,
                    "in" => TokenKind::In,
                    "do" => TokenKind::Do,
                    "return" => TokenKind::Return,
                    "break" => TokenKind::Break,
                    "next" => TokenKind::Next,
                    "true" => TokenKind::True,
                    "false" => TokenKind::False,
                    "nil" => TokenKind::Nil,
                    "and" => TokenKind::And,
                    "or" => TokenKind::Or,
                    "not" => TokenKind::Not,
                    "self" => TokenKind::SelfKw,
                    "attr_accessor" => TokenKind::AttrAccessor,
                    "attr_reader" => TokenKind::AttrReader,
                    _ => TokenKind::Ident(ident),
                };
                tokens.push(Token::new(kind, line, col, space_before));
                continue;
            }

            // Operators & Punctuation
            let kind = match c {
                '(' => {
                    self.advance();
                    paren_depth += 1;
                    TokenKind::LParen
                }
                ')' => {
                    self.advance();
                    paren_depth = paren_depth.saturating_sub(1);
                    TokenKind::RParen
                }
                '[' => {
                    self.advance();
                    paren_depth += 1;
                    TokenKind::LBracket
                }
                ']' => {
                    self.advance();
                    paren_depth = paren_depth.saturating_sub(1);
                    TokenKind::RBracket
                }
                '{' => {
                    self.advance();
                    TokenKind::LBrace
                }
                '}' => {
                    self.advance();
                    TokenKind::RBrace
                }
                ',' => {
                    self.advance();
                    TokenKind::Comma
                }
                ';' => {
                    self.advance();
                    TokenKind::Semi
                }
                '?' => {
                    self.advance();
                    TokenKind::Question
                }
                '^' => {
                    self.advance();
                    TokenKind::Caret
                }
                '.' => {
                    self.advance();
                    if self.peek() == Some('.') {
                        self.advance();
                        if self.peek() == Some('.') {
                            self.advance();
                            TokenKind::DotDotDot
                        } else {
                            TokenKind::DotDot
                        }
                    } else {
                        TokenKind::Dot
                    }
                }
                '+' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::PlusEq
                    } else {
                        TokenKind::Plus
                    }
                }
                '-' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::MinusEq
                    } else {
                        TokenKind::Minus
                    }
                }
                '*' => {
                    self.advance();
                    if self.peek() == Some('*') {
                        self.advance();
                        TokenKind::StarStar
                    } else if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::StarEq
                    } else {
                        TokenKind::Star
                    }
                }
                '/' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::SlashEq
                    } else {
                        TokenKind::Slash
                    }
                }
                '%' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::PercentEq
                    } else {
                        TokenKind::Percent
                    }
                }
                '=' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::EqEq
                    } else if self.peek() == Some('>') {
                        self.advance();
                        TokenKind::FatArrow
                    } else {
                        TokenKind::Eq
                    }
                }
                '!' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::NotEq
                    } else {
                        TokenKind::Bang
                    }
                }
                '<' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::Le
                    } else if self.peek() == Some('<') {
                        self.advance();
                        TokenKind::Shl
                    } else {
                        TokenKind::Lt
                    }
                }
                '>' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::Ge
                    } else if self.peek() == Some('>') {
                        self.advance();
                        TokenKind::Shr
                    } else {
                        TokenKind::Gt
                    }
                }
                '&' => {
                    self.advance();
                    if self.peek() == Some('&') {
                        self.advance();
                        TokenKind::AmpAmp
                    } else {
                        TokenKind::Amp
                    }
                }
                '|' => {
                    self.advance();
                    if self.peek() == Some('|') {
                        self.advance();
                        TokenKind::PipePipe
                    } else {
                        TokenKind::Pipe
                    }
                }
                _ => {
                    return Err(format!(
                        "Line {}:{}: Unexpected character '{}'",
                        line, col, c
                    ));
                }
            };

            tokens.push(Token::new(kind, line, col, space_before));
        }

        tokens.push(Token::new(TokenKind::Eof, self.line, self.col, false));
        Ok(tokens)
    }

    fn lex_number(&mut self, line: usize, col: usize, space_before: bool) -> Result<Token, String> {
        if self.peek() == Some('0') {
            if matches!(self.peek_next(), Some('x') | Some('X')) {
                self.advance();
                self.advance();
                let mut hex = String::new();
                while let Some(ch) = self.peek() {
                    if ch.is_ascii_hexdigit() {
                        hex.push(ch);
                        self.advance();
                    } else if ch == '_' {
                        self.advance();
                    } else {
                        break;
                    }
                }
                let val = i64::from_str_radix(&hex, 16)
                    .map_err(|e| format!("Line {}:{}: Invalid hex literal: {}", line, col, e))?;
                return Ok(Token::new(TokenKind::Int(val), line, col, space_before));
            } else if matches!(self.peek_next(), Some('b') | Some('B')) {
                self.advance();
                self.advance();
                let mut bin = String::new();
                while let Some(ch) = self.peek() {
                    if ch == '0' || ch == '1' {
                        bin.push(ch);
                        self.advance();
                    } else if ch == '_' {
                        self.advance();
                    } else {
                        break;
                    }
                }
                let val = i64::from_str_radix(&bin, 2)
                    .map_err(|e| format!("Line {}:{}: Invalid binary literal: {}", line, col, e))?;
                return Ok(Token::new(TokenKind::Int(val), line, col, space_before));
            }
        }

        let mut num_str = String::new();
        let mut is_float = false;

        while let Some(ch) = self.peek() {
            if ch.is_ascii_digit() {
                num_str.push(ch);
                self.advance();
            } else if ch == '_' {
                self.advance();
            } else {
                break;
            }
        }

        if self.peek() == Some('.') {
            if let Some(nc) = self.peek_next() {
                if nc.is_ascii_digit() {
                    is_float = true;
                    num_str.push('.');
                    self.advance();
                    while let Some(ch) = self.peek() {
                        if ch.is_ascii_digit() {
                            num_str.push(ch);
                            self.advance();
                        } else if ch == '_' {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                }
            }
        }

        if matches!(self.peek(), Some('e') | Some('E')) {
            is_float = true;
            num_str.push('e');
            self.advance();
            if matches!(self.peek(), Some('+') | Some('-')) {
                num_str.push(self.peek().unwrap());
                self.advance();
            }
            while let Some(ch) = self.peek() {
                if ch.is_ascii_digit() {
                    num_str.push(ch);
                    self.advance();
                } else if ch == '_' {
                    self.advance();
                } else {
                    break;
                }
            }
        }

        if is_float {
            let val: f64 = num_str.parse().map_err(|e| {
                format!("Line {}:{}: Invalid float '{}': {}", line, col, num_str, e)
            })?;
            Ok(Token::new(TokenKind::Float(val), line, col, space_before))
        } else {
            let val: i64 = num_str.parse().map_err(|e| {
                format!(
                    "Line {}:{}: Invalid integer '{}': {}",
                    line, col, num_str, e
                )
            })?;
            Ok(Token::new(TokenKind::Int(val), line, col, space_before))
        }
    }

    fn lex_double_string(
        &mut self,
        line: usize,
        col: usize,
        space_before: bool,
    ) -> Result<Token, String> {
        self.advance(); // consume opening "
        let mut segments: Vec<InterpSegment> = Vec::new();
        let mut current = String::new();
        let mut has_interp = false;

        while let Some(c) = self.peek() {
            if c == '"' {
                self.advance();
                if has_interp {
                    if !current.is_empty() {
                        segments.push(InterpSegment::Lit(current));
                    }
                    return Ok(Token::new(
                        TokenKind::InterpStr(segments),
                        line,
                        col,
                        space_before,
                    ));
                } else {
                    return Ok(Token::new(TokenKind::Str(current), line, col, space_before));
                }
            } else if c == '\\' {
                self.advance();
                match self.peek() {
                    Some('n') => {
                        current.push('\n');
                        self.advance();
                    }
                    Some('t') => {
                        current.push('\t');
                        self.advance();
                    }
                    Some('r') => {
                        current.push('\r');
                        self.advance();
                    }
                    Some('"') => {
                        current.push('"');
                        self.advance();
                    }
                    Some('\\') => {
                        current.push('\\');
                        self.advance();
                    }
                    Some('#') => {
                        current.push('#');
                        self.advance();
                    }
                    Some(other) => {
                        current.push(other);
                        self.advance();
                    }
                    None => {
                        return Err(format!(
                            "Line {}:{}: Unterminated escape in string",
                            line, col
                        ));
                    }
                }
            } else if c == '#' && self.peek_next() == Some('{') {
                has_interp = true;
                if !current.is_empty() {
                    segments.push(InterpSegment::Lit(std::mem::take(&mut current)));
                }
                self.advance(); // #
                self.advance(); // {
                let mut expr_src = String::new();
                let mut depth = 1usize;
                while let Some(ec) = self.peek() {
                    if ec == '{' {
                        depth += 1;
                        expr_src.push(ec);
                        self.advance();
                    } else if ec == '}' {
                        depth -= 1;
                        self.advance();
                        if depth == 0 {
                            break;
                        }
                        expr_src.push('}');
                    } else {
                        if ec == '\n' {
                            self.advance_newline();
                        } else {
                            self.advance();
                        }
                        expr_src.push(ec);
                    }
                }
                if depth != 0 {
                    return Err(format!(
                        "Line {}:{}: Unterminated string interpolation '#{{...}}'",
                        line, col
                    ));
                }
                segments.push(InterpSegment::Expr(expr_src));
            } else {
                if c == '\n' {
                    self.advance_newline();
                } else {
                    self.advance();
                }
                current.push(c);
            }
        }

        Err(format!(
            "Line {}:{}: Unterminated string literal",
            line, col
        ))
    }

    fn lex_single_string(
        &mut self,
        line: usize,
        col: usize,
        space_before: bool,
    ) -> Result<Token, String> {
        self.advance(); // consume '
        let mut s = String::new();
        while let Some(c) = self.peek() {
            if c == '\'' {
                self.advance();
                return Ok(Token::new(TokenKind::Str(s), line, col, space_before));
            } else if c == '\\' {
                self.advance();
                match self.peek() {
                    Some('\'') => {
                        s.push('\'');
                        self.advance();
                    }
                    Some('\\') => {
                        s.push('\\');
                        self.advance();
                    }
                    Some(other) => {
                        s.push('\\');
                        s.push(other);
                        self.advance();
                    }
                    None => {
                        return Err(format!(
                            "Line {}:{}: Unterminated single-quoted string",
                            line, col
                        ));
                    }
                }
            } else {
                if c == '\n' {
                    self.advance_newline();
                } else {
                    self.advance();
                }
                s.push(c);
            }
        }
        Err(format!(
            "Line {}:{}: Unterminated single-quoted string",
            line, col
        ))
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.chars.len()
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_next(&self) -> Option<char> {
        self.chars.get(self.pos + 1).copied()
    }

    fn advance(&mut self) {
        self.pos += 1;
        self.col += 1;
    }

    fn advance_newline(&mut self) {
        self.pos += 1;
        self.line += 1;
        self.col = 1;
    }
}

fn is_continuation_token(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Plus
            | TokenKind::Minus
            | TokenKind::Star
            | TokenKind::StarStar
            | TokenKind::Slash
            | TokenKind::Percent
            | TokenKind::Amp
            | TokenKind::Pipe
            | TokenKind::Caret
            | TokenKind::Shl
            | TokenKind::Shr
            | TokenKind::AmpAmp
            | TokenKind::PipePipe
            | TokenKind::EqEq
            | TokenKind::NotEq
            | TokenKind::Lt
            | TokenKind::Le
            | TokenKind::Gt
            | TokenKind::Ge
            | TokenKind::Eq
            | TokenKind::PlusEq
            | TokenKind::MinusEq
            | TokenKind::StarEq
            | TokenKind::SlashEq
            | TokenKind::PercentEq
            | TokenKind::Comma
            | TokenKind::Dot
            | TokenKind::FatArrow
            | TokenKind::Label(_)
            | TokenKind::And
            | TokenKind::Or
    )
}
