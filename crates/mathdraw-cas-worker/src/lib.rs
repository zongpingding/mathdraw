mod giac;
pub mod protocol;

pub use giac::GiacCliBackend;
use mathdraw_core::process::{kill_group, Diagnostics};
use mathdraw_core::{tolerance::scalar, Expr, WorldTolerance};
use protocol::{Arguments, Hello, Request, Response, LIMIT, OP, VERSION};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

pub trait SymbolicBackend: Send + Sync {
    fn version(&self) -> Result<String, String>;
    fn find_ssi_singularities(&self, eq1: &str, eq2: &str) -> Result<Vec<[f64; 3]>, String>;
}

pub enum CasRequest {
    FindSsiSingularities { eq1: String, eq2: String },
}
pub enum CasResponse {
    Points { points: Vec<[f64; 3]> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct CasSolveOutcome {
    pub points: Vec<[f64; 3]>,
    pub backend: String,
    pub cacheable: bool,
}

struct Worker {
    child: Child,
    tx: Option<mpsc::Sender<String>>,
    rx: mpsc::Receiver<Result<Response, String>>,
    diagnostics: Diagnostics,
}

impl Worker {
    fn spawn(path: &Path) -> Result<Self, String> {
        let mut child = Command::new(path)
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let diagnostics = Diagnostics::drain(child.stderr.take().unwrap());
        let (tx, requests) = mpsc::channel::<String>();
        let (responses, rx) = mpsc::channel();
        // The coordinator bounds both a blocked write and a stalled response.
        thread::spawn(move || {
            for request in requests {
                let result = exchange(&mut input, &mut output, &request);
                let failed = result.is_err();
                if responses.send(result).is_err() || failed {
                    break;
                }
            }
        });
        Ok(Self { child, tx: Some(tx), rx, diagnostics })
    }

    fn call(&self, request: &Request, deadline: Instant) -> Result<serde_json::Value, String> {
        let line = serde_json::to_string(request).map_err(|e| e.to_string())?;
        self.tx.as_ref().unwrap().send(line).map_err(|_| "worker disconnected")?;
        let reply = self
            .rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|e| format!("CAS response {e}: {}", self.diagnostics.message()))?
            .map_err(|e| format!("{e} {}", self.diagnostics.message()))?;
        if reply.v != VERSION || reply.id != request.id {
            return Err("CAS version or ID mismatch".into());
        }
        match (reply.ok, reply.result, reply.error) {
            (true, Some(data), None) => Ok(data),
            (false, None, Some(error)) => Err(format!("{}: {}", error.code, error.message)),
            _ => Err("invalid CAS response envelope".into()),
        }
    }

    fn stop(&mut self) {
        self.tx.take();
        kill_group(&mut self.child);
    }
}

fn exchange(input: &mut impl Write, output: &mut impl BufRead, line: &str) -> Result<Response, String> {
    writeln!(input, "{line}").and_then(|_| input.flush()).map_err(|e| e.to_string())?;
    let mut reply = String::new();
    output.take(LIMIT as u64).read_line(&mut reply).map_err(|e| e.to_string())?;
    if !reply.ends_with('\n') {
        return Err("CAS truncated or oversized response".into());
    }
    serde_json::from_str(&reply).map_err(|e| format!("CAS invalid JSON: {e}"))
}

impl Drop for Worker {
    fn drop(&mut self) {
        if self.tx.take().is_none() {
            return;
        }
        for _ in 0..20 {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        self.stop();
    }
}

pub struct CasWorkerClient {
    path: PathBuf,
    timeout: Duration,
    worker: Option<Worker>,
    next_id: u64,
    identity: String,
    custom: Option<Box<CasWorkerClient>>,
}

impl CasWorkerClient {
    pub fn new(path: PathBuf) -> Self {
        Self::with_timeout(path, Duration::from_millis(1500))
    }
    pub fn with_timeout(path: PathBuf, timeout: Duration) -> Self {
        Self { path, timeout, worker: None, next_id: 0, identity: String::new(), custom: None }
    }
    pub fn attach(&mut self, custom: Self) {
        self.custom = Some(Box::new(custom))
    }
    pub fn identity(&self) -> (&Path, &str, Option<(&Path, &str)>) {
        (&self.path, &self.identity, self.custom.as_deref().map(|c| (c.path.as_path(), c.identity.as_str())))
    }

    fn call(&mut self, args: Option<Arguments>, deadline: Instant) -> Result<serde_json::Value, String> {
        self.next_id += 1;
        let op = if args.is_some() { OP } else { "hello" };
        let timeout_ms =
            args.as_ref().map(|_| deadline.saturating_duration_since(Instant::now()).as_millis().max(1) as u64);
        let req = Request { v: VERSION, id: self.next_id.to_string(), op: op.into(), args, timeout_ms };
        self.worker.as_ref().unwrap().call(&req, deadline)
    }

    fn connect(&mut self, deadline: Instant) -> Result<(), String> {
        if self.worker.is_some() {
            return Ok(());
        }
        self.worker = Some(Worker::spawn(&self.path)?);
        let hello: Hello =
            serde_json::from_value(self.call(None, deadline)?).map_err(|e| format!("CAS handshake: {e}"))?;
        if !hello.ops.iter().any(|op| op == OP) || hello.backend.trim().is_empty() || hello.version.trim().is_empty() {
            return Err("incomplete CAS handshake or missing ssi.singularities".into());
        }
        self.identity = format!("{} {}", hello.backend, hello.version);
        Ok(())
    }

    fn query(&mut self, expr: &[Expr; 2], timeout: Duration, tol: f64) -> Result<Vec<[f64; 3]>, String> {
        let start = Instant::now();
        let deadline = start.checked_add(timeout).ok_or("CAS timeout out of range")?;
        let args = Arguments {
            variables: ["x", "y", "z"].map(String::from),
            equations: [protocol::canonical(&expr[0])?, protocol::canonical(&expr[1])?],
        };
        let result = self
            .connect(deadline)
            .and_then(|_| self.call(Some(args), deadline))
            .and_then(|data| serde_json::from_value(data["points"].clone()).map_err(|e| format!("CAS point list: {e}")))
            .and_then(|p| protocol::validate(p, expr, tol));
        eprintln!(
            "[CAS] {:?} {} id={} {} {:?} {:?}",
            self.path,
            self.identity,
            self.next_id,
            OP,
            start.elapsed(),
            result.as_ref().map(Vec::len)
        );
        if result.is_err() {
            self.identity.clear();
            if let Some(mut worker) = self.worker.take() {
                worker.stop()
            }
        }
        result
    }

    pub fn solve(
        &mut self,
        expr: &[Expr; 2],
        timeout: Option<Duration>,
        tol: f64,
    ) -> Result<CasSolveOutcome, String> {
        let timeout = timeout.unwrap_or(self.timeout);
        if let Some(custom) = self.custom.as_mut() {
            match custom.query(expr, timeout, tol) {
                Ok(points) => {
                    return Ok(CasSolveOutcome { points, backend: custom.identity.clone(), cacheable: true });
                }
                Err(e) => eprintln!("[CAS] adapter failed ({e}), retrying with Giac"),
            }
        }
        let points = self.query(expr, timeout, tol)?;
        Ok(CasSolveOutcome { points, backend: self.identity.clone(), cacheable: self.custom.is_none() })
    }

    pub fn query_with_timeout(&mut self, req: &CasRequest) -> Result<CasResponse, String> {
        let CasRequest::FindSsiSingularities { eq1, eq2 } = req;
        let expr = [protocol::expression(eq1)?, protocol::expression(eq2)?];
        self.solve(&expr, None, scalar::CAS_DEFAULT_RESIDUAL).map(|out| CasResponse::Points { points: out.points })
    }

    pub fn check(&mut self, full: bool) -> Result<&str, String> {
        let cases = [
            ("x^2+y^2+z^2=4", "(x-1)^2+y^2=1", vec![2.]),
            ("z", "(x^2-1)^2-y^2", vec![-1., 1.]),
            ("z", "x^2+y^2=1", vec![]),
            ("x^2+y^2+z^2=4", "(x-1)^2+y^2=1", vec![2.]),
        ];
        for (a, b, expected) in cases.into_iter().take(if full { 4 } else { 1 }) {
            let pts = self.query(
                &[protocol::expression(a)?, protocol::expression(b)?],
                self.timeout,
                scalar::CAS_CHECK_RESIDUAL,
            )?;
            if pts.len() != expected.len()
                || !expected.iter().all(|x| {
                    pts.iter().any(|p| {
                        (p[0] - x).abs() < WorldTolerance::CAS_POINT_CHECK_EPS
                            && p[1].abs() + p[2].abs() < WorldTolerance::CAS_POINT_CHECK_EPS
                    })
                })
            {
                return Err(format!("CAS self-test failed for {a}, {b}: {pts:?}"));
            }
        }
        Ok(&self.identity)
    }
}
