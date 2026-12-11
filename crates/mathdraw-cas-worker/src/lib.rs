use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Abstract symbolic computation trait decoupling the engine from Giac/SymEngine/Woxi.
pub trait SymbolicBackend: Send + Sync {
    fn find_ssi_singularities(&self, eq1: &str, eq2: &str) -> Result<Vec<[f64; 3]>, String>;
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum CasRequest {
    FindSsiSingularities { eq1: String, eq2: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status")]
pub enum CasResponse {
    Points { points: Vec<[f64; 3]> },
    Err { message: String },
}

/// Process-isolated Giac CLI backend used inside mathdraw-cas-worker.
pub struct GiacCliBackend;

fn normalize_equation_to_expr(eq: &str) -> String {
    let norm = eq.replace("==", "=");
    if let Some((lhs, rhs)) = norm.split_once('=') {
        format!("({})-({})", lhs.trim(), rhs.trim())
    } else {
        norm.trim().to_string()
    }
}

fn parse_giac_point_list(output: &str) -> Vec<[f64; 3]> {
    let mut points = Vec::new();
    let Some(list_line) = output.lines().find(|l| l.contains("list[") || l.starts_with('[')) else {
        return points;
    };
    let tail = list_line
        .find("list[")
        .map(|idx| &list_line[idx..])
        .unwrap_or(list_line);
    let cleaned = tail
        .trim()
        .trim_start_matches("list")
        .trim_start_matches('[')
        .trim_end_matches(']');

    for chunk in cleaned.split("],[") {
        let trimmed = chunk.trim_matches(|c| c == '[' || c == ']' || c == ' ');
        let nums: Vec<f64> = trimmed
            .split(',')
            .filter_map(|s| s.trim().parse::<f64>().ok())
            .collect();
        if nums.len() == 3 && nums.iter().all(|v| v.is_finite()) {
            points.push([nums[0], nums[1], nums[2]]);
        }
    }
    points
}

impl SymbolicBackend for GiacCliBackend {
    fn find_ssi_singularities(&self, eq1: &str, eq2: &str) -> Result<Vec<[f64; 3]>, String> {
        let f1 = normalize_equation_to_expr(eq1);
        let f2 = normalize_equation_to_expr(eq2);
        let script = format!(
            "f1:={f1}; f2:={f2}; g1:=grad(f1,[x,y,z]); g2:=grad(f2,[x,y,z]); cr:=cross(g1,g2); evalf(solve([f1=0,f2=0,cr[0]=0,cr[1]=0,cr[2]=0],[x,y,z]))"
        );

        let output = Command::new("giac")
            .arg(&script)
            .output()
            .map_err(|e| format!("failed to invoke giac: {}", e))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(parse_giac_point_list(&stdout))
    }
}

/// Supervises an isolated mathdraw-cas-worker child process with 1.5s hard timeout kill.
pub struct CasWorkerClient {
    worker_bin: PathBuf,
    timeout: Duration,
}

impl CasWorkerClient {
    pub fn new(worker_bin: PathBuf) -> Self {
        Self {
            worker_bin,
            timeout: Duration::from_millis(1500),
        }
    }

    fn spawn_worker(&self) -> Result<Child, String> {
        Command::new(&self.worker_bin)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("failed to spawn cas-worker: {}", e))
    }

    /// Executes one CAS request in an isolated subprocess with hard 1.5s timeout kill.
    pub fn query_with_timeout(&self, req: &CasRequest) -> Result<CasResponse, String> {
        let mut child = self.spawn_worker()?;
        let line = serde_json::to_string(req).map_err(|e| e.to_string())?;

        if let Some(mut stdin) = child.stdin.take() {
            let _ = writeln!(stdin, "{}", line);
        }
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "cas-worker stdout unavailable".to_string())?;

        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut resp_line = String::new();
            let res = reader.read_line(&mut resp_line).map(|_| resp_line);
            let _ = tx.send(res);
        });

        match rx.recv_timeout(self.timeout) {
            Ok(Ok(resp_str)) => {
                let _ = child.wait();
                serde_json::from_str::<CasResponse>(resp_str.trim())
                    .map_err(|e| format!("invalid cas-worker response: {}", e))
            }
            Ok(Err(e)) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(format!("cas-worker io error: {}", e))
            }
            Err(_) => {
                // Hard kill on 1.5s timeout so pathological Groebner bases never freeze preview.
                let _ = child.kill();
                let _ = child.wait();
                Err("cas-worker timed out after 1.5s and was killed".to_string())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_giac_viviani_singularity_output() {
        let sample = "// Time 0\nlist[[2,0,0]]\n";
        let pts = parse_giac_point_list(sample);
        assert_eq!(pts, vec![[2.0, 0.0, 0.0]]);
    }
}
