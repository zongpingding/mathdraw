use std::f64::consts::{E, PI};

use glam::DVec3;

pub const MAX_SOURCE_BYTES: usize = 16384;
pub const MAX_TOKENS: usize = 2048;
pub const MAX_AST_NODES: usize = 1024;
pub const MAX_AST_DEPTH: usize = 64;

/// Exact or floating-point numeric literal preserved in the mathematical AST.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Number {
    Integer(i64),
    Approx(f64),
}

impl Number {
    pub fn as_f64(self) -> f64 {
        match self {
            Self::Integer(i) => i as f64,
            Self::Approx(v) => v,
        }
    }

    pub fn is_finite(self) -> bool {
        match self {
            Self::Integer(_) => true,
            Self::Approx(v) => v.is_finite(),
        }
    }
}

/// Symbolic mathematical constants kept distinct from approximate float literals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MathConstant {
    Pi,
    E,
}

impl MathConstant {
    pub fn as_f64(self) -> f64 {
        match self {
            Self::Pi => PI,
            Self::E => E,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Pi => "pi",
            Self::E => "e",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnaryOp {
    Neg,
    Sin,
    Cos,
    Exp,
    Sqrt,
    Ln,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}

/// General backend-independent mathematical expression AST.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Number(Number),
    Constant(MathConstant),
    Var(String),
    Unary(UnaryOp, Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
}

/// Value + exact partial derivatives `(dx, dy, dz)` via forward-mode dual numbers.
#[derive(Clone, Copy, Debug)]
pub struct Jet3 {
    pub val: f64,
    pub grad: DVec3,
}

/// Structured numeric evaluation errors for domain-safe evaluation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvalError {
    DomainError(&'static str),
    NonFinite,
    UnboundVariable(String),
}

/// Bound scalar function `f(vars...) = expr`.
#[derive(Clone, Debug, PartialEq)]
pub struct ScalarFunction {
    pub vars: Vec<String>,
    pub expr: Expr,
}

#[derive(Clone, Debug)]
enum CompiledNode {
    Const(f64),
    Slot(usize),
    Unary(UnaryOp, usize),
    Binary(BinaryOp, usize, usize),
}

/// Compiled slot-indexed numeric evaluator avoiding per-call variable string lookups.
#[derive(Clone, Debug)]
pub struct NumericFunction {
    arity: usize,
    nodes: Vec<CompiledNode>,
}

impl ScalarFunction {
    pub fn new(vars: Vec<String>, expr: Expr) -> Self {
        Self { vars, expr }
    }

    pub fn parse_implicit_xyz(input: &str) -> Result<Self, String> {
        let expr = Expr::parse_implicit(input)?;
        Ok(Self { vars: vec!["x".into(), "y".into(), "z".into()], expr })
    }

    pub fn compile(&self) -> Result<NumericFunction, EvalError> {
        let mut nodes = Vec::new();
        compile_node(&self.expr, &self.vars, &mut nodes)?;
        Ok(NumericFunction { arity: self.vars.len(), nodes })
    }
}

fn compile_node(expr: &Expr, vars: &[String], out: &mut Vec<CompiledNode>) -> Result<usize, EvalError> {
    let node = match expr {
        Expr::Number(n) => CompiledNode::Const(n.as_f64()),
        Expr::Constant(c) => CompiledNode::Const(c.as_f64()),
        Expr::Var(name) => {
            let slot = vars.iter().position(|v| v == name).ok_or_else(|| EvalError::UnboundVariable(name.clone()))?;
            CompiledNode::Slot(slot)
        }
        Expr::Unary(op, a) => {
            let ia = compile_node(a, vars, out)?;
            CompiledNode::Unary(*op, ia)
        }
        Expr::Binary(op, a, b) => {
            let ia = compile_node(a, vars, out)?;
            let ib = compile_node(b, vars, out)?;
            CompiledNode::Binary(*op, ia, ib)
        }
    };
    let idx = out.len();
    out.push(node);
    Ok(idx)
}

impl NumericFunction {
    pub fn eval(&self, args: &[f64]) -> Result<f64, EvalError> {
        if args.len() != self.arity {
            return Err(EvalError::DomainError("argument arity mismatch"));
        }
        let mut vals = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            let v = match *node {
                CompiledNode::Const(c) => c,
                CompiledNode::Slot(s) => args[s],
                CompiledNode::Unary(op, a) => eval_unary_val(op, vals[a]),
                CompiledNode::Binary(op, a, b) => eval_binary_val(op, vals[a], vals[b]),
            };
            if !v.is_finite() {
                return Err(EvalError::NonFinite);
            }
            vals.push(v);
        }
        vals.last().copied().ok_or(EvalError::NonFinite)
    }
}

impl Expr {
    /// Parses a general mathematical expression with optional variable whitelist.
    pub fn parse(input: &str, allowed_vars: Option<&[&str]>) -> Result<Self, String> {
        if input.len() > MAX_SOURCE_BYTES {
            return Err(format!("expression exceeds {MAX_SOURCE_BYTES} bytes"));
        }
        let expr = parse_single(input, allowed_vars)?;
        expr.validate_bounds()?;
        Ok(expr)
    }

    /// Parses an implicit equation (`lhs == rhs` or `lhs = rhs` or `expr`) in `(x, y, z)` into `lhs - rhs`.
    pub fn parse_implicit(input: &str) -> Result<Self, String> {
        if input.len() > MAX_SOURCE_BYTES {
            return Err(format!("expression exceeds {MAX_SOURCE_BYTES} bytes"));
        }
        let allowed = ["x", "y", "z"];
        let normalized = input.replace("==", "=");
        let expr = if let Some((lhs, rhs)) = normalized.split_once('=') {
            if rhs.contains('=') {
                return Err("multiple '=' in implicit equation".into());
            }
            let l = parse_single(lhs, Some(&allowed))?;
            let r = parse_single(rhs, Some(&allowed))?;
            Expr::Binary(BinaryOp::Sub, Box::new(l), Box::new(r))
        } else {
            parse_single(&normalized, Some(&allowed))?
        };
        expr.validate_bounds()?;
        Ok(expr)
    }

    pub fn is_constant(&self) -> bool {
        match self {
            Self::Number(_) | Self::Constant(_) => true,
            Self::Var(_) => false,
            Self::Unary(_, a) => a.is_constant(),
            Self::Binary(_, a, b) => a.is_constant() && b.is_constant(),
        }
    }

    pub fn node_count(&self) -> usize {
        match self {
            Self::Number(_) | Self::Constant(_) | Self::Var(_) => 1,
            Self::Unary(_, a) => 1 + a.node_count(),
            Self::Binary(_, a, b) => 1 + a.node_count() + b.node_count(),
        }
    }

    pub fn depth(&self) -> usize {
        match self {
            Self::Number(_) | Self::Constant(_) | Self::Var(_) => 1,
            Self::Unary(_, a) => 1 + a.depth(),
            Self::Binary(_, a, b) => 1 + a.depth().max(b.depth()),
        }
    }

    pub fn estimated_bytes(&self) -> usize {
        self.node_count() * std::mem::size_of::<Self>()
    }

    pub fn validate_bounds(&self) -> Result<(), String> {
        if self.node_count() > MAX_AST_NODES {
            return Err(format!("expression exceeds {MAX_AST_NODES} AST nodes"));
        }
        if self.depth() > MAX_AST_DEPTH {
            return Err(format!("expression nesting exceeds {MAX_AST_DEPTH}"));
        }
        Ok(())
    }

    /// Renders this AST into canonical, parenthesized CAS-safe syntax.
    pub fn canonical(&self) -> Result<String, String> {
        self.validate_bounds()?;
        let mut out = String::new();
        render_canonical(self, 0, &mut out)?;
        if out.len() > MAX_SOURCE_BYTES {
            return Err("expanded expression too long".into());
        }
        Ok(out)
    }

    /// Evaluates the scalar expression value at `(x, y, z)` without partial derivatives.
    pub fn eval_val(&self, p: DVec3) -> f64 {
        match self {
            Self::Number(n) => n.as_f64(),
            Self::Constant(c) => c.as_f64(),
            Self::Var(name) => match name.as_str() {
                "x" => p.x,
                "y" => p.y,
                "z" => p.z,
                _ => f64::NAN,
            },
            Self::Unary(op, a) => eval_unary_val(*op, a.eval_val(p)),
            Self::Binary(op, a, b) => eval_binary_val(*op, a.eval_val(p), b.eval_val(p)),
        }
    }

    /// Evaluates value and exact forward-mode gradient `(dx, dy, dz)` with strict real-domain checks.
    pub fn eval_jet(&self, p: DVec3) -> Jet3 {
        match self {
            Self::Number(n) => Jet3 { val: n.as_f64(), grad: DVec3::ZERO },
            Self::Constant(c) => Jet3 { val: c.as_f64(), grad: DVec3::ZERO },
            Self::Var(name) => match name.as_str() {
                "x" => Jet3 { val: p.x, grad: DVec3::X },
                "y" => Jet3 { val: p.y, grad: DVec3::Y },
                "z" => Jet3 { val: p.z, grad: DVec3::Z },
                _ => Jet3 { val: f64::NAN, grad: DVec3::NAN },
            },
            Self::Unary(op, a) => eval_unary_jet(*op, a.eval_jet(p)),
            Self::Binary(op, a, b) => eval_binary_jet(*op, a.eval_jet(p), b.eval_jet(p), b.is_constant()),
        }
    }

    /// Domain-checked jet evaluation returning `Err` on NaN/Inf or real-domain violations.
    pub fn try_eval_jet(&self, p: DVec3) -> Result<Jet3, EvalError> {
        let j = self.eval_jet(p);
        if j.val.is_finite() && j.grad.is_finite() {
            Ok(j)
        } else {
            Err(EvalError::NonFinite)
        }
    }
}

fn eval_unary_val(op: UnaryOp, x: f64) -> f64 {
    match op {
        UnaryOp::Neg => -x,
        UnaryOp::Sin => x.sin(),
        UnaryOp::Cos => x.cos(),
        UnaryOp::Exp => x.exp(),
        UnaryOp::Sqrt => x.sqrt(),
        UnaryOp::Ln => x.ln(),
    }
}

fn eval_binary_val(op: BinaryOp, a: f64, b: f64) -> f64 {
    match op {
        BinaryOp::Add => a + b,
        BinaryOp::Sub => a - b,
        BinaryOp::Mul => a * b,
        BinaryOp::Div => a / b,
        BinaryOp::Pow => a.powf(b),
    }
}

fn eval_unary_jet(op: UnaryOp, ja: Jet3) -> Jet3 {
    match op {
        UnaryOp::Neg => Jet3 { val: -ja.val, grad: -ja.grad },
        UnaryOp::Sin => Jet3 { val: ja.val.sin(), grad: ja.grad * ja.val.cos() },
        UnaryOp::Cos => Jet3 { val: ja.val.cos(), grad: -ja.grad * ja.val.sin() },
        UnaryOp::Exp => {
            let ex = ja.val.exp();
            Jet3 { val: ex, grad: ja.grad * ex }
        }
        UnaryOp::Sqrt => {
            let s = ja.val.sqrt();
            Jet3 { val: s, grad: ja.grad / (2.0 * s) }
        }
        UnaryOp::Ln => {
            if ja.val <= 0.0 {
                return Jet3 { val: f64::NAN, grad: DVec3::NAN };
            }
            Jet3 { val: ja.val.ln(), grad: ja.grad / ja.val }
        }
    }
}

fn eval_binary_jet(op: BinaryOp, ja: Jet3, jb: Jet3, exp_is_const: bool) -> Jet3 {
    match op {
        BinaryOp::Add => Jet3 { val: ja.val + jb.val, grad: ja.grad + jb.grad },
        BinaryOp::Sub => Jet3 { val: ja.val - jb.val, grad: ja.grad - jb.grad },
        BinaryOp::Mul => Jet3 { val: ja.val * jb.val, grad: ja.grad * jb.val + jb.grad * ja.val },
        BinaryOp::Div => {
            let val = ja.val / jb.val;
            Jet3 { val, grad: (ja.grad - jb.grad * val) / jb.val }
        }
        BinaryOp::Pow => eval_pow_jet(ja, jb, exp_is_const),
    }
}

fn eval_pow_jet(ja: Jet3, jb: Jet3, exp_is_const: bool) -> Jet3 {
    if exp_is_const {
        let e = jb.val;
        if !e.is_finite() {
            return Jet3 { val: f64::NAN, grad: DVec3::NAN };
        }
        let is_int = e.fract() == 0.0;
        if !is_int && ja.val < 0.0 {
            return Jet3 { val: f64::NAN, grad: DVec3::NAN };
        }
        let val = ja.val.powf(e);
        let deriv = if e == 0.0 {
            0.0
        } else if ja.val == 0.0 && e < 1.0 {
            f64::NAN
        } else {
            e * ja.val.powf(e - 1.0)
        };
        return Jet3 { val, grad: ja.grad * deriv };
    }
    // Variable exponent a^b = exp(b * ln(a)) is only real-differentiable for a > 0.
    if ja.val <= 0.0 || !ja.val.is_finite() || !jb.val.is_finite() {
        return Jet3 { val: f64::NAN, grad: DVec3::NAN };
    }
    let val = ja.val.powf(jb.val);
    let grad = val * (jb.grad * ja.val.ln() + ja.grad * (jb.val / ja.val));
    Jet3 { val, grad }
}

fn render_canonical(e: &Expr, depth: usize, out: &mut String) -> Result<(), String> {
    if depth > MAX_AST_DEPTH {
        return Err(format!("expression nesting exceeds {MAX_AST_DEPTH}"));
    }
    match e {
        Expr::Number(Number::Integer(i)) => out.push_str(&i.to_string()),
        Expr::Number(Number::Approx(v)) if !v.is_finite() => return Err("non-finite literal".into()),
        Expr::Number(Number::Approx(v)) => out.push_str(&v.to_string()),
        Expr::Constant(c) => out.push_str(c.name()),
        Expr::Var(v) => out.push_str(v),
        Expr::Binary(op, a, b) => {
            out.push('(');
            render_canonical(a, depth + 1, out)?;
            out.push(match op {
                BinaryOp::Add => '+',
                BinaryOp::Sub => '-',
                BinaryOp::Mul => '*',
                BinaryOp::Div => '/',
                BinaryOp::Pow => '^',
            });
            render_canonical(b, depth + 1, out)?;
            out.push(')');
        }
        Expr::Unary(op, a) => {
            out.push_str(match op {
                UnaryOp::Neg => "(-",
                UnaryOp::Sin => "sin(",
                UnaryOp::Cos => "cos(",
                UnaryOp::Exp => "exp(",
                UnaryOp::Sqrt => "sqrt(",
                UnaryOp::Ln => "ln(",
            });
            render_canonical(a, depth + 1, out)?;
            out.push(')');
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Num(Number),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    LParen,
    RParen,
}

fn scan_number(chars: &[char], start: usize) -> Result<(Number, usize), String> {
    let mut i = start;
    let mut has_dot_or_exp = false;
    while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
        if chars[i] == '.' {
            has_dot_or_exp = true;
        }
        i += 1;
    }
    if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
        has_dot_or_exp = true;
        i += 1;
        if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
            i += 1;
        }
        let exp_start = i;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp_start {
            return Err("invalid scientific notation exponent".into());
        }
    }
    let slice: String = chars[start..i].iter().collect();
    if !has_dot_or_exp {
        if let Ok(iv) = slice.parse::<i64>() {
            return Ok((Number::Integer(iv), i));
        }
    }
    let fv = slice.parse::<f64>().map_err(|_| "invalid number literal".to_string())?;
    if !fv.is_finite() {
        return Err("non-finite number literal".into());
    }
    Ok((Number::Approx(fv), i))
}

fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() || c == '.' {
            let (num, next_i) = scan_number(&chars, i)?;
            tokens.push(Token::Num(num));
            i = next_i;
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            tokens.push(Token::Ident(chars[start..i].iter().collect()));
            continue;
        }
        tokens.push(tokenize_symbol(c)?);
        i += 1;
    }
    Ok(tokens)
}

fn tokenize_symbol(c: char) -> Result<Token, String> {
    match c {
        '+' => Ok(Token::Plus),
        '-' => Ok(Token::Minus),
        '*' => Ok(Token::Star),
        '/' => Ok(Token::Slash),
        '^' => Ok(Token::Caret),
        '(' => Ok(Token::LParen),
        ')' => Ok(Token::RParen),
        _ => Err(format!("unexpected character '{c}'")),
    }
}

struct Parser<'a> {
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
    nodes: usize,
    allowed_vars: Option<&'a [&'a str]>,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        let tok = self.tokens.get(self.pos).cloned();
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    fn bump_node(&mut self) -> Result<(), String> {
        self.nodes += 1;
        if self.nodes > MAX_AST_NODES {
            return Err(format!("expression exceeds {MAX_AST_NODES} AST nodes"));
        }
        Ok(())
    }

    fn parse_add(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_mul()?;
        while let Some(tok) = self.peek().cloned() {
            let op = match tok {
                Token::Plus => BinaryOp::Add,
                Token::Minus => BinaryOp::Sub,
                _ => break,
            };
            self.next();
            self.bump_node()?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(self.parse_mul()?));
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_unary()?;
        while let Some(tok) = self.peek().cloned() {
            let op = match tok {
                Token::Star => BinaryOp::Mul,
                Token::Slash => BinaryOp::Div,
                _ => break,
            };
            self.next();
            self.bump_node()?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(self.parse_unary()?));
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        if self.depth >= MAX_AST_DEPTH {
            return Err(format!("expression nesting exceeds {MAX_AST_DEPTH}"));
        }
        self.depth += 1;
        let value = self.parse_signed();
        self.depth -= 1;
        value
    }

    fn parse_signed(&mut self) -> Result<Expr, String> {
        if matches!(self.peek(), Some(Token::Minus)) {
            self.next();
            self.bump_node()?;
            return Ok(Expr::Unary(UnaryOp::Neg, Box::new(self.parse_unary()?)));
        }
        if matches!(self.peek(), Some(Token::Plus)) {
            self.next();
            return self.parse_unary();
        }
        self.parse_pow()
    }

    fn parse_pow(&mut self) -> Result<Expr, String> {
        let base = self.parse_primary()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.next();
            self.bump_node()?;
            let exp = self.parse_unary()?;
            return Ok(Expr::Binary(BinaryOp::Pow, Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        match self.next() {
            Some(Token::Num(v)) => {
                self.bump_node()?;
                Ok(Expr::Number(v))
            }
            Some(Token::Ident(name)) => self.parse_ident(&name),
            Some(Token::LParen) => {
                let inner = self.parse_add()?;
                if self.next() != Some(Token::RParen) {
                    return Err("missing closing ')'".to_string());
                }
                Ok(inner)
            }
            _ => Err("unexpected token in expression".to_string()),
        }
    }

    fn parse_ident(&mut self, name: &str) -> Result<Expr, String> {
        match name {
            "pi" => {
                self.bump_node()?;
                Ok(Expr::Constant(MathConstant::Pi))
            }
            "e" => {
                self.bump_node()?;
                Ok(Expr::Constant(MathConstant::E))
            }
            "sin" | "cos" | "exp" | "sqrt" | "ln" => self.parse_call(name),
            _ => {
                if let Some(allowed) = self.allowed_vars {
                    if !allowed.contains(&name) {
                        return Err(format!("unknown identifier '{name}'"));
                    }
                }
                self.bump_node()?;
                Ok(Expr::Var(name.to_owned()))
            }
        }
    }

    fn parse_call(&mut self, func: &str) -> Result<Expr, String> {
        if self.next() != Some(Token::LParen) {
            return Err(format!("expected '(' after '{func}'"));
        }
        let arg = Box::new(self.parse_add()?);
        if self.next() != Some(Token::RParen) {
            return Err(format!("expected ')' after '{func}'"));
        }
        self.bump_node()?;
        let op = match func {
            "sin" => UnaryOp::Sin,
            "cos" => UnaryOp::Cos,
            "exp" => UnaryOp::Exp,
            "sqrt" => UnaryOp::Sqrt,
            "ln" => UnaryOp::Ln,
            _ => return Err(format!("unsupported function '{func}'")),
        };
        Ok(Expr::Unary(op, arg))
    }
}

fn parse_single(input: &str, allowed_vars: Option<&[&str]>) -> Result<Expr, String> {
    let tokens = tokenize(input)?;
    if tokens.len() > MAX_TOKENS {
        return Err("too many expression tokens".into());
    }
    let mut parser = Parser { tokens, pos: 0, depth: 0, nodes: 0, allowed_vars };
    let expr = parser.parse_add()?;
    if parser.pos != parser.tokens.len() {
        return Err("trailing tokens in expression".to_string());
    }
    Ok(expr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguish_poles_from_stationary_points() {
        let eval = |s: &str, x: f64| Expr::parse_implicit(s).unwrap().eval_jet(DVec3::X * x);
        assert!(!eval("1/x", 0.).val.is_finite());
        assert_eq!(eval("1/x", 1e-10).val, 1e10);
        assert!(eval("sqrt(x)", -1.).val.is_nan());
        assert!(!eval("sqrt(x)", 0.).grad.is_finite());
        assert_eq!(eval("x^2", 0.).grad, DVec3::ZERO);
        assert_eq!(eval("x^2", 2.).grad, 4. * DVec3::X);
    }

    #[test]
    fn preserves_constants_vs_approx_and_compiled_numeric_eval() {
        let e_pi = Expr::parse("pi + 3.141592653589793", None).unwrap();
        assert_eq!(e_pi.canonical().unwrap(), "(pi+3.141592653589793)");
        let sf =
            ScalarFunction::new(vec!["u".into(), "v".into()], Expr::parse("u^2 + 2*v", Some(&["u", "v"])).unwrap());
        let nf = sf.compile().unwrap();
        assert!((nf.eval(&[3.0, 4.0]).unwrap() - 17.0).abs() < 1e-12);
    }
}
