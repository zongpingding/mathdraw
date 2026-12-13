use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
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

fn handle_client(mut stream: impl Read + Write, cache: &mut DaemonCache, cas_client: &mut CasWorkerClient) {
    let mut session_pins: HashSet<GeomHandle> = HashSet::new();

    while let Ok(Some(payload)) = read_frame(&mut stream) {
        let resp = match rmp_serde::from_slice::<RpcRequest>(&payload) {
            Ok(req) => dispatch_request(req, cache, &mut session_pins, cas_client),
            Err(e) => RpcResponse::Err { error: EngineError::new("DECODE_ERROR", e.to_string()) },
        };
        if write_frame(&mut stream, &resp).is_err() {
            break;
        }
    }

    // Always unpin handles when the socket disconnects to prevent cache leaks.
    cache.unpin_session(&mut session_pins);
}

fn locate_cas_worker_binary() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        let sibling = exe.with_file_name("mathdraw-cas-worker");
        if sibling.exists() {
            return sibling;
        }
    }
    PathBuf::from("mathdraw-cas-worker")
}

/// Binds a local Unix Domain Socket and serves sequential MessagePack RPC sessions.
pub fn serve_unix_socket(socket_path: &Path, cache: &mut DaemonCache, cas_timeout: Duration) -> io::Result<()> {
    // Binding must never replace a live listener or an unrelated file.
    let listener = UnixListener::bind(socket_path)?;
    eprintln!("mathdraw-daemon listening on {}", socket_path.display());

    let mut cas_client = CasWorkerClient::with_timeout(locate_cas_worker_binary(), cas_timeout);
    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => handle_client(stream, cache, &mut cas_client),
            Err(e) => eprintln!("accept error: {}", e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::DaemonCacheConfig;
    use mathdraw_core::PrimitiveSpec;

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
        let mut cas = CasWorkerClient::new(locate_cas_worker_binary());
        handle_client(&mut stream, &mut cache, &mut cas);
        stream.set_position(request_size);
        let response = read_frame(&mut stream).unwrap().unwrap();
        assert!(matches!(rmp_serde::from_slice::<RpcResponse>(&response), Ok(RpcResponse::Handle { .. })));
        assert_eq!(cache.total_bytes(), 0);
    }
}
