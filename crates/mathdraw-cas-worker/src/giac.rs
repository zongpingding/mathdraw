use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;

use crate::protocol::{canonical, expression, LIMIT};
use crate::SymbolicBackend;
use mathdraw_core::process::Diagnostics;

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
}

fn parse_points(s: &str) -> Result<Vec<[f64; 3]>, String> {
    let raw = s.strip_prefix("list").unwrap_or(s);
    serde_json::from_str(raw).map_err(|e| format!("invalid Giac point list: {e}"))
}

impl SymbolicBackend for GiacCliBackend {
    fn version(&self) -> Result<String, String> {
        let text = self.eval(r#"cat("__MD_", "RESULT__",version())"#)?;
        text.split(',')
            .next()
            .and_then(|v| v.strip_prefix("giac "))
            .filter(|s| !s.is_empty())
            .map(String::from)
            .ok_or("invalid Giac version".into())
    }

    fn find_ssi_singularities(&self, eq1: &str, eq2: &str) -> Result<Vec<[f64; 3]>, String> {
        let f1 = canonical(&expression(eq1)?)?;
        let f2 = canonical(&expression(eq2)?)?;
        let script = format!(
            r#"f1:={f1}; f2:={f2}; cr:=cross(grad(f1,[x,y,z]),grad(f2,[x,y,z]));
cat("__MD_", "RESULT__",string(evalf(solve([f1=0,f2=0,cr[0]=0,cr[1]=0,cr[2]=0],[x,y,z]))))"#
        );
        parse_points(&self.eval(&script)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn successive_operations_reuse_the_giac_process() {
        let backend = GiacCliBackend::new();
        backend.version().unwrap();
        let pid = || backend.session.lock().unwrap().as_ref().unwrap().child.id();
        let original = pid();
        for eq in ["x*y", "(x^2-1)^2-y^2", "x^2+y^2-1", "x*y"] {
            backend.find_ssi_singularities("z", eq).unwrap();
            assert_eq!(pid(), original);
        }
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
