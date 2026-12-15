use signal_hook::{
    consts::{SIGINT, SIGTERM},
    iterator::Signals,
};
use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::os::unix::{
    fs::MetadataExt,
    net::{UnixListener, UnixStream},
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mathdraw_cas_worker::CasWorkerClient;
use mathdraw_core::GeomHandle;

use crate::cache::DaemonCache;
use crate::dispatch::dispatch_request;
use crate::protocol::{EngineError, RpcRequest, RpcResponse};

/// Reads a single 4-byte big-endian length-prefixed MessagePack frame.
/// Returns Ok(None) on clean EOF.
fn read_frame(stream: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut len_buf = [0u8; 4];
    match stream.read_exact(&mut len_buf) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_be_bytes(len_buf) as usize;
    if len > 256 * 1024 * 1024 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "RPC frame exceeds 256 MiB"));
    }
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload)?;
    Ok(Some(payload))
}

/// Writes a single 4-byte big-endian length-prefixed MessagePack frame.
fn write_frame(stream: &mut impl Write, resp: &RpcResponse) -> io::Result<()> {
    let bytes = rmp_serde::to_vec_named(resp).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let len = (bytes.len() as u32).to_be_bytes();
    stream.write_all(&len)?;
    stream.write_all(&bytes)?;
    stream.flush()
}

fn stage(req: &RpcRequest) -> &'static str {
    use RpcRequest::*;
    match req {
        RequireProtocol { .. } | EndSession => "session",
        FormulaLayout { .. } | FormulaAsset { .. } | TexLayout { .. } | TexAsset { .. } | TextLayout { .. } => "text",
        WrapWith { .. } => "wrap",
        ImportAsset { .. } | ImportPdfDoc { .. } | ExtractPdfPage { .. } | BuildPath2D { .. } | ParseSvgPath { .. } => {
            "asset"
        }
        RenderRaster(_) | Render2DOverlay { .. } | RenderWith { .. } | UnwrapItems { .. } => "render",
        ExportPdf { .. } | ExportSvg { .. } | ExportGlb { .. } => "export",
        _ => "geometry",
    }
}

fn handle_client(mut stream: impl Read + Write, cache: &mut DaemonCache, cas_client: &mut CasWorkerClient) {
    let mut session_pins: HashSet<GeomHandle> = HashSet::new();

    while let Ok(Some(payload)) = read_frame(&mut stream) {
        let profile = std::env::var_os("MATHDRAW_PROFILE").is_some();
        let start = std::time::Instant::now();
        let decoded = rmp_serde::from_slice::<RpcRequest>(&payload);
        let decode = start.elapsed().as_micros();
        let stage = decoded.as_ref().map_or("invalid", stage);
        let resp = match decoded {
            Ok(req) => dispatch_request(req, cache, &mut session_pins, cas_client),
            Err(e) => RpcResponse::Err { error: EngineError::new("DECODE_ERROR", e.to_string()) },
        };
        if profile {
            let elapsed = start.elapsed().as_micros() - decode;
            eprintln!(
                "profile request_bytes={} decode_us={decode} dispatch_us={elapsed} {stage}_us={elapsed}",
                payload.len()
            );
        }
        if write_frame(&mut stream, &resp).is_err() {
            break;
        }
    }

    // Always unpin handles when the socket disconnects to prevent cache leaks.
    cache.unpin_session(&mut session_pins);
}

#[derive(Default)]
struct Shutdown {
    requested: bool,
    active: Option<UnixStream>,
}

fn shutdown_handler(path: &Path) -> io::Result<Arc<Mutex<Shutdown>>> {
    let state = Arc::new(Mutex::new(Shutdown::default()));
    let shared = state.clone();
    let wake = path.to_owned();
    let mut signals = Signals::new([SIGINT, SIGTERM])?;
    std::thread::spawn(move || {
        if signals.forever().next().is_none() {
            return;
        }
        let mut guard = shared.lock().unwrap();
        guard.requested = true;
        if let Some(stream) = guard.active.take() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        drop(guard);
        let _ = UnixStream::connect(wake);
    });
    Ok(state)
}

/// Binds a local Unix Domain Socket and serves sequential MessagePack RPC sessions.
pub fn serve_unix_socket(
    socket_path: &Path,
    cache: &mut DaemonCache,
    cas_timeout: Duration,
    adapter: Option<PathBuf>,
) -> io::Result<()> {
    let worker = std::env::current_exe()?.with_file_name("mathdraw-cas-worker");
    let mut cas_client = CasWorkerClient::with_timeout(worker, cas_timeout);
    let giac = cas_client.check(false).map(str::to_owned);
    let mut custom = adapter.map(|p| CasWorkerClient::with_timeout(p, cas_timeout));
    let selected = custom.as_mut().map(|client| client.check(false).map(str::to_owned)).transpose();
    if giac.is_err() || selected.is_err() {
        return Err(io::Error::other(format!("CAS startup: Giac {giac:?}, adapter {selected:?}")));
    }
    if let Some(client) = custom {
        cas_client.attach(client)
    }
    // Binding must never replace a live listener or an unrelated file.
    let shutdown = shutdown_handler(socket_path)?;
    let listener = UnixListener::bind(socket_path)?;
    let inode = socket_path.symlink_metadata()?.ino();
    eprintln!("mathdraw-daemon listening on {}", socket_path.display());
    for incoming in listener.incoming() {
        let stream = match incoming {
            Ok(s) => s,
            Err(e) => {
                eprintln!("accept error: {e}");
                continue;
            }
        };
        let mut guard = shutdown.lock().unwrap();
        if guard.requested {
            break;
        }
        guard.active = stream.try_clone().ok();
        drop(guard);
        handle_client(stream, cache, &mut cas_client);
        shutdown.lock().unwrap().active = None;
    }
    if socket_path.symlink_metadata().is_ok_and(|m| m.ino() == inode) {
        std::fs::remove_file(socket_path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::DaemonCacheConfig;
    use mathdraw_core::PrimitiveSpec;

    #[test]
    fn oversized_frame_rejected_before_payload_allocation() {
        assert_eq!(read_frame(&mut u32::MAX.to_be_bytes().as_slice()).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn disconnect_before_end_session_releases_pins() {
        let mut frames = Vec::new();
        let spec = PrimitiveSpec::Sphere { center: [0.; 3], radius: 1., u_segs: 12, v_segs: 6 };
        let payload = rmp_serde::to_vec_named(&RpcRequest::RegisterPrimitive { spec }).unwrap();
        frames.write_all(&(payload.len() as u32).to_be_bytes()).unwrap();
        frames.write_all(&payload).unwrap();
        let request_size = frames.len() as u64;
        let mut stream = io::Cursor::new(frames);
        let mut cache = DaemonCache::new(DaemonCacheConfig { max_bytes: 1 });
        let mut cas = CasWorkerClient::new("unused".into());
        handle_client(&mut stream, &mut cache, &mut cas);
        stream.set_position(request_size);
        let response = read_frame(&mut stream).unwrap().unwrap();
        assert!(matches!(rmp_serde::from_slice::<RpcResponse>(&response), Ok(RpcResponse::Handle { .. })));
        assert_eq!(cache.total_bytes(), 0);
    }
}
