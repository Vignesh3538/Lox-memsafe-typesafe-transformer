use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::Path;
use std::process;

// Defines AST Node representations and typing symbols for Lox
pub mod ast {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Type { Number, Bool, String }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Op { Add, Sub, Eq, Lt, Le, Gt, Ge }

    #[derive(Debug, Clone)]
    pub enum Expr {
        IntLit(i64), BoolLit(bool), StrLit(String),
        Var(String, usize),
        BinOp { left: (String, usize), op: Op, right: (String, usize) },
    }

    #[derive(Debug, Clone)]
    pub enum Stmt {
        VarDecl { stmt_id: usize, name: String, var_id: usize, init: Expr, raw_line: String },
        Assign { stmt_id: usize, name: String, var_id: usize, expr: Expr, raw_line: String },
        Print { stmt_id: usize, var: String, var_id: usize, raw_line: String },
        Input { stmt_id: usize, var: String, var_id: usize, raw_line: String },
        If {
            stmt_id: usize, cond: Expr, cond_line: String, then_open: String, then_body: Vec<Stmt>, then_close: String,
            else_line: Option<String>, else_open: Option<String>, else_body: Option<Vec<Stmt>>, else_close: Option<String>,
        },
        While {
            stmt_id: usize, cond: Expr, cond_line: String, body_open: String, body: Vec<Stmt>, body_close: String,
        },
        Drop(Vec<String>),
    }

    impl Stmt {
        // Retrieves the unique statement identifier for tracking liveness boundaries
        pub fn id(&self) -> usize {
            match self {
                Stmt::VarDecl { stmt_id, .. } | Stmt::Assign { stmt_id, .. } | Stmt::Print { stmt_id, .. } | 
                Stmt::Input { stmt_id, .. } | Stmt::If { stmt_id, .. } | Stmt::While { stmt_id, .. } => *stmt_id,
                Stmt::Drop(_) => 0,
            }
        }
    }
}

// Parses Lox keywords, symbols, identifiers, literals into Tokens
pub mod lexer {
    #[derive(Debug, Clone, PartialEq)]
    pub enum Token {
        Var, Print, Input, If, Else, While,
        Id(String), Int(i64), Str(String), Bool(bool),
        Assign, Plus, Minus, EqEq, Lt, Le, Gt, Ge,
        Semi, LParen, RParen, LBrace, RBrace,
    }

    // Tokenizes a single line of input string into a vector of Tokens preserving order
    pub fn tokenize(line: &str) -> Result<Vec<Token>, String> {
        let mut tokens = Vec::new();
        let mut chars = line.chars().peekable();
        while let Some(&c) = chars.peek() {
            match c {
                ' ' | '\t' | '\r' | '\n' => { chars.next(); }
                '+' => { tokens.push(Token::Plus); chars.next(); }
                '-' => { tokens.push(Token::Minus); chars.next(); }
                '=' => {
                    chars.next();
                    if chars.peek() == Some(&'=') {
                        tokens.push(Token::EqEq); chars.next();
                    } else { tokens.push(Token::Assign); }
                }
                '<' => {
                    chars.next();
                    if chars.peek() == Some(&'=') {
                        tokens.push(Token::Le); chars.next();
                    } else { tokens.push(Token::Lt); }
                }
                '>' => {
                    chars.next();
                    if chars.peek() == Some(&'=') {
                        tokens.push(Token::Ge); chars.next();
                    } else { tokens.push(Token::Gt); }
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
                    tokens.push(Token::Int(s.parse().unwrap()));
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

// Generates an Abstract Syntax Tree from Lox string slices preserving raw string structure
pub mod parser {
    use crate::ast::*;
    use crate::lexer::{self, Token};

    // Main parsing entrypoint handling block discovery and line iteration
    pub fn parse(source: &str) -> Result<Vec<Stmt>, String> {
        let lines: Vec<&str> = source.lines().collect();
        let mut stmts = Vec::new();
        let mut i = 0;
        let mut next_stmt_id = 1;
        while i < lines.len() {
            let line = lines[i];
            let raw_line = line.to_string();
            let trimmed = line.trim();
            if trimmed.is_empty() { i += 1; continue; }
            let tokens = lexer::tokenize(trimmed)?;
            if tokens.is_empty() { i += 1; continue; }
            let stmt_id = next_stmt_id;
            next_stmt_id += 1;
            match tokens[0] {
                Token::Var => {
                    let (name, init) = parse_var_decl(&tokens)?;
                    stmts.push(Stmt::VarDecl { stmt_id, name, var_id: 0, init, raw_line });
                    i += 1;
                }
                Token::Print => {
                    stmts.push(Stmt::Print { stmt_id, var: parse_print(&tokens)?, var_id: 0, raw_line });
                    i += 1;
                }
                Token::Input => {
                    stmts.push(Stmt::Input { stmt_id, var: parse_input(&tokens)?, var_id: 0, raw_line });
                    i += 1;
                }
                Token::If => {
                    let cond = parse_condition(&tokens)?;
                    i += 1;
                    let then_open = check_and_consume_brace(&lines, &mut i, "{")?;
                    let then_body = parse_block(&lines, &mut i, &mut next_stmt_id)?;
                    let then_close = check_and_consume_brace(&lines, &mut i, "}")?;
                    let (mut else_line, mut else_open, mut else_body, mut else_close) = (None, None, None, None);
                    let saved_i = i;
                    while i < lines.len() && lines[i].trim().is_empty() { i += 1; }
                    if i < lines.len() && lines[i].trim() == "else" {
                        else_line = Some(lines[i].to_string()); i += 1;
                        else_open = Some(check_and_consume_brace(&lines, &mut i, "{")?);
                        else_body = Some(parse_block(&lines, &mut i, &mut next_stmt_id)?);
                        else_close = Some(check_and_consume_brace(&lines, &mut i, "}")?);
                    } else { i = saved_i; }
                    stmts.push(Stmt::If { stmt_id, cond, cond_line: raw_line, then_open, then_body, then_close, else_line, else_open, else_body, else_close });
                }
                Token::While => {
                    let cond = parse_condition(&tokens)?;
                    i += 1;
                    let body_open = check_and_consume_brace(&lines, &mut i, "{")?;
                    let body = parse_block(&lines, &mut i, &mut next_stmt_id)?;
                    let body_close = check_and_consume_brace(&lines, &mut i, "}")?;
                    stmts.push(Stmt::While { stmt_id, cond, cond_line: raw_line, body_open, body, body_close });
                }
                Token::Id(ref name) => {
                    if tokens.len() > 1 && tokens[1] == Token::Assign {
                        let expr = parse_expr(&tokens[2..tokens.len()-1])?;
                        stmts.push(Stmt::Assign { stmt_id, name: name.clone(), var_id: 0, expr, raw_line });
                        i += 1;
                    } else { return Err(format!("Unexpected tokens starting with ID {}", name)); }
                }
                _ => return Err(format!("Unexpected start of statement: {:?}", tokens[0])),
            }
        }
        Ok(stmts)
    }

    // Ensures strict bracket layout per line requirements isolating tokens
    fn check_and_consume_brace(lines: &[&str], i: &mut usize, expected: &str) -> Result<String, String> {
        while *i < lines.len() {
            let line = lines[*i];
            let trimmed = line.trim();
            if trimmed.is_empty() { *i += 1; continue; }
            if trimmed == expected { *i += 1; return Ok(line.to_string()); }
            else { return Err(format!("Expected '{}', found '{}'", expected, trimmed)); }
        }
        Err(format!("Expected '{}', but reached EOF", expected))
    }

    // Recursively processes non-nested block inner contents terminating at braces
    fn parse_block(lines: &[&str], i: &mut usize, next_stmt_id: &mut usize) -> Result<Vec<Stmt>, String> {
        let mut body = Vec::new();
        while *i < lines.len() {
            let line = lines[*i];
            let trimmed = line.trim();
            if trimmed.is_empty() { *i += 1; continue; }
            if trimmed == "}" { break; }
            let tokens = lexer::tokenize(trimmed)?;
            let raw_line = line.to_string();
            let stmt_id = *next_stmt_id;
            *next_stmt_id += 1;
            match tokens[0] {
                Token::Var => {
                    let (name, init) = parse_var_decl(&tokens)?;
                    body.push(Stmt::VarDecl { stmt_id, name, var_id: 0, init, raw_line });
                }
                Token::Print => {
                    body.push(Stmt::Print { stmt_id, var: parse_print(&tokens)?, var_id: 0, raw_line });
                }
                Token::Input => {
                    body.push(Stmt::Input { stmt_id, var: parse_input(&tokens)?, var_id: 0, raw_line });
                }
                Token::Id(ref name) => {
                    if tokens.len() > 1 && tokens[1] == Token::Assign {
                        let expr = parse_expr(&tokens[2..tokens.len()-1])?;
                        body.push(Stmt::Assign { stmt_id, name: name.clone(), var_id: 0, expr, raw_line });
                    } else { return Err(format!("Invalid statement in block: {}", trimmed)); }
                }
                _ => return Err(format!("Compound statements cannot be nested, or invalid stmt: {}", trimmed)),
            }
            *i += 1;
        }
        Ok(body)
    }

    // Identifies binary operators and scalar literals within an expression assignment strictly
    fn parse_expr(tokens: &[Token]) -> Result<Expr, String> {
        if tokens.len() == 1 {
            match &tokens[0] {
                Token::Int(n) => Ok(Expr::IntLit(*n)),
                Token::Bool(b) => Ok(Expr::BoolLit(*b)),
                Token::Str(s) => Ok(Expr::StrLit(s.clone())),
                Token::Id(name) => Ok(Expr::Var(name.clone(), 0)),
                _ => Err(format!("Invalid expression: {:?}", tokens)),
            }
        } else if tokens.len() == 3 {
            let left = match &tokens[0] { Token::Id(name) => name.clone(), _ => return Err("Left operand must be a variable".to_string()) };
            let right = match &tokens[2] { Token::Id(name) => name.clone(), _ => return Err("Right operand must be a variable".to_string()) };
            let op = match &tokens[1] {
                Token::Plus => Op::Add, Token::Minus => Op::Sub, Token::EqEq => Op::Eq,
                Token::Lt => Op::Lt, Token::Le => Op::Le, Token::Gt => Op::Gt, Token::Ge => Op::Ge,
                _ => return Err("Invalid operator".to_string()),
            };
            Ok(Expr::BinOp { left: (left, 0), op, right: (right, 0) })
        } else { Err("Expressions may only contain 1 literal/variable or 2 variables with 1 operator".to_string()) }
    }

    // Enforces structure and extraction of valid variable declarations rejecting malformed inputs
    fn parse_var_decl(tokens: &[Token]) -> Result<(String, Expr), String> {
        if tokens.len() < 5 || tokens[0] != Token::Var || tokens[2] != Token::Assign || tokens.last() != Some(&Token::Semi) { return Err("Invalid var declaration".to_string()); }
        let name = match &tokens[1] { Token::Id(name) => name.clone(), _ => return Err("Expected identifier after 'var'".to_string()) };
        Ok((name, parse_expr(&tokens[3..tokens.len()-1])?))
    }

    // Enforces structure and extraction of single-variable print statements precisely
    fn parse_print(tokens: &[Token]) -> Result<String, String> {
        if tokens.len() == 3 && tokens[0] == Token::Print && tokens[2] == Token::Semi {
            if let Token::Id(name) = &tokens[1] { return Ok(name.clone()); }
        }
        Err("Invalid print statement".to_string())
    }

    // Enforces structure and extraction of input queries targeted to a specific numeric variable rigidly
    fn parse_input(tokens: &[Token]) -> Result<String, String> {
        if tokens.len() == 3 && tokens[0] == Token::Input && tokens[2] == Token::Semi {
            if let Token::Id(name) = &tokens[1] { return Ok(name.clone()); }
        }
        Err("Invalid input statement".to_string())
    }

    // Extracts boundary definitions and boolean operators surrounding conditional bodies explicitly
    fn parse_condition(tokens: &[Token]) -> Result<Expr, String> {
        if tokens.len() >= 4 && tokens[1] == Token::LParen && tokens.last() == Some(&Token::RParen) {
            parse_expr(&tokens[2..tokens.len()-1])
        } else { Err("Invalid if/while condition format".to_string()) }
    }
}

// Evaluates operator constraints, scope bindings, variable type signatures, and rejects unsafe behavior
pub mod type_checker {
    use crate::ast::*;
    use std::collections::HashMap;

    pub struct TypeChecker {
        scopes: Vec<HashMap<String, (Type, usize)>>,
        pub next_var_id: usize,
        pub string_vars: Vec<usize>,
        pub var_names: HashMap<usize, String>,
    }

    impl TypeChecker {
        // Initializes context frame with the base scope layer securely
        pub fn new() -> Self {
            Self { scopes: vec![HashMap::new()], next_var_id: 1, string_vars: Vec::new(), var_names: HashMap::new() }
        }

        // Commences block depth entry tracking shadowing capabilities
        fn enter_scope(&mut self) { self.scopes.push(HashMap::new()); }

        // Clears variable environments exiting block bounds isolating allocations
        fn exit_scope(&mut self) { self.scopes.pop(); }

        // Binds new variable IDs within active scope layers barring local collisions
        fn declare(&mut self, name: &str, ty: Type) -> Result<usize, String> {
            let current = self.scopes.last_mut().unwrap();
            if current.contains_key(name) { return Err(format!("Variable '{}' already declared in this scope", name)); }
            let id = self.next_var_id;
            self.next_var_id += 1;
            current.insert(name.to_string(), (ty.clone(), id));
            self.var_names.insert(id, name.to_string());
            if ty == Type::String { self.string_vars.push(id); }
            Ok(id)
        }

        // Resolves shadowed scoping upward looking for a valid variable reference mapping globally
        fn lookup(&self, name: &str) -> Result<(Type, usize), String> {
            for scope in self.scopes.iter().rev() {
                if let Some(res) = scope.get(name) { return Ok(res.clone()); }
            }
            Err(format!("Undeclared variable '{}'", name))
        }

        // Resolves type derivations and ensures operator conformity over inner operands recursively
        fn check_expr(&mut self, expr: &mut Expr) -> Result<Type, String> {
            match expr {
                Expr::IntLit(_) => Ok(Type::Number),
                Expr::BoolLit(_) => Ok(Type::Bool),
                Expr::StrLit(_) => Ok(Type::String),
                Expr::Var(name, id_out) => {
                    let (ty, id) = self.lookup(name)?;
                    *id_out = id;
                    Ok(ty)
                },
                Expr::BinOp { left, op, right } => {
                    let (t1, id1) = self.lookup(&left.0)?; left.1 = id1;
                    let (t2, id2) = self.lookup(&right.0)?; right.1 = id2;
                    match op {
                        Op::Add => {
                            if t1 == Type::Number && t2 == Type::Number { Ok(Type::Number) }
                            else if t1 == Type::String && t2 == Type::String { Ok(Type::String) }
                            else { Err("'+' operands must be either both Number or both String".to_string()) }
                        }
                        Op::Sub => {
                            if t1 == Type::Number && t2 == Type::Number { Ok(Type::Number) }
                            else { Err("'-' operands must be Number".to_string()) }
                        }
                        Op::Eq => {
                            if t1 == t2 { Ok(Type::Bool) }
                            else { Err("'==' operands must have matching types".to_string()) }
                        }
                        Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                            if t1 == Type::Number && t2 == Type::Number { Ok(Type::Bool) }
                            else { Err("Relational operator (<, <=, >, >=) operands must be Number".to_string()) }
                        }
                    }
                }
            }
        }

        // Validates structural block constraints binding execution layers iteratively matching AST
        pub fn check_stmt(&mut self, stmt: &mut Stmt) -> Result<(), String> {
            match stmt {
                Stmt::VarDecl { name, init, var_id, .. } => {
                    let ty = self.check_expr(init)?;
                    *var_id = self.declare(name, ty)?;
                }
                Stmt::Assign { name, expr, var_id, .. } => {
                    let expr_ty = self.check_expr(expr)?;
                    let (var_ty, id) = self.lookup(name)?;
                    if expr_ty != var_ty { return Err(format!("Type mismatch assigning to '{}'", name)); }
                    *var_id = id;
                }
                Stmt::Print { var, var_id, .. } => {
                    let (_, id) = self.lookup(var)?;
                    *var_id = id;
                }
                Stmt::Input { var, var_id, .. } => {
                    let (ty, id) = self.lookup(var)?;
                    if ty != Type::Number { return Err(format!("'input' requires Number, found {:?}", ty)); }
                    *var_id = id;
                }
                Stmt::If { cond, then_body, else_body, .. } => {
                    if self.check_expr(cond)? != Type::Bool { return Err(format!("'if' condition must be Bool")); }
                    self.enter_scope(); for s in then_body { self.check_stmt(s)?; } self.exit_scope();
                    if let Some(eb) = else_body { self.enter_scope(); for s in eb { self.check_stmt(s)?; } self.exit_scope(); }
                }
                Stmt::While { cond, body, .. } => {
                    if self.check_expr(cond)? != Type::Bool { return Err(format!("'while' condition must be Bool")); }
                    self.enter_scope(); for s in body { self.check_stmt(s)?; } self.exit_scope();
                }
                Stmt::Drop(_) => {}
            }
            Ok(())
        }
    }
}

// Reconciles alias derivations leveraging backward liveness tracking yielding exact immediate-drop placement
pub mod drop_analyzer {
    use crate::ast::*;
    use std::collections::{HashMap, HashSet};

    type VarId = usize;
    type LiveSet = HashSet<VarId>;
    type AliasClass = HashSet<VarId>;
    type AliasState = Vec<AliasClass>;

    pub struct DropAnalyzer {
        string_vars: HashSet<VarId>,
        var_names: HashMap<VarId, String>,
        live_in: HashMap<usize, LiveSet>,
        live_out: HashMap<usize, LiveSet>,
        live_in_then: HashMap<usize, LiveSet>,
        live_in_else: HashMap<usize, LiveSet>,
        live_in_body: HashMap<usize, LiveSet>,
    }

    impl DropAnalyzer {
        // Bootstraps constraints required to trace abstract memory graph effectively
        pub fn new(string_vars: Vec<VarId>, var_names: HashMap<VarId, String>) -> Self {
            Self {
                string_vars: string_vars.into_iter().collect(),
                var_names,
                live_in: HashMap::new(), live_out: HashMap::new(),
                live_in_then: HashMap::new(), live_in_else: HashMap::new(), live_in_body: HashMap::new(),
            }
        }

        // Resolves liveness paths bottom-up evaluating closure exits across branching scenarios robustly
        pub fn compute_liveness(&mut self, stmts: &[Stmt], out_live: &LiveSet) -> LiveSet {
            let mut curr = out_live.clone();
            for stmt in stmts.iter().rev() {
                let s_id = stmt.id();
                self.live_out.insert(s_id, curr.clone());
                match stmt {
                    Stmt::VarDecl { var_id, init, .. } => { curr.remove(var_id); self.use_expr(init, &mut curr); }
                    Stmt::Assign { var_id, expr, .. } => { if self.string_vars.contains(var_id) { curr.remove(var_id); } self.use_expr(expr, &mut curr); }
                    Stmt::Print { var_id, .. } | Stmt::Input { var_id, .. } => { if self.string_vars.contains(var_id) { curr.insert(*var_id); } }
                    Stmt::If { cond, then_body, else_body, .. } => {
                        let l_then = self.compute_liveness(then_body, &curr);
                        let l_else = if let Some(eb) = else_body { self.compute_liveness(eb, &curr) } else { curr.clone() };
                        self.live_in_then.insert(s_id, l_then.clone()); self.live_in_else.insert(s_id, l_else.clone());
                        curr = l_then.union(&l_else).cloned().collect();
                        self.use_expr(cond, &mut curr);
                    }
                    Stmt::While { cond, body, .. } => {
                        let mut loop_live = curr.clone();
                        loop {
                            let old_live = loop_live.clone();
                            let l_body = self.compute_liveness(body, &loop_live);
                            loop_live = loop_live.union(&l_body).cloned().collect();
                            self.use_expr(cond, &mut loop_live);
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

        // Appends operand evaluations affecting reference counts over string nodes directly
        fn use_expr(&self, expr: &Expr, live: &mut LiveSet) {
            match expr {
                Expr::Var(_, id) => { if self.string_vars.contains(id) { live.insert(*id); } }
                Expr::BinOp { left, right, .. } => {
                    if self.string_vars.contains(&left.1) { live.insert(left.1); }
                    if self.string_vars.contains(&right.1) { live.insert(right.1); }
                }
                _ => {}
            }
        }

        // Pulls smallest identifier label representing the allocation group stably
        fn pick_var(&self, class: &AliasClass) -> String {
            let min_id = class.iter().min().unwrap();
            self.var_names.get(min_id).unwrap().clone()
        }

        // Strictly limits permissibility checking aliasing structural equivalents escaping disjoint branch bounds logically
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

        // Emits precise AST injection nodes dynamically tracing forward allocation graphs conditionally
        pub fn process_blocks(&self, stmts: &[Stmt], mut state: AliasState, block_out_live: &LiveSet) -> Result<(Vec<Stmt>, AliasState), String> {
            let mut new_stmts = Vec::new();
            for stmt in stmts {
                let stmt_id = stmt.id();
                let mut drops_before = Vec::new();
                let mut drops_after = Vec::new();
                let mut next_state = state.clone();

                match stmt {
                    Stmt::VarDecl { var_id, init, .. } => {
                        if self.string_vars.contains(var_id) {
                            if let Expr::Var(_, r) = init {
                                for class in &mut next_state { if class.contains(r) { class.insert(*var_id); } }
                            } else { next_state.push(vec![*var_id].into_iter().collect()); }
                        }
                    }
                    Stmt::Assign { var_id, expr, .. } => {
                        if self.string_vars.contains(var_id) {
                            let is_self_assign = if let Expr::Var(_, r) = expr { r == var_id } else { false };
                            if !is_self_assign {
                                for class in &mut next_state {
                                    if class.remove(var_id) && class.is_empty() { drops_before.push(self.var_names.get(var_id).unwrap().clone()); }
                                }
                                next_state.retain(|c| !c.is_empty());
                                if let Expr::Var(_, r) = expr {
                                    for class in &mut next_state { if class.contains(r) { class.insert(*var_id); } }
                                } else { next_state.push(vec![*var_id].into_iter().collect()); }
                            }
                        }
                    }
                    Stmt::If { cond, then_body, else_body, cond_line, then_open, then_close, else_line, else_open, else_close, .. } => {
                        let (then_s, t_state) = self.process_branch(then_body, &next_state, &self.live_in_then[&stmt_id], &self.live_out[&stmt_id])?;
                        let (else_s, e_state) = if let Some(eb) = else_body {
                            self.process_branch(eb, &next_state, &self.live_in_else[&stmt_id], &self.live_out[&stmt_id])?
                        } else { self.process_branch(&[], &next_state, &self.live_in_else[&stmt_id], &self.live_out[&stmt_id])? };

                        if !Self::partition_compatible(&t_state, &e_state, &self.live_out[&stmt_id]) {
                            return Err("Permissiveness error: Unable to reconcile divergent string aliasing across if/else branches.".into());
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
                            else_line: final_else_line, else_open: final_else_open, else_body: Some(else_s), else_close: final_else_close,
                        });
                        state = merged; continue;
                    }
                    Stmt::While { cond, body, cond_line, body_open, body_close, .. } => {
                        let mut loop_inv = next_state.clone();
                        for class in &mut loop_inv { class.retain(|v| self.live_in[&stmt_id].contains(v)); }
                        loop_inv.retain(|c| !c.is_empty());

                        let (body_s, body_out_state) = self.process_branch(body, &next_state, &self.live_in_body[&stmt_id], &self.live_in[&stmt_id])?;
                        if !Self::partition_compatible(&body_out_state, &loop_inv, &self.live_in[&stmt_id]) {
                            return Err("Permissiveness error: String aliasing mutates unsafely across while loop iterations.".into());
                        }
                        
                        new_stmts.push(Stmt::While {
                            stmt_id, cond: cond.clone(), cond_line: cond_line.clone(), body_open: body_open.clone(), body: body_s, body_close: body_close.clone(),
                        });
                        state = loop_inv; continue;
                    }
                    _ => {}
                }

                let mut final_state = Vec::new();
                let stmt_out = &self.live_out[&stmt_id];

                for mut class in next_state {
                    let orig = class.clone();
                    class.retain(|v| stmt_out.contains(v));
                    if class.is_empty() && !orig.is_empty() {
                        let is_modified = match stmt { Stmt::VarDecl { var_id, .. } | Stmt::Assign { var_id, .. } => orig.contains(var_id), _ => false };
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

        // Sub-closure processor preserving isolated environments across discrete blocks safely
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

// Transforms local directory mapping pointing accurately toward _o suffix configuration targets
fn compute_output_filename(input_path: &str) -> String {
    let path = Path::new(input_path);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("output");
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => {
            parent.join(format!("{}_o.rs", stem)).to_string_lossy().into_owned()
        }
        _ => format!("{}_o.rs", stem),
    }
}

// Dumps structurally accurate AST node strings enforcing preservation of raw unformatted Lox text mappings correctly
fn reconstruct_ast(stmts: &[ast::Stmt], prefix: &str) -> String {
    let mut out = String::new();
    for stmt in stmts {
        match stmt {
            ast::Stmt::VarDecl { raw_line, .. } | ast::Stmt::Assign { raw_line, .. } | ast::Stmt::Print { raw_line, .. } | ast::Stmt::Input { raw_line, .. } => {
                out.push_str(raw_line); out.push('\n');
            }
            ast::Stmt::If { cond_line, then_open, then_body, then_close, else_line, else_open, else_body, else_close, .. } => {
                out.push_str(cond_line); out.push('\n');
                out.push_str(then_open); out.push('\n');
                out.push_str(&reconstruct_ast(then_body, prefix));
                out.push_str(then_close); out.push('\n');
                if let Some(eline) = else_line {
                    out.push_str(eline); out.push('\n');
                    out.push_str(else_open.as_ref().unwrap()); out.push('\n');
                    if let Some(eb) = else_body { out.push_str(&reconstruct_ast(eb, prefix)); }
                    out.push_str(else_close.as_ref().unwrap()); out.push('\n');
                }
            }
            ast::Stmt::While { cond_line, body_open, body, body_close, .. } => {
                out.push_str(cond_line); out.push('\n');
                out.push_str(body_open); out.push('\n');
                out.push_str(&reconstruct_ast(body, prefix));
                out.push_str(body_close); out.push('\n');
            }
            ast::Stmt::Drop(vars) => {
                out.push_str(&format!("{}drop {};\n", prefix, vars.join(", ")));
            }
        }
    }
    out
}

// Orchestrates the AST pipeline handling exceptions implicitly over Lox context bounds reliably
fn transform_lox(source: &str) -> Result<String, String> {
    let mut stmts = parser::parse(source)?;
    let mut checker = type_checker::TypeChecker::new();
    for stmt in &mut stmts { checker.check_stmt(stmt)?; }
    let mut analyzer = drop_analyzer::DropAnalyzer::new(checker.string_vars, checker.var_names);
    let empty_set = HashSet::new();
    analyzer.compute_liveness(&stmts, &empty_set);
    let (final_stmts, _) = analyzer.process_blocks(&stmts, Vec::new(), &empty_set)?;
    Ok(reconstruct_ast(&final_stmts, "")) 
}

// Execution interface initializing I/O handling processing cleanly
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