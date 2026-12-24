use signal_hook::{
    consts::{SIGINT, SIGTERM},
    iterator::Signals,
};
use std::collections::HashMap;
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
use crate::dispatch::export::AnimOwnership;
use crate::dispatch::{dispatch_request, DaemonShared};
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
    shared: &DaemonShared,
    pin_stack: &mut PinStack,
    anim: &mut AnimOwnership,
) -> RpcResponse {
    match req {
        RpcRequest::BeginScope => {
            pin_stack.push();
            RpcResponse::Ok
        }
        RpcRequest::EndScope { transfer } => {
            let mut cache = shared.cache.lock().unwrap();
            match pin_stack.pop(&mut cache, &transfer) {
                Ok(()) => RpcResponse::Ok,
                Err(error) => RpcResponse::Err { error },
            }
        }
        RpcRequest::EndSession => {
            anim.abort_owned(&shared.anims);
            let mut cache = shared.cache.lock().unwrap();
            pin_stack.release_all(&mut cache);
            RpcResponse::Ok
        }
        mut other => {
            if let Err(error) = crate::dispatch::handles::request(&mut other, &mut |lease| {
                *lease = pin_stack.resolve(*lease)?;
                Ok(())
            }) {
                return RpcResponse::Err { error };
            }
            let mut resp = dispatch_request(other, shared, pin_stack.top_mut(), anim);
            let mut cache = shared.cache.lock().unwrap();
            if let Err(error) = crate::dispatch::handles::response(&mut resp, &mut |resource| {
                *resource = pin_stack.issue(*resource, &mut cache);
                Ok(())
            }) {
                return RpcResponse::Err { error };
            }
            resp
        }
    }
}

fn handle_client(mut stream: impl Read + Write, shared: &DaemonShared) {
    let mut pin_stack = PinStack::new();
    let mut anim = AnimOwnership::default();

    while let Ok(Some(payload)) = read_frame(&mut stream) {
        let profile = std::env::var_os("MATHDRAW_PROFILE").is_some();
        let start = std::time::Instant::now();
        let decoded = rmp_serde::from_slice::<RpcRequest>(&payload);
        let decode = start.elapsed().as_micros();
        let stage = decoded.as_ref().map_or("invalid", stage);
        let resp = match decoded {
            Ok(req) => dispatch_scoped(req, shared, &mut pin_stack, &mut anim),
            Err(e) => RpcResponse::Err { error: EngineError::new("DECODE_ERROR", e.to_string()) },
        };
        if profile {
            let (root, local) = pin_stack.counts();
            shared.cache.lock().unwrap().profile_residency(root, local);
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

    // Always abort any unfinished animation stream owned by this connection and unpin handles.
    anim.abort_owned(&shared.anims);
    let mut cache = shared.cache.lock().unwrap();
    pin_stack.release_all(&mut cache);
    if std::env::var_os("MATHDRAW_PROFILE").is_some() {
        cache.profile_residency(0, 0);
    }
}

#[derive(Default)]
struct Shutdown {
    requested: bool,
    next_conn_id: u64,
    active: HashMap<u64, UnixStream>,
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
        for (_, stream) in guard.active.drain() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        drop(guard);
        let _ = UnixStream::connect(wake);
    });
    Ok(state)
}

/// Binds a local Unix Domain Socket and serves concurrent MessagePack RPC sessions.
pub fn serve_unix_socket(
    socket_path: &Path,
    cache: DaemonCache,
    cas_timeout: Duration,
    adapter: Option<PathBuf>,
) -> io::Result<()> {
    let worker = std::env::current_exe()?.with_file_name("mathdraw-cas-worker");
    let mut cas_client = CasWorkerClient::with_timeout(worker, cas_timeout);
    if let Some(path) = adapter {
        cas_client.attach(CasWorkerClient::with_timeout(path, cas_timeout));
    }
    let shared = Arc::new(DaemonShared::new(cache, cas_client));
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
        let conn_id = {
            let mut guard = shutdown.lock().unwrap();
            if guard.requested {
                break;
            }
            guard.next_conn_id += 1;
            let id = guard.next_conn_id;
            if let Ok(cloned) = stream.try_clone() {
                guard.active.insert(id, cloned);
            }
            id
        };
        let shared_ref = Arc::clone(&shared);
        let shutdown_ref = Arc::clone(&shutdown);
        std::thread::spawn(move || {
            handle_client(stream, &shared_ref);
            shutdown_ref.lock().unwrap().active.remove(&conn_id);
        });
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

    fn test_shared(config: DaemonCacheConfig) -> DaemonShared {
        DaemonShared::new(DaemonCache::new(config), CasWorkerClient::new("unused".into()))
    }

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
        let shared = test_shared(DaemonCacheConfig { max_bytes: 1 });
        handle_client(&mut stream, &shared);
        stream.set_position(request_size);
        let response = read_frame(&mut stream).unwrap().unwrap();
        assert!(matches!(rmp_serde::from_slice::<RpcResponse>(&response), Ok(RpcResponse::Handle { .. })));
        assert_eq!(shared.cache.lock().unwrap().total_bytes(), 0);
    }

    fn sphere() -> RpcRequest {
        RpcRequest::RegisterPrimitive {
            spec: PrimitiveSpec::Sphere { center: [0.; 3], radius: 1., u_segs: 8, v_segs: 4 },
        }
    }

    fn register(pins: &mut PinStack, shared: &DaemonShared) -> mathdraw_core::GeomHandle {
        let mut anim = AnimOwnership::default();
        let RpcResponse::Handle { handle } = dispatch_scoped(sphere(), shared, pins, &mut anim) else {
            panic!("expected a resource lease");
        };
        handle
    }

    #[test]
    fn cached_geometry_cannot_revive_an_expired_lease() {
        let shared = test_shared(DaemonCacheConfig::default());
        let mut pins = PinStack::new();
        pins.push();
        let old = register(&mut pins, &shared);
        let resource = pins.resolve(old).unwrap();
        pins.pop(&mut shared.cache.lock().unwrap(), &[]).unwrap();
        let new = register(&mut pins, &shared);
        assert_ne!(old, new);
        assert_eq!(pins.resolve(new).unwrap(), resource);
        assert!(pins.resolve(old).is_err());
        let req = RpcRequest::BoundingBox { target: mathdraw_core::GeomInput::Handle(old) };
        let mut anim = AnimOwnership::default();
        assert!(matches!(dispatch_scoped(req, &shared, &mut pins, &mut anim), RpcResponse::Err { error }
            if error.code == "INVALID_HANDLE"));
        pins.release_all(&mut shared.cache.lock().unwrap());
        assert!(pins.resolve(new).is_err());
    }

    #[test]
    fn transfer_is_atomic_and_goes_only_one_scope_up() {
        let shared = test_shared(DaemonCacheConfig::default());
        let mut pins = PinStack::new();
        pins.push();
        pins.push();
        let valid = register(&mut pins, &shared);
        assert!(pins.pop(&mut shared.cache.lock().unwrap(), &[valid, mathdraw_core::GeomHandle(0)]).is_err());
        assert!(pins.resolve(valid).is_err());
        pins.push();
        let one_level = register(&mut pins, &shared);
        pins.pop(&mut shared.cache.lock().unwrap(), &[one_level]).unwrap();
        assert!(pins.resolve(one_level).is_ok());
        assert_eq!(pins.counts(), (0, 1));
        pins.pop(&mut shared.cache.lock().unwrap(), &[]).unwrap();
        assert!(pins.resolve(one_level).is_err());
        assert!(pins.pop(&mut shared.cache.lock().unwrap(), &[]).is_err());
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
                        dash_offset_pt: 0.0,
                    },
                }],
                ..Default::default()
            },
        }
    }

    fn begin_anim_req(path: &Path, frame_count: u32) -> RpcRequest {
        RpcRequest::BeginAnim {
            path: path.to_str().unwrap().to_string(),
            frame_count,
            fps_num: 30,
            fps_den: 1,
            coord_mode: crate::protocol::RpcCoordMode::I32PlanarDelta,
            coord_scale: 128.0,
            playback_mode: crate::protocol::RpcPlaybackMode::Loop,
            export_policy: crate::protocol::RpcExportPolicy::VectorOnly,
            background: mathdraw_core::ColorRgba::rgb(1.0, 1.0, 1.0),
            gop_size: 0,
            predictive_paths: false,
        }
    }

    #[test]
    fn require_protocol_v11_accepts_and_v10_rejects() {
        let shared = test_shared(DaemonCacheConfig::default());
        let mut pins = PinStack::new();
        let mut anim = AnimOwnership::default();

        assert!(matches!(
            dispatch_scoped(RpcRequest::RequireProtocol { version: 10 }, &shared, &mut pins, &mut anim),
            RpcResponse::Err { error } if error.code == "PROTOCOL_MISMATCH"
        ));
        assert!(matches!(
            dispatch_scoped(RpcRequest::RequireProtocol { version: 11 }, &shared, &mut pins, &mut anim),
            RpcResponse::Ok
        ));
    }

    #[test]
    fn register_revolve_cache_isolates_cap_ends() {
        let shared = test_shared(DaemonCacheConfig::default());
        let mut pins = PinStack::new();
        let mut anim = AnimOwnership::default();
        let prof = vec![[1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
        let open = RpcRequest::RegisterRevolve {
            profile_rz: prof.clone(),
            angle_range: (0.0, std::f64::consts::PI),
            u_segs: 12,
            opts: mathdraw_core::RevolveSpec { clamp_full_turn: true, closed_v: true, cap_ends: false },
        };
        let capped = RpcRequest::RegisterRevolve {
            profile_rz: prof,
            angle_range: (0.0, std::f64::consts::PI),
            u_segs: 12,
            opts: mathdraw_core::RevolveSpec { clamp_full_turn: true, closed_v: true, cap_ends: true },
        };
        let RpcResponse::Handle { handle: h_open } = dispatch_scoped(open, &shared, &mut pins, &mut anim) else {
            panic!("expected open revolve handle");
        };
        let RpcResponse::Handle { handle: h_cap } = dispatch_scoped(capped, &shared, &mut pins, &mut anim) else {
            panic!("expected capped revolve handle");
        };
        assert_ne!(h_open, h_cap, "cap_ends must participate in RegisterRevolve cache key");
    }

    #[test]
    fn anim_rpc_roundtrip_and_scoped_frame_push() {
        let dir = tempfile::tempdir().unwrap();
        let out_path = dir.path().join("rpc_roundtrip.mdva");
        let shared = test_shared(DaemonCacheConfig::default());
        let mut pins = PinStack::new();
        let mut anim = AnimOwnership::default();

        let RpcResponse::AnimSession { anim_id } =
            dispatch_scoped(begin_anim_req(&out_path, 3), &shared, &mut pins, &mut anim)
        else {
            panic!("expected AnimSession");
        };

        // Concurrent BeginAnim on same connection must be rejected with ANIM_IN_PROGRESS.
        assert!(matches!(
            dispatch_scoped(begin_anim_req(&dir.path().join("other.mdva"), 1), &shared, &mut pins, &mut anim),
            RpcResponse::Err { error } if error.code == "ANIM_IN_PROGRESS"
        ));

        for idx in 0..3u32 {
            assert!(matches!(dispatch_scoped(RpcRequest::BeginScope, &shared, &mut pins, &mut anim), RpcResponse::Ok));
            let RpcResponse::Diagram { diagram } =
                dispatch_scoped(overlay_req(idx as f64 * 5.0), &shared, &mut pins, &mut anim)
            else {
                panic!("expected Diagram");
            };
            assert!(matches!(
                dispatch_scoped(
                    RpcRequest::PushAnimFrame { anim_id, frame_idx: idx, diagram },
                    &shared,
                    &mut pins,
                    &mut anim
                ),
                RpcResponse::Ok
            ));
            assert!(matches!(
                dispatch_scoped(RpcRequest::EndScope { transfer: vec![] }, &shared, &mut pins, &mut anim),
                RpcResponse::Ok
            ));
        }

        let RpcResponse::AnimReport { report } =
            dispatch_scoped(RpcRequest::FinishAnim { anim_id }, &shared, &mut pins, &mut anim)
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
    fn concurrent_out_of_order_anim_frames_produce_identical_mdva() {
        let dir = tempfile::tempdir().unwrap();
        let seq_path = dir.path().join("seq.mdva");
        let par_path = dir.path().join("par.mdva");
        let shared = Arc::new(test_shared(DaemonCacheConfig::default()));

        // Sequential reference
        {
            let mut pins = PinStack::new();
            let mut anim = AnimOwnership::default();
            let RpcResponse::AnimSession { anim_id } =
                dispatch_scoped(begin_anim_req(&seq_path, 4), &shared, &mut pins, &mut anim)
            else {
                panic!("expected AnimSession");
            };
            for idx in 0..4u32 {
                let RpcResponse::Diagram { diagram } =
                    dispatch_scoped(overlay_req(idx as f64 * 7.0), &shared, &mut pins, &mut anim)
                else {
                    panic!("expected Diagram");
                };
                assert!(matches!(
                    dispatch_scoped(
                        RpcRequest::PushAnimFrame { anim_id, frame_idx: idx, diagram },
                        &shared,
                        &mut pins,
                        &mut anim
                    ),
                    RpcResponse::Ok
                ));
            }
            assert!(matches!(
                dispatch_scoped(RpcRequest::FinishAnim { anim_id }, &shared, &mut pins, &mut anim),
                RpcResponse::AnimReport { .. }
            ));
            pins.release_all(&mut shared.cache.lock().unwrap());
        }

        // Concurrent out-of-order submission across 4 separate worker connections
        let mut main_pins = PinStack::new();
        let mut main_anim = AnimOwnership::default();
        let RpcResponse::AnimSession { anim_id } =
            dispatch_scoped(begin_anim_req(&par_path, 4), &shared, &mut main_pins, &mut main_anim)
        else {
            panic!("expected AnimSession");
        };
        let order = [3u32, 1, 0, 2];
        std::thread::scope(|s| {
            for &idx in &order {
                let sh = Arc::clone(&shared);
                s.spawn(move || {
                    let mut w_pins = PinStack::new();
                    let mut w_anim = AnimOwnership::default();
                    let RpcResponse::Diagram { diagram } =
                        dispatch_scoped(overlay_req(idx as f64 * 7.0), &sh, &mut w_pins, &mut w_anim)
                    else {
                        panic!("expected Diagram");
                    };
                    assert!(matches!(
                        dispatch_scoped(
                            RpcRequest::PushAnimFrame { anim_id, frame_idx: idx, diagram },
                            &sh,
                            &mut w_pins,
                            &mut w_anim
                        ),
                        RpcResponse::Ok
                    ));
                    w_pins.release_all(&mut sh.cache.lock().unwrap());
                });
            }
        });
        assert!(matches!(
            dispatch_scoped(RpcRequest::FinishAnim { anim_id }, &shared, &mut main_pins, &mut main_anim),
            RpcResponse::AnimReport { .. }
        ));
        assert_eq!(std::fs::read(&seq_path).unwrap(), std::fs::read(&par_path).unwrap());
    }

    #[test]
    fn update_mesh_vertices_rpc_roundtrip() {
        let shared = test_shared(DaemonCacheConfig::default());
        let mut pins = PinStack::new();
        let mut anim = AnimOwnership::default();
        let verts = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let faces = vec![vec![0, 1, 2]];
        let RpcResponse::Handle { handle: base } =
            dispatch_scoped(RpcRequest::RegisterPolyhedron { vertices: verts, faces }, &shared, &mut pins, &mut anim)
        else {
            panic!("expected base handle");
        };
        let shifted = vec![[1.0, 0.0, 0.0], [3.0, 0.0, 0.0], [1.0, 2.0, 0.0]];
        let colors = vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let RpcResponse::Handle { handle: updated } = dispatch_scoped(
            RpcRequest::UpdateMeshVertices {
                target: mathdraw_core::GeomInput::Handle(base),
                positions: shifted,
                vertex_colors: Some(colors),
            },
            &shared,
            &mut pins,
            &mut anim,
        ) else {
            panic!("expected updated handle");
        };
        let RpcResponse::BBox { min, max } = dispatch_scoped(
            RpcRequest::BoundingBox { target: mathdraw_core::GeomInput::Handle(updated) },
            &shared,
            &mut pins,
            &mut anim,
        ) else {
            panic!("expected bbox");
        };
        assert_eq!(min, [1.0, 0.0, 0.0]);
        assert_eq!(max, [3.0, 2.0, 0.0]);
    }

    #[test]
    fn anim_rpc_abort_and_disconnect_preserve_existing_target() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("existing.mdva");
        std::fs::write(&target, b"SENTINEL-GOOD-FILE").unwrap();

        // 1. Explicit AbortAnim leaves target intact and cleans temp files.
        {
            let shared = test_shared(DaemonCacheConfig::default());
            let mut pins = PinStack::new();
            let mut anim = AnimOwnership::default();
            let RpcResponse::AnimSession { anim_id } =
                dispatch_scoped(begin_anim_req(&target, 2), &shared, &mut pins, &mut anim)
            else {
                panic!("expected AnimSession");
            };
            assert!(matches!(
                dispatch_scoped(RpcRequest::AbortAnim { anim_id }, &shared, &mut pins, &mut anim),
                RpcResponse::Ok
            ));
        }
        assert_eq!(std::fs::read(&target).unwrap(), b"SENTINEL-GOOD-FILE");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

        // 2. Abrupt EOF disconnect mid-stream leaves target intact and removes temp files.
        let mut frames = Vec::new();
        write_rpc_frame(&mut frames, &begin_anim_req(&target, 5));
        let mut stream = io::Cursor::new(frames);
        let shared = test_shared(DaemonCacheConfig::default());
        handle_client(&mut stream, &shared);
        assert_eq!(std::fs::read(&target).unwrap(), b"SENTINEL-GOOD-FILE");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn field3_implicit_and_sdf3_rpc_roundtrip() {
        let shared = DaemonShared::new(
            DaemonCache::new(crate::cache::DaemonCacheConfig::default()),
            CasWorkerClient::new(std::path::PathBuf::from("/nonexistent")),
        );
        let mut pins = PinStack::new();
        let mut anim = AnimOwnership::default();
        let spec = mathdraw_core::Field3Spec { nx: 12, ny: 12, nz: 12, min: [-1.1; 3], max: [1.1; 3] };
        let RpcResponse::Handle { handle: sphere_h } = dispatch_scoped(
            RpcRequest::MeshFromImplicit {
                eq: "x^2 + y^2 + z^2 - 0.7^2".into(),
                spec,
                level: 0.0,
                boundary: mathdraw_core::FieldBoundaryMode::Open,
                project_steps: 2,
            },
            &shared,
            &mut pins,
            &mut anim,
        ) else {
            panic!("expected MeshFromImplicit handle");
        };
        let RpcResponse::SignedDistances { distances_le } = dispatch_scoped(
            RpcRequest::MeshSignedDistance3D {
                target: mathdraw_core::GeomInput::Handle(sphere_h),
                sign_mode: mathdraw_core::SdfSignMode::WindingNumber,
                query: crate::protocol::SdfQuery3D::Grid { spec },
            },
            &shared,
            &mut pins,
            &mut anim,
        ) else {
            panic!("expected SignedDistances");
        };
        assert_eq!(distances_le.len(), 12 * 12 * 12 * 8);
        let RpcResponse::Handle { handle: rebuilt_h } = dispatch_scoped(
            RpcRequest::MeshFromField3D {
                spec,
                level: 0.0,
                boundary: mathdraw_core::FieldBoundaryMode::CapBox,
                values_le: distances_le,
            },
            &shared,
            &mut pins,
            &mut anim,
        ) else {
            panic!("expected MeshFromField3D handle");
        };
        assert_ne!(rebuilt_h, sphere_h);
    }
}
