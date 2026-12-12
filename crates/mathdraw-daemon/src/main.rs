mod cache;
mod dispatch;
mod dispatch_p35;
mod dispatch_p39;
mod layout;
mod protocol;
mod server;

use std::path::PathBuf;
use std::time::Duration;

use crate::cache::{DaemonCache, DaemonCacheConfig};
use crate::server::serve_unix_socket;

struct CliArgs {
    socket_path: PathBuf,
    max_cache_mb: usize,
    cas_timeout_ms: u64,
}

fn apply_cli_arg(cli: &mut CliArgs, arg: &str, rest: &mut impl Iterator<Item = String>) {
    match arg {
        "--socket" => {
            if let Some(val) = rest.next() {
                cli.socket_path = PathBuf::from(val);
            }
        }
        "--max-cache-mb" => {
            if let Some(mb) = rest.next().and_then(|v| v.parse::<usize>().ok()) {
                cli.max_cache_mb = mb.max(1);
            }
        }
        "--cas-timeout-ms" => {
            if let Some(ms) = rest.next().and_then(|v| v.parse::<u64>().ok()) {
                cli.cas_timeout_ms = ms.max(100);
            }
        }
        _ => {}
    }
}

fn parse_args() -> CliArgs {
    let mut cli = CliArgs {
        socket_path: PathBuf::from("/tmp/mathdraw-daemon.sock"),
        max_cache_mb: 512,
        cas_timeout_ms: 1500,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        apply_cli_arg(&mut cli, &arg, &mut args);
    }
    cli
}

fn main() {
    let cli = parse_args();
    let config = DaemonCacheConfig {
        max_bytes: cli.max_cache_mb * 1024 * 1024,
    };
    let mut cache = DaemonCache::new(config);
    let cas_timeout = Duration::from_millis(cli.cas_timeout_ms);
    if let Err(e) = serve_unix_socket(&cli.socket_path, &mut cache, cas_timeout) {
        eprintln!("mathdraw-daemon fatal error: {}", e);
        std::process::exit(1);
    }
}
