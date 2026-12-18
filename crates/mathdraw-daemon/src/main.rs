mod cache;
mod dispatch;
mod layout;
mod protocol;
mod scopes;
mod server;

use std::path::PathBuf;
use std::time::Duration;

use crate::cache::{DaemonCache, DaemonCacheConfig};
use crate::server::serve_unix_socket;

struct CliArgs {
    adapter: Option<PathBuf>,
    socket_path: PathBuf,
    max_cache_mb: usize,
    cas_timeout_ms: u64,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut cli = CliArgs {
        adapter: None,
        socket_path: std::env::var_os("MATHDRAW_SOCKET")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp/mathdraw-daemon.sock")),
        max_cache_mb: 512,
        cas_timeout_ms: 1500,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let val = args
            .next()
            .filter(|s| !s.starts_with("--") && !s.is_empty())
            .ok_or_else(|| format!("unknown option or missing value: {arg}"))?;
        match arg.as_str() {
            "--socket" => cli.socket_path = val.into(),
            "--max-cache-mb" => {
                cli.max_cache_mb = val
                    .parse()
                    .ok()
                    .filter(|n| (1..=usize::MAX / (1024 * 1024)).contains(n))
                    .ok_or("invalid cache size")?
            }
            "--cas-timeout-ms" => {
                cli.cas_timeout_ms = val.parse().ok().filter(|n| *n >= 100).ok_or("expected timeout >= 100 ms")?
            }
            "--cas-adapter" if std::path::Path::new(&val).is_absolute() => cli.adapter = Some(val.into()),
            _ => return Err(format!("invalid argument {arg} {val}")),
        }
    }
    Ok(cli)
}

fn main() {
    if std::env::args().skip(1).eq(["--version"]) {
        println!("mathdraw-daemon {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let cli = parse_args().unwrap_or_else(|e| {
        eprintln!(
            "{e}\nUsage: mathdraw-daemon [--socket PATH] [--max-cache-mb N] [--cas-timeout-ms N] [--cas-adapter /PATH]"
        );
        std::process::exit(2)
    });
    let config = DaemonCacheConfig { max_bytes: cli.max_cache_mb * 1024 * 1024 };
    let mut cache = DaemonCache::new(config);
    let timeout = Duration::from_millis(cli.cas_timeout_ms);
    if let Err(e) = serve_unix_socket(&cli.socket_path, &mut cache, timeout, cli.adapter) {
        eprintln!("mathdraw-daemon fatal error: {e}");
        std::process::exit(1);
    }
}
