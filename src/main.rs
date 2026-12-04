use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::Path;
use std::process;

pub mod ast {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct TypeSet {
        pub has_num: bool,
        pub has_bool: bool,
        pub has_str: bool,
    }

    impl TypeSet {
        // The empty type set: the variable has no known type (it has not been initialised).
        pub fn empty() -> Self { Self { has_num: false, has_bool: false, has_str: false } }

        // The type set containing only Number.
        pub fn num() -> Self { Self { has_num: true, has_bool: false, has_str: false } }

        // The type set containing only Bool.
        pub fn bool() -> Self { Self { has_num: false, has_bool: true, has_str: false } }

        // The type set containing only String.
        pub fn str() -> Self { Self { has_num: false, has_bool: false, has_str: true } }

        // True if the set holds more than one type, i.e. the variable's type
        // depends on which execution path was taken.
        pub fn is_conflict(&self) -> bool {
            (self.has_num as u8 + self.has_bool as u8 + self.has_str as u8) > 1
        }

        // Union of two type sets. Used where two control-flow paths join
        // (after an if/else, and at the head of a while loop).
        pub fn merge(&self, other: &Self) -> Self {
            Self {
                has_num: self.has_num || other.has_num,
                has_bool: self.has_bool || other.has_bool,
                has_str: self.has_str || other.has_str,
            }
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Op { Add, Sub, Eq, Lt, Le, Gt, Ge }

    #[derive(Debug, Clone)]
    pub enum Expr {
        IntLit(f64),
        BoolLit(bool),
        StrLit(String),
        Var(String, usize),
        BinOp { left: (String, usize), op: Op, right: (String, usize) },
    }

    #[derive(Debug, Clone)]
    pub enum Stmt {
        VarDecl { stmt_id: usize, name: String, var_id: usize, init: Expr, raw_line: String, line_num: usize },
        Assign { stmt_id: usize, name: String, var_id: usize, expr: Expr, raw_line: String, line_num: usize },
        Print { stmt_id: usize, var: String, var_id: usize, raw_line: String, line_num: usize },
        Input { stmt_id: usize, var: String, var_id: usize, raw_line: String, line_num: usize },
        If {
            stmt_id: usize, cond: Expr, cond_line: String, then_open: String, then_body: Vec<Stmt>, then_close: String,
            else_line: Option<String>, else_open: Option<String>, else_body: Option<Vec<Stmt>>, else_close: Option<String>,
            line_num: usize
        },
        While {
            stmt_id: usize, cond: Expr, cond_line: String, body_open: String, body: Vec<Stmt>, body_close: String,
            line_num: usize
        },
        Drop(Vec<String>),
    }

    impl Stmt {
        // Returns the unique id the parser gave this statement. The analyses use it
        // as the key for per-statement facts (types, live variables). Drop statements
        // are created later by the drop analyzer and all have id 0.
        pub fn id(&self) -> usize {
            match self {
                Stmt::VarDecl { stmt_id, .. } | Stmt::Assign { stmt_id, .. } | Stmt::Print { stmt_id, .. } |
                Stmt::Input { stmt_id, .. } | Stmt::If { stmt_id, .. } | Stmt::While { stmt_id, .. } => *stmt_id,
                Stmt::Drop(_) => 0,
            }
        }

        // Returns the 1-based source line of the statement, for error messages
        // (0 for drop statements, which have no source line).
        pub fn line_num(&self) -> usize {
            match self {
                Stmt::VarDecl { line_num, .. } | Stmt::Assign { line_num, .. } | Stmt::Print { line_num, .. } |
                Stmt::Input { line_num, .. } | Stmt::If { line_num, .. } | Stmt::While { line_num, .. } => *line_num,
                Stmt::Drop(_) => 0,
            }
        }
    }
}

pub mod lexer {
    #[derive(Debug, Clone, PartialEq)]
    pub enum Token {
        Var, Print, Input, If, Else, While,
        Id(String), Int(f64), Str(String), Bool(bool),
        Assign, Plus, Minus, EqEq, Lt, Le, Gt, Ge,
        Semi, LParen, RParen, LBrace, RBrace,
    }

    // Splits one source line into tokens. Scanning stops at a `//` comment.
    // Keywords (var, print, input, if, else, while) and the literals true/false
    // get their own tokens; integer literals are stored as f64 because Lox
    // numbers are doubles. Returns an error for an unterminated string literal
    // or for any character outside the supported Lox subset.
    pub fn tokenize(line: &str) -> Result<Vec<Token>, String> {
        let mut tokens = Vec::new();
        let mut chars = line.chars().peekable();
        while let Some(&c) = chars.peek() {
            match c {
                ' ' | '\t' | '\r' | '\n' => { chars.next(); }
                '/' => {
                    chars.next();
                    if chars.peek() == Some(&'/') { break; }
                    else { return Err("Unexpected character: /".to_string()); }
                }
                '+' => { tokens.push(Token::Plus); chars.next(); }
                '-' => { tokens.push(Token::Minus); chars.next(); }
                '=' => {
                    chars.next();
                    if chars.peek() == Some(&'=') { tokens.push(Token::EqEq); chars.next(); }
                    else { tokens.push(Token::Assign); }
                }
                '<' => {
                    chars.next();
                    if chars.peek() == Some(&'=') { tokens.push(Token::Le); chars.next(); }
                    else { tokens.push(Token::Lt); }
                }
                '>' => {
                    chars.next();
                    if chars.peek() == Some(&'=') { tokens.push(Token::Ge); chars.next(); }
                    else { tokens.push(Token::Gt); }
                }
                ';' => { tokens.push(Token::Semi); chars.next(); }
                '(' => { tokens.push(Token::LParen); chars.next(); }
                ')' => { tokens.push(Token::RParen); chars.next(); }
                '{' => { tokens.push(Token::LBrace); chars.next(); }
                '}' => { tokens.push(Token::RBrace); chars.next(); }
                '"' => {
                    chars.next();
                    let mut s = String::new();
                    while let Some(&c) = chars.peek() {
                        if c == '"' { break; }
                        s.push(c); chars.next();
                    }
                    if chars.peek() != Some(&'"') { return Err("Unterminated string literal".to_string()); }
                    chars.next();
                    tokens.push(Token::Str(s));
                }
                '0'..='9' => {
                    let mut s = String::new();
                    while let Some(&c) = chars.peek() {
                        if c.is_ascii_digit() { s.push(c); chars.next(); } else { break; }
                    }
                    tokens.push(Token::Int(s.parse::<f64>().map_err(|e| format!("Invalid number: {}", e))?));
                }
                'a'..='z' | 'A'..='Z' | '_' => {
                    let mut s = String::new();
                    while let Some(&c) = chars.peek() {
                        if c.is_ascii_alphanumeric() || c == '_' { s.push(c); chars.next(); } else { break; }
                    }
                    match s.as_str() {
                        "var" => tokens.push(Token::Var), "print" => tokens.push(Token::Print),
                        "input" => tokens.push(Token::Input), "if" => tokens.push(Token::If),
                        "else" => tokens.push(Token::Else), "while" => tokens.push(Token::While),
                        "true" => tokens.push(Token::Bool(true)), "false" => tokens.push(Token::Bool(false)),
                        _ => tokens.push(Token::Id(s)),
                    }
                }
                _ => return Err(format!("Unexpected character: {}", c)),
            }
        }
        Ok(tokens)
    }
}

pub mod parser {
    use crate::ast::*;
    use crate::lexer::{self, Token};

    // True if a trimmed line consists only of a `//` comment.
    fn is_comment_line(trimmed: &str) -> bool {
        trimmed.starts_with("//")
    }

    // Returns the part of a trimmed line before any `//` comment, without trailing
    // spaces. Used to recognise `{`, `}` and `else` lines that carry a trailing comment.
    fn code_part(trimmed: &str) -> &str {
        match trimmed.find("//") {
            Some(pos) => trimmed[..pos].trim_end(),
            None => trimmed,
        }
    }

    // Returns `line` preceded by the buffered comment-only lines (one per line) and
    // empties the buffer. Comment lines are attached to the next real line this way,
    // so the printer emits them at their original position, in their original order.
    fn take_pending(pending: &mut Vec<String>, line: &str) -> String {
        if pending.is_empty() { return line.to_string(); }
        let mut text = pending.join("\n");
        text.push('\n');
        text.push_str(line);
        pending.clear();
        text
    }

    // Parses the whole program, line by line, into a list of top-level statements.
    // Every simple statement must fit on one line. An `if`/`while` header is followed
    // by a `{ ... }` block (each brace on its own line), and an `else` block is
    // attached when the next non-blank, non-comment line is `else`. The original text
    // of every line is kept so the output reproduces the input. Blank lines are
    // dropped; comment-only lines are kept and attached to the next line. Returns
    // the statements and the comment lines that follow the last statement.
    pub fn parse(source: &str) -> Result<(Vec<Stmt>, Vec<String>), String> {
        let lines: Vec<&str> = source.lines().collect();
        let mut stmts = Vec::new();
        let mut pending: Vec<String> = Vec::new();
        let mut i = 0;
        let mut next_stmt_id = 1;
        while i < lines.len() {
            let line = lines[i];
            let trimmed = line.trim();
            if trimmed.is_empty() { i += 1; continue; }
            if is_comment_line(trimmed) { pending.push(line.to_string()); i += 1; continue; }
            let tokens = lexer::tokenize(trimmed)?;
            if tokens.is_empty() { pending.push(line.to_string()); i += 1; continue; }
            let raw_line = take_pending(&mut pending, line);
            let stmt_id = next_stmt_id;
            next_stmt_id += 1;
            match tokens[0] {
                Token::Var => {
                    let (name, init) = parse_var_decl(&tokens, i + 1)?;
                    stmts.push(Stmt::VarDecl { stmt_id, name, var_id: 0, init, raw_line, line_num: i + 1 });
                    i += 1;
                }
                Token::Print => {
                    stmts.push(Stmt::Print { stmt_id, var: parse_print(&tokens, i + 1)?, var_id: 0, raw_line, line_num: i + 1 });
                    i += 1;
                }
                Token::Input => {
                    stmts.push(Stmt::Input { stmt_id, var: parse_input(&tokens, i + 1)?, var_id: 0, raw_line, line_num: i + 1 });
                    i += 1;
                }
                Token::If => {
                    let cond = parse_condition(&tokens, i + 1)?;
                    let line_num = i + 1;
                    i += 1;
                    let then_open = check_and_consume_brace(&lines, &mut i, "{", &mut pending)?;
                    let then_body = parse_block(&lines, &mut i, &mut next_stmt_id, &mut pending)?;
                    let then_close = check_and_consume_brace(&lines, &mut i, "}", &mut pending)?;
                    let (mut else_line, mut else_open, mut else_body, mut else_close) = (None, None, None, None);
                    let saved_i = i;
                    let mut skipped_comments = Vec::new();
                    while i < lines.len() && (lines[i].trim().is_empty() || is_comment_line(lines[i].trim())) {
                        if is_comment_line(lines[i].trim()) { skipped_comments.push(lines[i].to_string()); }
                        i += 1;
                    }
                    if i < lines.len() && code_part(lines[i].trim()) == "else" {
                        pending.extend(skipped_comments);
                        else_line = Some(take_pending(&mut pending, lines[i])); i += 1;
                        else_open = Some(check_and_consume_brace(&lines, &mut i, "{", &mut pending)?);
                        else_body = Some(parse_block(&lines, &mut i, &mut next_stmt_id, &mut pending)?);
                        else_close = Some(check_and_consume_brace(&lines, &mut i, "}", &mut pending)?);
                    } else { i = saved_i; }
                    stmts.push(Stmt::If { stmt_id, cond, cond_line: raw_line, then_open, then_body, then_close, else_line, else_open, else_body, else_close, line_num });
                }
                Token::While => {
                    let cond = parse_condition(&tokens, i + 1)?;
                    let line_num = i + 1;
                    i += 1;
                    let body_open = check_and_consume_brace(&lines, &mut i, "{", &mut pending)?;
                    let body = parse_block(&lines, &mut i, &mut next_stmt_id, &mut pending)?;
                    let body_close = check_and_consume_brace(&lines, &mut i, "}", &mut pending)?;
                    stmts.push(Stmt::While { stmt_id, cond, cond_line: raw_line, body_open, body, body_close, line_num });
                }
                Token::Id(ref name) => {
                    if tokens.len() > 1 && tokens[1] == Token::Assign {
                        let expr = parse_expr(&tokens[2..], i + 1)?;
                        stmts.push(Stmt::Assign { stmt_id, name: name.clone(), var_id: 0, expr, raw_line, line_num: i + 1 });
                        i += 1;
                    } else { return Err(format!("Line {}: Unexpected tokens starting with ID {}", i + 1, name)); }
                }
                _ => return Err(format!("Line {}: Unexpected start of statement: {:?}", i + 1, tokens[0])),
            }
        }
        Ok((stmts, pending))
    }

    // Skips blank lines (and buffers comment lines), then requires the next line to
    // be exactly `expected` (`{` or `}`), optionally followed by a `//` comment.
    // Returns that line's original text with any buffered comments in front of it.
    fn check_and_consume_brace(lines: &[&str], i: &mut usize, expected: &str, pending: &mut Vec<String>) -> Result<String, String> {
        while *i < lines.len() {
            let line = lines[*i];
            let trimmed = line.trim();
            if trimmed.is_empty() { *i += 1; continue; }
            if is_comment_line(trimmed) { pending.push(line.to_string()); *i += 1; continue; }
            if code_part(trimmed) == expected { *i += 1; return Ok(take_pending(pending, line)); }
            else { return Err(format!("Line {}: Expected '{}', found '{}'", *i + 1, expected, trimmed)); }
        }
        Err(format!("Expected '{}', but reached EOF", expected))
    }

    // Parses the statements of a block body, stopping at (but not consuming) the
    // closing `}`. Only simple statements are allowed: a nested `if` or `while` is
    // rejected because the language subset forbids nesting compound statements.
    // Comment lines just before the `}` stay buffered and are attached to the `}` line.
    fn parse_block(lines: &[&str], i: &mut usize, next_stmt_id: &mut usize, pending: &mut Vec<String>) -> Result<Vec<Stmt>, String> {
        let mut body = Vec::new();
        while *i < lines.len() {
            let line = lines[*i];
            let trimmed = line.trim();
            if trimmed.is_empty() { *i += 1; continue; }
            if is_comment_line(trimmed) { pending.push(line.to_string()); *i += 1; continue; }
            if code_part(trimmed) == "}" { break; }
            let tokens = lexer::tokenize(trimmed)?;
            let raw_line = take_pending(pending, line);
            let stmt_id = *next_stmt_id;
            *next_stmt_id += 1;
            match tokens[0] {
                Token::Var => {
                    let (name, init) = parse_var_decl(&tokens, *i + 1)?;
                    body.push(Stmt::VarDecl { stmt_id, name, var_id: 0, init, raw_line, line_num: *i + 1 });
                }
                Token::Print => {
                    body.push(Stmt::Print { stmt_id, var: parse_print(&tokens, *i + 1)?, var_id: 0, raw_line, line_num: *i + 1 });
                }
                Token::Input => {
                    body.push(Stmt::Input { stmt_id, var: parse_input(&tokens, *i + 1)?, var_id: 0, raw_line, line_num: *i + 1 });
                }
                Token::Id(ref name) => {
                    if tokens.len() > 1 && tokens[1] == Token::Assign {
                        let expr = parse_expr(&tokens[2..], *i + 1)?;
                        body.push(Stmt::Assign { stmt_id, name: name.clone(), var_id: 0, expr, raw_line, line_num: *i + 1 });
                    } else { return Err(format!("Line {}: Invalid statement in block: {}", *i + 1, trimmed)); }
                }
                _ => return Err(format!("Line {}: Compound statements cannot be nested, or invalid stmt: {}", *i + 1, trimmed)),
            }
            *i += 1;
        }
        Ok(body)
    }

    // Parses an expression: either a single literal or variable, or
    // `variable operator variable` with exactly one operator (operands of an
    // operator must be variables). A trailing `;` is ignored.
    fn parse_expr(tokens: &[Token], line_num: usize) -> Result<Expr, String> {
        let len = tokens.len();
        if len == 0 { return Err(format!("Line {}: Empty expression", line_num)); }

        let t = if tokens.last() == Some(&Token::Semi) { &tokens[..len-1] } else { tokens };

        if t.len() == 1 {
            match &t[0] {
                Token::Int(n) => Ok(Expr::IntLit(*n)),
                Token::Bool(b) => Ok(Expr::BoolLit(*b)),
                Token::Str(s) => Ok(Expr::StrLit(s.clone())),
                Token::Id(name) => Ok(Expr::Var(name.clone(), 0)),
                _ => Err(format!("Line {}: Invalid expression", line_num)),
            }
        } else if t.len() == 3 {
            let left = match &t[0] { Token::Id(name) => name.clone(), _ => return Err(format!("Line {}: Left operand must be a variable", line_num)) };
            let right = match &t[2] { Token::Id(name) => name.clone(), _ => return Err(format!("Line {}: Right operand must be a variable", line_num)) };
            let op = match &t[1] {
                Token::Plus => Op::Add, Token::Minus => Op::Sub, Token::EqEq => Op::Eq,
                Token::Lt => Op::Lt, Token::Le => Op::Le, Token::Gt => Op::Gt, Token::Ge => Op::Ge,
                _ => return Err(format!("Line {}: Invalid operator", line_num)),
            };
            Ok(Expr::BinOp { left: (left, 0), op, right: (right, 0) })
        } else { Err(format!("Line {}: Expressions may only contain 1 literal/variable or 2 variables with 1 operator", line_num)) }
    }

    // Parses `var name = expression;` and returns the name and the initialiser.
    fn parse_var_decl(tokens: &[Token], line_num: usize) -> Result<(String, Expr), String> {
        if tokens.len() < 4 || tokens[0] != Token::Var || tokens[2] != Token::Assign || tokens.last() != Some(&Token::Semi) { return Err(format!("Line {}: Invalid var declaration", line_num)); }
        let name = match &tokens[1] { Token::Id(name) => name.clone(), _ => return Err(format!("Line {}: Expected identifier after 'var'", line_num)) };
        Ok((name, parse_expr(&tokens[3..], line_num)?))
    }

    // Parses `print name;` and returns the variable name.
    fn parse_print(tokens: &[Token], line_num: usize) -> Result<String, String> {
        if tokens.len() == 3 && tokens[0] == Token::Print && tokens[2] == Token::Semi {
            if let Token::Id(name) = &tokens[1] { return Ok(name.clone()); }
        }
        Err(format!("Line {}: Invalid print statement", line_num))
    }

    // Parses `input name;` and returns the variable name.
    fn parse_input(tokens: &[Token], line_num: usize) -> Result<String, String> {
        if tokens.len() == 3 && tokens[0] == Token::Input && tokens[2] == Token::Semi {
            if let Token::Id(name) = &tokens[1] { return Ok(name.clone()); }
        }
        Err(format!("Line {}: Invalid input statement", line_num))
    }

    // Parses the expression between the parentheses of an `if (...)` or
    // `while (...)` header, which must take up the whole line.
    fn parse_condition(tokens: &[Token], line_num: usize) -> Result<Expr, String> {
        if tokens.len() >= 4 && tokens[1] == Token::LParen && tokens.last() == Some(&Token::RParen) {
            parse_expr(&tokens[2..tokens.len()-1], line_num)
        } else { Err(format!("Line {}: Invalid if/while condition format", line_num)) }
    }
}

pub mod scope_resolver {
    use crate::ast::*;
    use std::collections::HashMap;

    pub struct ScopeResolver {
        scopes: Vec<HashMap<String, usize>>,
        next_var_id: usize,
        pub var_names: HashMap<usize, String>,
    }

    impl ScopeResolver {
        // Creates a resolver with only the global scope open.
        pub fn new() -> Self {
            Self { scopes: vec![HashMap::new()], next_var_id: 1, var_names: HashMap::new() }
        }

        // Opens a new innermost scope (for an if, else or while body).
        fn enter_scope(&mut self) { self.scopes.push(HashMap::new()); }

        // Closes the innermost scope; its variables are no longer visible.
        fn exit_scope(&mut self) { self.scopes.pop(); }

        // Declares `name` in the innermost scope and gives it a fresh numeric id, so a
        // variable that shadows an outer one is treated as a different variable.
        // A second declaration of the same name in the same scope is an error.
        fn declare(&mut self, name: &str, line_num: usize) -> Result<usize, String> {
            let current = self.scopes.last_mut().unwrap();
            if current.contains_key(name) { return Err(format!("Line {}: Variable '{}' already declared in scope", line_num, name)); }
            let id = self.next_var_id;
            self.next_var_id += 1;
            current.insert(name.to_string(), id);
            self.var_names.insert(id, name.to_string());
            Ok(id)
        }

        // Returns the id of the nearest visible declaration of `name`, searching from
        // the innermost scope outwards. Using an undeclared variable is an error.
        fn lookup(&self, name: &str, line_num: usize) -> Result<usize, String> {
            for scope in self.scopes.iter().rev() {
                if let Some(&id) = scope.get(name) { return Ok(id); }
            }
            Err(format!("Line {}: Undeclared variable '{}'", line_num, name))
        }

        // Fills in the resolved id of every variable used in an expression.
        fn resolve_expr(&self, expr: &mut Expr, line_num: usize) -> Result<(), String> {
            match expr {
                Expr::Var(name, id_out) => { *id_out = self.lookup(name, line_num)?; }
                Expr::BinOp { left, right, .. } => {
                    left.1 = self.lookup(&left.0, line_num)?;
                    right.1 = self.lookup(&right.0, line_num)?;
                }
                _ => {}
            }
            Ok(())
        }

        // Resolves every variable reference in a statement to a unique id. A
        // declaration's initialiser is resolved before the new variable is declared,
        // so in `var s = s;` the right-hand `s` refers to the outer variable. Each
        // if, else and while body is resolved in its own scope.
        pub fn resolve_stmt(&mut self, stmt: &mut Stmt) -> Result<(), String> {
            match stmt {
                Stmt::VarDecl { name, var_id, init, line_num, .. } => {
                    self.resolve_expr(init, *line_num)?;
                    *var_id = self.declare(name, *line_num)?;
                }
                Stmt::Assign { name, var_id, expr, line_num, .. } => {
                    self.resolve_expr(expr, *line_num)?;
                    *var_id = self.lookup(name, *line_num)?;
                }
                Stmt::Print { var, var_id, line_num, .. } | Stmt::Input { var, var_id, line_num, .. } => {
                    *var_id = self.lookup(var, *line_num)?;
                }
                Stmt::If { cond, then_body, else_body, line_num, .. } => {
                    self.resolve_expr(cond, *line_num)?;
                    self.enter_scope(); for s in then_body { self.resolve_stmt(s)?; } self.exit_scope();
                    if let Some(eb) = else_body {
                        self.enter_scope(); for s in eb { self.resolve_stmt(s)?; } self.exit_scope();
                    }
                }
                Stmt::While { cond, body, line_num, .. } => {
                    self.resolve_expr(cond, *line_num)?;
                    self.enter_scope(); for s in body { self.resolve_stmt(s)?; } self.exit_scope();
                }
                Stmt::Drop(_) => {}
            }
            Ok(())
        }
    }
}

pub mod type_checker {
    use crate::ast::*;
    use std::collections::HashMap;

    pub struct TypeChecker {
        pub current_types: HashMap<usize, TypeSet>,
        pub env_before: HashMap<usize, HashMap<usize, TypeSet>>,
        pub env_after: HashMap<usize, HashMap<usize, TypeSet>>,
    }

    impl TypeChecker {
        // Creates a checker with no variables typed yet.
        pub fn new() -> Self {
            Self { current_types: HashMap::new(), env_before: HashMap::new(), env_after: HashMap::new() }
        }

        // Computes the type set of an expression and rejects anything that could be
        // type-unsafe on some execution path: `+` needs two Numbers or two Strings,
        // `-` and `<`, `<=`, `>`, `>=` need two Numbers, and `==` needs two operands
        // of the same single type. Reading a variable that may be a String on one
        // path and another type on another path is rejected too, because no fixed
        // drop placement can then free its string correctly on every path.
        fn check_expr(&self, expr: &Expr, line_num: usize) -> Result<TypeSet, String> {
            match expr {
                Expr::IntLit(_) => Ok(TypeSet::num()),
                Expr::BoolLit(_) => Ok(TypeSet::bool()),
                Expr::StrLit(_) => Ok(TypeSet::str()),
                Expr::Var(name, id) => {
                    let ts = self.current_types.get(id).cloned().unwrap_or(TypeSet::empty());
                    if ts.has_str && ts.is_conflict() { return Err(format!("Line {}: Variable '{}' has conflicting types on execution paths (including String)", line_num, name)); }
                    if ts == TypeSet::empty() { return Err(format!("Line {}: Variable '{}' read before initialization", line_num, name)); }
                    Ok(ts)
                },
                Expr::BinOp { left, op, right } => {
                    let t1 = self.current_types.get(&left.1).cloned().unwrap_or(TypeSet::empty());
                    let t2 = self.current_types.get(&right.1).cloned().unwrap_or(TypeSet::empty());
                    if (t1.has_str && t1.is_conflict()) || (t2.has_str && t2.is_conflict()) {
                        return Err(format!("Line {}: Conflicting types in operands (including String)", line_num));
                    }

                    match op {
                        Op::Add => {
                            if t1.has_num && t2.has_num && !t1.has_str && !t2.has_str && !t1.has_bool && !t2.has_bool { Ok(TypeSet::num()) }
                            else if t1.has_str && t2.has_str && !t1.has_num && !t2.has_num && !t1.has_bool && !t2.has_bool { Ok(TypeSet::str()) }
                            else { Err(format!("Line {}: '+' operands must match (both Number or both String)", line_num)) }
                        }
                        Op::Sub => {
                            if t1.has_num && t2.has_num && !t1.has_str && !t2.has_str && !t1.has_bool && !t2.has_bool { Ok(TypeSet::num()) }
                            else { Err(format!("Line {}: '-' operands must be strictly Number", line_num)) }
                        }
                        Op::Eq => {
                            if (t1.has_num && t2.has_num && !t1.has_str && !t1.has_bool && !t2.has_str && !t2.has_bool) ||
                               (t1.has_str && t2.has_str && !t1.has_num && !t1.has_bool && !t2.has_num && !t2.has_bool) ||
                               (t1.has_bool && t2.has_bool && !t1.has_num && !t1.has_str && !t2.has_num && !t2.has_str) { Ok(TypeSet::bool()) }
                            else { Err(format!("Line {}: '==' operands must match types strictly", line_num)) }
                        }
                        Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                            if t1.has_num && t2.has_num && !t1.has_str && !t2.has_str && !t1.has_bool && !t2.has_bool { Ok(TypeSet::bool()) }
                            else { Err(format!("Line {}: Relational ops require Number", line_num)) }
                        }
                    }
                }
            }
        }

        // Type-checks one statement and records the variable types just before and
        // just after it (keyed by statement id) for the drop analysis. An assignment
        // gives the variable the type of its new value, and `input` makes it a Number.
        // If/while conditions must be exactly Bool. The two branches of an if are
        // checked separately and their results merged by set union; a while body is
        // re-checked until the types at the loop head stop changing. Printing a
        // variable that may be a String or another type is rejected.
        pub fn check_stmt(&mut self, stmt: &Stmt) -> Result<(), String> {
            let s_id = stmt.id();
            let line_num = stmt.line_num();
            self.env_before.insert(s_id, self.current_types.clone());

            match stmt {
                Stmt::VarDecl { var_id, init, .. } => {
                    let ts = self.check_expr(init, line_num)?;
                    self.current_types.insert(*var_id, ts);
                }
                Stmt::Assign { var_id, expr, .. } => {
                    let ts = self.check_expr(expr, line_num)?;
                    self.current_types.insert(*var_id, ts);
                }
                Stmt::Print { var, var_id, line_num, .. } => {
                    let ts = self.current_types.get(var_id).cloned().unwrap_or(TypeSet::empty());
                    if ts.has_str && ts.is_conflict() { return Err(format!("Line {}: Cannot print '{}' because it may be a String or another type", line_num, var)); }
                }
                Stmt::Input { var_id, .. } => {
                    self.current_types.insert(*var_id, TypeSet::num());
                }
                Stmt::If { cond, then_body, else_body, .. } => {
                    let cond_ts = self.check_expr(cond, line_num)?;
                    if !cond_ts.has_bool || cond_ts.has_num || cond_ts.has_str { return Err(format!("Line {}: If condition must be bool", line_num)); }

                    let base = self.current_types.clone();

                    self.current_types = base.clone();
                    for s in then_body { self.check_stmt(s)?; }
                    let then_types = self.current_types.clone();

                    self.current_types = base;
                    if let Some(eb) = else_body {
                        for s in eb { self.check_stmt(s)?; }
                    }
                    let else_types = self.current_types.clone();

                    self.current_types.clear();
                    for (id, t1) in then_types {
                        if let Some(t2) = else_types.get(&id) {
                            self.current_types.insert(id, t1.merge(t2));
                        } else {
                            self.current_types.insert(id, t1);
                        }
                    }
                    for (id, t2) in else_types {
                        if !self.current_types.contains_key(&id) {
                            self.current_types.insert(id, t2);
                        }
                    }
                }
                Stmt::While { cond, body, .. } => {
                    let mut loop_types = self.current_types.clone();
                    loop {
                        let old = loop_types.clone();
                        self.current_types = old.clone();

                        let cond_ts = self.check_expr(cond, line_num)?;
                        if !cond_ts.has_bool || cond_ts.has_num || cond_ts.has_str { return Err(format!("Line {}: While cond must be bool", line_num)); }
                        for s in body { self.check_stmt(s)?; }

                        let mut changed = false;
                        for (id, t1) in self.current_types.clone() {
                            match old.get(&id) {
                                Some(t2) => {
                                    let merged = t1.merge(t2);
                                    if merged != *t2 {
                                        loop_types.insert(id, merged); changed = true;
                                    }
                                }
                                None => {
                                    loop_types.insert(id, t1); changed = true;
                                }
                            }
                        }
                        if !changed { break; }
                    }
                    self.current_types = loop_types;
                }
                Stmt::Drop(_) => {}
            }

            self.env_after.insert(s_id, self.current_types.clone());
            Ok(())
        }
    }
}

pub mod drop_analyzer {
    use crate::ast::*;
    use std::collections::{HashMap, HashSet};

    type VarId = usize;
    type LiveSet = HashSet<VarId>;
    type AliasClass = HashSet<VarId>;
    type AliasState = Vec<AliasClass>;

    pub struct DropAnalyzer {
        var_names: HashMap<VarId, String>,
        env_before: HashMap<usize, HashMap<usize, TypeSet>>,
        env_after: HashMap<usize, HashMap<usize, TypeSet>>,
        live_in: HashMap<usize, LiveSet>,
        live_out: HashMap<usize, LiveSet>,
        live_in_then: HashMap<usize, LiveSet>,
        live_in_else: HashMap<usize, LiveSet>,
        live_in_body: HashMap<usize, LiveSet>,
    }

    impl DropAnalyzer {
        // Creates an analyzer from the variable names (by id) and the per-statement
        // types computed by the type checker.
        pub fn new(var_names: HashMap<VarId, String>, env_before: HashMap<usize, HashMap<usize, TypeSet>>, env_after: HashMap<usize, HashMap<usize, TypeSet>>) -> Self {
            Self {
                var_names, env_before, env_after,
                live_in: HashMap::new(), live_out: HashMap::new(),
                live_in_then: HashMap::new(), live_in_else: HashMap::new(), live_in_body: HashMap::new(),
            }
        }

        // Backward live-variable analysis over the variables that may hold strings.
        // A variable is live if its current value may still be read later. Records
        // the live set before and after every statement, at the start of each if
        // branch, and at the start of each loop body (loops are iterated to a fixed
        // point). `out_live` is the live set after the block; returns the live set
        // at its start.
        pub fn compute_liveness(&mut self, stmts: &[Stmt], out_live: &LiveSet) -> LiveSet {
            let mut curr = out_live.clone();
            for stmt in stmts.iter().rev() {
                let s_id = stmt.id();
                self.live_out.insert(s_id, curr.clone());

                let env_b = self.env_before.get(&s_id).unwrap().clone();

                match stmt {
                    Stmt::VarDecl { var_id, init, .. } => {
                        curr.remove(var_id);
                        self.use_expr(init, &mut curr, &env_b);
                    }
                    Stmt::Assign { var_id, expr, .. } => {
                        curr.remove(var_id);
                        self.use_expr(expr, &mut curr, &env_b);
                    }
                    Stmt::Print { var_id, .. } => {
                        if let Some(ts) = env_b.get(var_id) { if ts.has_str { curr.insert(*var_id); } }
                    }
                    Stmt::Input { var_id, .. } => {
                        curr.remove(var_id);
                    }
                    Stmt::If { cond, then_body, else_body, .. } => {
                        let l_then = self.compute_liveness(then_body, &curr);
                        let l_else = if let Some(eb) = else_body { self.compute_liveness(eb, &curr) } else { curr.clone() };
                        self.live_in_then.insert(s_id, l_then.clone());
                        self.live_in_else.insert(s_id, l_else.clone());
                        curr = l_then.union(&l_else).cloned().collect();
                        self.use_expr(cond, &mut curr, &env_b);
                    }
                    Stmt::While { cond, body, .. } => {
                        let mut loop_live = curr.clone();
                        loop {
                            let old_live = loop_live.clone();
                            let l_body = self.compute_liveness(body, &loop_live);
                            loop_live = loop_live.union(&l_body).cloned().collect();
                            self.use_expr(cond, &mut loop_live, &env_b);
                            if loop_live == old_live { self.live_in_body.insert(s_id, l_body); break; }
                        }
                        curr = loop_live;
                    }
                    Stmt::Drop(_) => {}
                }
                self.live_in.insert(s_id, curr.clone());
            }
            curr
        }

        // Marks every variable read by `expr` as live, if it may hold a string.
        fn use_expr(&self, expr: &Expr, live: &mut LiveSet, env_b: &HashMap<usize, TypeSet>) {
            match expr {
                Expr::Var(_, id) => {
                    if let Some(ts) = env_b.get(id) { if ts.has_str { live.insert(*id); } }
                }
                Expr::BinOp { left, right, .. } => {
                    if let Some(ts) = env_b.get(&left.1) { if ts.has_str { live.insert(left.1); } }
                    if let Some(ts) = env_b.get(&right.1) { if ts.has_str { live.insert(right.1); } }
                }
                _ => {}
            }
        }

        // Chooses which variable of an alias class to name in a `drop`. Every member
        // points to the same string, so any would do; the one with the smallest id is
        // used so the output is deterministic.
        fn pick_var(&self, class: &AliasClass) -> String {
            let min_id = class.iter().min().unwrap();
            self.var_names.get(min_id).unwrap().clone()
        }

        // Compares the aliasing in two alias states, considering only `target_vars`:
        // for every pair of those variables that appear in `s1`, whether they point to
        // the same string must be the same in `s2`. Used where two paths join (after
        // an if/else, and between the end and the start of a loop body). If aliasing
        // differs there, no fixed drop placement frees each string exactly once, so
        // the program is rejected.
        fn partition_compatible(s1: &AliasState, s2: &AliasState, target_vars: &LiveSet) -> bool {
            let mut m1: HashMap<VarId, usize> = HashMap::new();
            for (i, c) in s1.iter().enumerate() { for v in c { if target_vars.contains(v) { m1.insert(*v, i); } } }
            let mut m2: HashMap<VarId, usize> = HashMap::new();
            for (i, c) in s2.iter().enumerate() { for v in c { if target_vars.contains(v) { m2.insert(*v, i); } } }
            for (v1, g1) in &m1 {
                for (v2, g1_other) in &m1 {
                    if (g1 == g1_other) != (m2.get(v1) == m2.get(v2)) { return false; }
                }
            }
            true
        }

        // Walks a block in order and inserts `drop` statements. It tracks alias
        // classes: groups of variables that point to the same heap string. A string
        // literal or concatenation creates a new class; `x = y` adds x to y's class.
        // A string is dropped when its last reference is overwritten (assignment or
        // input) or when no variable of its class is live any more. The drop goes
        // after the statement if that statement just defined a member of the class;
        // otherwise it goes before the statement, relying on the deferred-drop rule
        // (the string is freed only after that statement's expression is evaluated).
        // If and while statements are handled through process_branch, and programs
        // whose aliasing differs where paths join are rejected. Strings not live at the
        // end of the block are dropped there. Returns the rewritten block and the alias
        // state at its end.
        pub fn process_blocks(&self, stmts: &[Stmt], mut state: AliasState, block_out_live: &LiveSet) -> Result<(Vec<Stmt>, AliasState), String> {
            let mut new_stmts = Vec::new();
            for stmt in stmts {
                let stmt_id = stmt.id();
                let mut drops_before = Vec::new();
                let mut drops_after = Vec::new();
                let mut next_state = state.clone();

                let env_b = self.env_before.get(&stmt_id).unwrap();
                let env_a = self.env_after.get(&stmt_id).unwrap();

                match stmt {
                    Stmt::VarDecl { var_id, init, .. } => {
                        let is_str = env_a.get(var_id).map(|t| t.has_str).unwrap_or(false);
                        if is_str {
                            if let Expr::Var(_, r) = init {
                                for class in &mut next_state { if class.contains(r) { class.insert(*var_id); } }
                            } else { next_state.push(vec![*var_id].into_iter().collect()); }
                        }
                    }
                    Stmt::Assign { var_id, expr, .. } => {
                        let was_str = env_b.get(var_id).map(|t| t.has_str).unwrap_or(false);
                        let is_str = env_a.get(var_id).map(|t| t.has_str).unwrap_or(false);
                        let is_self_assign = if let Expr::Var(_, r) = expr { r == var_id } else { false };

                        if was_str && !is_self_assign {
                            for class in &mut next_state {
                                if class.remove(var_id) && class.is_empty() { drops_before.push(self.var_names.get(var_id).unwrap().clone()); }
                            }
                            next_state.retain(|c| !c.is_empty());
                        }

                        if is_str {
                            if let Expr::Var(_, r) = expr {
                                if !is_self_assign {
                                    for class in &mut next_state { if class.contains(r) { class.insert(*var_id); } }
                                }
                            } else if let Expr::StrLit(_) | Expr::BinOp { .. } = expr {
                                next_state.push(vec![*var_id].into_iter().collect());
                            }
                        }
                    }
                    Stmt::Input { var_id, .. } => {
                        let was_str = env_b.get(var_id).map(|t| t.has_str).unwrap_or(false);
                        if was_str {
                            for class in &mut next_state {
                                if class.remove(var_id) && class.is_empty() { drops_before.push(self.var_names.get(var_id).unwrap().clone()); }
                            }
                            next_state.retain(|c| !c.is_empty());
                        }
                    }
                    Stmt::If { cond, then_body, else_body, cond_line, then_open, then_close, else_line, else_open, else_close, line_num, .. } => {
                        let (then_s, t_state) = self.process_branch(then_body, &next_state, &self.live_in_then[&stmt_id], &self.live_out[&stmt_id])?;
                        let (else_s, e_state) = if let Some(eb) = else_body {
                            self.process_branch(eb, &next_state, &self.live_in_else[&stmt_id], &self.live_out[&stmt_id])?
                        } else { self.process_branch(&[], &next_state, &self.live_in_else[&stmt_id], &self.live_out[&stmt_id])? };

                        if !Self::partition_compatible(&t_state, &e_state, &self.live_out[&stmt_id]) {
                            return Err(format!("Line {}: Permissiveness error: Unable to reconcile divergent string aliasing across if/else branches.", line_num));
                        }

                        let mut merged = Vec::new();
                        for mut class in t_state {
                            class.retain(|v| self.live_out[&stmt_id].contains(v));
                            if !class.is_empty() { merged.push(class); }
                        }

                        let (mut final_else_line, mut final_else_open, mut final_else_close) = (else_line.clone(), else_open.clone(), else_close.clone());
                        if else_s.len() > 0 && final_else_line.is_none() {
                            final_else_line = Some("else".to_string()); final_else_open = Some("{".to_string()); final_else_close = Some("}".to_string());
                        }

                        new_stmts.push(Stmt::If {
                            stmt_id, cond: cond.clone(), cond_line: cond_line.clone(), then_open: then_open.clone(), then_body: then_s, then_close: then_close.clone(),
                            else_line: final_else_line, else_open: final_else_open, else_body: Some(else_s), else_close: final_else_close, line_num: *line_num
                        });
                        state = merged; continue;
                    }
                    Stmt::While { cond, body, cond_line, body_open, body_close, line_num, .. } => {
                        let mut loop_inv = next_state.clone();
                        for class in &mut loop_inv { class.retain(|v| self.live_in[&stmt_id].contains(v)); }
                        loop_inv.retain(|c| !c.is_empty());

                        let (body_s, body_out_state) = self.process_branch(body, &next_state, &self.live_in_body[&stmt_id], &self.live_in[&stmt_id])?;
                        if !Self::partition_compatible(&body_out_state, &loop_inv, &self.live_in[&stmt_id]) {
                            return Err(format!("Line {}: Permissiveness error: String aliasing mutates unsafely across while loop iterations.", line_num));
                        }

                        let out = &self.live_out[&stmt_id];
                        let mut after_drops = Vec::new();
                        let mut kept = Vec::new();
                        for mut class in loop_inv {
                            let orig = class.clone();
                            class.retain(|v| out.contains(v));
                            if class.is_empty() { after_drops.push(self.pick_var(&orig)); }
                            else { kept.push(class); }
                        }

                        new_stmts.push(Stmt::While {
                            stmt_id, cond: cond.clone(), cond_line: cond_line.clone(), body_open: body_open.clone(), body: body_s, body_close: body_close.clone(), line_num: *line_num
                        });
                        if !after_drops.is_empty() { new_stmts.push(Stmt::Drop(after_drops)); }
                        state = kept; continue;
                    }
                    _ => {}
                }

                let mut final_state = Vec::new();
                let stmt_out = &self.live_out[&stmt_id];

                for mut class in next_state {
                    let orig = class.clone();
                    class.retain(|v| stmt_out.contains(v));
                    if class.is_empty() && !orig.is_empty() {
                        let is_modified = match stmt { Stmt::VarDecl { var_id, .. } | Stmt::Assign { var_id, .. } | Stmt::Input { var_id, .. } => orig.contains(var_id), _ => false };
                        if is_modified { drops_after.push(self.pick_var(&orig)); } else { drops_before.push(self.pick_var(&orig)); }
                    } else if !class.is_empty() { final_state.push(class); }
                }

                if !drops_before.is_empty() { new_stmts.push(Stmt::Drop(drops_before)); }
                new_stmts.push(stmt.clone());
                if !drops_after.is_empty() { new_stmts.push(Stmt::Drop(drops_after)); }
                state = final_state;
            }

            let mut block_drops = Vec::new();
            let mut final_state = Vec::new();
            for mut class in state {
                let orig = class.clone();
                class.retain(|v| block_out_live.contains(v));
                if class.is_empty() && !orig.is_empty() { block_drops.push(self.pick_var(&orig)); } else if !class.is_empty() { final_state.push(class); }
            }
            if !block_drops.is_empty() { new_stmts.push(Stmt::Drop(block_drops)); }
            Ok((new_stmts, final_state))
        }

        // Processes an if branch or a loop body. Strings that are not live on entry
        // to the branch are dropped at its start; the remaining alias classes become
        // the branch's starting state. Returns the rewritten branch and its end state.
        fn process_branch(&self, stmts: &[Stmt], parent_state: &AliasState, branch_in: &LiveSet, branch_out: &LiveSet) -> Result<(Vec<Stmt>, AliasState), String> {
            let mut edge_drops = Vec::new();
            let mut entry_state = Vec::new();
            for class in parent_state {
                let mut c = class.clone();
                c.retain(|v| branch_in.contains(v));
                if c.is_empty() && !class.is_empty() { edge_drops.push(self.pick_var(class)); } else if !c.is_empty() { entry_state.push(c); }
            }
            let (mut out_stmts, final_state) = self.process_blocks(stmts, entry_state, branch_out)?;
            if !edge_drops.is_empty() { out_stmts.insert(0, Stmt::Drop(edge_drops)); }
            Ok((out_stmts, final_state))
        }
    }
}

// Builds the output file path: `dir/foo.lox` becomes `dir/foo_o.lox`.
fn compute_output_filename(input_path: &str) -> String {
    let path = Path::new(input_path);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("output");
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => {
            parent.join(format!("{}_o.lox", stem)).to_string_lossy().into_owned()
        }
        _ => format!("{}_o.lox", stem),
    }
}

// Prints statements back as source text. Original statements are printed from
// their saved source lines (including any comment lines attached to them), and
// each inserted drop is printed as `drop a, b;`.
fn reconstruct_ast(stmts: &[ast::Stmt]) -> String {
    let mut out = String::new();
    for stmt in stmts {
        match stmt {
            ast::Stmt::VarDecl { raw_line, .. } | ast::Stmt::Assign { raw_line, .. } | ast::Stmt::Print { raw_line, .. } | ast::Stmt::Input { raw_line, .. } => {
                out.push_str(raw_line); out.push('\n');
            }
            ast::Stmt::If { cond_line, then_open, then_body, then_close, else_line, else_open, else_body, else_close, .. } => {
                out.push_str(cond_line); out.push('\n');
                out.push_str(then_open); out.push('\n');
                out.push_str(&reconstruct_ast(then_body));
                out.push_str(then_close); out.push('\n');
                if let Some(eline) = else_line {
                    out.push_str(eline); out.push('\n');
                    out.push_str(else_open.as_ref().unwrap()); out.push('\n');
                    if let Some(eb) = else_body { out.push_str(&reconstruct_ast(eb)); }
                    out.push_str(else_close.as_ref().unwrap()); out.push('\n');
                }
            }
            ast::Stmt::While { cond_line, body_open, body, body_close, .. } => {
                out.push_str(cond_line); out.push('\n');
                out.push_str(body_open); out.push('\n');
                out.push_str(&reconstruct_ast(body));
                out.push_str(body_close); out.push('\n');
            }
            ast::Stmt::Drop(vars) => {
                out.push_str(&format!("drop {};\n", vars.join(", ")));
            }
        }
    }
    out
}

// Runs the whole transformation: parse, resolve scopes, type-check, compute
// liveness, insert drops, and print the result. Comment lines after the last
// statement are appended at the end. The first error found aborts the
// transformation and is returned.
fn transform_lox(source: &str) -> Result<String, String> {
    let (mut stmts, trailing_comments) = parser::parse(source)?;

    let mut resolver = scope_resolver::ScopeResolver::new();
    for stmt in &mut stmts { resolver.resolve_stmt(stmt)?; }

    let mut checker = type_checker::TypeChecker::new();
    for stmt in &stmts { checker.check_stmt(stmt)?; }

    let mut analyzer = drop_analyzer::DropAnalyzer::new(resolver.var_names, checker.env_before, checker.env_after);
    let empty_set = HashSet::new();
    analyzer.compute_liveness(&stmts, &empty_set);

    let (final_stmts, _) = analyzer.process_blocks(&stmts, Vec::new(), &empty_set)?;
    let mut output = reconstruct_ast(&final_stmts);
    for comment in trailing_comments {
        output.push_str(&comment);
        output.push('\n');
    }
    Ok(output)
}

// Command-line entry point: `Lox-transformer <file.lox>`. On success, writes the
// transformed program to `<file>_o.lox` and exits with code 0. On any error, prints
// a message to stderr, writes no output file, and exits with code 1.
fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() != 2 {
        eprintln!("Usage: cargo run --bin Lox-transformer -- <input_file.lox>");
        process::exit(1);
    }
    let input_path = &args[1];
    let source = match fs::read_to_string(input_path) {
        Ok(content) => content,
        Err(err) => { eprintln!("Error reading file '{}': {}", input_path, err); process::exit(1); }
    };
    match transform_lox(&source) {
        Ok(transformed_code) => {
            let out_path = compute_output_filename(input_path);
            if let Err(err) = fs::write(&out_path, transformed_code) {
                eprintln!("Error writing output file '{}': {}", out_path, err);
                process::exit(1);
            }
            process::exit(0);
        }
        Err(err_msg) => {
            eprintln!("Analysis Error: {}", err_msg);
            process::exit(1);
        }
    }
}