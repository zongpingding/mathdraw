mod cache;
mod dispatch;
mod layout;
mod protocol;
mod server;

use std::path::PathBuf;

use crate::cache::{DaemonCache, DaemonCacheConfig};
use crate::server::serve_unix_socket;

struct CliArgs {
    socket_path: PathBuf,
    max_cache_mb: usize,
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
        _ => {}
    }
}

fn parse_args() -> CliArgs {
    let mut cli = CliArgs {
        socket_path: PathBuf::from("/tmp/mathdraw-daemon.sock"),
        max_cache_mb: 512,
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
    if let Err(e) = serve_unix_socket(&cli.socket_path, &mut cache) {
        eprintln!("mathdraw-daemon fatal error: {}", e);
        std::process::exit(1);
    }
}
