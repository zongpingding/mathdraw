use crate::dispatch_p35::*;
use crate::dispatch_p39::{
    handle_apply_scalar_colormap, handle_bounding_box, handle_build_instanced_mesh, handle_build_path2d,
    handle_import_mesh3d, handle_parse_svg_path, handle_project_point, handle_register_cone, handle_register_extrude,
    handle_register_loft, handle_register_polyhedron, handle_register_revolve, handle_render_2d_overlay,
    handle_set_vertex_colors, resolve_curve_markers, resolve_markers_3d, resolve_overlay_layer,
};
use mathdraw_core::{Label3D, ParamSurfaceGrid, WrappedAsset3D, WrappedPolygon3D};
use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use glam::{DVec2, DVec3};
use mathdraw_cas_worker::{CasRequest, CasResponse, CasWorkerClient};
use mathdraw_core::{
    boolean_meshes_with_crease, cut_by_plane, intersect_implicit_surfaces, project_mesh_onto_plane,
    split_by_plane_manifold, sweep_profile_with_tangents, unwrap_uv_scene, wrap_onto_cylinder, BoolOp, CameraSpec,
    ColorRgba, Curve3D, CutOptions, CylinderSpec, DvisvgmProvider, FormulaProvider, GeomHandle, GeomInput,
    GeometrySolver, LightingSpec, Polygon2D, PrimitiveSpec, Profile2D, Scene3D, SceneMesh, SceneWrappedPoly,
    SphereSpec, SsiConfig, SweepOptions, TriMesh3D, UVRect, WrapOptions,
};
use mathdraw_export::{write_scene_glb, write_vector_pdf, write_vector_svg, ViewportPanel};

use crate::cache::{hash_bytes, CachedCurveBranches, DaemonCache, OpCacheKey};
use crate::layout::{layout_diagram, measure_diagram};
use crate::protocol::{
    Curve3DRef, Diagram2DRef, EngineError, RpcCutOptions, RpcRequest, RpcResponse, RpcWrapOptions, Scene3DRef,
};

fn hash_serde<T: serde::Serialize>(val: &T) -> u64 {
    let bytes = rmp_serde::to_vec(val).unwrap_or_default();
    hash_bytes(&bytes)
}

fn build_primitive_mesh(spec: &PrimitiveSpec, host_id: u64) -> TriMesh3D {
    match spec {
        PrimitiveSpec::Cylinder { center, radius, z_min, z_max, u_segs, v_segs, capped } => TriMesh3D::cylinder(
            CylinderSpec {
                center: DVec3::from_array(*center),
                radius: *radius,
                z_min: *z_min,
                z_max: *z_max,
                u_segs: *u_segs,
                v_segs: *v_segs,
                capped: *capped,
            },
            host_id,
        ),
        PrimitiveSpec::Sphere { center, radius, u_segs, v_segs } => TriMesh3D::sphere_with_host(
            SphereSpec { center: DVec3::from_array(*center), radius: *radius, u_segs: *u_segs, v_segs: *v_segs },
            host_id,
        ),
    }
}

/// Resolves a GeomInput into a cached handle and its content hash.
pub(crate) fn resolve_geom_input(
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
            let key = OpCacheKey { op_name: "primitive", input_hashes: Vec::new(), params_hash: p_hash };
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

fn write_output_bytes(path: &str, bytes: &[u8]) -> RpcResponse {
    let out_path = Path::new(path);
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() && fs::create_dir_all(parent).is_err() {
            return RpcResponse::Err { error: EngineError::new("IO_ERROR", "failed to create output directory") };
        }
    }
    match fs::write(out_path, bytes) {
        Ok(()) => RpcResponse::Ok,
        Err(e) => RpcResponse::Err { error: EngineError::new("IO_ERROR", e.to_string()) },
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
    if solver == GeometrySolver::Cgal {
        return RpcResponse::Err {
            error: EngineError::new("SOLVER_UNAVAILABLE", "CGAL backend is reserved and not compiled into this binary"),
        };
    }

    let (target_h, target_hash) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };

    let Some(plane) = mathdraw_core::geometry::clip::normalized_plane(plane) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_PLANE", "expected finite nonzero plane normal") };
    };
    let params_hash = hash_serde(&(plane, solver, opts));
    let key = OpCacheKey { op_name: "cut_by_plane", input_hashes: vec![target_hash], params_hash };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::CutHandles { lower: cached[0], upper: cached[1] };
    }

    let Some(mesh) = cache.get_mesh(target_h) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "target handle is not a mesh") };
    };

    let (lower_mesh, upper_mesh) = if solver == GeometrySolver::Manifold {
        match split_by_plane_manifold(mesh, plane) {
            Ok(cut) => (cut.lower, cut.upper),
            Err(msg) => {
                return RpcResponse::Err { error: EngineError::new("MANIFOLD_CUT_ERROR", msg) };
            }
        }
    } else {
        let cut = cut_by_plane(
            mesh,
            plane,
            CutOptions { cut_cap: opts.cut_cap, plane_eps: opts.plane_eps, cap_weld_eps: opts.cap_weld_eps },
        );
        (cut.lower, cut.upper)
    };

    let lower_hash = hash_serde(&(target_hash, params_hash, "lower"));
    let upper_hash = hash_serde(&(target_hash, params_hash, "upper"));
    let lower = cache.insert_mesh(lower_mesh, lower_hash, pins);
    let upper = cache.insert_mesh(upper_mesh, upper_hash, pins);
    cache.insert_op_result(key, vec![lower, upper]);
    RpcResponse::CutHandles { lower, upper }
}

fn handle_bool_op(
    op: BoolOp,
    a: &GeomInput,
    b: &GeomInput,
    solver: GeometrySolver,
    crease_angle_deg: Option<f64>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (ha, hash_a) = match resolve_geom_input(a, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let (hb, hash_b) = match resolve_geom_input(b, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };

    let crease_deg = crease_angle_deg.unwrap_or(32.0);
    let params_hash = hash_serde(&(op, solver, crease_deg));
    let key = OpCacheKey { op_name: "bool_op", input_hashes: vec![hash_a, hash_b], params_hash };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Handle { handle: cached[0] };
    }

    let (Some(mesh_a), Some(mesh_b)) = (cache.peek_mesh(ha), cache.peek_mesh(hb)) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "boolean operand is not a mesh") };
    };

    match boolean_meshes_with_crease(op, mesh_a, mesh_b, solver, crease_deg) {
        Ok(out_mesh) => {
            let out_hash = hash_serde(&(hash_a, hash_b, params_hash));
            let handle = cache.insert_mesh(out_mesh, out_hash, pins);
            cache.insert_op_result(key, vec![handle]);
            RpcResponse::Handle { handle }
        }
        Err(msg) => {
            let code = if msg.contains("SOLVER_UNAVAILABLE") { "SOLVER_UNAVAILABLE" } else { "BOOLEAN_ERROR" };
            RpcResponse::Err { error: EngineError::new(code, msg) }
        }
    }
}

fn handle_project_mesh(
    target: &GeomInput,
    plane: [f64; 4],
    dir: Option<[f64; 3]>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (target_h, target_hash) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };

    let params_hash = hash_serde(&(plane, dir));
    let key = OpCacheKey { op_name: "project_mesh", input_hashes: vec![target_hash], params_hash };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Handle { handle: cached[0] };
    }

    let Some(mesh) = cache.get_mesh(target_h) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "projection target is not a mesh") };
    };

    let dir_vec = dir.map(DVec3::from_array);
    match project_mesh_onto_plane(mesh, plane, dir_vec) {
        Ok(projected) => {
            let out_hash = hash_serde(&(target_hash, params_hash));
            let handle = cache.insert_mesh(projected, out_hash, pins);
            cache.insert_op_result(key, vec![handle]);
            RpcResponse::Handle { handle }
        }
        Err(msg) => RpcResponse::Err { error: EngineError::new("DEGENERATE_PROJECTION", msg) },
    }
}

fn handle_unwrap_uv(
    host_input: &GeomInput,
    curves: &[Curve3DRef],
    wrapped_handles: &[GeomHandle],
    viewport_pt: [f64; 2],
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (host_h, host_hash) = match resolve_geom_input(host_input, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };

    let params_hash = hash_serde(&(curves, viewport_pt));
    let mut wrapped_polys: Vec<WrappedPolygon3D> = Vec::new();
    let mut input_hashes = vec![host_hash];
    for &wh in wrapped_handles {
        if let Some(wh_hash) = cache.content_hash_of(wh) {
            input_hashes.push(wh_hash);
            cache.pin_handle(wh, pins);
        }
    }
    let key = OpCacheKey { op_name: "unwrap_uv", input_hashes, params_hash };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Diagram {
            diagram: Diagram2DRef::Panel { id: cached[0].0, width_pt: viewport_pt[0], height_pt: viewport_pt[1] },
        };
    }

    for &wh in wrapped_handles {
        if let Some(p) = cache.get_wrapped(wh) {
            wrapped_polys.push(p.clone());
        } else if let Some(WrappedAsset3D::Polys(ps)) = cache.get_wrapped_asset(wh) {
            wrapped_polys.extend_from_slice(ps);
        } else {
            return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "expected a vector decal") };
        }
    }
    let host_meta = cache.get_mesh(host_h).and_then(|m| m.host.clone());
    let Some(host) = host_meta else {
        return RpcResponse::Err {
            error: EngineError::new("MISSING_HOST", "target mesh lacks ParametricHost metadata"),
        };
    };

    let core_curves: Vec<Curve3D> = curves
        .iter()
        .map(|c| Curve3D {
            points: c.points.iter().map(|p| DVec3::from_array(*p)).collect(),
            visible_stroke: c.visible_stroke.clone(),
            hidden_stroke: c.hidden_stroke.clone(),
            vertex_colors: c.vertex_colors.clone(),
            markers: resolve_curve_markers(&c.markers, cache),
        })
        .collect();
    let rendered = unwrap_uv_scene(&host, &core_curves, &wrapped_polys, (viewport_pt[0], viewport_pt[1]));
    let handle = cache.insert_panel(rendered, params_hash, pins);
    cache.insert_op_result(key, vec![handle]);
    RpcResponse::Diagram {
        diagram: Diagram2DRef::Panel { id: handle.0, width_pt: viewport_pt[0], height_pt: viewport_pt[1] },
    }
}

fn handle_tex_layout(source: &str, cache: &mut DaemonCache, pins: &mut HashSet<GeomHandle>) -> RpcResponse {
    let params_hash = hash_serde(&source);
    let key = OpCacheKey { op_name: "tex_layout", input_hashes: Vec::new(), params_hash };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        if let Some(hit) = cache.get_formula(cached[0]).cloned() {
            return RpcResponse::FormulaLayout { width_pt: hit.width_pt, height_pt: hit.height_pt, paths: hit.paths };
        }
    }

    let provider = DvisvgmProvider;
    match provider.layout_tex(source) {
        Ok(layout) => {
            let resp = RpcResponse::FormulaLayout {
                width_pt: layout.width_pt,
                height_pt: layout.height_pt,
                paths: layout.paths.clone(),
            };
            let handle = cache.insert_formula(layout, params_hash, pins);
            cache.insert_op_result(key, vec![handle]);
            resp
        }
        Err(msg) => RpcResponse::Err { error: EngineError::new("TEX_LAYOUT_ERROR", msg) },
    }
}

#[allow(clippy::too_many_arguments)]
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
    let key = OpCacheKey { op_name: "wrap_onto", input_hashes: vec![host_hash], params_hash };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Handle { handle: cached[0] };
    }

    let host_meta = cache.get_mesh(host_h).and_then(|m| m.host.clone());
    let Some(host) = host_meta else {
        return RpcResponse::Err {
            error: EngineError::new("MISSING_HOST", "target mesh lacks ParametricHost metadata"),
        };
    };

    let poly = Polygon2D { holes: Vec::new(), exterior: path.iter().map(|p| DVec2::from_array(*p)).collect() };
    let wrapped = wrap_onto_cylinder(
        &host,
        rect,
        WrapOptions { wrap_lift: opts.wrap_lift, max_subdiv_step: opts.max_subdiv_step },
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
    tangents: &[[f64; 3]],
    profile: &Profile2D,
    opts: SweepOptions,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let params_hash = hash_serde(&(spine, tangents, profile, opts));
    let key = OpCacheKey { op_name: "sweep", input_hashes: Vec::new(), params_hash };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Handle { handle: cached[0] };
    }

    let spine_pts: Vec<DVec3> = spine.iter().map(|p| DVec3::from_array(*p)).collect();
    let derivatives: Vec<_> = tangents.iter().copied().map(DVec3::from_array).collect();
    let mesh = sweep_profile_with_tangents(&spine_pts, &derivatives, profile, opts);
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

#[allow(clippy::too_many_arguments)]
fn handle_intersect_surfaces(
    eq1: &str,
    eq2: &str,
    bbox_min: [f64; 3],
    bbox_max: [f64; 3],
    grid_res: usize,
    timeout_ms: Option<u64>,
    max_newton_iters: Option<usize>,
    tol: Option<f64>,
    max_trace_steps: Option<usize>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
    cas_client: &mut CasWorkerClient,
) -> RpcResponse {
    let params_hash = hash_serde(&(eq1, eq2, bbox_min, bbox_max, grid_res, max_newton_iters, tol, max_trace_steps));
    let key = OpCacheKey { op_name: "intersect_surfaces", input_hashes: Vec::new(), params_hash };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        if let Some(hit) = cache.get_curve_branches(cached[0]).cloned() {
            return RpcResponse::CurveBranches { branches: hit.branches, singularities: hit.singularities };
        }
    }

    let cas_req = CasRequest::FindSsiSingularities { eq1: eq1.to_string(), eq2: eq2.to_string() };
    let custom_timeout = timeout_ms.map(|ms| Duration::from_millis(ms.max(100)));
    let (singularities, cacheable) = match cas_client.query_with_custom_timeout(&cas_req, custom_timeout) {
        Ok(CasResponse::Points { points }) => (
            points
                .into_iter()
                .filter(|p| (0..3).all(|i| p[i] >= bbox_min[i] && p[i] <= bbox_max[i]))
                .collect::<Vec<_>>(),
            true,
        ),
        _ => (Vec::new(), false),
    };

    let sing_vecs: Vec<DVec3> = singularities.iter().map(|p| DVec3::from_array(*p)).collect();
    let def = SsiConfig::default();
    let cfg = SsiConfig {
        bbox_min: DVec3::from_array(bbox_min),
        bbox_max: DVec3::from_array(bbox_max),
        grid_res: grid_res.clamp(8, 64),
        max_newton_iters: max_newton_iters.unwrap_or(def.max_newton_iters),
        tol: tol.unwrap_or(def.tol),
        max_trace_steps: max_trace_steps.unwrap_or(def.max_trace_steps),
    };

    match intersect_implicit_surfaces(eq1, eq2, &sing_vecs, cfg) {
        Ok(branches) => {
            let wire: Vec<Vec<[f64; 3]>> =
                branches.into_iter().map(|b| b.into_iter().map(|p| p.to_array()).collect()).collect();
            if cacheable {
                let stored = CachedCurveBranches { branches: wire.clone(), singularities: singularities.clone() };
                let handle = cache.insert_curve_branches(stored, params_hash, pins);
                cache.insert_op_result(key, vec![handle]);
            }
            RpcResponse::CurveBranches { branches: wire, singularities }
        }
        Err(msg) => RpcResponse::Err { error: EngineError::new("SSI_ERROR", msg) },
    }
}

struct SceneInputs {
    meshes: Vec<GeomHandle>,
    hashes: Vec<u64>,
}

fn scene_inputs(
    scene: &Scene3DRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> Result<SceneInputs, EngineError> {
    let mut inputs = SceneInputs { meshes: Vec::new(), hashes: Vec::new() };
    for sm in &scene.meshes {
        let (h, hash) = resolve_geom_input(&sm.target, cache, pins)?;
        inputs.meshes.push(h);
        inputs.hashes.push(hash);
    }
    let markers = scene.curves.iter().flat_map(|c| &c.markers).filter_map(|m| match m.kind {
        crate::protocol::MarkerKindRef::ScreenAsset { asset, .. } => Some(asset),
        _ => None,
    });
    let assets = scene
        .labels
        .iter()
        .map(|l| l.asset)
        .chain(scene.markers_3d.iter().map(|m| m.asset))
        .chain(scene.overlays_2d.iter().flat_map(|l| l.stamps.iter().map(|s| s.asset)))
        .chain(markers);
    for h in scene.wrapped_polys.iter().copied().chain(assets) {
        let hash = cache.content_hash_of(h).ok_or_else(|| EngineError::new("INVALID_HANDLE", "missing scene asset"))?;
        cache.pin_handle(h, pins);
        inputs.hashes.push(hash);
    }
    Ok(inputs)
}

fn build_scene_from_ref(
    scene_ref: &Scene3DRef,
    cache: &mut DaemonCache,
    handles: Vec<GeomHandle>,
) -> Result<Scene3D, EngineError> {
    let mut meshes = Vec::with_capacity(handles.len());
    for (sm, h) in scene_ref.meshes.iter().zip(handles) {
        let base_mesh =
            cache.get_mesh(h).ok_or_else(|| EngineError::new("INVALID_HANDLE", "scene mesh handle missing"))?;
        let delta = DVec3::from_array(sm.translate);
        let mesh = if delta.length_squared() > 0.0 { base_mesh.translate(delta) } else { base_mesh.clone() };
        meshes.push(SceneMesh {
            mesh,
            material: sm.material.clone(),
            silhouette_stroke: sm.silhouette_stroke.clone(),
            hidden_silhouette_stroke: sm.hidden_silhouette_stroke.clone(),
        });
    }

    let mut wrapped_polys = Vec::with_capacity(scene_ref.wrapped_polys.len());
    let mut wrapped_rasters = Vec::new();
    for &wh in &scene_ref.wrapped_polys {
        if let Some(poly) = cache.get_wrapped(wh).cloned() {
            wrapped_polys.push(SceneWrappedPoly { poly });
        } else if let Some(wa) = cache.get_wrapped_asset(wh).cloned() {
            match wa {
                WrappedAsset3D::Polys(ps) => {
                    wrapped_polys.extend(ps.into_iter().map(|poly| SceneWrappedPoly { poly }));
                }
                WrappedAsset3D::Raster(r) => wrapped_rasters.push(r),
            }
        } else {
            return Err(EngineError::new("INVALID_HANDLE", "handle is not a wrapped poly or asset"));
        }
    }

    let mut labels = Vec::with_capacity(scene_ref.labels.len());
    for lr in &scene_ref.labels {
        let asset = cache
            .get_asset(lr.asset)
            .ok_or_else(|| EngineError::new("INVALID_HANDLE", "handle is not an Asset2D"))?
            .clone();
        labels.push(Label3D {
            anchor: DVec3::from_array(lr.anchor),
            offset_pt: glam::DVec2::from_array(lr.offset_pt),
            width_pt: lr.width_pt,
            height_pt: lr.height_pt,
            asset,
            color_override: lr.color_override,
        });
    }

    let scene = assemble_scene_3d(scene_ref, meshes, wrapped_polys, wrapped_rasters, labels, cache);
    Ok(scene)
}

fn assemble_scene_3d(
    scene_ref: &Scene3DRef,
    meshes: Vec<SceneMesh>,
    wrapped_polys: Vec<SceneWrappedPoly>,
    wrapped_rasters: Vec<mathdraw_core::WrappedRaster3D>,
    labels: Vec<Label3D>,
    cache: &mut DaemonCache,
) -> Scene3D {
    let curves = scene_ref
        .curves
        .iter()
        .map(|c| Curve3D {
            points: c.points.iter().map(|p| DVec3::from_array(*p)).collect(),
            visible_stroke: c.visible_stroke.clone(),
            hidden_stroke: c.hidden_stroke.clone(),
            vertex_colors: c.vertex_colors.clone(),
            markers: resolve_curve_markers(&c.markers, cache),
        })
        .collect();
    let eye = DVec3::from_array(scene_ref.camera.eye);
    let target = DVec3::from_array(scene_ref.camera.target);
    let near = scene_ref.camera.near.unwrap_or(0.05);
    let far = scene_ref.camera.far.unwrap_or(500.0);
    let camera = match scene_ref.camera.ortho_half_height {
        Some(hh) => CameraSpec::orthographic_with_clip(eye, target, hh, near, far),
        None => CameraSpec::perspective_with_clip(eye, target, scene_ref.camera.fov_y_deg, near, far),
    };
    Scene3D {
        meshes,
        curves,
        wrapped_polys,
        wrapped_rasters,
        labels,
        markers_3d: resolve_markers_3d(&scene_ref.markers_3d, cache),
        overlays_2d: scene_ref.overlays_2d.iter().map(|l| resolve_overlay_layer(l, cache)).collect(),
        lighting: LightingSpec {
            dir: DVec3::from_array(scene_ref.lighting.dir).normalize_or_zero(),
            ambient: scene_ref.lighting.ambient,
            diffuse: scene_ref.lighting.diffuse,
        },
        camera,
        tuning: scene_ref.tuning,
    }
}

fn handle_render_2d(
    viewport_pt: [f64; 2],
    scene_ref: &Scene3DRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let inputs = match scene_inputs(scene_ref, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };

    let params_hash = hash_serde(&(viewport_pt, scene_ref));
    let key = OpCacheKey { op_name: "render_2d", input_hashes: inputs.hashes, params_hash };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Diagram {
            diagram: Diagram2DRef::Panel { id: cached[0].0, width_pt: viewport_pt[0], height_pt: viewport_pt[1] },
        };
    }

    let scene = match build_scene_from_ref(scene_ref, cache, inputs.meshes) {
        Ok(s) => s,
        Err(error) => return RpcResponse::Err { error },
    };
    let rendered = scene.render_2d((viewport_pt[0], viewport_pt[1]));
    let handle = cache.insert_panel(rendered, params_hash, pins);
    cache.insert_op_result(key, vec![handle]);
    RpcResponse::Diagram {
        diagram: Diagram2DRef::Panel { id: handle.0, width_pt: viewport_pt[0], height_pt: viewport_pt[1] },
    }
}

type PlacedRenderedPanel<'a> = (f32, f32, &'a mathdraw_core::RenderedScene2D);
type ResolvedDiagram<'a> = (f32, f32, Vec<PlacedRenderedPanel<'a>>);

fn collect_layout_panels<'a>(
    diagram: &Diagram2DRef,
    cache: &'a mut DaemonCache,
) -> Result<ResolvedDiagram<'a>, EngineError> {
    let margin = 14.0_f64;
    let (content_w, content_h) = measure_diagram(diagram);
    let page_w = (content_w + 2.0 * margin) as f32;
    let page_h = (content_h + 2.0 * margin) as f32;

    let mut placed = Vec::new();
    layout_diagram(diagram, margin, margin, &mut placed);

    for p in &placed {
        cache.touch(GeomHandle(p.id));
    }
    let mut owned_scenes = Vec::with_capacity(placed.len());
    for p in &placed {
        let Some(scene) = cache.get_panel(GeomHandle(p.id)) else {
            return Err(EngineError::new("INVALID_PANEL", format!("missing panel handle {}", p.id)));
        };
        owned_scenes.push((p.x_pt, p.y_pt, scene));
    }
    Ok((page_w, page_h, owned_scenes))
}

fn handle_export_pdf(path: &str, diagram: &Diagram2DRef, cache: &mut DaemonCache) -> RpcResponse {
    let (page_w, page_h, owned_scenes) = match collect_layout_panels(diagram, cache) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let panels: Vec<ViewportPanel<'_>> =
        owned_scenes.iter().map(|(x, y, s)| ViewportPanel { offset_x_pt: *x, offset_y_pt: *y, scene: s }).collect();
    let bytes = write_vector_pdf(page_w, page_h, &panels);
    write_output_bytes(path, &bytes)
}

fn handle_export_svg(path: &str, diagram: &Diagram2DRef, cache: &mut DaemonCache) -> RpcResponse {
    let (page_w, page_h, owned_scenes) = match collect_layout_panels(diagram, cache) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let panels: Vec<ViewportPanel<'_>> =
        owned_scenes.iter().map(|(x, y, s)| ViewportPanel { offset_x_pt: *x, offset_y_pt: *y, scene: s }).collect();
    let svg_text = write_vector_svg(page_w, page_h, &panels);
    write_output_bytes(path, svg_text.as_bytes())
}

fn handle_export_gltf(
    path: &str,
    scene_ref: &Scene3DRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let scene =
        match scene_inputs(scene_ref, cache, pins).and_then(|i| build_scene_from_ref(scene_ref, cache, i.meshes)) {
            Ok(v) => v,
            Err(error) => return RpcResponse::Err { error },
        };
    let bytes = write_scene_glb(&scene);
    write_output_bytes(path, &bytes)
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
        RpcRequest::RegisterParamSurface {
            u_count,
            v_count,
            u_range,
            v_range,
            points,
            normals,
            u_periodic,
            v_periodic,
        } => handle_register_param_surface(
            ParamSurfaceGrid { u_count, v_count, u_range, v_range, points, normals, u_periodic, v_periodic },
            cache,
            pins,
        ),
        RpcRequest::TransformMesh { target, matrix } => handle_transform_mesh(&target, matrix, cache, pins),
        RpcRequest::CutByPlane { target, plane, solver, opts } => {
            handle_cut_by_plane(&target, plane, solver, opts, cache, pins)
        }
        RpcRequest::BoolOp { bool_op, a, b, solver, crease_angle_deg } => {
            handle_bool_op(bool_op, &a, &b, solver, crease_angle_deg, cache, pins)
        }
        RpcRequest::ProjectMesh { target, plane, dir } => handle_project_mesh(&target, plane, dir, cache, pins),
        RpcRequest::UnwrapUv { host, curves, wrapped_polys, viewport_pt } => {
            handle_unwrap_uv(&host, &curves, &wrapped_polys, viewport_pt, cache, pins)
        }
        RpcRequest::TexLayout { source } => handle_tex_layout(&source, cache, pins),
        RpcRequest::TexAsset { source } => handle_tex_asset(&source, cache, pins),
        RpcRequest::TextLayout { text, font_size_pt, font_path, color, flatten_opts } => {
            handle_text_layout(&text, font_size_pt, font_path.as_deref(), color, flatten_opts, cache, pins)
        }
        RpcRequest::ImportAsset { path, kind } => handle_import_asset(&path, &kind, cache, pins),
        RpcRequest::ImportPdfDoc { path } => handle_import_pdf_doc(&path, cache, pins),
        RpcRequest::ExtractPdfPage { doc, page } => handle_extract_pdf_page(doc, page, cache, pins),
        RpcRequest::WrapAssetOnto { host, rect, opts, asset, fill_visible, fill_hidden } => {
            handle_wrap_asset_onto(&host, rect, opts, asset, fill_visible, fill_hidden, cache, pins)
        }
        RpcRequest::IntersectCurveSurface { curve, target } => {
            handle_intersect_curve_surface(&curve, &target, cache, pins)
        }
        other => dispatch_p39_request(other, cache, pins, cas_client),
    }
}

fn dispatch_p39_request(
    req: RpcRequest,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
    cas_client: &mut CasWorkerClient,
) -> RpcResponse {
    match req {
        RpcRequest::BuildPath2D { items } => handle_build_path2d(&items, cache, pins),
        RpcRequest::ParseSvgPath { d, fill, stroke, flatten_opts } => {
            handle_parse_svg_path(&d, fill, stroke, flatten_opts, cache, pins)
        }
        RpcRequest::RegisterCone { center, r_bottom, r_top, height, u_segs, v_segs, capped, apex_eps_ratio } => {
            handle_register_cone(center, r_bottom, r_top, height, u_segs, v_segs, capped, apex_eps_ratio, cache, pins)
        }
        RpcRequest::RegisterLoft { sections, u_segs, v_subdivs, closed_u, smooth_v } => {
            handle_register_loft(&sections, u_segs, v_subdivs, closed_u, smooth_v, cache, pins)
        }
        RpcRequest::RegisterPolyhedron { vertices, faces } => {
            handle_register_polyhedron(&vertices, &faces, cache, pins)
        }
        RpcRequest::RegisterRevolve { profile_rz, angle_range, u_segs, opts } => {
            handle_register_revolve(&profile_rz, angle_range, u_segs, opts, cache, pins)
        }
        RpcRequest::RegisterExtrude { profile_xy, height, v_segs, capped } => {
            handle_register_extrude(&profile_xy, height, v_segs, capped, cache, pins)
        }
        RpcRequest::BuildInstancedMesh { target, instances } => {
            handle_build_instanced_mesh(&target, &instances, cache, pins)
        }
        RpcRequest::ApplyScalarColormap { target, scalars, palette, range } => {
            handle_apply_scalar_colormap(&target, &scalars, palette, range, cache, pins)
        }
        RpcRequest::SetVertexColors { target, colors } => handle_set_vertex_colors(&target, &colors, cache, pins),
        RpcRequest::ImportMesh3D { path, opts } => handle_import_mesh3d(&path, opts, cache, pins),
        RpcRequest::BoundingBox { target } => handle_bounding_box(&target, cache, pins),
        RpcRequest::ProjectPoint { camera, viewport_pt, point } => handle_project_point(camera, viewport_pt, point),
        RpcRequest::Render2DOverlay { viewport_pt, layer } => {
            handle_render_2d_overlay(viewport_pt, &layer, cache, pins)
        }
        other => dispatch_p39_tail(other, cache, pins, cas_client),
    }
}

fn dispatch_p39_tail(
    req: RpcRequest,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
    cas_client: &mut CasWorkerClient,
) -> RpcResponse {
    match req {
        RpcRequest::WrapOnto { host, rect, opts, path, fill_visible, fill_hidden } => {
            handle_wrap_onto(&host, rect, opts, &path, fill_visible, fill_hidden, cache, pins)
        }
        RpcRequest::Sweep { spine, tangents, profile, opts } => {
            handle_sweep(&spine, &tangents, &profile, opts, cache, pins)
        }
        RpcRequest::IntersectSurfaces {
            eq1,
            eq2,
            bbox_min,
            bbox_max,
            grid_res,
            timeout_ms,
            max_newton_iters,
            tol,
            max_trace_steps,
        } => handle_intersect_surfaces(
            &eq1,
            &eq2,
            bbox_min,
            bbox_max,
            grid_res,
            timeout_ms,
            max_newton_iters,
            tol,
            max_trace_steps,
            cache,
            pins,
            cas_client,
        ),
        RpcRequest::Render2D { viewport_pt, scene } => handle_render_2d(viewport_pt, &scene, cache, pins),
        RpcRequest::ExportPdf { path, diagram, .. } => handle_export_pdf(&path, &diagram, cache),
        RpcRequest::ExportSvg { path, diagram } => handle_export_svg(&path, &diagram, cache),
        RpcRequest::ExportGltf { path, scene } => handle_export_gltf(&path, &scene, cache, pins),
        RpcRequest::EndSession => {
            cache.unpin_session(pins);
            RpcResponse::Ok
        }
        _ => unreachable!("handled in dispatch_request"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssi_timeout_does_not_cache_fallback_and_retry_reaches_worker() {
        let worker = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/delayed-worker.sh");
        let mut cas = CasWorkerClient::new(worker);
        let mut cache = DaemonCache::new(Default::default());
        let mut pins = HashSet::new();
        let mut query = |timeout| {
            let result = handle_intersect_surfaces(
                "x*y==0",
                "z==0",
                [-1.; 3],
                [1.; 3],
                8,
                Some(timeout),
                None,
                None,
                None,
                &mut cache,
                &mut pins,
                &mut cas,
            );
            let RpcResponse::CurveBranches { singularities, .. } = result else { panic!("SSI failed") };
            singularities
        };
        assert!(query(100).is_empty());
        assert_eq!(query(3000), vec![[0.; 3]]);
        assert_eq!(query(100), vec![[0.; 3]]);
    }
}
