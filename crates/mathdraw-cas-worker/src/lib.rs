use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{mpsc, Mutex};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

const GIAC_SENTINEL_CMD: &str = "cat(\"__MD_\", \"DONE__\");";
const GIAC_SENTINEL_OUT: &str = "__MD_DONE__";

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

struct GiacSession {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl GiacSession {
    fn spawn() -> Result<Self, String> {
        let mut child = Command::new("giac")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("failed to spawn giac: {}", e))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "giac stdin unavailable".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "giac stdout unavailable".to_string())?;
        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }

    fn eval_script(&mut self, script: &str) -> Result<String, String> {
        writeln!(self.stdin, "{};", script).map_err(|e| e.to_string())?;
        writeln!(self.stdin, "{}", GIAC_SENTINEL_CMD).map_err(|e| e.to_string())?;
        self.stdin.flush().map_err(|e| e.to_string())?;

        let mut collected = String::new();
        let mut line = String::new();
        loop {
            line.clear();
            let n = self.stdout.read_line(&mut line).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("giac process exited unexpectedly".to_string());
            }
            if line.contains(GIAC_SENTINEL_OUT) {
                break;
            }
            collected.push_str(&line);
        }
        Ok(collected)
    }
}

impl Drop for GiacSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Process-isolated resident Giac interactive backend used inside mathdraw-cas-worker.
pub struct GiacCliBackend {
    session: Mutex<Option<GiacSession>>,
}

impl Default for GiacCliBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl GiacCliBackend {
    pub fn new() -> Self {
        Self {
            session: Mutex::new(None),
        }
    }
}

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
    let Some(list_line) = output
        .lines()
        .rev()
        .find(|l| l.contains("list[") || l.trim_start().starts_with('['))
    else {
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

        let mut guard = self
            .session
            .lock()
            .map_err(|_| "giac session mutex poisoned".to_string())?;
        if guard.is_none() {
            *guard = Some(GiacSession::spawn()?);
        }
        let res = match guard.as_mut() {
            Some(sess) => sess.eval_script(&script),
            None => Err("giac session unavailable".to_string()),
        };
        match res {
            Ok(stdout) => Ok(parse_giac_point_list(&stdout)),
            Err(err) => {
                *guard = None;
                Err(err)
            }
        }
    }
}

struct WorkerHandle {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: mpsc::Receiver<io::Result<String>>,
}

impl WorkerHandle {
    fn spawn(worker_bin: &PathBuf) -> Result<Self, String> {
        let mut child = Command::new(worker_bin)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("failed to spawn cas-worker: {}", e))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "cas-worker stdin unavailable".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "cas-worker stdout unavailable".to_string())?;

        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut resp_line = String::new();
                match reader.read_line(&mut resp_line) {
                    Ok(0) => break,
                    Ok(_) => {
                        if tx.send(Ok(resp_line)).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        break;
                    }
                }
            }
        });

        Ok(Self {
            child,
            stdin: Some(stdin),
            rx,
        })
    }

    fn shutdown(mut self, hard_kill: bool) {
        // Close stdin first so a healthy worker exits cleanly and drops its Giac child.
        drop(self.stdin.take());
        if hard_kill {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

/// Supervises a resident isolated mathdraw-cas-worker child process with 1.5s hard timeout kill.
pub struct CasWorkerClient {
    worker_bin: PathBuf,
    timeout: Duration,
    worker: Option<WorkerHandle>,
}

impl CasWorkerClient {
    pub fn new(worker_bin: PathBuf) -> Self {
        Self::with_timeout(worker_bin, Duration::from_millis(1500))
    }

    pub fn with_timeout(worker_bin: PathBuf, timeout: Duration) -> Self {
        Self {
            worker_bin,
            timeout,
            worker: None,
        }
    }

    fn ensure_worker(&mut self) -> Result<&mut WorkerHandle, String> {
        if self.worker.is_none() {
            self.worker = Some(WorkerHandle::spawn(&self.worker_bin)?);
        }
        self.worker
            .as_mut()
            .ok_or_else(|| "cas-worker handle unavailable".to_string())
    }

    fn reset_worker(&mut self, hard_kill: bool) {
        if let Some(handle) = self.worker.take() {
            handle.shutdown(hard_kill);
        }
    }

    /// Executes one CAS request on the resident worker using the configured default timeout.
    pub fn query_with_timeout(&mut self, req: &CasRequest) -> Result<CasResponse, String> {
        self.query_with_custom_timeout(req, None)
    }

    /// Executes one CAS request with an optional per-operator timeout override.
    pub fn query_with_custom_timeout(
        &mut self,
        req: &CasRequest,
        override_timeout: Option<Duration>,
    ) -> Result<CasResponse, String> {
        let line = serde_json::to_string(req).map_err(|e| e.to_string())?;
        let timeout = override_timeout.unwrap_or(self.timeout);
        let write_res = {
            let worker = self.ensure_worker()?;
            match worker.stdin.as_mut() {
                Some(stdin) => writeln!(stdin, "{}", line).and_then(|_| stdin.flush()),
                None => Err(io::Error::new(io::ErrorKind::BrokenPipe, "stdin closed")),
            }
        };
        if let Err(e) = write_res {
            self.reset_worker(true);
            return Err(format!("cas-worker write error: {}", e));
        }

        let recv_res = match self.worker.as_ref() {
            Some(worker) => worker.rx.recv_timeout(timeout),
            None => return Err("cas-worker unavailable".to_string()),
        };

        match recv_res {
            Ok(Ok(resp_str)) => serde_json::from_str::<CasResponse>(resp_str.trim())
                .map_err(|e| format!("invalid cas-worker response: {}", e)),
            Ok(Err(e)) => {
                self.reset_worker(true);
                Err(format!("cas-worker io error: {}", e))
            }
            Err(_) => {
                // Hard kill on 1.5s timeout so pathological Groebner bases never freeze preview.
                self.reset_worker(true);
                Err(format!("cas-worker timed out after {}ms and was killed", timeout.as_millis()))
            }
        }
    }
}

impl Drop for CasWorkerClient {
    fn drop(&mut self) {
        self.reset_worker(false);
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

    #[test]
    fn parses_resident_giac_multi_statement_output() {
        let sample = "0>> f1:=...;\nx^2+y^2+z^2-4,list[[2.0,0.0,0.0]]\n";
        let pts = parse_giac_point_list(sample);
        assert_eq!(pts, vec![[2.0, 0.0, 0.0]]);
    }
}
