mod giac;
pub mod protocol;

pub use giac::GiacCliBackend;
use mathdraw_core::process::{kill_group, Diagnostics};
use mathdraw_core::{tolerance::scalar, validate_ssi_singularity_candidates, Expr, WorldTolerance};
pub use protocol::{
    BackendInfo, Completeness, SymbolicError, SymbolicErrorCode, SymbolicRequest, SymbolicResult, EXPRESSION_SCHEMA,
    OP_DIFFERENTIATE, OP_SSI_SINGULARITIES, VERSION,
};
use protocol::{DiffArguments, Hello, Request, Response, SsiArguments, LIMIT};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

pub trait SymbolicBackend: Send + Sync {
    fn info(&self) -> Result<BackendInfo, SymbolicError>;
    fn execute(&self, req: &SymbolicRequest) -> Result<SymbolicResult, SymbolicError>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct CasSolveOutcome {
    pub points: Vec<[f64; 3]>,
    pub completeness: Completeness,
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
    fn spawn(path: &Path) -> Result<Self, SymbolicError> {
        let mut child = Command::new(path)
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| SymbolicError::new(SymbolicErrorCode::StartFailed, format!("{}: {e}", path.display())))?;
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

    fn call(&self, request: &Request, deadline: Instant) -> Result<Value, SymbolicError> {
        let line =
            serde_json::to_string(request).map_err(|e| SymbolicError::new(SymbolicErrorCode::Input, e.to_string()))?;
        self.tx
            .as_ref()
            .unwrap()
            .send(line)
            .map_err(|_| SymbolicError::new(SymbolicErrorCode::Transport, "worker disconnected"))?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        let reply = self
            .rx
            .recv_timeout(remaining)
            .map_err(|e| {
                SymbolicError::new(
                    SymbolicErrorCode::Timeout,
                    format!("CAS response {e}: {}", self.diagnostics.message()),
                )
            })?
            .map_err(|e| {
                SymbolicError::new(SymbolicErrorCode::Transport, format!("{e} {}", self.diagnostics.message()))
            })?;
        if reply.v != VERSION || reply.id != request.id {
            return Err(SymbolicError::new(SymbolicErrorCode::Version, "CAS version or ID mismatch"));
        }
        match (reply.ok, reply.result, reply.error) {
            (true, Some(data), None) => Ok(data),
            (false, None, Some(error)) => {
                Err(SymbolicError::new(SymbolicErrorCode::from_wire(&error.code), error.message))
            }
            _ => Err(SymbolicError::new(SymbolicErrorCode::Transport, "invalid CAS response envelope")),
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
    ops: Vec<String>,
    custom: Option<Box<CasWorkerClient>>,
}

impl CasWorkerClient {
    pub fn new(path: PathBuf) -> Self {
        Self::with_timeout(path, Duration::from_millis(1500))
    }

    pub fn with_timeout(path: PathBuf, timeout: Duration) -> Self {
        Self { path, timeout, worker: None, next_id: 0, identity: String::new(), ops: Vec::new(), custom: None }
    }

    pub fn attach(&mut self, custom: Self) {
        self.custom = Some(Box::new(custom))
    }

    pub fn identity(&self) -> (&Path, &str, Option<(&Path, &str)>) {
        (&self.path, &self.identity, self.custom.as_deref().map(|c| (c.path.as_path(), c.identity.as_str())))
    }

    pub fn supports_op(&self, op: &str) -> bool {
        self.ops.iter().any(|o| o == op)
    }

    fn reset_worker(&mut self) {
        self.identity.clear();
        self.ops.clear();
        if let Some(mut worker) = self.worker.take() {
            worker.stop();
        }
    }

    fn call_raw(&mut self, op: &str, args: Option<Value>, deadline: Instant) -> Result<Value, SymbolicError> {
        self.next_id += 1;
        let timeout_ms =
            args.as_ref().map(|_| deadline.saturating_duration_since(Instant::now()).as_millis().max(1) as u64);
        let req = Request { v: VERSION, id: self.next_id.to_string(), op: op.into(), args, timeout_ms };
        self.worker.as_ref().unwrap().call(&req, deadline)
    }

    fn connect(&mut self, deadline: Instant) -> Result<(), SymbolicError> {
        if self.worker.is_some() {
            return Ok(());
        }
        self.worker = Some(Worker::spawn(&self.path)?);
        let raw = self.call_raw("hello", None, deadline);
        let data = match raw {
            Ok(d) => d,
            Err(e) => {
                self.reset_worker();
                return Err(e);
            }
        };
        let hello: Hello = serde_json::from_value(data)
            .map_err(|e| SymbolicError::new(SymbolicErrorCode::Transport, format!("CAS handshake: {e}")))?;
        if hello.expression_schema != EXPRESSION_SCHEMA
            || hello.ops.is_empty()
            || hello.backend.trim().is_empty()
            || hello.version.trim().is_empty()
        {
            self.reset_worker();
            return Err(SymbolicError::new(SymbolicErrorCode::Version, "incomplete CAS v2 handshake"));
        }
        self.identity = format!("{} {}", hello.backend, hello.version);
        self.ops = hello.ops;
        Ok(())
    }

    fn query_op(&mut self, op: &str, args: Value, deadline: Instant) -> Result<Value, SymbolicError> {
        let start = Instant::now();
        self.connect(deadline)?;
        if !self.supports_op(op) {
            return Err(SymbolicError::new(SymbolicErrorCode::Unsupported, format!("backend does not advertise {op}")));
        }
        let result = self.call_raw(op, Some(args), deadline);
        eprintln!(
            "[CAS] {:?} {} id={} {} {:?} ok={}",
            self.path,
            self.identity,
            self.next_id,
            op,
            start.elapsed(),
            result.is_ok()
        );
        if let Err(ref err) = result {
            if err.code.is_fatal_transport() {
                self.reset_worker();
            }
        }
        result
    }

    fn query_ssi(
        &mut self,
        expr: &[Expr; 2],
        deadline: Instant,
        tol: f64,
    ) -> Result<(Vec<[f64; 3]>, Completeness), SymbolicError> {
        let args = serde_json::to_value(SsiArguments {
            variables: ["x", "y", "z"].map(String::from),
            equations: [
                protocol::canonical(&expr[0]).map_err(|e| SymbolicError::new(SymbolicErrorCode::Input, e))?,
                protocol::canonical(&expr[1]).map_err(|e| SymbolicError::new(SymbolicErrorCode::Input, e))?,
            ],
        })
        .map_err(|e| SymbolicError::new(SymbolicErrorCode::Input, e.to_string()))?;
        let data = self.query_op(OP_SSI_SINGULARITIES, args, deadline)?;
        let points: Vec<[f64; 3]> = serde_json::from_value(data["points"].clone())
            .map_err(|e| SymbolicError::new(SymbolicErrorCode::Transport, format!("CAS point list: {e}")))?;
        let completeness: Completeness =
            serde_json::from_value(data["completeness"].clone()).unwrap_or(Completeness::CandidatesOnly);
        let validated = validate_ssi_singularity_candidates(points, &expr[0], &expr[1], tol)
            .map_err(|e| SymbolicError::new(SymbolicErrorCode::SolveFailed, e))?;
        Ok((validated, completeness))
    }

    pub fn solve(&mut self, expr: &[Expr; 2], timeout: Option<Duration>, tol: f64) -> Result<CasSolveOutcome, String> {
        let budget = timeout.unwrap_or(self.timeout);
        let deadline = Instant::now().checked_add(budget).ok_or("CAS timeout out of range")?;
        if let Some(custom) = self.custom.as_mut() {
            match custom.query_ssi(expr, deadline, tol) {
                Ok((points, completeness)) => {
                    return Ok(CasSolveOutcome {
                        points,
                        completeness,
                        backend: custom.identity.clone(),
                        cacheable: true,
                    });
                }
                Err(e) => eprintln!("[CAS] adapter failed ({e}), retrying with Giac"),
            }
        }
        let (points, completeness) = self.query_ssi(expr, deadline, tol).map_err(|e| e.to_string())?;
        Ok(CasSolveOutcome { points, completeness, backend: self.identity.clone(), cacheable: self.custom.is_none() })
    }

    pub fn differentiate(
        &mut self,
        expr: &Expr,
        var: &str,
        timeout: Option<Duration>,
    ) -> Result<(Expr, String), String> {
        let budget = timeout.unwrap_or(self.timeout);
        let deadline = Instant::now().checked_add(budget).ok_or("CAS timeout out of range")?;
        let canon = protocol::canonical(expr)?;
        let args =
            serde_json::to_value(DiffArguments { expr: canon, var: var.to_owned() }).map_err(|e| e.to_string())?;
        if let Some(custom) = self.custom.as_mut() {
            match custom.query_op(OP_DIFFERENTIATE, args.clone(), deadline) {
                Ok(data) => {
                    let s = data["expr"].as_str().ok_or("missing expr string")?;
                    return Ok((Expr::parse(s, None)?, custom.identity.clone()));
                }
                Err(e) if e.code == SymbolicErrorCode::Unsupported => {}
                Err(e) => eprintln!("[CAS] adapter diff failed ({e}), retrying with Giac"),
            }
        }
        let data = self.query_op(OP_DIFFERENTIATE, args, deadline).map_err(|e| e.to_string())?;
        let s = data["expr"].as_str().ok_or("missing expr string")?;
        Ok((Expr::parse(s, None)?, self.identity.clone()))
    }

    pub fn check(&mut self, full: bool) -> Result<&str, String> {
        let cases = [
            ("x^2+y^2+z^2=4", "(x-1)^2+y^2=1", vec![2.]),
            ("z", "(x^2-1)^2-y^2", vec![-1., 1.]),
            ("z", "x^2+y^2=1", vec![]),
            ("x^2+y^2+z^2=4", "(x-1)^2+y^2=1", vec![2.]),
        ];
        for (a, b, expected) in cases.into_iter().take(if full { 4 } else { 1 }) {
            let deadline = Instant::now().checked_add(self.timeout).ok_or("CAS timeout out of range")?;
            let (pts, _) = self
                .query_ssi(&[protocol::expression(a)?, protocol::expression(b)?], deadline, scalar::CAS_CHECK_RESIDUAL)
                .map_err(|e| e.to_string())?;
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
