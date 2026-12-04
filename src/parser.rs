use crate::ast::*;
use crate::lexer::Lexer;
use crate::token::{InterpSegment, Token, TokenKind};
use std::collections::HashSet;

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    anon_counter: usize,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Self {
            tokens,
            pos: 0,
            anon_counter: 0,
        }
    }

    pub fn parse_source(src: &str) -> Result<Program, String> {
        let mut lexer = Lexer::new(src);
        let tokens = lexer.tokenize()?;
        let mut parser = Parser::new(tokens);
        let mut prog = parser.parse_program()?;
        normalize_program(&mut prog);
        Ok(prog)
    }

    fn parse_program(&mut self) -> Result<Program, String> {
        let mut classes = Vec::new();
        let mut functions = Vec::new();
        let mut stmts = Vec::new();

        self.skip_separators();
        while !self.is_eof() {
            match &self.peek().kind {
                TokenKind::Class => {
                    classes.push(self.parse_class()?);
                }
                TokenKind::Def => {
                    functions.push(self.parse_def()?);
                }
                _ => {
                    stmts.push(self.parse_stmt()?);
                }
            }
            self.skip_separators();
        }

        Ok(Program {
            classes,
            functions,
            stmts,
        })
    }

    fn parse_class(&mut self) -> Result<ClassDef, String> {
        self.expect(&TokenKind::Class)?;
        let name = self.expect_ident()?;
        // Optional `< SuperClass` (not needed for now, consume if present)
        if self.peek().kind == TokenKind::Lt {
            self.advance();
            let _ = self.expect_ident()?;
        }
        self.skip_separators();

        let mut fields_order: Vec<String> = Vec::new();
        let mut fields_seen: HashSet<String> = HashSet::new();
        let mut methods: Vec<FunctionDef> = Vec::new();

        while !self.is_eof() && self.peek().kind != TokenKind::End {
            match &self.peek().kind {
                TokenKind::AttrAccessor | TokenKind::AttrReader => {
                    let is_accessor = self.peek().kind == TokenKind::AttrAccessor;
                    self.advance();
                    loop {
                        let attr_name = match &self.peek().kind {
                            TokenKind::Symbol(s) => {
                                let s = s.clone();
                                self.advance();
                                s
                            }
                            TokenKind::Ident(s) => {
                                let s = s.clone();
                                self.advance();
                                s
                            }
                            _ => {
                                return Err(self.err(
                                    "Expected symbol or identifier in attr_accessor/attr_reader",
                                ));
                            }
                        };

                        if fields_seen.insert(attr_name.clone()) {
                            fields_order.push(attr_name.clone());
                        }

                        // Getter: def x; return @x; end
                        methods.push(FunctionDef {
                            name: attr_name.clone(),
                            params: vec![],
                            body: vec![Stmt::Return(Some(Expr::IVar(attr_name.clone())))],
                        });

                        // Setter: def x=(val); @x = val; end
                        if is_accessor {
                            methods.push(FunctionDef {
                                name: format!("{}=", attr_name),
                                params: vec![("__val".to_string(), None)],
                                body: vec![Stmt::Assign {
                                    target: AssignTarget::IVar(attr_name),
                                    value: Expr::Var("__val".to_string()),
                                }],
                            });
                        }

                        if self.peek().kind == TokenKind::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                }
                TokenKind::Def => {
                    let method = self.parse_def()?;
                    collect_ivars_in_stmts(&method.body, &mut fields_order, &mut fields_seen);
                    // Replace earlier synthesized getter/setter if explicitly overridden
                    methods.retain(|m| m.name != method.name);
                    methods.push(method);
                }
                _ => {
                    return Err(self.err(
                        "Expected 'def', 'attr_accessor', 'attr_reader', or 'end' inside class",
                    ));
                }
            }
            self.skip_separators();
        }

        self.expect(&TokenKind::End)?;
        Ok(ClassDef {
            name,
            fields: fields_order,
            methods,
        })
    }

    fn parse_def(&mut self) -> Result<FunctionDef, String> {
        self.expect(&TokenKind::Def)?;
        let mut name = self.expect_ident()?;
        // Support setter definition `def x=(v)`
        if self.peek().kind == TokenKind::Eq && !self.peek().space_before {
            self.advance();
            name.push('=');
        }

        let mut params = Vec::new();
        if self.peek().kind == TokenKind::LParen {
            self.advance();
            if self.peek().kind != TokenKind::RParen {
                loop {
                    let pname = self.expect_ident()?;
                    let default_val = if self.peek().kind == TokenKind::Eq {
                        self.advance();
                        Some(self.parse_expr()?)
                    } else {
                        None
                    };
                    params.push((pname, default_val));
                    if self.peek().kind == TokenKind::Comma {
                        self.advance();
                    } else {
                        break;
                    }
                }
            }
            self.expect(&TokenKind::RParen)?;
        } else if !self.at_stmt_end() {
            // Ruby paren-less parameter list: `def foo a, b`
            loop {
                let pname = self.expect_ident()?;
                let default_val = if self.peek().kind == TokenKind::Eq {
                    self.advance();
                    Some(self.parse_expr()?)
                } else {
                    None
                };
                params.push((pname, default_val));
                if self.peek().kind == TokenKind::Comma {
                    self.advance();
                } else {
                    break;
                }
            }
        }

        self.skip_separators();
        let mut body = Vec::new();
        while !self.is_eof() && self.peek().kind != TokenKind::End {
            body.push(self.parse_stmt()?);
            self.skip_separators();
        }
        self.expect(&TokenKind::End)?;

        Ok(FunctionDef { name, params, body })
    }

    fn parse_stmt(&mut self) -> Result<Stmt, String> {
        match &self.peek().kind {
            TokenKind::If => self.parse_if(false),
            TokenKind::Unless => self.parse_if(true),
            TokenKind::Case => self.parse_case(),
            TokenKind::While => self.parse_while(false),
            TokenKind::Until => self.parse_while(true),
            TokenKind::For => self.parse_for(),
            TokenKind::Return => {
                self.advance();
                let val = if self.at_stmt_end()
                    || matches!(self.peek().kind, TokenKind::If | TokenKind::Unless)
                {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                let stmt = Stmt::Return(val);
                self.maybe_wrap_modifier(stmt)
            }
            TokenKind::Break => {
                self.advance();
                self.maybe_wrap_modifier(Stmt::Break)
            }
            TokenKind::Next => {
                self.advance();
                self.maybe_wrap_modifier(Stmt::Next)
            }
            _ => self.parse_expr_or_assign_or_block_stmt(),
        }
    }

    fn maybe_wrap_modifier(&mut self, stmt: Stmt) -> Result<Stmt, String> {
        if self.peek().kind == TokenKind::If {
            self.advance();
            let cond = self.parse_expr()?;
            Ok(Stmt::If {
                cond,
                then_body: vec![stmt],
                elsif_branches: vec![],
                else_body: vec![],
            })
        } else if self.peek().kind == TokenKind::Unless {
            self.advance();
            let cond = self.parse_expr()?;
            Ok(Stmt::If {
                cond: Expr::Unary {
                    op: UnOp::Not,
                    expr: Box::new(cond),
                },
                then_body: vec![stmt],
                elsif_branches: vec![],
                else_body: vec![],
            })
        } else {
            Ok(stmt)
        }
    }

    fn parse_case(&mut self) -> Result<Stmt, String> {
        self.expect(&TokenKind::Case)?;
        let subject = if self.at_stmt_end() || self.peek().kind == TokenKind::When {
            None
        } else {
            Some(self.parse_expr()?)
        };
        self.skip_separators();

        let mut when_branches = Vec::new();
        while self.peek().kind == TokenKind::When {
            self.advance(); // consume `when`
            let mut patterns = Vec::new();
            loop {
                let first = self.parse_expr()?;
                let pat = if matches!(self.peek().kind, TokenKind::DotDot | TokenKind::DotDotDot) {
                    let inclusive = self.peek().kind == TokenKind::DotDot;
                    self.advance();
                    let end = self.parse_expr()?;
                    Expr::RangeToArray {
                        start: Box::new(first),
                        end: Box::new(end),
                        inclusive,
                    }
                } else {
                    first
                };
                patterns.push(pat);
                if self.peek().kind == TokenKind::Comma {
                    self.advance();
                } else {
                    break;
                }
            }
            if matches!(&self.peek().kind, TokenKind::Ident(s) if s == "then") {
                self.advance();
            }
            self.skip_separators();

            let mut body = Vec::new();
            while !self.is_eof()
                && !matches!(
                    self.peek().kind,
                    TokenKind::When | TokenKind::Else | TokenKind::End
                )
            {
                body.push(self.parse_stmt()?);
                self.skip_separators();
            }
            when_branches.push((patterns, body));
        }

        let mut else_body = Vec::new();
        if self.peek().kind == TokenKind::Else {
            self.advance();
            self.skip_separators();
            while !self.is_eof() && self.peek().kind != TokenKind::End {
                else_body.push(self.parse_stmt()?);
                self.skip_separators();
            }
        }

        self.expect(&TokenKind::End)?;
        Ok(Stmt::Case {
            subject,
            when_branches,
            else_body,
        })
    }

    fn parse_if(&mut self, invert: bool) -> Result<Stmt, String> {
        self.advance(); // consume if / unless
        let raw_cond = self.parse_expr()?;
        let cond = if invert {
            Expr::Unary {
                op: UnOp::Not,
                expr: Box::new(raw_cond),
            }
        } else {
            raw_cond
        };
        // Optional `then` keyword or separator
        if matches!(&self.peek().kind, TokenKind::Ident(s) if s == "then") {
            self.advance();
        }
        self.skip_separators();

        let mut then_body = Vec::new();
        while !self.is_eof()
            && !matches!(
                self.peek().kind,
                TokenKind::Elsif | TokenKind::Else | TokenKind::End
            )
        {
            then_body.push(self.parse_stmt()?);
            self.skip_separators();
        }

        let mut elsif_branches = Vec::new();
        while self.peek().kind == TokenKind::Elsif {
            self.advance();
            let econd = self.parse_expr()?;
            if matches!(&self.peek().kind, TokenKind::Ident(s) if s == "then") {
                self.advance();
            }
            self.skip_separators();
            let mut ebody = Vec::new();
            while !self.is_eof()
                && !matches!(
                    self.peek().kind,
                    TokenKind::Elsif | TokenKind::Else | TokenKind::End
                )
            {
                ebody.push(self.parse_stmt()?);
                self.skip_separators();
            }
            elsif_branches.push((econd, ebody));
        }

        let mut else_body = Vec::new();
        if self.peek().kind == TokenKind::Else {
            self.advance();
            self.skip_separators();
            while !self.is_eof() && self.peek().kind != TokenKind::End {
                else_body.push(self.parse_stmt()?);
                self.skip_separators();
            }
        }

        self.expect(&TokenKind::End)?;
        Ok(Stmt::If {
            cond,
            then_body,
            elsif_branches,
            else_body,
        })
    }

    fn parse_while(&mut self, invert: bool) -> Result<Stmt, String> {
        self.advance(); // consume while / until
        let raw_cond = self.parse_expr()?;
        let cond = if invert {
            Expr::Unary {
                op: UnOp::Not,
                expr: Box::new(raw_cond),
            }
        } else {
            raw_cond
        };
        if self.peek().kind == TokenKind::Do {
            self.advance();
        }
        self.skip_separators();

        let mut body = Vec::new();
        while !self.is_eof() && self.peek().kind != TokenKind::End {
            body.push(self.parse_stmt()?);
            self.skip_separators();
        }
        self.expect(&TokenKind::End)?;
        Ok(Stmt::While { cond, body })
    }

    fn parse_for(&mut self) -> Result<Stmt, String> {
        self.expect(&TokenKind::For)?;
        let var = self.expect_ident()?;
        self.expect(&TokenKind::In)?;

        // Parse range `start..end` or `start...end` or collection expr
        let first = self.parse_additive()?;
        if matches!(self.peek().kind, TokenKind::DotDot | TokenKind::DotDotDot) {
            let inclusive = self.peek().kind == TokenKind::DotDot;
            self.advance();
            let end = self.parse_additive()?;
            if self.peek().kind == TokenKind::Do {
                self.advance();
            }
            self.skip_separators();
            let mut body = Vec::new();
            while !self.is_eof() && self.peek().kind != TokenKind::End {
                body.push(self.parse_stmt()?);
                self.skip_separators();
            }
            self.expect(&TokenKind::End)?;
            Ok(Stmt::ForRange {
                var,
                start: first,
                end,
                inclusive,
                body,
            })
        } else {
            if self.peek().kind == TokenKind::Do {
                self.advance();
            }
            self.skip_separators();
            let mut body = Vec::new();
            while !self.is_eof() && self.peek().kind != TokenKind::End {
                body.push(self.parse_stmt()?);
                self.skip_separators();
            }
            self.expect(&TokenKind::End)?;
            Ok(Stmt::ForEach {
                var,
                collection: first,
                body,
            })
        }
    }

    fn parse_expr_or_assign_or_block_stmt(&mut self) -> Result<Stmt, String> {
        // Check for `(start..end).each do/{ |v| ... end/}`
        if let Some(range_stmt) = self.try_parse_range_each_stmt()? {
            return Ok(range_stmt);
        }

        let expr = self.parse_expr()?;

        // Check for Ruby block iterator: `<receiver>.times` or `<receiver>.each` with `do ... end` or `{ ... }`
        if matches!(self.peek().kind, TokenKind::Do | TokenKind::LBrace) {
            if let Expr::MethodCall {
                receiver,
                method,
                args,
            } = &expr
            {
                if args.is_empty() && (method == "times" || method == "each") {
                    let is_times = method == "times";
                    let recv_expr = (**receiver).clone();
                    let close_tok = if self.peek().kind == TokenKind::LBrace {
                        TokenKind::RBrace
                    } else {
                        TokenKind::End
                    };
                    self.advance(); // consume `do` or `{`
                    let block_var = if self.peek().kind == TokenKind::Pipe {
                        self.advance();
                        let v = self.expect_ident()?;
                        self.expect(&TokenKind::Pipe)?;
                        v
                    } else {
                        self.anon_counter += 1;
                        format!("__iter_{}", self.anon_counter)
                    };
                    self.skip_separators();
                    let mut body = Vec::new();
                    while !self.is_eof() && self.peek().kind != close_tok {
                        body.push(self.parse_stmt()?);
                        self.skip_separators();
                    }
                    self.expect(&close_tok)?;
                    if is_times {
                        return Ok(Stmt::ForRange {
                            var: block_var,
                            start: Expr::Int(0),
                            end: recv_expr,
                            inclusive: false,
                            body,
                        });
                    } else {
                        return Ok(Stmt::ForEach {
                            var: block_var,
                            collection: recv_expr,
                            body,
                        });
                    }
                }
            }
        }

        // Check assignment operators
        let assign_op = match &self.peek().kind {
            TokenKind::Eq => Some(None),
            TokenKind::PlusEq => Some(Some(BinOp::Add)),
            TokenKind::MinusEq => Some(Some(BinOp::Sub)),
            TokenKind::StarEq => Some(Some(BinOp::Mul)),
            TokenKind::SlashEq => Some(Some(BinOp::Div)),
            TokenKind::PercentEq => Some(Some(BinOp::Mod)),
            _ => None,
        };

        if let Some(compound_op) = assign_op {
            self.advance();
            let target = expr_to_assign_target(&expr)
                .ok_or_else(|| self.err("Invalid assignment left-hand side"))?;
            if compound_op.is_none() {
                if let AssignTarget::Var(vname) = &target {
                    if !is_constant_name(vname)
                        && matches!(
                            self.peek().kind,
                            TokenKind::If | TokenKind::Unless | TokenKind::Case
                        )
                    {
                        let branch_stmt = match self.peek().kind {
                            TokenKind::If => self.parse_if(false)?,
                            TokenKind::Unless => self.parse_if(true)?,
                            TokenKind::Case => self.parse_case()?,
                            _ => unreachable!(),
                        };
                        let mut lowered = Vec::with_capacity(1);
                        assign_block_tail_to_var(branch_stmt, vname, &mut lowered);
                        let stmt = lowered.pop().unwrap();
                        return self.maybe_wrap_modifier(stmt);
                    }
                }
            }
            let rhs = self.parse_expr()?;
            let value = if let Some(bop) = compound_op {
                Expr::Binary {
                    op: bop,
                    left: Box::new(expr),
                    right: Box::new(rhs),
                }
            } else {
                rhs
            };
            let stmt = Stmt::Assign { target, value };
            return self.maybe_wrap_modifier(stmt);
        }

        let stmt = Stmt::Expr(expr);
        self.maybe_wrap_modifier(stmt)
    }

    fn try_parse_range_each_stmt(&mut self) -> Result<Option<Stmt>, String> {
        let saved = self.pos;
        if self.peek().kind != TokenKind::LParen {
            return Ok(None);
        }
        self.advance(); // (
        let start = match self.parse_additive() {
            Ok(e) => e,
            Err(_) => {
                self.pos = saved;
                return Ok(None);
            }
        };
        let inclusive = match &self.peek().kind {
            TokenKind::DotDot => true,
            TokenKind::DotDotDot => false,
            _ => {
                self.pos = saved;
                return Ok(None);
            }
        };
        self.advance();
        let end = match self.parse_additive() {
            Ok(e) => e,
            Err(_) => {
                self.pos = saved;
                return Ok(None);
            }
        };
        if self.peek().kind != TokenKind::RParen {
            self.pos = saved;
            return Ok(None);
        }
        self.advance(); // )
        if self.peek().kind != TokenKind::Dot {
            self.pos = saved;
            return Ok(None);
        }
        self.advance(); // .
        if !matches!(&self.peek().kind, TokenKind::Ident(m) if m == "each") {
            self.pos = saved;
            return Ok(None);
        }
        self.advance(); // each
        let close_tok = match &self.peek().kind {
            TokenKind::Do => TokenKind::End,
            TokenKind::LBrace => TokenKind::RBrace,
            _ => {
                self.pos = saved;
                return Ok(None);
            }
        };
        self.advance(); // consume `do` or `{`
        let var = if self.peek().kind == TokenKind::Pipe {
            self.advance();
            let v = self.expect_ident()?;
            self.expect(&TokenKind::Pipe)?;
            v
        } else {
            self.anon_counter += 1;
            format!("__iter_{}", self.anon_counter)
        };
        self.skip_separators();
        let mut body = Vec::new();
        while !self.is_eof() && self.peek().kind != close_tok {
            body.push(self.parse_stmt()?);
            self.skip_separators();
        }
        self.expect(&close_tok)?;
        Ok(Some(Stmt::ForRange {
            var,
            start,
            end,
            inclusive,
            body,
        }))
    }

    pub fn parse_expr(&mut self) -> Result<Expr, String> {
        self.parse_ternary()
    }

    fn parse_ternary(&mut self) -> Result<Expr, String> {
        let cond = self.parse_logical_or()?;
        if self.peek().kind == TokenKind::Question {
            self.advance();
            let then_expr = self.parse_expr()?;
            self.expect(&TokenKind::Colon)?;
            let else_expr = self.parse_expr()?;
            Ok(Expr::Ternary {
                cond: Box::new(cond),
                then_expr: Box::new(then_expr),
                else_expr: Box::new(else_expr),
            })
        } else {
            Ok(cond)
        }
    }

    fn parse_logical_or(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_logical_and()?;
        while matches!(self.peek().kind, TokenKind::PipePipe | TokenKind::Or) {
            self.advance();
            let right = self.parse_logical_and()?;
            left = Expr::Binary {
                op: BinOp::Or,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_logical_and(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_equality()?;
        while matches!(self.peek().kind, TokenKind::AmpAmp | TokenKind::And) {
            self.advance();
            let right = self.parse_equality()?;
            left = Expr::Binary {
                op: BinOp::And,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_equality(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_comparison()?;
        loop {
            let op = match &self.peek().kind {
                TokenKind::EqEq => BinOp::Eq,
                TokenKind::NotEq => BinOp::NotEq,
                _ => break,
            };
            self.advance();
            let right = self.parse_comparison()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_comparison(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_bitwise_or()?;
        loop {
            let op = match &self.peek().kind {
                TokenKind::Lt => BinOp::Lt,
                TokenKind::Le => BinOp::Le,
                TokenKind::Gt => BinOp::Gt,
                TokenKind::Ge => BinOp::Ge,
                _ => break,
            };
            self.advance();
            let right = self.parse_bitwise_or()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_bitwise_or(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_bitwise_and()?;
        loop {
            let op = match &self.peek().kind {
                TokenKind::Pipe => {
                    // Do not consume `|` if we are right after `do` (block parameter list)
                    BinOp::BitOr
                }
                TokenKind::Caret => BinOp::BitXor,
                _ => break,
            };
            self.advance();
            let right = self.parse_bitwise_and()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_bitwise_and(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_shift()?;
        while self.peek().kind == TokenKind::Amp {
            self.advance();
            let right = self.parse_shift()?;
            left = Expr::Binary {
                op: BinOp::BitAnd,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_shift(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_additive()?;
        loop {
            let op = match &self.peek().kind {
                TokenKind::Shl => BinOp::Shl,
                TokenKind::Shr => BinOp::Shr,
                _ => break,
            };
            self.advance();
            let right = self.parse_additive()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_additive(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_multiplicative()?;
        loop {
            let op = match &self.peek().kind {
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                _ => break,
            };
            self.advance();
            let right = self.parse_multiplicative()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match &self.peek().kind {
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                TokenKind::Percent => BinOp::Mod,
                _ => break,
            };
            self.advance();
            let right = self.parse_unary()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        match &self.peek().kind {
            TokenKind::Minus => {
                self.advance();
                let operand = self.parse_unary()?;
                // Constant fold negative literal immediately
                match operand {
                    Expr::Int(v) => Ok(Expr::Int(-v)),
                    Expr::Float(v) => Ok(Expr::Float(-v)),
                    other => Ok(Expr::Unary {
                        op: UnOp::Neg,
                        expr: Box::new(other),
                    }),
                }
            }
            TokenKind::Plus => {
                self.advance();
                self.parse_unary()
            }
            TokenKind::Bang | TokenKind::Not => {
                self.advance();
                let operand = self.parse_unary()?;
                Ok(Expr::Unary {
                    op: UnOp::Not,
                    expr: Box::new(operand),
                })
            }
            _ => self.parse_power(),
        }
    }

    fn parse_power(&mut self) -> Result<Expr, String> {
        let base = self.parse_postfix()?;
        if self.peek().kind == TokenKind::StarStar {
            self.advance();
            let exp = self.parse_unary()?;
            Ok(Expr::Binary {
                op: BinOp::Pow,
                left: Box::new(base),
                right: Box::new(exp),
            })
        } else {
            Ok(base)
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_primary()?;

        loop {
            // Support multi-line fluent `.method` chaining: `<expr>\n  .map { ... }`
            if self.peek().kind == TokenKind::Newline
                && matches!(
                    self.tokens.get(self.pos + 1).map(|t| &t.kind),
                    Some(TokenKind::Dot)
                )
            {
                self.advance();
            }

            if self.peek().kind == TokenKind::LBracket && !self.peek().space_before {
                self.advance();
                let idx = self.parse_expr()?;
                self.expect(&TokenKind::RBracket)?;
                expr = Expr::Index {
                    object: Box::new(expr),
                    index: Box::new(idx),
                };
            } else if matches!(self.peek().kind, TokenKind::Dot | TokenKind::ColonColon) {
                let is_scope = self.peek().kind == TokenKind::ColonColon;
                self.advance();
                let member = self.expect_ident()?;

                if is_scope {
                    // e.g., Process::CLOCK_MONOTONIC or Math::PI
                    if let Expr::Var(ns) = &expr {
                        if ns == "Math" && member == "PI" {
                            expr = Expr::Float(std::f64::consts::PI);
                            continue;
                        }
                        if ns == "Math" && member == "E" {
                            expr = Expr::Float(std::f64::consts::E);
                            continue;
                        }
                        if ns == "Process" && member == "CLOCK_MONOTONIC" {
                            expr = Expr::Int(1);
                            continue;
                        }
                    }
                }

                let mut args = Vec::new();
                if self.peek().kind == TokenKind::LParen && !self.peek().space_before {
                    self.advance();
                    if self.peek().kind != TokenKind::RParen {
                        loop {
                            args.push(self.parse_expr()?);
                            if self.peek().kind == TokenKind::Comma {
                                self.advance();
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect(&TokenKind::RParen)?;
                }

                // Recognize `Array.new(len, val)`, `Array.new(len)`, `Hash.new`
                if let Expr::Var(cname) = &expr {
                    if cname == "Array" && member == "new" {
                        match args.len() {
                            0 => {
                                expr = Expr::ArrayLit(vec![]);
                                continue;
                            }
                            1 => {
                                let len = args.remove(0);
                                expr = Expr::ArrayFill {
                                    len: Box::new(len),
                                    value: Box::new(Expr::Nil),
                                };
                                continue;
                            }
                            2 => {
                                let val = args.pop().unwrap();
                                let len = args.pop().unwrap();
                                expr = Expr::ArrayFill {
                                    len: Box::new(len),
                                    value: Box::new(val),
                                };
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if cname == "Hash" && member == "new" && args.is_empty() {
                        expr = Expr::HashLit(vec![]);
                        continue;
                    }
                }

                if member == "to_a" && args.is_empty() && matches!(expr, Expr::RangeToArray { .. })
                {
                    continue;
                }

                // Functional Enumerable block calls: `map`/`collect`, `select`/`filter`, `reject`, `count`, `any?`, `all?`
                if args.is_empty()
                    && matches!(
                        member.as_str(),
                        "map"
                            | "collect"
                            | "select"
                            | "filter"
                            | "reject"
                            | "count"
                            | "any?"
                            | "all?"
                    )
                    && matches!(self.peek().kind, TokenKind::LBrace | TokenKind::Do)
                {
                    let canonical = match member.as_str() {
                        "collect" => "map".to_string(),
                        "filter" => "select".to_string(),
                        _ => member,
                    };
                    let close_tok = if self.peek().kind == TokenKind::LBrace {
                        TokenKind::RBrace
                    } else {
                        TokenKind::End
                    };
                    self.advance(); // consume `{` or `do`
                    let param = if self.peek().kind == TokenKind::Pipe {
                        self.advance();
                        let v = self.expect_ident()?;
                        self.expect(&TokenKind::Pipe)?;
                        v
                    } else {
                        self.anon_counter += 1;
                        format!("__blk_{}", self.anon_counter)
                    };
                    self.skip_separators();
                    let mut stmts = Vec::new();
                    while !self.is_eof() && self.peek().kind != close_tok {
                        stmts.push(self.parse_stmt()?);
                        self.skip_separators();
                    }
                    self.expect(&close_tok)?;

                    let (body, value) = self.split_block_body_and_value(stmts);
                    expr = Expr::BlockCall {
                        receiver: Box::new(expr),
                        method: canonical,
                        param,
                        body,
                        value: Box::new(value),
                    };
                    continue;
                }

                expr = Expr::MethodCall {
                    receiver: Box::new(expr),
                    method: member,
                    args,
                };
            } else {
                break;
            }
        }

        Ok(expr)
    }

    fn split_block_body_and_value(&mut self, mut stmts: Vec<Stmt>) -> (Vec<Stmt>, Expr) {
        let Some(last) = stmts.pop() else {
            return (stmts, Expr::Nil);
        };
        match last {
            Stmt::Expr(e) => {
                if matches!(&e, Expr::Call { name, .. } if name == "puts" || name == "print") {
                    stmts.push(Stmt::Expr(e));
                    (stmts, Expr::Nil)
                } else {
                    (stmts, e)
                }
            }
            other => {
                self.anon_counter += 1;
                let res_var = format!("__blk_res_{}", self.anon_counter);
                assign_block_tail_to_var(other, &res_var, &mut stmts);
                (stmts, Expr::Var(res_var))
            }
        }
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Int(v) => {
                self.advance();
                Ok(Expr::Int(v))
            }
            TokenKind::Float(v) => {
                self.advance();
                Ok(Expr::Float(v))
            }
            TokenKind::True => {
                self.advance();
                Ok(Expr::Bool(true))
            }
            TokenKind::False => {
                self.advance();
                Ok(Expr::Bool(false))
            }
            TokenKind::Nil => {
                self.advance();
                Ok(Expr::Nil)
            }
            TokenKind::Str(s) => {
                self.advance();
                Ok(Expr::Str(s))
            }
            TokenKind::Symbol(s) => {
                self.advance();
                Ok(Expr::Str(s))
            }
            TokenKind::InterpStr(segs) => {
                self.advance();
                let mut nodes = Vec::new();
                for seg in segs {
                    match seg {
                        InterpSegment::Lit(s) => nodes.push(InterpNode::Lit(s)),
                        InterpSegment::Expr(src) => {
                            let mut sub_lex = Lexer::new(&src);
                            let sub_toks = sub_lex.tokenize()?;
                            let mut sub_parser = Parser::new(sub_toks);
                            let sub_expr = sub_parser.parse_expr()?;
                            nodes.push(InterpNode::Expr(sub_expr));
                        }
                    }
                }
                Ok(Expr::Interp(nodes))
            }
            TokenKind::IVar(name) => {
                self.advance();
                Ok(Expr::IVar(name))
            }
            TokenKind::SelfKw => {
                self.advance();
                Ok(Expr::SelfRef)
            }
            TokenKind::LParen => {
                self.advance();
                let inner = self.parse_expr()?;
                if matches!(self.peek().kind, TokenKind::DotDot | TokenKind::DotDotDot) {
                    let inclusive = self.peek().kind == TokenKind::DotDot;
                    self.advance();
                    let end = self.parse_expr()?;
                    self.expect(&TokenKind::RParen)?;
                    Ok(Expr::RangeToArray {
                        start: Box::new(inner),
                        end: Box::new(end),
                        inclusive,
                    })
                } else {
                    self.expect(&TokenKind::RParen)?;
                    Ok(inner)
                }
            }
            TokenKind::LBracket => {
                self.advance();
                let mut elems = Vec::new();
                if self.peek().kind != TokenKind::RBracket {
                    loop {
                        elems.push(self.parse_expr()?);
                        if self.peek().kind == TokenKind::Comma {
                            self.advance();
                            if self.peek().kind == TokenKind::RBracket {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                }
                self.expect(&TokenKind::RBracket)?;
                Ok(Expr::ArrayLit(elems))
            }
            TokenKind::LBrace => {
                self.advance(); // consume `{`
                self.skip_separators();
                let mut entries = Vec::new();
                if self.peek().kind != TokenKind::RBrace {
                    loop {
                        self.skip_separators();
                        if self.peek().kind == TokenKind::RBrace {
                            break;
                        }
                        let (k, v) = if let TokenKind::Label(lbl) = &self.peek().kind {
                            let key_str = lbl.clone();
                            self.advance();
                            self.skip_separators();
                            let val = self.parse_expr()?;
                            (Expr::Str(key_str), val)
                        } else {
                            let key = self.parse_expr()?;
                            self.expect(&TokenKind::FatArrow)?;
                            self.skip_separators();
                            let val = self.parse_expr()?;
                            (key, val)
                        };
                        entries.push((k, v));
                        if self.peek().kind == TokenKind::Comma {
                            self.advance();
                            self.skip_separators();
                            if self.peek().kind == TokenKind::RBrace {
                                break;
                            }
                        } else {
                            self.skip_separators();
                            break;
                        }
                    }
                }
                self.expect(&TokenKind::RBrace)?;
                Ok(Expr::HashLit(entries))
            }
            TokenKind::Ident(name) => {
                self.advance();
                // Explicit parenthesized call `foo(a, b)`
                if self.peek().kind == TokenKind::LParen && !self.peek().space_before {
                    self.advance();
                    let mut args = Vec::new();
                    if self.peek().kind != TokenKind::RParen {
                        loop {
                            args.push(self.parse_expr()?);
                            if self.peek().kind == TokenKind::Comma {
                                self.advance();
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect(&TokenKind::RParen)?;
                    return Ok(Expr::Call { name, args });
                }

                // Paren-less command calls (`puts ...`, `print ...`, `p ...`, `sprintf ...`)
                if matches!(name.as_str(), "puts" | "print" | "p" | "sprintf")
                    && can_start_command_arg(&self.peek().kind)
                {
                    let mut args = Vec::new();
                    loop {
                        args.push(self.parse_expr()?);
                        if self.peek().kind == TokenKind::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    return Ok(Expr::Call { name, args });
                }

                Ok(Expr::Var(name))
            }
            _ => Err(self.err(&format!("Unexpected token {:?}", tok.kind))),
        }
    }

    fn skip_separators(&mut self) {
        while matches!(self.peek().kind, TokenKind::Newline | TokenKind::Semi) {
            self.advance();
        }
    }

    fn at_stmt_end(&self) -> bool {
        matches!(
            self.peek().kind,
            TokenKind::Newline
                | TokenKind::Semi
                | TokenKind::Eof
                | TokenKind::End
                | TokenKind::Else
                | TokenKind::Elsif
                | TokenKind::When
                | TokenKind::RBrace
        )
    }

    fn is_eof(&self) -> bool {
        self.peek().kind == TokenKind::Eof
    }

    fn peek(&self) -> &Token {
        self.tokens
            .get(self.pos)
            .unwrap_or_else(|| self.tokens.last().unwrap())
    }

    fn advance(&mut self) -> &Token {
        let idx = self.pos;
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        &self.tokens[idx]
    }

    fn expect(&mut self, expected: &TokenKind) -> Result<(), String> {
        if &self.peek().kind == expected {
            self.advance();
            Ok(())
        } else {
            Err(self.err(&format!(
                "Expected {:?}, found {:?}",
                expected,
                self.peek().kind
            )))
        }
    }

    fn expect_ident(&mut self) -> Result<String, String> {
        match &self.peek().kind {
            TokenKind::Ident(s) => {
                let out = s.clone();
                self.advance();
                Ok(out)
            }
            other => Err(self.err(&format!("Expected identifier, found {:?}", other))),
        }
    }

    fn err(&self, msg: &str) -> String {
        let t = self.peek();
        format!("Syntax error at line {}:{}: {}", t.line, t.col, msg)
    }
}

fn can_start_command_arg(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Int(_)
            | TokenKind::Float(_)
            | TokenKind::Str(_)
            | TokenKind::InterpStr(_)
            | TokenKind::Symbol(_)
            | TokenKind::True
            | TokenKind::False
            | TokenKind::Nil
            | TokenKind::Ident(_)
            | TokenKind::IVar(_)
            | TokenKind::SelfKw
            | TokenKind::LParen
            | TokenKind::LBracket
            | TokenKind::Minus
            | TokenKind::Bang
            | TokenKind::Not
    )
}

fn expr_to_assign_target(expr: &Expr) -> Option<AssignTarget> {
    match expr {
        Expr::Var(name) => Some(AssignTarget::Var(name.clone())),
        Expr::IVar(name) => Some(AssignTarget::IVar(name.clone())),
        Expr::Index { object, index } => Some(AssignTarget::Index {
            object: object.clone(),
            index: index.clone(),
        }),
        Expr::MethodCall {
            receiver,
            method,
            args,
        } if args.is_empty() => Some(AssignTarget::Field {
            object: receiver.clone(),
            field: method.clone(),
        }),
        _ => None,
    }
}

fn assign_block_tail_to_var(stmt: Stmt, var: &str, out: &mut Vec<Stmt>) {
    match stmt {
        Stmt::Expr(e) => {
            if matches!(&e, Expr::Call { name, .. } if name == "puts" || name == "print") {
                out.push(Stmt::Expr(e));
                out.push(Stmt::Assign {
                    target: AssignTarget::Var(var.to_string()),
                    value: Expr::Nil,
                });
            } else {
                out.push(Stmt::Assign {
                    target: AssignTarget::Var(var.to_string()),
                    value: e,
                });
            }
        }
        Stmt::Assign {
            target: AssignTarget::Var(v),
            value,
        } if !is_constant_name(&v) => {
            out.push(Stmt::Assign {
                target: AssignTarget::Var(v.clone()),
                value,
            });
            out.push(Stmt::Assign {
                target: AssignTarget::Var(var.to_string()),
                value: Expr::Var(v),
            });
        }
        Stmt::If {
            cond,
            mut then_body,
            mut elsif_branches,
            mut else_body,
        } => {
            assign_branch_tail(&mut then_body, var);
            for (_, eb) in &mut elsif_branches {
                assign_branch_tail(eb, var);
            }
            assign_branch_tail(&mut else_body, var);
            out.push(Stmt::If {
                cond,
                then_body,
                elsif_branches,
                else_body,
            });
        }
        Stmt::Case {
            subject,
            mut when_branches,
            mut else_body,
        } => {
            for (_, wb) in &mut when_branches {
                assign_branch_tail(wb, var);
            }
            assign_branch_tail(&mut else_body, var);
            out.push(Stmt::Case {
                subject,
                when_branches,
                else_body,
            });
        }
        other => {
            out.push(other);
            out.push(Stmt::Assign {
                target: AssignTarget::Var(var.to_string()),
                value: Expr::Nil,
            });
        }
    }
}

fn assign_branch_tail(stmts: &mut Vec<Stmt>, var: &str) {
    if let Some(last) = stmts.pop() {
        assign_block_tail_to_var(last, var, stmts);
    } else {
        stmts.push(Stmt::Assign {
            target: AssignTarget::Var(var.to_string()),
            value: Expr::Nil,
        });
    }
}

fn collect_ivars_in_stmts(stmts: &[Stmt], order: &mut Vec<String>, seen: &mut HashSet<String>) {
    for stmt in stmts {
        match stmt {
            Stmt::Assign { target, value } => {
                match target {
                    AssignTarget::IVar(name) => {
                        if seen.insert(name.clone()) {
                            order.push(name.clone());
                        }
                    }
                    AssignTarget::Index { object, index } => {
                        collect_ivars_in_expr(object, order, seen);
                        collect_ivars_in_expr(index, order, seen);
                    }
                    AssignTarget::Field { object, .. } => {
                        collect_ivars_in_expr(object, order, seen);
                    }
                    AssignTarget::Var(_) => {}
                }
                collect_ivars_in_expr(value, order, seen);
            }
            Stmt::If {
                cond,
                then_body,
                elsif_branches,
                else_body,
            } => {
                collect_ivars_in_expr(cond, order, seen);
                collect_ivars_in_stmts(then_body, order, seen);
                for (ec, eb) in elsif_branches {
                    collect_ivars_in_expr(ec, order, seen);
                    collect_ivars_in_stmts(eb, order, seen);
                }
                collect_ivars_in_stmts(else_body, order, seen);
            }
            Stmt::Case {
                subject,
                when_branches,
                else_body,
            } => {
                if let Some(s) = subject {
                    collect_ivars_in_expr(s, order, seen);
                }
                for (pats, wb) in when_branches {
                    for p in pats {
                        collect_ivars_in_expr(p, order, seen);
                    }
                    collect_ivars_in_stmts(wb, order, seen);
                }
                collect_ivars_in_stmts(else_body, order, seen);
            }
            Stmt::While { cond, body } => {
                collect_ivars_in_expr(cond, order, seen);
                collect_ivars_in_stmts(body, order, seen);
            }
            Stmt::ForRange {
                start, end, body, ..
            } => {
                collect_ivars_in_expr(start, order, seen);
                collect_ivars_in_expr(end, order, seen);
                collect_ivars_in_stmts(body, order, seen);
            }
            Stmt::ForEach {
                collection, body, ..
            } => {
                collect_ivars_in_expr(collection, order, seen);
                collect_ivars_in_stmts(body, order, seen);
            }
            Stmt::Return(Some(e)) | Stmt::Expr(e) => collect_ivars_in_expr(e, order, seen),
            Stmt::Return(None) | Stmt::Break | Stmt::Next => {}
        }
    }
}

fn collect_ivars_in_expr(expr: &Expr, order: &mut Vec<String>, seen: &mut HashSet<String>) {
    match expr {
        Expr::IVar(name) => {
            if seen.insert(name.clone()) {
                order.push(name.clone());
            }
        }
        Expr::Interp(nodes) => {
            for n in nodes {
                if let InterpNode::Expr(e) = n {
                    collect_ivars_in_expr(e, order, seen);
                }
            }
        }
        Expr::ArrayLit(es) => {
            for e in es {
                collect_ivars_in_expr(e, order, seen);
            }
        }
        Expr::ArrayFill { len, value } => {
            collect_ivars_in_expr(len, order, seen);
            collect_ivars_in_expr(value, order, seen);
        }
        Expr::RangeToArray { start, end, .. } => {
            collect_ivars_in_expr(start, order, seen);
            collect_ivars_in_expr(end, order, seen);
        }
        Expr::HashLit(entries) => {
            for (k, v) in entries {
                collect_ivars_in_expr(k, order, seen);
                collect_ivars_in_expr(v, order, seen);
            }
        }
        Expr::Unary { expr: e, .. } => collect_ivars_in_expr(e, order, seen),
        Expr::Binary { left, right, .. } => {
            collect_ivars_in_expr(left, order, seen);
            collect_ivars_in_expr(right, order, seen);
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            collect_ivars_in_expr(cond, order, seen);
            collect_ivars_in_expr(then_expr, order, seen);
            collect_ivars_in_expr(else_expr, order, seen);
        }
        Expr::Index { object, index } => {
            collect_ivars_in_expr(object, order, seen);
            collect_ivars_in_expr(index, order, seen);
        }
        Expr::Call { args, .. } => {
            for a in args {
                collect_ivars_in_expr(a, order, seen);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            collect_ivars_in_expr(receiver, order, seen);
            for a in args {
                collect_ivars_in_expr(a, order, seen);
            }
        }
        Expr::BlockCall {
            receiver,
            body,
            value,
            ..
        } => {
            collect_ivars_in_expr(receiver, order, seen);
            collect_ivars_in_stmts(body, order, seen);
            collect_ivars_in_expr(value, order, seen);
        }
        _ => {}
    }
}

fn desugar_cases_in_stmts(stmts: &mut Vec<Stmt>, case_counter: &mut usize) {
    let old = std::mem::take(stmts);
    for stmt in old {
        match stmt {
            Stmt::Case {
                subject,
                mut when_branches,
                mut else_body,
            } => {
                for (_, wb) in &mut when_branches {
                    desugar_cases_in_stmts(wb, case_counter);
                }
                desugar_cases_in_stmts(&mut else_body, case_counter);

                let subj_var = if let Some(mut subj_expr) = subject {
                    desugar_cases_in_expr(&mut subj_expr, case_counter);
                    *case_counter += 1;
                    let vname = format!("__rr_case_{}", *case_counter);
                    stmts.push(Stmt::Assign {
                        target: AssignTarget::Var(vname.clone()),
                        value: subj_expr,
                    });
                    Some(vname)
                } else {
                    None
                };

                if when_branches.is_empty() {
                    stmts.extend(else_body);
                } else {
                    let mut iter = when_branches.into_iter();
                    let (first_pats, first_body) = iter.next().unwrap();
                    let first_cond = build_when_cond(first_pats, subj_var.as_deref(), case_counter);
                    let mut elsif_branches = Vec::new();
                    for (pats, wb) in iter {
                        let c = build_when_cond(pats, subj_var.as_deref(), case_counter);
                        elsif_branches.push((c, wb));
                    }
                    stmts.push(Stmt::If {
                        cond: first_cond,
                        then_body: first_body,
                        elsif_branches,
                        else_body,
                    });
                }
            }
            Stmt::Assign {
                mut target,
                mut value,
            } => {
                match &mut target {
                    AssignTarget::Index { object, index } => {
                        desugar_cases_in_expr(object, case_counter);
                        desugar_cases_in_expr(index, case_counter);
                    }
                    AssignTarget::Field { object, .. } => {
                        desugar_cases_in_expr(object, case_counter);
                    }
                    _ => {}
                }
                desugar_cases_in_expr(&mut value, case_counter);
                stmts.push(Stmt::Assign { target, value });
            }
            Stmt::If {
                mut cond,
                mut then_body,
                mut elsif_branches,
                mut else_body,
            } => {
                desugar_cases_in_expr(&mut cond, case_counter);
                desugar_cases_in_stmts(&mut then_body, case_counter);
                for (ec, eb) in &mut elsif_branches {
                    desugar_cases_in_expr(ec, case_counter);
                    desugar_cases_in_stmts(eb, case_counter);
                }
                desugar_cases_in_stmts(&mut else_body, case_counter);
                stmts.push(Stmt::If {
                    cond,
                    then_body,
                    elsif_branches,
                    else_body,
                });
            }
            Stmt::While { mut cond, mut body } => {
                desugar_cases_in_expr(&mut cond, case_counter);
                desugar_cases_in_stmts(&mut body, case_counter);
                stmts.push(Stmt::While { cond, body });
            }
            Stmt::ForRange {
                var,
                mut start,
                mut end,
                inclusive,
                mut body,
            } => {
                desugar_cases_in_expr(&mut start, case_counter);
                desugar_cases_in_expr(&mut end, case_counter);
                desugar_cases_in_stmts(&mut body, case_counter);
                stmts.push(Stmt::ForRange {
                    var,
                    start,
                    end,
                    inclusive,
                    body,
                });
            }
            Stmt::ForEach {
                var,
                mut collection,
                mut body,
            } => {
                desugar_cases_in_expr(&mut collection, case_counter);
                desugar_cases_in_stmts(&mut body, case_counter);
                stmts.push(Stmt::ForEach {
                    var,
                    collection,
                    body,
                });
            }
            Stmt::Return(Some(mut e)) => {
                desugar_cases_in_expr(&mut e, case_counter);
                stmts.push(Stmt::Return(Some(e)));
            }
            Stmt::Expr(mut e) => {
                desugar_cases_in_expr(&mut e, case_counter);
                stmts.push(Stmt::Expr(e));
            }
            other => stmts.push(other),
        }
    }
}

fn build_when_cond(pats: Vec<Expr>, subj_var: Option<&str>, case_counter: &mut usize) -> Expr {
    let mut combined: Option<Expr> = None;
    for mut pat in pats {
        desugar_cases_in_expr(&mut pat, case_counter);
        let check = if let Some(sv) = subj_var {
            if let Expr::RangeToArray {
                start,
                end,
                inclusive,
            } = pat
            {
                let ge = Expr::Binary {
                    op: BinOp::Ge,
                    left: Box::new(Expr::Var(sv.to_string())),
                    right: start,
                };
                let upper = Expr::Binary {
                    op: if inclusive { BinOp::Le } else { BinOp::Lt },
                    left: Box::new(Expr::Var(sv.to_string())),
                    right: end,
                };
                Expr::Binary {
                    op: BinOp::And,
                    left: Box::new(ge),
                    right: Box::new(upper),
                }
            } else {
                Expr::Binary {
                    op: BinOp::Eq,
                    left: Box::new(Expr::Var(sv.to_string())),
                    right: Box::new(pat),
                }
            }
        } else {
            pat
        };
        combined = Some(match combined {
            None => check,
            Some(prev) => Expr::Binary {
                op: BinOp::Or,
                left: Box::new(prev),
                right: Box::new(check),
            },
        });
    }
    combined.unwrap_or(Expr::Bool(false))
}

fn desugar_cases_in_expr(expr: &mut Expr, case_counter: &mut usize) {
    match expr {
        Expr::Interp(nodes) => {
            for n in nodes {
                if let InterpNode::Expr(e) = n {
                    desugar_cases_in_expr(e, case_counter);
                }
            }
        }
        Expr::ArrayLit(es) => {
            for e in es {
                desugar_cases_in_expr(e, case_counter);
            }
        }
        Expr::ArrayFill { len, value } => {
            desugar_cases_in_expr(len, case_counter);
            desugar_cases_in_expr(value, case_counter);
        }
        Expr::RangeToArray { start, end, .. } => {
            desugar_cases_in_expr(start, case_counter);
            desugar_cases_in_expr(end, case_counter);
        }
        Expr::HashLit(entries) => {
            for (k, v) in entries {
                desugar_cases_in_expr(k, case_counter);
                desugar_cases_in_expr(v, case_counter);
            }
        }
        Expr::Unary { expr: inner, .. } => desugar_cases_in_expr(inner, case_counter),
        Expr::Binary { left, right, .. } => {
            desugar_cases_in_expr(left, case_counter);
            desugar_cases_in_expr(right, case_counter);
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            desugar_cases_in_expr(cond, case_counter);
            desugar_cases_in_expr(then_expr, case_counter);
            desugar_cases_in_expr(else_expr, case_counter);
        }
        Expr::Index { object, index } => {
            desugar_cases_in_expr(object, case_counter);
            desugar_cases_in_expr(index, case_counter);
        }
        Expr::Call { args, .. } => {
            for a in args {
                desugar_cases_in_expr(a, case_counter);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            desugar_cases_in_expr(receiver, case_counter);
            for a in args {
                desugar_cases_in_expr(a, case_counter);
            }
        }
        Expr::BlockCall {
            receiver,
            body,
            value,
            ..
        } => {
            desugar_cases_in_expr(receiver, case_counter);
            desugar_cases_in_stmts(body, case_counter);
            desugar_cases_in_expr(value, case_counter);
        }
        _ => {}
    }
}

/// Normalizes Ruby implicit tail returns inside `def` functions and methods
/// (excluding `initialize` and `field=` setters), desugars `case/when`, and resolves zero-arg bare function calls.
fn normalize_program(prog: &mut Program) {
    let mut case_counter = 0usize;
    for f in &mut prog.functions {
        desugar_cases_in_stmts(&mut f.body, &mut case_counter);
    }
    for cls in &mut prog.classes {
        for m in &mut cls.methods {
            desugar_cases_in_stmts(&mut m.body, &mut case_counter);
        }
    }
    desugar_cases_in_stmts(&mut prog.stmts, &mut case_counter);

    let fn_names: HashSet<String> = prog.functions.iter().map(|f| f.name.clone()).collect();

    for f in &mut prog.functions {
        let mut locals: HashSet<String> = f.params.iter().map(|(p, _)| p.clone()).collect();
        rewrite_bare_calls_in_stmts(&mut f.body, &fn_names, &mut locals);
        ensure_tail_return(&mut f.body, &mut locals);
    }

    for cls in &mut prog.classes {
        let method_names: HashSet<String> = cls.methods.iter().map(|m| m.name.clone()).collect();

        for m in &mut cls.methods {
            let mut locals: HashSet<String> = m.params.iter().map(|(p, _)| p.clone()).collect();
            rewrite_bare_calls_in_stmts_class(&mut m.body, &fn_names, &method_names, &mut locals);
            if m.name != "initialize" && !m.name.ends_with('=') {
                ensure_tail_return(&mut m.body, &mut locals);
            }
        }
    }

    let mut top_locals = HashSet::new();
    rewrite_bare_calls_in_stmts(&mut prog.stmts, &fn_names, &mut top_locals);
}

fn fresh_tail_local(locals: &mut HashSet<String>) -> String {
    let mut idx = 0usize;
    loop {
        let candidate = format!("__rr_tail_{}", idx);
        if locals.insert(candidate.clone()) {
            return candidate;
        }
        idx += 1;
    }
}

fn bind_tail_temp(stmts: &mut Vec<Stmt>, expr: Expr, locals: &mut HashSet<String>) -> Expr {
    let name = fresh_tail_local(locals);
    stmts.push(Stmt::Assign {
        target: AssignTarget::Var(name.clone()),
        value: expr,
    });
    Expr::Var(name)
}

fn ensure_tail_return(stmts: &mut Vec<Stmt>, locals: &mut HashSet<String>) {
    let Some(last) = stmts.pop() else {
        stmts.push(Stmt::Return(Some(Expr::Nil)));
        return;
    };

    match last {
        Stmt::Expr(e) => {
            if matches!(&e, Expr::Call { name, .. } if name == "puts" || name == "print") {
                stmts.push(Stmt::Expr(e));
                stmts.push(Stmt::Return(Some(Expr::Nil)));
            } else {
                stmts.push(Stmt::Return(Some(e)));
            }
        }
        Stmt::Assign { target, value } => {
            // Preserve exact Ruby evaluation order (receiver -> index -> RHS)
            // and return the assigned RHS value directly without calling any getter.
            match target {
                AssignTarget::Var(v) if !is_constant_name(&v) => {
                    locals.insert(v.clone());
                    stmts.push(Stmt::Assign {
                        target: AssignTarget::Var(v.clone()),
                        value,
                    });
                    stmts.push(Stmt::Return(Some(Expr::Var(v))));
                }
                AssignTarget::Index { object, index } => {
                    let obj_tmp = bind_tail_temp(stmts, *object, locals);
                    let idx_tmp = bind_tail_temp(stmts, *index, locals);
                    let rhs_tmp = bind_tail_temp(stmts, value, locals);
                    stmts.push(Stmt::Assign {
                        target: AssignTarget::Index {
                            object: Box::new(obj_tmp),
                            index: Box::new(idx_tmp),
                        },
                        value: rhs_tmp.clone(),
                    });
                    stmts.push(Stmt::Return(Some(rhs_tmp)));
                }
                AssignTarget::Field { object, field } => {
                    let obj_tmp = bind_tail_temp(stmts, *object, locals);
                    let rhs_tmp = bind_tail_temp(stmts, value, locals);
                    stmts.push(Stmt::Assign {
                        target: AssignTarget::Field {
                            object: Box::new(obj_tmp),
                            field,
                        },
                        value: rhs_tmp.clone(),
                    });
                    stmts.push(Stmt::Return(Some(rhs_tmp)));
                }
                other_target => {
                    let rhs_tmp = bind_tail_temp(stmts, value, locals);
                    stmts.push(Stmt::Assign {
                        target: other_target,
                        value: rhs_tmp.clone(),
                    });
                    stmts.push(Stmt::Return(Some(rhs_tmp)));
                }
            }
        }
        Stmt::If {
            cond,
            mut then_body,
            mut elsif_branches,
            mut else_body,
        } => {
            ensure_tail_return(&mut then_body, locals);
            for (_, eb) in &mut elsif_branches {
                ensure_tail_return(eb, locals);
            }
            ensure_tail_return(&mut else_body, locals);
            stmts.push(Stmt::If {
                cond,
                then_body,
                elsif_branches,
                else_body,
            });
        }
        ret @ Stmt::Return(_) => {
            stmts.push(ret);
        }
        other => {
            stmts.push(other);
            stmts.push(Stmt::Return(Some(Expr::Nil)));
        }
    }
}

fn rewrite_bare_calls_in_stmts(
    stmts: &mut [Stmt],
    fn_names: &HashSet<String>,
    locals: &mut HashSet<String>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Assign { target, value } => {
                rewrite_bare_calls_in_expr(value, fn_names, None, locals);
                match target {
                    AssignTarget::Var(v) => {
                        locals.insert(v.clone());
                    }
                    AssignTarget::Index { object, index } => {
                        rewrite_bare_calls_in_expr(object, fn_names, None, locals);
                        rewrite_bare_calls_in_expr(index, fn_names, None, locals);
                    }
                    AssignTarget::Field { object, .. } => {
                        rewrite_bare_calls_in_expr(object, fn_names, None, locals);
                    }
                    AssignTarget::IVar(_) => {}
                }
            }
            Stmt::If {
                cond,
                then_body,
                elsif_branches,
                else_body,
            } => {
                rewrite_bare_calls_in_expr(cond, fn_names, None, locals);
                rewrite_bare_calls_in_stmts(then_body, fn_names, locals);
                for (ec, eb) in elsif_branches {
                    rewrite_bare_calls_in_expr(ec, fn_names, None, locals);
                    rewrite_bare_calls_in_stmts(eb, fn_names, locals);
                }
                rewrite_bare_calls_in_stmts(else_body, fn_names, locals);
            }
            Stmt::Case { .. } => unreachable!("Stmt::Case is desugared before rewrite_bare_calls"),
            Stmt::While { cond, body } => {
                rewrite_bare_calls_in_expr(cond, fn_names, None, locals);
                rewrite_bare_calls_in_stmts(body, fn_names, locals);
            }
            Stmt::ForRange {
                var,
                start,
                end,
                body,
                ..
            } => {
                rewrite_bare_calls_in_expr(start, fn_names, None, locals);
                rewrite_bare_calls_in_expr(end, fn_names, None, locals);
                locals.insert(var.clone());
                rewrite_bare_calls_in_stmts(body, fn_names, locals);
            }
            Stmt::ForEach {
                var,
                collection,
                body,
            } => {
                rewrite_bare_calls_in_expr(collection, fn_names, None, locals);
                locals.insert(var.clone());
                rewrite_bare_calls_in_stmts(body, fn_names, locals);
            }
            Stmt::Return(Some(e)) | Stmt::Expr(e) => {
                rewrite_bare_calls_in_expr(e, fn_names, None, locals);
            }
            Stmt::Return(None) | Stmt::Break | Stmt::Next => {}
        }
    }
}

fn rewrite_bare_calls_in_stmts_class(
    stmts: &mut [Stmt],
    fn_names: &HashSet<String>,
    method_names: &HashSet<String>,
    locals: &mut HashSet<String>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Assign { target, value } => {
                rewrite_bare_calls_in_expr(value, fn_names, Some(method_names), locals);
                match target {
                    AssignTarget::Var(v) => {
                        locals.insert(v.clone());
                    }
                    AssignTarget::Index { object, index } => {
                        rewrite_bare_calls_in_expr(object, fn_names, Some(method_names), locals);
                        rewrite_bare_calls_in_expr(index, fn_names, Some(method_names), locals);
                    }
                    AssignTarget::Field { object, .. } => {
                        rewrite_bare_calls_in_expr(object, fn_names, Some(method_names), locals);
                    }
                    AssignTarget::IVar(_) => {}
                }
            }
            Stmt::If {
                cond,
                then_body,
                elsif_branches,
                else_body,
            } => {
                rewrite_bare_calls_in_expr(cond, fn_names, Some(method_names), locals);
                rewrite_bare_calls_in_stmts_class(then_body, fn_names, method_names, locals);
                for (ec, eb) in elsif_branches {
                    rewrite_bare_calls_in_expr(ec, fn_names, Some(method_names), locals);
                    rewrite_bare_calls_in_stmts_class(eb, fn_names, method_names, locals);
                }
                rewrite_bare_calls_in_stmts_class(else_body, fn_names, method_names, locals);
            }
            Stmt::Case { .. } => unreachable!("Stmt::Case is desugared before rewrite_bare_calls"),
            Stmt::While { cond, body } => {
                rewrite_bare_calls_in_expr(cond, fn_names, Some(method_names), locals);
                rewrite_bare_calls_in_stmts_class(body, fn_names, method_names, locals);
            }
            Stmt::ForRange {
                var,
                start,
                end,
                body,
                ..
            } => {
                rewrite_bare_calls_in_expr(start, fn_names, Some(method_names), locals);
                rewrite_bare_calls_in_expr(end, fn_names, Some(method_names), locals);
                locals.insert(var.clone());
                rewrite_bare_calls_in_stmts_class(body, fn_names, method_names, locals);
            }
            Stmt::ForEach {
                var,
                collection,
                body,
            } => {
                rewrite_bare_calls_in_expr(collection, fn_names, Some(method_names), locals);
                locals.insert(var.clone());
                rewrite_bare_calls_in_stmts_class(body, fn_names, method_names, locals);
            }
            Stmt::Return(Some(e)) | Stmt::Expr(e) => {
                rewrite_bare_calls_in_expr(e, fn_names, Some(method_names), locals);
            }
            Stmt::Return(None) | Stmt::Break | Stmt::Next => {}
        }
    }
}

fn rewrite_bare_calls_in_expr(
    expr: &mut Expr,
    fn_names: &HashSet<String>,
    method_names: Option<&HashSet<String>>,
    locals: &mut HashSet<String>,
) {
    match expr {
        Expr::Var(name) => {
            if !locals.contains(name) && !is_constant_name(name) {
                if let Some(mset) = method_names {
                    if mset.contains(name) {
                        let m = name.clone();
                        *expr = Expr::MethodCall {
                            receiver: Box::new(Expr::SelfRef),
                            method: m,
                            args: vec![],
                        };
                        return;
                    }
                }
                if fn_names.contains(name) {
                    let fname = name.clone();
                    *expr = Expr::Call {
                        name: fname,
                        args: vec![],
                    };
                }
            }
        }
        Expr::Interp(nodes) => {
            for n in nodes {
                if let InterpNode::Expr(e) = n {
                    rewrite_bare_calls_in_expr(e, fn_names, method_names, locals);
                }
            }
        }
        Expr::ArrayLit(es) => {
            for e in es {
                rewrite_bare_calls_in_expr(e, fn_names, method_names, locals);
            }
        }
        Expr::ArrayFill { len, value } => {
            rewrite_bare_calls_in_expr(len, fn_names, method_names, locals);
            rewrite_bare_calls_in_expr(value, fn_names, method_names, locals);
        }
        Expr::RangeToArray { start, end, .. } => {
            rewrite_bare_calls_in_expr(start, fn_names, method_names, locals);
            rewrite_bare_calls_in_expr(end, fn_names, method_names, locals);
        }
        Expr::HashLit(entries) => {
            for (k, v) in entries {
                rewrite_bare_calls_in_expr(k, fn_names, method_names, locals);
                rewrite_bare_calls_in_expr(v, fn_names, method_names, locals);
            }
        }
        Expr::Unary { expr: inner, .. } => {
            rewrite_bare_calls_in_expr(inner, fn_names, method_names, locals);
        }
        Expr::Binary { left, right, .. } => {
            rewrite_bare_calls_in_expr(left, fn_names, method_names, locals);
            rewrite_bare_calls_in_expr(right, fn_names, method_names, locals);
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            rewrite_bare_calls_in_expr(cond, fn_names, method_names, locals);
            rewrite_bare_calls_in_expr(then_expr, fn_names, method_names, locals);
            rewrite_bare_calls_in_expr(else_expr, fn_names, method_names, locals);
        }
        Expr::Index { object, index } => {
            rewrite_bare_calls_in_expr(object, fn_names, method_names, locals);
            rewrite_bare_calls_in_expr(index, fn_names, method_names, locals);
        }
        Expr::Call { args, .. } => {
            for a in args {
                rewrite_bare_calls_in_expr(a, fn_names, method_names, locals);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            rewrite_bare_calls_in_expr(receiver, fn_names, method_names, locals);
            for a in args {
                rewrite_bare_calls_in_expr(a, fn_names, method_names, locals);
            }
        }
        Expr::BlockCall {
            receiver,
            param,
            body,
            value,
            ..
        } => {
            rewrite_bare_calls_in_expr(receiver, fn_names, method_names, locals);
            locals.insert(param.clone());
            if let Some(mset) = method_names {
                rewrite_bare_calls_in_stmts_class(body, fn_names, mset, locals);
            } else {
                rewrite_bare_calls_in_stmts(body, fn_names, locals);
            }
            rewrite_bare_calls_in_expr(value, fn_names, method_names, locals);
        }
        _ => {}
    }
}
