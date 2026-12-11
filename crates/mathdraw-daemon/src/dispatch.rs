use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use glam::{DVec2, DVec3};
use mathdraw_cas_worker::{CasRequest, CasResponse, CasWorkerClient};
use mathdraw_core::{
    cut_by_plane, intersect_implicit_surfaces, sweep_profile, wrap_onto_cylinder, CameraSpec,
    ColorRgba, Curve3D, CutOptions, CylinderSpec, GeomHandle, GeomInput, GeometrySolver,
    LightingSpec, Polygon2D, PrimitiveSpec, Profile2D, Scene3D, SceneMesh, SceneWrappedPoly,
    SphereSpec, SsiConfig, SweepOptions, TriMesh3D, UVRect, WrapOptions,
};
use mathdraw_pdf::{write_vector_pdf, ViewportPanel};

use crate::cache::{hash_bytes, CachedCurveBranches, DaemonCache, OpCacheKey};
use crate::layout::{layout_diagram, measure_diagram};
use crate::protocol::{
    Diagram2DRef, EngineError, RpcCutOptions, RpcRequest, RpcResponse, RpcWrapOptions, Scene3DRef,
};

fn hash_serde<T: serde::Serialize>(val: &T) -> u64 {
    let bytes = rmp_serde::to_vec(val).unwrap_or_default();
    hash_bytes(&bytes)
}

fn build_primitive_mesh(spec: &PrimitiveSpec, host_id: u64) -> TriMesh3D {
    match spec {
        PrimitiveSpec::Cylinder {
            center,
            radius,
            z_min,
            z_max,
            u_segs,
            v_segs,
        } => TriMesh3D::cylinder(
            CylinderSpec {
                center: DVec3::from_array(*center),
                radius: *radius,
                z_min: *z_min,
                z_max: *z_max,
                u_segs: *u_segs,
                v_segs: *v_segs,
                capped: true,
            },
            host_id,
        ),
        PrimitiveSpec::Sphere {
            center,
            radius,
            u_segs,
            v_segs,
        } => TriMesh3D::sphere(SphereSpec {
            center: DVec3::from_array(*center),
            radius: *radius,
            u_segs: *u_segs,
            v_segs: *v_segs,
        }),
    }
}

/// Resolves a GeomInput into a cached handle and its content hash.
fn resolve_geom_input(
    input: &GeomInput,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> Result<(GeomHandle, u64), EngineError> {
    match input {
        GeomInput::Handle(h) => {
            let hash = cache
                .content_hash_of(*h)
                .ok_or_else(|| EngineError::new("INVALID_HANDLE", format!("unknown handle {}", h.0)))?;
            cache.pin_handle(*h, pins);
            Ok((*h, hash))
        }
        GeomInput::Inline(spec) => {
            let p_hash = hash_serde(spec);
            let key = OpCacheKey {
                op_name: "primitive",
                input_hashes: Vec::new(),
                params_hash: p_hash,
            };
            if let Some(cached) = cache.lookup_op(&key, pins) {
                return Ok((cached[0], p_hash));
            }
            let mesh = build_primitive_mesh(spec, p_hash);
            let h = cache.insert_mesh(mesh, p_hash, pins);
            cache.insert_op_result(key, vec![h]);
            Ok((h, p_hash))
        }
    }
}

fn handle_cut_by_plane(
    target: &GeomInput,
    plane: [f64; 4],
    solver: GeometrySolver,
    opts: RpcCutOptions,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    if matches!(solver, GeometrySolver::Manifold | GeometrySolver::Cgal) {
        return RpcResponse::Err {
            error: EngineError::new(
                "SOLVER_UNAVAILABLE",
                "only Auto and LightCut solvers are active in Phase 1",
            ),
        };
    }

    let (target_h, target_hash) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };

    let params_hash = hash_serde(&(plane, solver, opts));
    let key = OpCacheKey {
        op_name: "cut_by_plane",
        input_hashes: vec![target_hash],
        params_hash,
    };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::CutHandles {
            lower: cached[0],
            upper: cached[1],
        };
    }

    let Some(mesh) = cache.get_mesh(target_h).cloned() else {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_HANDLE", "target handle is not a mesh"),
        };
    };

    let cut = cut_by_plane(&mesh, plane, CutOptions { cut_cap: opts.cut_cap });
    let lower_hash = hash_serde(&(target_hash, params_hash, "lower"));
    let upper_hash = hash_serde(&(target_hash, params_hash, "upper"));
    let lower = cache.insert_mesh(cut.lower, lower_hash, pins);
    let upper = cache.insert_mesh(cut.upper, upper_hash, pins);
    cache.insert_op_result(key, vec![lower, upper]);
    RpcResponse::CutHandles { lower, upper }
}

fn handle_wrap_onto(
    host_input: &GeomInput,
    rect: UVRect,
    opts: RpcWrapOptions,
    path: &[[f64; 2]],
    fill_visible: ColorRgba,
    fill_hidden: Option<ColorRgba>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (host_h, host_hash) = match resolve_geom_input(host_input, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };

    let params_hash = hash_serde(&(rect, opts, path, fill_visible, fill_hidden));
    let key = OpCacheKey {
        op_name: "wrap_onto",
        input_hashes: vec![host_hash],
        params_hash,
    };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Handle { handle: cached[0] };
    }

    let host_meta = cache.get_mesh(host_h).and_then(|m| m.host.clone());
    let Some(host) = host_meta else {
        return RpcResponse::Err {
            error: EngineError::new("MISSING_HOST", "target mesh lacks ParametricHost metadata"),
        };
    };

    let poly = Polygon2D {
        exterior: path.iter().map(|p| DVec2::from_array(*p)).collect(),
    };
    let wrapped = wrap_onto_cylinder(
        &host,
        rect,
        WrapOptions {
            wrap_lift: opts.wrap_lift,
            max_subdiv_step: opts.max_subdiv_step,
        },
        &poly,
        fill_visible,
        fill_hidden,
    );
    let out_hash = hash_serde(&(host_hash, params_hash));
    let handle = cache.insert_wrapped(wrapped, out_hash, pins);
    cache.insert_op_result(key, vec![handle]);
    RpcResponse::Handle { handle }
}

fn handle_sweep(
    spine: &[[f64; 3]],
    profile: &Profile2D,
    opts: SweepOptions,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let params_hash = hash_serde(&(spine, profile, opts));
    let key = OpCacheKey {
        op_name: "sweep",
        input_hashes: Vec::new(),
        params_hash,
    };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Handle { handle: cached[0] };
    }

    let spine_pts: Vec<DVec3> = spine.iter().map(|p| DVec3::from_array(*p)).collect();
    let mesh = sweep_profile(&spine_pts, profile, opts);
    let handle = cache.insert_mesh(mesh, params_hash, pins);
    cache.insert_op_result(key, vec![handle]);
    RpcResponse::Handle { handle }
}

pub fn locate_cas_worker_binary() -> PathBuf {
    if let Ok(exe) = env::current_exe() {
        let sibling = exe.with_file_name("mathdraw-cas-worker");
        if sibling.exists() {
            return sibling;
        }
    }
    PathBuf::from("mathdraw-cas-worker")
}

fn handle_intersect_surfaces(
    eq1: &str,
    eq2: &str,
    bbox_min: [f64; 3],
    bbox_max: [f64; 3],
    grid_res: usize,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
    cas_client: &mut CasWorkerClient,
) -> RpcResponse {
    let params_hash = hash_serde(&(eq1, eq2, bbox_min, bbox_max, grid_res));
    let key = OpCacheKey {
        op_name: "intersect_surfaces",
        input_hashes: Vec::new(),
        params_hash,
    };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        if let Some(hit) = cache.get_curve_branches(cached[0]).cloned() {
            return RpcResponse::CurveBranches {
                branches: hit.branches,
                singularities: hit.singularities,
            };
        }
    }

    let cas_req = CasRequest::FindSsiSingularities {
        eq1: eq1.to_string(),
        eq2: eq2.to_string(),
    };
    let singularities = match cas_client.query_with_timeout(&cas_req) {
        Ok(CasResponse::Points { points }) => points,
        _ => Vec::new(),
    };

    let sing_vecs: Vec<DVec3> = singularities
        .iter()
        .map(|p| DVec3::from_array(*p))
        .collect();
    let cfg = SsiConfig {
        bbox_min: DVec3::from_array(bbox_min),
        bbox_max: DVec3::from_array(bbox_max),
        grid_res: grid_res.clamp(8, 64),
        ..SsiConfig::default()
    };

    match intersect_implicit_surfaces(eq1, eq2, &sing_vecs, cfg) {
        Ok(branches) => {
            let wire: Vec<Vec<[f64; 3]>> = branches
                .into_iter()
                .map(|b| b.into_iter().map(|p| p.to_array()).collect())
                .collect();
            let stored = CachedCurveBranches {
                branches: wire.clone(),
                singularities: singularities.clone(),
            };
            let handle = cache.insert_curve_branches(stored, params_hash, pins);
            cache.insert_op_result(key, vec![handle]);
            RpcResponse::CurveBranches {
                branches: wire,
                singularities,
            }
        }
        Err(msg) => RpcResponse::Err {
            error: EngineError::new("SSI_ERROR", msg),
        },
    }
}

fn build_scene_from_ref(
    scene_ref: &Scene3DRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> Result<(Scene3D, Vec<u64>), EngineError> {
    let mut input_hashes = Vec::new();
    let mut meshes = Vec::with_capacity(scene_ref.meshes.len());
    for sm in &scene_ref.meshes {
        let (h, hash) = resolve_geom_input(&sm.target, cache, pins)?;
        input_hashes.push(hash);
        let base_mesh = cache
            .get_mesh(h)
            .ok_or_else(|| EngineError::new("INVALID_HANDLE", "scene mesh handle missing"))?
            .clone();
        let delta = DVec3::from_array(sm.translate);
        let mesh = if delta.length_squared() > 0.0 {
            base_mesh.translate(delta)
        } else {
            base_mesh
        };
        meshes.push(SceneMesh {
            mesh,
            material: sm.material.clone(),
            silhouette_stroke: sm.silhouette_stroke.clone(),
        });
    }

    let mut wrapped_polys = Vec::with_capacity(scene_ref.wrapped_polys.len());
    for &wh in &scene_ref.wrapped_polys {
        let hash = cache
            .content_hash_of(wh)
            .ok_or_else(|| EngineError::new("INVALID_HANDLE", "wrapped poly handle missing"))?;
        cache.pin_handle(wh, pins);
        input_hashes.push(hash);
        let poly = cache
            .get_wrapped(wh)
            .ok_or_else(|| EngineError::new("INVALID_HANDLE", "handle is not a wrapped poly"))?
            .clone();
        wrapped_polys.push(SceneWrappedPoly { poly });
    }

    let curves = scene_ref
        .curves
        .iter()
        .map(|c| Curve3D {
            points: c.points.iter().map(|p| DVec3::from_array(*p)).collect(),
            visible_stroke: c.visible_stroke.clone(),
            hidden_stroke: c.hidden_stroke.clone(),
        })
        .collect();

    let scene = Scene3D {
        meshes,
        curves,
        wrapped_polys,
        lighting: LightingSpec {
            dir: DVec3::from_array(scene_ref.lighting.dir).normalize_or_zero(),
            ambient: scene_ref.lighting.ambient,
            diffuse: scene_ref.lighting.diffuse,
        },
        camera: CameraSpec::perspective(
            DVec3::from_array(scene_ref.camera.eye),
            DVec3::from_array(scene_ref.camera.target),
            scene_ref.camera.fov_y_deg,
        ),
    };
    Ok((scene, input_hashes))
}

fn handle_render_2d(
    viewport_pt: [f64; 2],
    scene_ref: &Scene3DRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (scene, input_hashes) = match build_scene_from_ref(scene_ref, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };

    let params_hash = hash_serde(&(viewport_pt, scene_ref));
    let key = OpCacheKey {
        op_name: "render_2d",
        input_hashes,
        params_hash,
    };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Diagram {
            diagram: Diagram2DRef::Panel {
                id: cached[0].0,
                width_pt: viewport_pt[0],
                height_pt: viewport_pt[1],
            },
        };
    }

    let rendered = scene.render_2d((viewport_pt[0], viewport_pt[1]));
    let handle = cache.insert_panel(rendered, params_hash, pins);
    cache.insert_op_result(key, vec![handle]);
    RpcResponse::Diagram {
        diagram: Diagram2DRef::Panel {
            id: handle.0,
            width_pt: viewport_pt[0],
            height_pt: viewport_pt[1],
        },
    }
}

fn handle_export_pdf(
    path: &str,
    diagram: &Diagram2DRef,
    cache: &mut DaemonCache,
) -> RpcResponse {
    let margin = 14.0_f64;
    let (content_w, content_h) = measure_diagram(diagram);
    let page_w = (content_w + 2.0 * margin) as f32;
    let page_h = (content_h + 2.0 * margin) as f32;

    let mut placed = Vec::new();
    layout_diagram(diagram, margin, margin, &mut placed);

    let mut owned_scenes = Vec::with_capacity(placed.len());
    for p in &placed {
        let Some(scene) = cache.get_panel(GeomHandle(p.id)).cloned() else {
            return RpcResponse::Err {
                error: EngineError::new("INVALID_PANEL", format!("missing panel handle {}", p.id)),
            };
        };
        owned_scenes.push((p.x_pt, p.y_pt, scene));
    }

    let panels: Vec<ViewportPanel<'_>> = owned_scenes
        .iter()
        .map(|(x, y, s)| ViewportPanel {
            offset_x_pt: *x,
            offset_y_pt: *y,
            scene: s,
        })
        .collect();

    let bytes = write_vector_pdf(page_w, page_h, &panels);
    let out_path = Path::new(path);
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() && fs::create_dir_all(parent).is_err() {
            return RpcResponse::Err {
                error: EngineError::new("IO_ERROR", "failed to create output directory"),
            };
        }
    }
    match fs::write(out_path, bytes) {
        Ok(()) => RpcResponse::Ok,
        Err(e) => RpcResponse::Err {
            error: EngineError::new("IO_ERROR", e.to_string()),
        },
    }
}

fn handle_register_primitive(
    spec: PrimitiveSpec,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    match resolve_geom_input(&GeomInput::Inline(spec), cache, pins) {
        Ok((handle, _)) => RpcResponse::Handle { handle },
        Err(error) => RpcResponse::Err { error },
    }
}

/// Dispatches a single RPC request against the shared DaemonCache and active session pins.
pub fn dispatch_request(
    req: RpcRequest,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
    cas_client: &mut CasWorkerClient,
) -> RpcResponse {
    match req {
        RpcRequest::RegisterPrimitive { spec } => handle_register_primitive(spec, cache, pins),
        RpcRequest::CutByPlane {
            target,
            plane,
            solver,
            opts,
        } => handle_cut_by_plane(&target, plane, solver, opts, cache, pins),
        RpcRequest::WrapOnto {
            host,
            rect,
            opts,
            path,
            fill_visible,
            fill_hidden,
        } => handle_wrap_onto(
            &host,
            rect,
            opts,
            &path,
            fill_visible,
            fill_hidden,
            cache,
            pins,
        ),
        RpcRequest::Sweep {
            spine,
            profile,
            opts,
        } => handle_sweep(&spine, &profile, opts, cache, pins),
        RpcRequest::IntersectSurfaces {
            eq1,
            eq2,
            bbox_min,
            bbox_max,
            grid_res,
        } => handle_intersect_surfaces(&eq1, &eq2, bbox_min, bbox_max, grid_res, cache, pins, cas_client),
        RpcRequest::Render2D { viewport_pt, scene } => {
            handle_render_2d(viewport_pt, &scene, cache, pins)
        }
        RpcRequest::ExportPdf { path, diagram, .. } => handle_export_pdf(&path, &diagram, cache),
        RpcRequest::EndSession => {
            cache.unpin_session(pins);
            RpcResponse::Ok
        }
    }
}
