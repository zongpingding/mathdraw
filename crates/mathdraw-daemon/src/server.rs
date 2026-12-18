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
use crate::protocol::{Diagram2DRef, EngineError, RpcRequest, RpcResponse};

/// Lexical pin stack supporting `BeginScope` / `EndScope` handle reclamation.
struct PinStack {
    scopes: Vec<HashSet<GeomHandle>>,
}

impl PinStack {
    fn new() -> Self {
        Self { scopes: vec![HashSet::new()] }
    }

    fn push(&mut self) {
        self.scopes.push(HashSet::new());
    }

    fn pop(&mut self, cache: &mut DaemonCache) -> Result<(), EngineError> {
        if self.scopes.len() <= 1 {
            return Err(EngineError::new("INVALID_SCOPE", "no active lexical scope to end"));
        }
        if let Some(mut inner) = self.scopes.pop() {
            cache.unpin_session(&mut inner);
        }
        Ok(())
    }

    fn top_mut(&mut self) -> &mut HashSet<GeomHandle> {
        self.scopes.last_mut().expect("root session scope always exists")
    }

    fn promote_to_root(&mut self, handle: GeomHandle, cache: &mut DaemonCache) {
        if self.scopes.len() >= 2 {
            cache.pin_handle(handle, &mut self.scopes[0]);
        }
    }

    fn release_all(&mut self, cache: &mut DaemonCache) {
        while let Some(mut scope) = self.scopes.pop() {
            cache.unpin_session(&mut scope);
        }
        self.scopes.push(HashSet::new());
    }
}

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
        RequireProtocol { .. } | BeginScope | EndScope | EndSession => "session",
        FormulaAsset { .. } | TextLayout { .. } => "text",
        WrapWith { .. } => "wrap",
        ImportAsset { .. }
        | ImportPdfDoc { .. }
        | ExtractPdfPage { .. }
        | BuildPath2D { .. }
        | ParseSvgPath { .. }
        | BuildPixelAsset(_) => "asset",
        MeasureScene { .. } | Render2DOverlay { .. } | RenderWith { .. } | UnwrapItems { .. } => "render",
        ExportPdf { .. } | ExportSvg { .. } | ExportGlb { .. } => "export",
        _ => "geometry",
    }
}

fn dispatch_scoped(
    req: RpcRequest,
    cache: &mut DaemonCache,
    pin_stack: &mut PinStack,
    cas_client: &mut CasWorkerClient,
) -> RpcResponse {
    match req {
        RpcRequest::BeginScope => {
            pin_stack.push();
            RpcResponse::Ok
        }
        RpcRequest::EndScope => match pin_stack.pop(cache) {
            Ok(()) => RpcResponse::Ok,
            Err(error) => RpcResponse::Err { error },
        },
        RpcRequest::EndSession => {
            pin_stack.release_all(cache);
            RpcResponse::Ok
        }
        other => {
            let resp = dispatch_request(other, cache, pin_stack.top_mut(), cas_client);
            if let RpcResponse::Diagram { diagram: Diagram2DRef::Panel { id, .. } } = &resp {
                pin_stack.promote_to_root(GeomHandle(*id), cache);
            }
            resp
        }
    }
}

fn handle_client(mut stream: impl Read + Write, cache: &mut DaemonCache, cas_client: &mut CasWorkerClient) {
    let mut pin_stack = PinStack::new();

    while let Ok(Some(payload)) = read_frame(&mut stream) {
        let profile = std::env::var_os("MATHDRAW_PROFILE").is_some();
        let start = std::time::Instant::now();
        let decoded = rmp_serde::from_slice::<RpcRequest>(&payload);
        let decode = start.elapsed().as_micros();
        let stage = decoded.as_ref().map_or("invalid", stage);
        let resp = match decoded {
            Ok(req) => dispatch_scoped(req, cache, &mut pin_stack, cas_client),
            Err(e) => RpcResponse::Err { error: EngineError::new("DECODE_ERROR", e.to_string()) },
        };
        if profile {
            cache.profile_residency(pin_stack.scopes[0].len(), pin_stack.scopes.iter().skip(1).map(HashSet::len).sum());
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

    // Always unpin handles across all scopes when the socket disconnects to prevent cache leaks.
    pin_stack.release_all(cache);
    if std::env::var_os("MATHDRAW_PROFILE").is_some() {
        cache.profile_residency(0, 0);
    }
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
    if let Some(path) = adapter {
        cas_client.attach(CasWorkerClient::with_timeout(path, cas_timeout));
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

    #[test]
    fn lexical_scope_releases_inner_handles_while_keeping_outer_handles() {
        let mut cache = DaemonCache::new(DaemonCacheConfig { max_bytes: 1 });
        let mut pins = PinStack::new();
        let mut cas = CasWorkerClient::new("unused".into());

        let outer_spec = PrimitiveSpec::Sphere { center: [0.; 3], radius: 1., u_segs: 8, v_segs: 4 };
        let RpcResponse::Handle { handle: outer_h } =
            dispatch_scoped(RpcRequest::RegisterPrimitive { spec: outer_spec }, &mut cache, &mut pins, &mut cas)
        else {
            panic!("expected outer handle");
        };
        assert!(matches!(dispatch_scoped(RpcRequest::BeginScope, &mut cache, &mut pins, &mut cas), RpcResponse::Ok));
        let inner_spec = PrimitiveSpec::Sphere { center: [2., 0., 0.], radius: 1., u_segs: 8, v_segs: 4 };
        let RpcResponse::Handle { handle: inner_h } =
            dispatch_scoped(RpcRequest::RegisterPrimitive { spec: inner_spec }, &mut cache, &mut pins, &mut cas)
        else {
            panic!("expected inner handle");
        };
        assert!(cache.peek_mesh(outer_h).is_some());
        assert!(cache.peek_mesh(inner_h).is_some());

        assert!(matches!(dispatch_scoped(RpcRequest::EndScope, &mut cache, &mut pins, &mut cas), RpcResponse::Ok));
        assert!(cache.peek_mesh(outer_h).is_some());
        assert!(cache.peek_mesh(inner_h).is_none());

        let underflow = dispatch_scoped(RpcRequest::EndScope, &mut cache, &mut pins, &mut cas);
        assert!(matches!(underflow, RpcResponse::Err { error } if error.code == "INVALID_SCOPE"));
    }

    #[test]
    fn panel_produced_inside_scope_survives_end_scope_while_mesh_evicts() {
        use crate::protocol::Overlay2DLayerRef;

        let mut cache = DaemonCache::new(DaemonCacheConfig { max_bytes: 1 });
        let mut pins = PinStack::new();
        let mut cas = CasWorkerClient::new("unused".into());

        assert!(matches!(dispatch_scoped(RpcRequest::BeginScope, &mut cache, &mut pins, &mut cas), RpcResponse::Ok));
        assert!(matches!(dispatch_scoped(RpcRequest::BeginScope, &mut cache, &mut pins, &mut cas), RpcResponse::Ok));

        let spec = PrimitiveSpec::Sphere { center: [0.; 3], radius: 1., u_segs: 8, v_segs: 4 };
        let RpcResponse::Handle { handle: mesh_h } =
            dispatch_scoped(RpcRequest::RegisterPrimitive { spec }, &mut cache, &mut pins, &mut cas)
        else {
            panic!("expected mesh handle");
        };
        let layer = Overlay2DLayerRef::default();
        let RpcResponse::Diagram { diagram: Diagram2DRef::Panel { id: panel_id, .. } } = dispatch_scoped(
            RpcRequest::Render2DOverlay { viewport_pt: [100.0, 80.0], layer },
            &mut cache,
            &mut pins,
            &mut cas,
        ) else {
            panic!("expected panel diagram");
        };
        let panel_h = GeomHandle(panel_id);
        pins.promote_to_root(panel_h, &mut cache);
        pins.promote_to_root(panel_h, &mut cache);
        assert_eq!(pins.scopes[0].len(), 1);

        assert!(matches!(dispatch_scoped(RpcRequest::EndScope, &mut cache, &mut pins, &mut cas), RpcResponse::Ok));
        assert!(cache.peek_mesh(mesh_h).is_none());
        assert!(cache.get_panel(panel_h).is_some());

        assert!(matches!(dispatch_scoped(RpcRequest::EndScope, &mut cache, &mut pins, &mut cas), RpcResponse::Ok));
        assert!(cache.get_panel(panel_h).is_some());

        assert!(matches!(dispatch_scoped(RpcRequest::EndSession, &mut cache, &mut pins, &mut cas), RpcResponse::Ok));
        assert!(cache.get_panel(panel_h).is_none());
    }
}
