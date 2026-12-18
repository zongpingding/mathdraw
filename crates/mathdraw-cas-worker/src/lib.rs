mod giac;
pub mod protocol;

pub use giac::GiacCliBackend;
use mathdraw_core::process::{kill_group, Diagnostics};
use mathdraw_core::{tolerance::scalar, validate_ssi_singularity_candidates, Expr, WorldTolerance};
pub use protocol::{
    BackendInfo, Completeness, SymbolicError, SymbolicErrorCode, SymbolicRequest, SymbolicResult, EXPRESSION_SCHEMA,
    OP_DIFFERENTIATE, OP_SSI_SINGULARITIES, VERSION,
};
use protocol::{DiffArguments, DiffResultPayload, Hello, Request, Response, SsiArguments, SsiResultPayload, LIMIT};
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
    pub fallback_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CasDiffOutcome {
    pub expr: Expr,
    pub completeness: Completeness,
    pub backend: String,
    pub cacheable: bool,
    pub fallback_reason: Option<String>,
}

fn collect_variables<'a>(expr: &'a Expr, out: &mut Vec<&'a str>) {
    match expr {
        Expr::Var(name) => out.push(name),
        Expr::Unary(_, a) => collect_variables(a, out),
        Expr::Binary(_, a, b) => {
            collect_variables(a, out);
            collect_variables(b, out);
        }
        _ => {}
    }
}

struct Worker {
    child: Child,
    tx: Option<mpsc::Sender<(String, Instant)>>,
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
        let (tx, requests) = mpsc::channel::<(String, Instant)>();
        let (responses, rx) = mpsc::channel();
        // The coordinator bounds both a blocked write and a stalled response.
        thread::spawn(move || {
            for (request, deadline) in requests {
                let result = remaining_budget(deadline)
                    .map_err(|e| e.to_string())
                    .and_then(|_| exchange(&mut input, &mut output, &request));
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
        if line.len() + 1 > LIMIT {
            return Err(SymbolicError::new(SymbolicErrorCode::Input, "CAS request exceeds 1 MiB frame limit"));
        }
        remaining_budget(deadline)?;
        self.tx
            .as_ref()
            .unwrap()
            .send((line, deadline))
            .map_err(|_| SymbolicError::new(SymbolicErrorCode::Transport, "worker disconnected"))?;
        let reply = self
            .rx
            .recv_timeout(remaining_budget(deadline)?)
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

fn remaining_budget(deadline: Instant) -> Result<Duration, SymbolicError> {
    let rem = deadline
        .checked_duration_since(Instant::now())
        .filter(|d| d.as_millis() > 0)
        .ok_or_else(|| SymbolicError::new(SymbolicErrorCode::Timeout, "CAS deadline expired"))?;
    Ok(rem)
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

    fn next_request(&mut self, op: &str, args: Option<Value>, deadline: Instant) -> Result<Request, SymbolicError> {
        let remaining = remaining_budget(deadline)?;
        self.next_id += 1;
        let timeout_ms = args.as_ref().map(|_| remaining.as_millis() as u64);
        Ok(Request { v: VERSION, id: self.next_id.to_string(), op: op.into(), args, timeout_ms })
    }

    fn connect(&mut self, deadline: Instant) -> Result<(), SymbolicError> {
        if self.worker.is_some() {
            return Ok(());
        }
        let _ = remaining_budget(deadline)?;
        let mut candidate = Worker::spawn(&self.path)?;
        let req = match self.next_request("hello", None, deadline) {
            Ok(r) => r,
            Err(e) => {
                candidate.stop();
                return Err(e);
            }
        };
        let hello = match candidate.call(&req, deadline).and_then(parse_hello) {
            Ok(h) => h,
            Err(e) => {
                candidate.stop();
                return Err(e);
            }
        };
        self.worker = Some(candidate);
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
        let req = self.next_request(op, Some(args), deadline)?;
        let result = self.worker.as_ref().unwrap().call(&req, deadline);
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
        let payload: SsiResultPayload = match serde_json::from_value(data) {
            Ok(p) => p,
            Err(e) => {
                self.reset_worker();
                return Err(SymbolicError::new(SymbolicErrorCode::Transport, format!("CAS ssi payload: {e}")));
            }
        };
        if payload.completeness == Completeness::Incomplete {
            return Err(SymbolicError::new(SymbolicErrorCode::SolveFailed, "CAS returned incomplete SSI result"));
        }
        let validated = validate_ssi_singularity_candidates(payload.points, &expr[0], &expr[1], tol)
            .map_err(|e| SymbolicError::new(SymbolicErrorCode::SolveFailed, e))?;
        Ok((validated, payload.completeness))
    }

    fn query_diff(&mut self, canon: &str, var: &str, deadline: Instant) -> Result<(Expr, Completeness), SymbolicError> {
        let args = serde_json::to_value(DiffArguments { expr: canon.to_owned(), var: var.to_owned() })
            .map_err(|e| SymbolicError::new(SymbolicErrorCode::Input, e.to_string()))?;
        let data = self.query_op(OP_DIFFERENTIATE, args, deadline)?;
        let payload: DiffResultPayload = match serde_json::from_value(data) {
            Ok(p) => p,
            Err(e) => {
                self.reset_worker();
                return Err(SymbolicError::new(SymbolicErrorCode::Transport, format!("CAS diff payload: {e}")));
            }
        };
        if payload.completeness == Completeness::Incomplete {
            return Err(SymbolicError::new(SymbolicErrorCode::SolveFailed, "CAS returned incomplete derivative"));
        }
        let input = Expr::parse(canon, None).map_err(|e| SymbolicError::new(SymbolicErrorCode::Input, e))?;
        let mut vars = Vec::new();
        collect_variables(&input, &mut vars);
        let parsed = Expr::parse(&payload.expr, Some(&vars)).map_err(|e| {
            self.reset_worker();
            SymbolicError::new(SymbolicErrorCode::Transport, format!("invalid derivative payload: {e}"))
        })?;
        Ok((parsed, payload.completeness))
    }

    pub fn solve(&mut self, expr: &[Expr; 2], timeout: Option<Duration>, tol: f64) -> Result<CasSolveOutcome, String> {
        let budget = timeout.unwrap_or(self.timeout);
        let deadline = Instant::now().checked_add(budget).ok_or("CAS timeout out of range")?;
        let mut fallback_reason = None;
        if let Some(custom) = self.custom.as_mut() {
            match custom.query_ssi(expr, deadline, tol) {
                Ok((points, completeness)) => {
                    return Ok(CasSolveOutcome {
                        points,
                        completeness,
                        backend: custom.identity.clone(),
                        cacheable: true,
                        fallback_reason: None,
                    });
                }
                Err(e) if e.code == SymbolicErrorCode::Unsupported => {}
                Err(e) => fallback_reason = Some(e.to_string()),
            }
        }
        let (points, completeness) = self.query_ssi(expr, deadline, tol).map_err(|e| e.to_string())?;
        Ok(CasSolveOutcome {
            points,
            completeness,
            backend: self.identity.clone(),
            cacheable: fallback_reason.is_none(),
            fallback_reason,
        })
    }

    pub fn differentiate(
        &mut self,
        expr: &Expr,
        var: &str,
        timeout: Option<Duration>,
    ) -> Result<CasDiffOutcome, String> {
        let budget = timeout.unwrap_or(self.timeout);
        let deadline = Instant::now().checked_add(budget).ok_or("CAS timeout out of range")?;
        if !mathdraw_core::expr::valid_variable(var) {
            return Err("invalid differentiation variable".into());
        }
        let canon = protocol::canonical(expr)?;
        let mut fallback_reason = None;
        if let Some(custom) = self.custom.as_mut() {
            match custom.query_diff(&canon, var, deadline) {
                Ok((parsed, completeness)) => {
                    return Ok(CasDiffOutcome {
                        expr: parsed,
                        completeness,
                        backend: custom.identity.clone(),
                        cacheable: true,
                        fallback_reason: None,
                    });
                }
                Err(e) if e.code == SymbolicErrorCode::Unsupported => {}
                Err(e) => fallback_reason = Some(e.to_string()),
            }
        }
        let (parsed, completeness) = self.query_diff(&canon, var, deadline).map_err(|e| e.to_string())?;
        Ok(CasDiffOutcome {
            expr: parsed,
            completeness,
            backend: self.identity.clone(),
            cacheable: fallback_reason.is_none(),
            fallback_reason,
        })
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

fn parse_hello(data: Value) -> Result<Hello, SymbolicError> {
    let hello: Hello = serde_json::from_value(data)
        .map_err(|e| SymbolicError::new(SymbolicErrorCode::Transport, format!("CAS handshake: {e}")))?;
    if hello.expression_schema != EXPRESSION_SCHEMA
        || hello.ops.is_empty()
        || hello.backend.trim().is_empty()
        || hello.version.trim().is_empty()
    {
        return Err(SymbolicError::new(SymbolicErrorCode::Version, "incomplete CAS v2 handshake"));
    }
    Ok(hello)
}
