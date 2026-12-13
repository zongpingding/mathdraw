use mathdraw_core::Expr;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const VERSION: u8 = 1;
pub const OP: &str = "ssi.singularities";
pub const LIMIT: usize = 1 << 20;

#[derive(Serialize, Deserialize)]
pub struct Request {
    pub v: u8,
    pub id: String,
    pub op: String,
    #[serde(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Arguments>,
}

#[derive(Serialize, Deserialize)]
pub struct Arguments {
    pub variables: [String; 3],
    pub equations: [String; 2],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub v: u8,
    pub id: String,
    pub ok: bool,
    pub result: Option<Value>,
    pub error: Option<Failure>,
}

#[derive(Deserialize)]
pub struct Failure {
    pub code: String,
    pub message: String,
}

#[derive(Deserialize)]
pub struct Hello {
    pub backend: String,
    pub version: String,
    pub ops: Vec<String>,
}

pub fn serve(req: &Request, backend: &dyn crate::SymbolicBackend) -> Result<Value, (&'static str, String)> {
    if req.v != VERSION {
        return Err(("VERSION", "expected protocol 1".into()));
    }
    if req.op == "hello" {
        return Ok(json!({"backend":"giac","version":backend.version().map_err(|e|("START_FAILED",e))?,"ops":[OP]}));
    }
    if req.op != OP {
        return Err(("UNSUPPORTED", req.op.clone()));
    }
    let args = req.args.as_ref().ok_or(("INPUT", "missing args".into()))?;
    if args.variables != ["x", "y", "z"] {
        return Err(("INPUT", "expected x,y,z".into()));
    }
    let [a, b] = &args.equations;
    let points = backend.find_ssi_singularities(a, b).map_err(|e| ("SOLVE_FAILED", e))?;
    Ok(json!({"points":points}))
}

pub fn expression(source: &str) -> Result<Expr, String> {
    if source.len() > 16384 {
        return Err("expression too long".into());
    }
    let expr = Expr::parse_implicit(source)?;
    let mut s = String::new();
    render(&expr, 0, &mut s)?;
    if s.len() > 16384 {
        return Err("expanded expression too long".into());
    }
    Ok(expr)
}

pub fn canonical(expr: &Expr) -> Result<String, String> {
    let mut text = String::new();
    render(expr, 0, &mut text)?;
    Ok(text)
}

fn render(e: &Expr, depth: usize, out: &mut String) -> Result<(), String> {
    use Expr::*;
    if depth > 64 {
        return Err("expression nesting exceeds 64".into());
    }
    match e {
        Const(v) if !v.is_finite() => return Err("non-finite literal".into()),
        Const(v) if *v == std::f64::consts::PI => out.push_str("pi"),
        Const(v) => out.push_str(&v.to_string()),
        VarX => out.push('x'),
        VarY => out.push('y'),
        VarZ => out.push('z'),
        Add(a, b) | Sub(a, b) | Mul(a, b) | Div(a, b) | Pow(a, b) => {
            out.push('(');
            render(a, depth + 1, out)?;
            out.push(match e {
                Add(..) => '+',
                Sub(..) => '-',
                Mul(..) => '*',
                Div(..) => '/',
                _ => '^',
            });
            render(b, depth + 1, out)?;
            out.push(')');
        }
        Neg(a) | Sin(a) | Cos(a) | Exp(a) | Sqrt(a) => {
            out.push_str(match e {
                Neg(..) => "(-",
                Sin(..) => "sin(",
                Cos(..) => "cos(",
                Exp(..) => "exp(",
                _ => "sqrt(",
            });
            render(a, depth + 1, out)?;
            out.push(')');
        }
    }
    Ok(())
}

pub fn validate(points: Vec<[f64; 3]>, expressions: &[Expr; 2], tol: f64) -> Result<Vec<[f64; 3]>, String> {
    let mut accepted = Vec::new();
    if points.len() > 4096 {
        return Err("too many candidates".into());
    }
    for point in points {
        let [a, b] = expressions.each_ref().map(|e| e.eval_jet(point.into()));
        let scale = a.grad.length() * b.grad.length();
        if !point.iter().all(|v| v.is_finite())
            || !a.val.is_finite()
            || !b.val.is_finite()
            || a.val.abs() > tol
            || b.val.abs() > tol
            || !scale.is_finite()
            || a.grad.cross(b.grad).length() > tol * scale.max(1.0)
        {
            return Err("invalid singularity candidate".into());
        }
        if !accepted.iter().any(|p: &[f64; 3]| (0..3).all(|i| (p[i] - point[i]).abs() <= tol)) {
            accepted.push(point);
        }
    }
    Ok(accepted)
}
