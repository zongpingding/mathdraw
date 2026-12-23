//! Unix subprocess management for external tools.
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread;
use std::time::{Duration, Instant};

use nix::sys::signal::{killpg, Signal};
use nix::unistd::Pid;

pub fn kill_group(child: &mut Child) {
    if killpg(Pid::from_raw(child.id() as i32), Signal::SIGKILL).is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
}

#[derive(Clone, Default)]
pub struct Diagnostics(Arc<Mutex<Vec<u8>>>, Arc<AtomicBool>);

impl Diagnostics {
    pub fn drain(mut stream: impl Read + Send + 'static) -> Self {
        let tail = Self::default();
        let state = tail.clone();
        thread::spawn(move || {
            let mut buf = [0; 4096];
            while let Ok(n) = stream.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut bytes = state.0.lock().unwrap();
                bytes.extend_from_slice(&buf[..n]);
                let excess = bytes.len().saturating_sub(4096);
                bytes.drain(..excess);
            }
            state.1.store(true, Ordering::Release);
        });
        tail
    }

    fn finish(&self) -> String {
        for _ in 0..100 {
            if self.1.load(Ordering::Acquire) {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
        self.message()
    }

    pub fn message(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).trim().replace('\x1b', "")
    }
}

pub fn run_tool(cmd: &mut Command, timeout: Duration) -> Result<String, String> {
    let name = cmd.get_program().to_string_lossy().into_owned();
    let mut child = cmd
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{name}: {e}"))?;
    let out = Diagnostics::drain(child.stdout.take().unwrap());
    let err = Diagnostics::drain(child.stderr.take().unwrap());
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(out.finish()),
            Ok(Some(status)) => return Err(format!("{name} {status}: {} {}", err.finish(), out.finish())),
            Ok(None) if start.elapsed() < timeout => thread::sleep(Duration::from_millis(10)),
            result => {
                kill_group(&mut child);
                return Err(format!(
                    "{name}: {} {}",
                    result.err().map_or("timeout".into(), |e| e.to_string()),
                    err.message()
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_external_tool_execution_and_diagnostics() {
        let err = run_tool(Command::new("sh").args(["-c", "sleep 5"]), Duration::from_millis(50)).unwrap_err();
        assert!(err.contains("timeout"));
        let out = run_tool(Command::new("sh").args(["-c", "printf %05000d 1"]), Duration::from_secs(1)).unwrap();
        assert_eq!(out.len(), 4096);
        assert!(out.ends_with('1'));
    }
}
