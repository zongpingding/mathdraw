use mathdraw_core::Expr;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const VERSION: u8 = 2;
pub const EXPRESSION_SCHEMA: u8 = 1;
pub const OP_SSI_SINGULARITIES: &str = "ssi.singularities";
pub const OP_DIFFERENTIATE: &str = "expr.differentiate";
pub const LIMIT: usize = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Completeness {
    Exact,
    CandidatesOnly,
    Incomplete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolicErrorCode {
    Version,
    Unsupported,
    Input,
    StartFailed,
    SolveFailed,
    Timeout,
    Transport,
}

impl SymbolicErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Version => "VERSION",
            Self::Unsupported => "UNSUPPORTED",
            Self::Input => "INPUT",
            Self::StartFailed => "START_FAILED",
            Self::SolveFailed => "SOLVE_FAILED",
            Self::Timeout => "TIMEOUT",
            Self::Transport => "TRANSPORT",
        }
    }

    pub fn is_fatal_transport(self) -> bool {
        matches!(self, Self::Version | Self::StartFailed | Self::Timeout | Self::Transport)
    }

    pub fn from_wire(code: &str) -> Self {
        match code {
            "VERSION" => Self::Version,
            "UNSUPPORTED" => Self::Unsupported,
            "INPUT" => Self::Input,
            "START_FAILED" => Self::StartFailed,
            "TIMEOUT" => Self::Timeout,
            "SOLVE_FAILED" => Self::SolveFailed,
            _ => Self::Transport,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolicError {
    pub code: SymbolicErrorCode,
    pub message: String,
}

impl SymbolicError {
    pub fn new(code: SymbolicErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl std::fmt::Display for SymbolicError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code.as_str(), self.message)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendInfo {
    pub backend: String,
    pub version: String,
    pub ops: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SymbolicRequest {
    SsiSingularities { variables: [String; 3], equations: [String; 2] },
    Differentiate { expr: String, var: String },
}

impl SymbolicRequest {
    pub fn op_name(&self) -> &'static str {
        match self {
            Self::SsiSingularities { .. } => OP_SSI_SINGULARITIES,
            Self::Differentiate { .. } => OP_DIFFERENTIATE,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SymbolicResult {
    SsiSingularities { points: Vec<[f64; 3]>, completeness: Completeness },
    Expression { expr: String, completeness: Completeness },
}

#[derive(Serialize, Deserialize)]
pub struct Request {
    pub v: u8,
    pub id: String,
    pub op: String,
    #[serde(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SsiArguments {
    pub variables: [String; 3],
    pub equations: [String; 2],
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiffArguments {
    pub expr: String,
    pub var: String,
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
#[serde(deny_unknown_fields)]
pub struct Hello {
    pub backend: String,
    pub version: String,
    pub ops: Vec<String>,
    pub expression_schema: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SsiResultPayload {
    pub points: Vec<[f64; 3]>,
    pub completeness: Completeness,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiffResultPayload {
    pub expr: String,
    pub completeness: Completeness,
}

pub fn serve(req: &Request, backend: &dyn crate::SymbolicBackend) -> Result<Value, (&'static str, String)> {
    if req.v != VERSION {
        return Err(("VERSION", format!("expected protocol {VERSION}")));
    }
    if req.op == "hello" {
        let info = backend.info().map_err(|e| (e.code.as_str(), e.message))?;
        return Ok(json!({
            "backend": info.backend,
            "version": info.version,
            "ops": info.ops,
            "expression_schema": EXPRESSION_SCHEMA,
        }));
    }
    let args = req.args.as_ref().ok_or(("INPUT", "missing args".into()))?;
    let sym_req = decode_request(&req.op, args)?;
    let sym_res = backend.execute(&sym_req).map_err(|e| (e.code.as_str(), e.message))?;
    encode_result(&sym_req, sym_res)
}

fn decode_request(op: &str, args: &Value) -> Result<SymbolicRequest, (&'static str, String)> {
    match op {
        OP_SSI_SINGULARITIES => {
            let parsed: SsiArguments =
                serde_json::from_value(args.clone()).map_err(|e| ("INPUT", format!("invalid ssi args: {e}")))?;
            if parsed.variables != ["x", "y", "z"] {
                return Err(("INPUT", "expected x,y,z".into()));
            }
            Ok(SymbolicRequest::SsiSingularities { variables: parsed.variables, equations: parsed.equations })
        }
        OP_DIFFERENTIATE => {
            let parsed: DiffArguments =
                serde_json::from_value(args.clone()).map_err(|e| ("INPUT", format!("invalid diff args: {e}")))?;
            if parsed.var.is_empty() || !parsed.var.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(("INPUT", "invalid differentiation variable".into()));
            }
            Ok(SymbolicRequest::Differentiate { expr: parsed.expr, var: parsed.var })
        }
        _ => Err(("UNSUPPORTED", op.to_owned())),
    }
}

fn encode_result(req: &SymbolicRequest, res: SymbolicResult) -> Result<Value, (&'static str, String)> {
    match (req, res) {
        (SymbolicRequest::SsiSingularities { .. }, SymbolicResult::SsiSingularities { points, completeness }) => {
            Ok(json!({ "points": points, "completeness": completeness }))
        }
        (SymbolicRequest::Differentiate { .. }, SymbolicResult::Expression { expr, completeness }) => {
            Ok(json!({ "expr": expr, "completeness": completeness }))
        }
        _ => Err(("SOLVE_FAILED", "backend returned mismatched result kind".into())),
    }
}

pub fn expression(source: &str) -> Result<Expr, String> {
    let expr = Expr::parse_implicit(source)?;
    let _ = expr.canonical()?;
    Ok(expr)
}

pub fn canonical(expr: &Expr) -> Result<String, String> {
    expr.canonical()
}
