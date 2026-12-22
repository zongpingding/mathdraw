use signal_hook::{
    consts::{SIGINT, SIGTERM},
    iterator::Signals,
};
use std::io::{self, Read, Write};
use std::os::unix::{
    fs::MetadataExt,
    net::{UnixListener, UnixStream},
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mathdraw_cas_worker::CasWorkerClient;

use crate::cache::DaemonCache;
use crate::dispatch::dispatch_request;
use crate::protocol::{EngineError, RpcRequest, RpcResponse};
use crate::scopes::PinStack;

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
    if bytes.len() > 256 * 1024 * 1024 {
        return write_frame(
            stream,
            &RpcResponse::Err { error: EngineError::new("RPC_LIMIT", "response exceeds 256 MiB") },
        );
    }
    let len = (bytes.len() as u32).to_be_bytes();
    stream.write_all(&len)?;
    stream.write_all(&bytes)?;
    stream.flush()
}

fn stage(req: &RpcRequest) -> &'static str {
    use RpcRequest::*;
    match req {
        RequireProtocol { .. } | BeginScope | EndScope { .. } | EndSession => "session",
        FormulaAsset { .. }
        | ShapeText { .. }
        | BuildPositionedGlyphRun { .. }
        | GetGlyphOutline { .. }
        | GetGlyphRunItems { .. }
        | GetRunOutlines { .. }
        | BuildGlyphRunAsset { .. } => "text",
        WrapWith { .. } => "wrap",
        ImportAsset { .. }
        | ImportPdfDoc { .. }
        | ExtractPdfPage { .. }
        | BuildPath2D { .. }
        | ParseSvgPath { .. }
        | BuildPixelAsset(_) => "asset",
        MeasureScene { .. }
        | MeasurePreparedFrame { .. }
        | RenderPreparedFrame { .. }
        | Render2DOverlay { .. }
        | TransformBox { .. }
        | StackBoxes { .. }
        | RenderWith { .. }
        | UnwrapItems { .. } => "render",
        ExportPdf { .. }
        | ExportSvg { .. }
        | ExportGlb { .. }
        | BeginAnim { .. }
        | PushAnimFrame { .. }
        | FinishAnim { .. }
        | AbortAnim { .. } => "export",
        _ => "geometry",
    }
}

fn dispatch_scoped(
    req: RpcRequest,
    cache: &mut DaemonCache,
    pin_stack: &mut PinStack,
    cas_client: &mut CasWorkerClient,
    anim: &mut crate::dispatch::export::AnimSessionState,
) -> RpcResponse {
    match req {
        RpcRequest::BeginScope => {
            pin_stack.push();
            RpcResponse::Ok
        }
        RpcRequest::EndScope { transfer } => match pin_stack.pop(cache, &transfer) {
            Ok(()) => RpcResponse::Ok,
            Err(error) => RpcResponse::Err { error },
        },
        RpcRequest::EndSession => {
            anim.abort_active();
            pin_stack.release_all(cache);
            RpcResponse::Ok
        }
        mut other => {
            if let Err(error) = crate::dispatch::handles::request(&mut other, &mut |lease| {
                *lease = pin_stack.resolve(*lease)?;
                Ok(())
            }) {
                return RpcResponse::Err { error };
            }
            let mut resp = dispatch_request(other, cache, pin_stack.top_mut(), cas_client, anim);
            if let Err(error) = crate::dispatch::handles::response(&mut resp, &mut |resource| {
                *resource = pin_stack.issue(*resource, cache);
                Ok(())
            }) {
                return RpcResponse::Err { error };
            }
            resp
        }
    }
}

fn handle_client(mut stream: impl Read + Write, cache: &mut DaemonCache, cas_client: &mut CasWorkerClient) {
    let mut pin_stack = PinStack::new();
    let mut anim = crate::dispatch::export::AnimSessionState::default();

    while let Ok(Some(payload)) = read_frame(&mut stream) {
        let profile = std::env::var_os("MATHDRAW_PROFILE").is_some();
        let start = std::time::Instant::now();
        let decoded = rmp_serde::from_slice::<RpcRequest>(&payload);
        let decode = start.elapsed().as_micros();
        let stage = decoded.as_ref().map_or("invalid", stage);
        let resp = match decoded {
            Ok(req) => dispatch_scoped(req, cache, &mut pin_stack, cas_client, &mut anim),
            Err(e) => RpcResponse::Err { error: EngineError::new("DECODE_ERROR", e.to_string()) },
        };
        if profile {
            let (root, local) = pin_stack.counts();
            cache.profile_residency(root, local);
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

    // Always abort any unfinished animation stream and unpin handles on disconnect.
    anim.abort_active();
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

    fn sphere() -> RpcRequest {
        RpcRequest::RegisterPrimitive {
            spec: PrimitiveSpec::Sphere { center: [0.; 3], radius: 1., u_segs: 8, v_segs: 4 },
        }
    }

    fn register(pins: &mut PinStack, cache: &mut DaemonCache, cas: &mut CasWorkerClient) -> mathdraw_core::GeomHandle {
        let mut anim = crate::dispatch::export::AnimSessionState::default();
        let RpcResponse::Handle { handle } = dispatch_scoped(sphere(), cache, pins, cas, &mut anim) else {
            panic!("expected a resource lease");
        };
        handle
    }

    #[test]
    fn cached_geometry_cannot_revive_an_expired_lease() {
        let mut cache = DaemonCache::new(DaemonCacheConfig::default());
        let mut pins = PinStack::new();
        let mut cas = CasWorkerClient::new("unused".into());
        pins.push();
        let old = register(&mut pins, &mut cache, &mut cas);
        let resource = pins.resolve(old).unwrap();
        pins.pop(&mut cache, &[]).unwrap();
        let new = register(&mut pins, &mut cache, &mut cas);
        assert_ne!(old, new);
        assert_eq!(pins.resolve(new).unwrap(), resource);
        assert!(pins.resolve(old).is_err());
        let req = RpcRequest::BoundingBox { target: mathdraw_core::GeomInput::Handle(old) };
        let mut anim = crate::dispatch::export::AnimSessionState::default();
        assert!(matches!(dispatch_scoped(req, &mut cache, &mut pins, &mut cas, &mut anim), RpcResponse::Err { error }
            if error.code == "INVALID_HANDLE"));
        pins.release_all(&mut cache);
        assert!(pins.resolve(new).is_err());
    }

    #[test]
    fn transfer_is_atomic_and_goes_only_one_scope_up() {
        let mut cache = DaemonCache::new(DaemonCacheConfig::default());
        let mut pins = PinStack::new();
        let mut cas = CasWorkerClient::new("unused".into());
        pins.push();
        pins.push();
        let valid = register(&mut pins, &mut cache, &mut cas);
        assert!(pins.pop(&mut cache, &[valid, mathdraw_core::GeomHandle(0)]).is_err());
        assert!(pins.resolve(valid).is_err());
        pins.push();
        let one_level = register(&mut pins, &mut cache, &mut cas);
        pins.pop(&mut cache, &[one_level]).unwrap();
        assert!(pins.resolve(one_level).is_ok());
        assert_eq!(pins.counts(), (0, 1));
        pins.pop(&mut cache, &[]).unwrap();
        assert!(pins.resolve(one_level).is_err());
        assert!(pins.pop(&mut cache, &[]).is_err());
    }

    fn write_rpc_frame(buf: &mut Vec<u8>, req: &RpcRequest) {
        let payload = rmp_serde::to_vec_named(req).unwrap();
        buf.write_all(&(payload.len() as u32).to_be_bytes()).unwrap();
        buf.write_all(&payload).unwrap();
    }

    fn overlay_req(dx: f64) -> RpcRequest {
        RpcRequest::Render2DOverlay {
            viewport_pt: [120.0, 80.0],
            layer: crate::protocol::Overlay2DLayerRef {
                nodes: vec![crate::protocol::OverlayNodeRef::Path {
                    item: mathdraw_core::Path2DItem {
                        cmds: vec![
                            mathdraw_core::PathCmd::MoveTo { x: 10.0 + dx, y: 10.0 },
                            mathdraw_core::PathCmd::LineTo { x: 60.0 + dx, y: 10.0 },
                            mathdraw_core::PathCmd::LineTo { x: 35.0 + dx, y: 60.0 },
                            mathdraw_core::PathCmd::Close,
                        ],
                        fill: Some(mathdraw_core::ColorRgba::rgb(0.2, 0.4, 0.8)),
                        fill_rule: mathdraw_core::FillRule::NonZero,
                        stroke: None,
                    },
                }],
                ..Default::default()
            },
        }
    }

    #[test]
    fn require_protocol_v7_accepts_and_v6_rejects() {
        let mut cache = DaemonCache::new(DaemonCacheConfig::default());
        let mut pins = PinStack::new();
        let mut cas = CasWorkerClient::new("unused".into());
        let mut anim = crate::dispatch::export::AnimSessionState::default();

        assert!(matches!(
            dispatch_scoped(RpcRequest::RequireProtocol { version: 6 }, &mut cache, &mut pins, &mut cas, &mut anim),
            RpcResponse::Err { error } if error.code == "PROTOCOL_MISMATCH"
        ));
        assert!(matches!(
            dispatch_scoped(RpcRequest::RequireProtocol { version: 8 }, &mut cache, &mut pins, &mut cas, &mut anim),
            RpcResponse::Ok
        ));
    }

    #[test]
    fn anim_rpc_roundtrip_and_scoped_frame_push() {
        let dir = tempfile::tempdir().unwrap();
        let out_path = dir.path().join("rpc_roundtrip.mdva");
        let mut cache = DaemonCache::new(DaemonCacheConfig::default());
        let mut pins = PinStack::new();
        let mut cas = CasWorkerClient::new("unused".into());
        let mut anim = crate::dispatch::export::AnimSessionState::default();

        let RpcResponse::AnimSession { anim_id } = dispatch_scoped(
            RpcRequest::BeginAnim {
                path: out_path.to_str().unwrap().to_string(),
                frame_count: 3,
                fps_num: 30,
                fps_den: 1,
                coord_mode: crate::protocol::RpcCoordMode::I32PlanarDelta,
                coord_scale: 128.0,
                playback_mode: crate::protocol::RpcPlaybackMode::Loop,
                export_policy: crate::protocol::RpcExportPolicy::VectorOnly,
                background: mathdraw_core::ColorRgba::rgb(1.0, 1.0, 1.0),
                gop_size: 0,
                predictive_paths: false,
            },
            &mut cache,
            &mut pins,
            &mut cas,
            &mut anim,
        ) else {
            panic!("expected AnimSession");
        };

        // Concurrent BeginAnim on same connection must be rejected with ANIM_IN_PROGRESS.
        assert!(matches!(
            dispatch_scoped(
                RpcRequest::BeginAnim {
                    path: dir.path().join("other.mdva").to_str().unwrap().to_string(),
                    frame_count: 1,
                    fps_num: 30,
                    fps_den: 1,
                    coord_mode: crate::protocol::RpcCoordMode::I32PlanarDelta,
                    coord_scale: 128.0,
                    playback_mode: crate::protocol::RpcPlaybackMode::Loop,
                    export_policy: crate::protocol::RpcExportPolicy::VectorOnly,
                    background: mathdraw_core::ColorRgba::rgb(1.0, 1.0, 1.0),
                gop_size: 0,
                predictive_paths: false,
                },
                &mut cache,
                &mut pins,
                &mut cas,
                &mut anim,
            ),
            RpcResponse::Err { error } if error.code == "ANIM_IN_PROGRESS"
        ));

        for idx in 0..3u32 {
            assert!(matches!(
                dispatch_scoped(RpcRequest::BeginScope, &mut cache, &mut pins, &mut cas, &mut anim),
                RpcResponse::Ok
            ));
            let RpcResponse::Diagram { diagram } =
                dispatch_scoped(overlay_req(idx as f64 * 5.0), &mut cache, &mut pins, &mut cas, &mut anim)
            else {
                panic!("expected Diagram");
            };
            assert!(matches!(
                dispatch_scoped(
                    RpcRequest::PushAnimFrame { anim_id, frame_idx: idx, diagram },
                    &mut cache,
                    &mut pins,
                    &mut cas,
                    &mut anim,
                ),
                RpcResponse::Ok
            ));
            assert!(matches!(
                dispatch_scoped(RpcRequest::EndScope { transfer: vec![] }, &mut cache, &mut pins, &mut cas, &mut anim),
                RpcResponse::Ok
            ));
        }

        let RpcResponse::AnimReport { report } =
            dispatch_scoped(RpcRequest::FinishAnim { anim_id }, &mut cache, &mut pins, &mut cas, &mut anim)
        else {
            panic!("expected AnimReport");
        };
        assert_eq!(report.frame_count, 3);
        assert_eq!(report.width_pt, 148.0);
        assert_eq!(report.height_pt, 108.0);

        let bytes = std::fs::read(&out_path).unwrap();
        let reader = mathdraw_export::MdvaReader::open(&bytes, mathdraw_export::MdvaLimits::default()).unwrap();
        assert_eq!(reader.metadata().footer.frame_count, 3);
        for idx in 0..3u32 {
            let ops = reader.decode_frame(idx).unwrap();
            assert!(!ops.ops.is_empty());
        }
    }

    #[test]
    fn anim_rpc_abort_and_disconnect_preserve_existing_target() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("existing.mdva");
        std::fs::write(&target, b"SENTINEL-GOOD-FILE").unwrap();

        // 1. Explicit AbortAnim leaves target intact and cleans temp files.
        {
            let mut cache = DaemonCache::new(DaemonCacheConfig::default());
            let mut pins = PinStack::new();
            let mut cas = CasWorkerClient::new("unused".into());
            let mut anim = crate::dispatch::export::AnimSessionState::default();
            let RpcResponse::AnimSession { anim_id } = dispatch_scoped(
                RpcRequest::BeginAnim {
                    path: target.to_str().unwrap().to_string(),
                    frame_count: 2,
                    fps_num: 30,
                    fps_den: 1,
                    coord_mode: crate::protocol::RpcCoordMode::I32PlanarDelta,
                    coord_scale: 128.0,
                    playback_mode: crate::protocol::RpcPlaybackMode::Loop,
                    export_policy: crate::protocol::RpcExportPolicy::VectorOnly,
                    background: mathdraw_core::ColorRgba::rgb(1.0, 1.0, 1.0),
                    gop_size: 0,
                    predictive_paths: false,
                },
                &mut cache,
                &mut pins,
                &mut cas,
                &mut anim,
            ) else {
                panic!("expected AnimSession");
            };
            assert!(matches!(
                dispatch_scoped(RpcRequest::AbortAnim { anim_id }, &mut cache, &mut pins, &mut cas, &mut anim),
                RpcResponse::Ok
            ));
        }
        assert_eq!(std::fs::read(&target).unwrap(), b"SENTINEL-GOOD-FILE");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

        // 2. Abrupt EOF disconnect mid-stream leaves target intact and removes temp files.
        let mut frames = Vec::new();
        write_rpc_frame(
            &mut frames,
            &RpcRequest::BeginAnim {
                path: target.to_str().unwrap().to_string(),
                frame_count: 5,
                fps_num: 30,
                fps_den: 1,
                coord_mode: crate::protocol::RpcCoordMode::I32PlanarDelta,
                coord_scale: 128.0,
                playback_mode: crate::protocol::RpcPlaybackMode::Loop,
                export_policy: crate::protocol::RpcExportPolicy::VectorOnly,
                background: mathdraw_core::ColorRgba::rgb(1.0, 1.0, 1.0),
                gop_size: 0,
                predictive_paths: false,
            },
        );
        let mut stream = io::Cursor::new(frames);
        let mut cache = DaemonCache::new(DaemonCacheConfig::default());
        let mut cas = CasWorkerClient::new("unused".into());
        handle_client(&mut stream, &mut cache, &mut cas);
        assert_eq!(std::fs::read(&target).unwrap(), b"SENTINEL-GOOD-FILE");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
