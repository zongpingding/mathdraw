use crate::tolerance::scalar;
use std::f64::consts::PI;

use glam::DVec3;

/// Parsed algebraic expression supporting exact forward-mode gradient evaluation.
#[derive(Clone, Debug)]
pub enum Expr {
    Const(f64),
    VarX,
    VarY,
    VarZ,
    Neg(Box<Expr>),
    Add(Box<Expr>, Box<Expr>),
    Sub(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    Div(Box<Expr>, Box<Expr>),
    Pow(Box<Expr>, Box<Expr>),
    Sin(Box<Expr>),
    Cos(Box<Expr>),
    Exp(Box<Expr>),
    Sqrt(Box<Expr>),
}

/// Value + exact partial derivatives (dx, dy, dz) via forward-mode dual numbers.
#[derive(Clone, Copy, Debug)]
pub struct Jet3 {
    pub val: f64,
    pub grad: DVec3,
}

impl Expr {
    /// Parses an implicit equation (`lhs == rhs` or `lhs = rhs` or `expr`) into `lhs - rhs`.
    pub fn parse_implicit(input: &str) -> Result<Self, String> {
        let normalized = input.replace("==", "=");
        if let Some((lhs, rhs)) = normalized.split_once('=') {
            let l = parse_single(lhs)?;
            let r = parse_single(rhs)?;
            Ok(Expr::Sub(Box::new(l), Box::new(r)))
        } else {
            parse_single(&normalized)
        }
    }

    /// Evaluates the scalar expression value without computing partial derivatives.
    pub fn eval_val(&self, p: DVec3) -> f64 {
        match self {
            Expr::Const(c) => *c,
            Expr::VarX => p.x,
            Expr::VarY => p.y,
            Expr::VarZ => p.z,
            Expr::Neg(a) => -a.eval_val(p),
            Expr::Add(a, b) => a.eval_val(p) + b.eval_val(p),
            Expr::Sub(a, b) => a.eval_val(p) - b.eval_val(p),
            Expr::Mul(a, b) => a.eval_val(p) * b.eval_val(p),
            Expr::Div(a, b) => a.eval_val(p) / b.eval_val(p),
            Expr::Pow(a, b) => a.eval_val(p).powf(b.eval_val(p)),
            Expr::Sin(a) => a.eval_val(p).sin(),
            Expr::Cos(a) => a.eval_val(p).cos(),
            Expr::Exp(a) => a.eval_val(p).exp(),
            Expr::Sqrt(a) => a.eval_val(p).sqrt(),
        }
    }

    pub fn eval_jet(&self, p: DVec3) -> Jet3 {
        match self {
            Expr::Const(c) => Jet3 { val: *c, grad: DVec3::ZERO },
            Expr::VarX => Jet3 { val: p.x, grad: DVec3::X },
            Expr::VarY => Jet3 { val: p.y, grad: DVec3::Y },
            Expr::VarZ => Jet3 { val: p.z, grad: DVec3::Z },
            Expr::Neg(a) => {
                let ja = a.eval_jet(p);
                Jet3 { val: -ja.val, grad: -ja.grad }
            }
            Expr::Add(a, b) => {
                let (ja, jb) = (a.eval_jet(p), b.eval_jet(p));
                Jet3 { val: ja.val + jb.val, grad: ja.grad + jb.grad }
            }
            Expr::Sub(a, b) => {
                let (ja, jb) = (a.eval_jet(p), b.eval_jet(p));
                Jet3 { val: ja.val - jb.val, grad: ja.grad - jb.grad }
            }
            Expr::Mul(a, b) => {
                let (ja, jb) = (a.eval_jet(p), b.eval_jet(p));
                Jet3 { val: ja.val * jb.val, grad: ja.grad * jb.val + jb.grad * ja.val }
            }
            Expr::Div(a, b) => eval_div_jet(a.eval_jet(p), b.eval_jet(p)),
            Expr::Pow(a, b) => eval_pow_jet(a.eval_jet(p), b.eval_jet(p)),
            Expr::Sin(a) => {
                let ja = a.eval_jet(p);
                Jet3 { val: ja.val.sin(), grad: ja.grad * ja.val.cos() }
            }
            Expr::Cos(a) => {
                let ja = a.eval_jet(p);
                Jet3 { val: ja.val.cos(), grad: -ja.grad * ja.val.sin() }
            }
            Expr::Exp(a) => {
                let ja = a.eval_jet(p);
                let ex = ja.val.exp();
                Jet3 { val: ex, grad: ja.grad * ex }
            }
            Expr::Sqrt(a) => {
                let ja = a.eval_jet(p);
                let s = ja.val.sqrt();
                let grad = ja.grad / (2.0 * s);
                Jet3 { val: s, grad }
            }
        }
    }
}

fn eval_div_jet(ja: Jet3, jb: Jet3) -> Jet3 {
    let val = ja.val / jb.val;
    Jet3 { val, grad: (ja.grad - jb.grad * val) / jb.val }
}

fn eval_pow_jet(ja: Jet3, jb: Jet3) -> Jet3 {
    // Fast path for constant exponents (the common polynomial case).
    if jb.grad.length_squared() == 0.0 {
        let e = jb.val;
        let val = ja.val.powf(e);
        let deriv = if e == 0.0 { 0.0 } else { e * ja.val.powf(e - 1.0) };
        return Jet3 { val, grad: ja.grad * deriv };
    }
    let val = ja.val.powf(jb.val);
    let grad = val * (jb.grad * ja.val.abs().max(scalar::LOG_ARGUMENT_MIN).ln() + ja.grad * (jb.val / ja.val));
    Jet3 { val, grad }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Num(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    LParen,
    RParen,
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
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let num = chars[start..i]
                .iter()
                .collect::<String>()
                .parse::<f64>()
                .map_err(|_| "invalid number literal".to_string())?;
            tokens.push(Token::Num(num));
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
        _ => Err(format!("unexpected character '{}'", c)),
    }
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
}

impl Parser {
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

    fn parse_add(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_mul()?;
        while let Some(tok) = self.peek().cloned() {
            match tok {
                Token::Plus => {
                    self.next();
                    lhs = Expr::Add(Box::new(lhs), Box::new(self.parse_mul()?));
                }
                Token::Minus => {
                    self.next();
                    lhs = Expr::Sub(Box::new(lhs), Box::new(self.parse_mul()?));
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_unary()?;
        while let Some(tok) = self.peek().cloned() {
            match tok {
                Token::Star => {
                    self.next();
                    lhs = Expr::Mul(Box::new(lhs), Box::new(self.parse_unary()?));
                }
                Token::Slash => {
                    self.next();
                    lhs = Expr::Div(Box::new(lhs), Box::new(self.parse_unary()?));
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        if self.depth >= 128 {
            return Err("expression nesting exceeds the parser limit".into());
        }
        self.depth += 1;
        let value = self.parse_signed();
        self.depth -= 1;
        value
    }

    fn parse_signed(&mut self) -> Result<Expr, String> {
        if matches!(self.peek(), Some(Token::Minus)) {
            self.next();
            return Ok(Expr::Neg(Box::new(self.parse_unary()?)));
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
            let exp = self.parse_unary()?;
            return Ok(Expr::Pow(Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        match self.next() {
            Some(Token::Num(v)) => Ok(Expr::Const(v)),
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
            "x" => Ok(Expr::VarX),
            "y" => Ok(Expr::VarY),
            "z" => Ok(Expr::VarZ),
            "pi" => Ok(Expr::Const(PI)),
            "sin" | "cos" | "exp" | "sqrt" => self.parse_call(name),
            _ => Err(format!("unknown identifier '{}'", name)),
        }
    }

    fn parse_call(&mut self, func: &str) -> Result<Expr, String> {
        if self.next() != Some(Token::LParen) {
            return Err(format!("expected '(' after '{}'", func));
        }
        let arg = Box::new(self.parse_add()?);
        if self.next() != Some(Token::RParen) {
            return Err(format!("expected ')' after '{}'", func));
        }
        match func {
            "sin" => Ok(Expr::Sin(arg)),
            "cos" => Ok(Expr::Cos(arg)),
            "exp" => Ok(Expr::Exp(arg)),
            "sqrt" => Ok(Expr::Sqrt(arg)),
            _ => Err(format!("unsupported function '{}'", func)),
        }
    }
}

fn parse_single(input: &str) -> Result<Expr, String> {
    let tokens = tokenize(input)?;
    if tokens.len() > 2048 {
        return Err("too many expression tokens".into());
    }
    let mut parser = Parser { tokens, pos: 0, depth: 0 };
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
}
