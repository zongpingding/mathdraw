use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;

use crate::protocol::{
    canonical, expression, BackendInfo, Completeness, SymbolicError, SymbolicErrorCode, SymbolicRequest,
    SymbolicResult, LIMIT, OP_DIFFERENTIATE, OP_SSI_SINGULARITIES,
};
use crate::SymbolicBackend;
use mathdraw_core::process::Diagnostics;
use mathdraw_core::Expr;

struct GiacSession {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    diagnostics: Diagnostics,
}

impl GiacSession {
    fn spawn() -> Result<Self, String> {
        let mut child = Command::new("giac")
            .env_remove("DISPLAY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("failed to spawn giac: {e}"))?;
        Ok(Self {
            stdin: child.stdin.take().unwrap(),
            stdout: BufReader::new(child.stdout.take().unwrap()),
            diagnostics: Diagnostics::drain(child.stderr.take().unwrap()),
            child,
        })
    }

    fn eval(&mut self, script: &str) -> Result<String, String> {
        // Split the marker so command echoes cannot terminate a response.
        writeln!(self.stdin, "{script};\ncat(\"__MD_\", \"DONE__\");")
            .and_then(|_| self.stdin.flush())
            .map_err(|e| e.to_string())?;
        let mut size = 0;
        let mut result = None;
        while size < LIMIT {
            let mut line = String::new();
            let count =
                self.stdout.by_ref().take((LIMIT - size) as u64).read_line(&mut line).map_err(|e| e.to_string())?;
            if count == 0 {
                return Err(format!("giac exited: {}", self.diagnostics.message()));
            }
            size += count;
            let output = line.trim().trim_matches('"');
            if output == "__MD_DONE__" {
                return result.ok_or_else(|| format!("missing Giac result: {}", self.diagnostics.message()));
            }
            if let Some(payload) = output.strip_prefix("__MD_RESULT__") {
                if result.replace(payload.to_owned()).is_some() {
                    return Err("duplicate Giac response".into());
                }
            }
        }
        Err("Giac output exceeded limit".into())
    }
}

impl Drop for GiacSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
pub struct GiacCliBackend {
    session: Mutex<Option<GiacSession>>,
}

impl GiacCliBackend {
    pub fn new() -> Self {
        Self::default()
    }

    fn eval(&self, script: &str) -> Result<String, String> {
        let mut guard = self.session.lock().map_err(|_| "Giac session poisoned")?;
        if guard.is_none() {
            *guard = Some(GiacSession::spawn()?)
        }
        let result = guard.as_mut().unwrap().eval(script);
        if result.is_err() {
            *guard = None
        }
        result
    }

    fn version_string(&self) -> Result<String, SymbolicError> {
        let text = self
            .eval(r#"cat("__MD_", "RESULT__",version())"#)
            .map_err(|e| SymbolicError::new(SymbolicErrorCode::StartFailed, e))?;
        text.split(',')
            .next()
            .and_then(|v| v.strip_prefix("giac "))
            .filter(|s| !s.is_empty())
            .map(String::from)
            .ok_or_else(|| SymbolicError::new(SymbolicErrorCode::StartFailed, "invalid Giac version"))
    }
}

fn parse_points(s: &str) -> Result<Vec<[f64; 3]>, String> {
    let raw = s.strip_prefix("list").unwrap_or(s);
    serde_json::from_str(raw).map_err(|e| format!("invalid Giac point list: {e}"))
}

fn parse_giac_expr(raw: &str) -> Result<String, String> {
    // Giac 2.x formats powers with `**` in `string(...)`; normalize to canonical `^`.
    let normalized = raw.replace("**", "^");
    Expr::parse(&normalized, None)
        .and_then(|e| canonical(&e))
        .map_err(|e| format!("invalid Giac expression '{raw}': {e}"))
}

fn is_valid_giac_ident(var: &str) -> bool {
    let mut chars = var.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphabetic() && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl SymbolicBackend for GiacCliBackend {
    fn info(&self) -> Result<BackendInfo, SymbolicError> {
        Ok(BackendInfo {
            backend: "giac".into(),
            version: self.version_string()?,
            ops: vec![OP_SSI_SINGULARITIES.into(), OP_DIFFERENTIATE.into()],
        })
    }

    fn execute(&self, req: &SymbolicRequest) -> Result<SymbolicResult, SymbolicError> {
        match req {
            SymbolicRequest::SsiSingularities { equations: [eq1, eq2], .. } => {
                let f1 = expression(eq1)
                    .and_then(|e| canonical(&e))
                    .map_err(|e| SymbolicError::new(SymbolicErrorCode::Input, e))?;
                let f2 = expression(eq2)
                    .and_then(|e| canonical(&e))
                    .map_err(|e| SymbolicError::new(SymbolicErrorCode::Input, e))?;
                let script = format!(
                    r#"purge(f1,f2,cr):; f1:={f1}:; f2:={f2}:; cr:=cross(grad(f1,[x,y,z]),grad(f2,[x,y,z])):;
cat("__MD_", "RESULT__",string(evalf(solve([f1=0,f2=0,cr[0]=0,cr[1]=0,cr[2]=0],[x,y,z]))))"#
                );
                let raw = self.eval(&script).map_err(|e| SymbolicError::new(SymbolicErrorCode::SolveFailed, e))?;
                let points = parse_points(&raw).map_err(|e| SymbolicError::new(SymbolicErrorCode::SolveFailed, e))?;
                Ok(SymbolicResult::SsiSingularities { points, completeness: Completeness::CandidatesOnly })
            }
            SymbolicRequest::Differentiate { expr, var } => {
                if !is_valid_giac_ident(var) {
                    return Err(SymbolicError::new(
                        SymbolicErrorCode::Input,
                        format!("invalid variable name: {var}"),
                    ));
                }
                let parsed = Expr::parse(expr, None).map_err(|e| SymbolicError::new(SymbolicErrorCode::Input, e))?;
                let canon = canonical(&parsed).map_err(|e| SymbolicError::new(SymbolicErrorCode::Input, e))?;
                let script = format!(
                    r#"purge({var}):;
cat("__MD_", "RESULT__",string(simplify(diff({canon},{var}))))"#
                );
                let raw = self.eval(&script).map_err(|e| SymbolicError::new(SymbolicErrorCode::SolveFailed, e))?;
                let validated =
                    parse_giac_expr(&raw).map_err(|e| SymbolicError::new(SymbolicErrorCode::SolveFailed, e))?;
                Ok(SymbolicResult::Expression { expr: validated, completeness: Completeness::Exact })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn successive_operations_reuse_the_giac_process() {
        let backend = GiacCliBackend::new();
        backend.info().unwrap();
        let pid = || backend.session.lock().unwrap().as_ref().unwrap().child.id();
        let original = pid();
        for eq in ["x*y", "(x^2-1)^2-y^2", "x^2+y^2-1", "x*y"] {
            let req = SymbolicRequest::SsiSingularities {
                variables: ["x".into(), "y".into(), "z".into()],
                equations: ["z".into(), eq.into()],
            };
            let res = backend.execute(&req).unwrap();
            assert!(matches!(res, SymbolicResult::SsiSingularities { completeness: Completeness::CandidatesOnly, .. }));
            assert_eq!(pid(), original);
        }
    }

    #[test]
    fn differentiates_expression_symbolically() {
        let backend = GiacCliBackend::new();
        let req = SymbolicRequest::Differentiate { expr: "x^3 + 2*x".into(), var: "x".into() };
        let SymbolicResult::Expression { expr, completeness } = backend.execute(&req).unwrap() else {
            panic!("expected expression result");
        };
        assert_eq!(completeness, Completeness::Exact);
        let parsed = Expr::parse(&expr, Some(&["x"])).unwrap();
        let nf = mathdraw_core::ScalarFunction::new(vec!["x".into()], parsed).compile().unwrap();
        assert!((nf.eval(&[2.0]).unwrap() - 14.0).abs() < 1e-12);
    }

    #[test]
    fn parses_giac_v1_and_v2_power_syntax() {
        assert_eq!(parse_giac_expr("3*x^2+2").unwrap(), "((3*(x^2))+2)");
        assert_eq!(parse_giac_expr("3*x**2+2").unwrap(), "((3*(x^2))+2)");
    }

    #[test]
    fn strict_point_lists() {
        assert_eq!(parse_points("list[[2,0,0], [1.0,0,0]]").unwrap().len(), 2);
        assert!(parse_points("[]").unwrap().is_empty());
        for sample in ["", "error", "list[[0,0]]", "[[0,0,0],[a,2,3]]", "[[1e999,0,0]]"] {
            assert!(parse_points(sample).is_err());
        }
    }
}
