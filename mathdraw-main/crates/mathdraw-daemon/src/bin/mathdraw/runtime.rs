use super::{CAS_PROTOCOL_VERSION, CORE_RPC_VERSION, VERSION};
use mathdraw_core::process::{run_tool, Diagnostics};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

fn io_error(e: io::Error) -> String {
    e.to_string()
}

pub fn components(dir: &Path) -> Result<PathBuf, String> {
    for name in ["mathdraw-daemon", "mathdraw-cas-worker"] {
        let version = run_tool(Command::new(dir.join(name)).arg("--version"), Duration::from_secs(2))?;
        if version != format!("{name} {VERSION}") {
            return Err(format!("unexpected sibling version: {version}, reinstall MathDraw {VERSION}"));
        }
    }
    let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging");
    if matches!(dir.file_name().and_then(|v| v.to_str()), Some("release" | "debug")) && dev.is_dir() {
        return Ok(dev);
    }
    let share = dir.ancestors().nth(3).ok_or("invalid install prefix")?.join("share/mathdraw").join(VERSION);
    let data = fs::read(share.join("manifest.json")).map_err(|e| format!("{}: {e}", share.display()))?;
    let manifest: serde_json::Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    if manifest["version"] != VERSION
        || !manifest["haskell"].as_str().is_some_and(|v| !v.is_empty())
        || manifest["core_rpc"] != CORE_RPC_VERSION
        || manifest["cas"] != CAS_PROTOCOL_VERSION
    {
        return Err("incompatible manifest, reinstall matching components".into());
    }
    Ok(share)
}

fn rpc_ok(stream: &mut UnixStream, payload: &[u8], label: &str) -> io::Result<()> {
    stream.write_all(&(payload.len() as u32).to_be_bytes())?;
    stream.write_all(payload)?;
    let mut size = [0; 4];
    stream.read_exact(&mut size)?;
    let mut reply = vec![0; u32::from_be_bytes(size).min(4096) as usize];
    stream.read_exact(&mut reply)?;
    let response: BTreeMap<String, String> = rmp_serde::from_slice(&reply).map_err(io::Error::other)?;
    if response.get("status").map(String::as_str) != Some("Ok") {
        return Err(io::Error::other(format!("{label} failed")));
    }
    Ok(())
}

fn session(path: &Path) -> io::Result<()> {
    let mut stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let handshake = rmp_serde::to_vec_named(&serde_json::json!({
        "op": "RequireProtocol",
        "version": CORE_RPC_VERSION,
    }))
    .map_err(io::Error::other)?;
    rpc_ok(&mut stream, &handshake, "RequireProtocol")?;
    let end = rmp_serde::to_vec_named(&BTreeMap::from([("op", "EndSession")])).map_err(io::Error::other)?;
    rpc_ok(&mut stream, &end, "EndSession")
}

pub struct Service {
    pub dir: TempDir,
    child: Child,
    socket: PathBuf,
}

impl Service {
    pub fn start(dir: &Path, adapter: Option<&Path>) -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(io_error)?;
        let socket = temp.path().join("check.sock");
        let mut cmd = Command::new(dir.join("mathdraw-daemon"));
        cmd.arg("--socket").arg(&socket).stderr(Stdio::piped());
        if let Some(path) = adapter {
            cmd.arg("--cas-adapter").arg(path);
        }
        let mut service = Self { dir: temp, child: cmd.spawn().map_err(io_error)?, socket };
        let logs = Diagnostics::drain(service.child.stderr.take().unwrap());
        let start = Instant::now();
        while !service.socket.exists() {
            if service.child.try_wait().map_err(io_error)?.is_some() || start.elapsed() > Duration::from_secs(10) {
                return Err(format!("daemon startup: {}", logs.message()));
            }
            thread::sleep(Duration::from_millis(10));
        }
        for _ in 0..2 {
            session(&service.socket).map_err(io_error)?;
        }
        Ok(service)
    }

    pub fn example(&self, share: &Path, deadline: Instant) -> Result<(), String> {
        let root = self.dir.path();
        for name in ["Main.hs", "cabal.project", "mathdraw-example.cabal"] {
            fs::copy(share.join("template").join(name), root.join(name)).map_err(io_error)?;
        }
        let lib = if share.ends_with("packaging") { share.join("../haskell") } else { share.join("haskell") };
        std::os::unix::fs::symlink(lib, root.join("mathdraw")).map_err(io_error)?;
        for tool in ["ghc", "cabal"] {
            run_tool(Command::new(tool).arg("--version"), Duration::from_secs(3))?;
        }
        run_tool(
            Command::new("cabal")
                .args(["--logs-dir=logs", "run", "--offline", "--disable-optimization", "exe:mathdraw-example"])
                .current_dir(root)
                .env("MATHDRAW_SOCKET", &self.socket),
            Duration::from_secs(90).min(deadline.saturating_duration_since(Instant::now())),
        )
        .map_err(|e| format!("{e}\nInstall GHC, Cabal and network. Run cabal build in a writable template copy."))?;
        Ok(())
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        use nix::{
            sys::signal::{kill, Signal},
            unistd::Pid,
        };
        if self.child.try_wait().ok().flatten().is_some() {
            return;
        }
        let _ = kill(Pid::from_raw(self.child.id() as i32), Signal::SIGTERM);
        for _ in 0..100 {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
