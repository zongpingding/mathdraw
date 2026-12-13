use crate::cache::{hash_serde, CachedCurveBranches, DaemonCache, OpCacheKey};
use crate::protocol::{
    Curve3DRef, Diagram2DRef, EngineError, RpcCutOptions, RpcResponse, RpcWrapOptions, SurfaceIntersection,
};
use glam::{DVec2, DVec3};
use mathdraw_cas_worker::{protocol::expression, CasWorkerClient};
use mathdraw_core::{
    boolean_meshes_with_crease, intersect_implicit_surfaces, project_mesh_onto_plane, split_by_plane_manifold,
    sweep_profile_with_tangents, unwrap_uv_scene, wrap_asset_onto_host, wrap_onto_cylinder, BoolOp, ColorRgba, Curve3D,
    CutOptions, GeomHandle, GeomInput, GeometrySolver, Polygon2D, Profile2D, SsiConfig, SweepOptions, UVRect,
    WrapOptions, WrappedAsset3D, WrappedPolygon3D,
};
use std::collections::HashSet;
use std::time::Duration;

use super::geometry::resolve_geom_input;
use super::scene::resolve_curve_markers;

pub(super) fn cut_by_plane(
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
        let cut = mathdraw_core::cut_by_plane(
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

pub(super) fn bool_op(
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

pub(super) fn project_mesh(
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

pub(super) fn unwrap_uv(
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

#[allow(clippy::too_many_arguments)]
pub(super) fn wrap_onto(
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

pub(super) fn sweep(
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

#[allow(clippy::too_many_arguments)]
pub(super) fn wrap_asset_onto(
    host_in: &GeomInput,
    rect: UVRect,
    opts: RpcWrapOptions,
    asset_handle: GeomHandle,
    fill_visible: Option<ColorRgba>,
    fill_hidden: Option<ColorRgba>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (h, h_hash) = match resolve_geom_input(host_in, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let Some(a_hash) = cache.content_hash_of(asset_handle) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "missing Asset2D handle") };
    };
    let key = OpCacheKey {
        op_name: "wrap_asset_onto",
        input_hashes: vec![h_hash, a_hash],
        params_hash: hash_serde(&(rect, opts, fill_visible, fill_hidden)),
    };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Handle { handle: cached[0] };
    }
    let Some(host) = cache.get_mesh(h).and_then(|m| m.host.clone()) else {
        return RpcResponse::Err {
            error: EngineError::new("MISSING_HOST", "target mesh lacks ParametricHost metadata"),
        };
    };
    let Some(asset) = cache.get_asset(asset_handle).cloned() else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "handle is not an Asset2D") };
    };
    let wrapped = wrap_asset_onto_host(
        &host,
        rect,
        WrapOptions { wrap_lift: opts.wrap_lift, max_subdiv_step: opts.max_subdiv_step },
        &asset,
        fill_visible,
        fill_hidden,
    );
    let ch = key.params_hash ^ h_hash ^ a_hash;
    let handle = cache.insert_wrapped_asset(wrapped, ch, pins);
    cache.insert_op_result(key, vec![handle]);
    RpcResponse::Handle { handle }
}

pub(super) fn intersect_curve_surface(
    curve: &[[f64; 3]],
    target: &GeomInput,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (h, _) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let Some(mesh) = cache.get_mesh(h) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "missing target mesh for intersection") };
    };
    let pts: Vec<DVec3> = curve.iter().map(|p| DVec3::from_array(*p)).collect();
    let hits: Vec<[f64; 3]> =
        mathdraw_core::intersect_curve_surface(&pts, mesh).into_iter().map(|p| p.to_array()).collect();
    RpcResponse::Points3D { points: hits }
}

pub(super) fn intersect_surfaces(
    params: SurfaceIntersection,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
    cas_client: &mut CasWorkerClient,
) -> RpcResponse {
    let SurfaceIntersection {
        eq1,
        eq2,
        bbox_min,
        bbox_max,
        grid_res,
        timeout_ms,
        max_newton_iters,
        tol,
        max_trace_steps,
    } = params;
    let expr = match expression(&eq1).and_then(|a| expression(&eq2).map(|b| [a, b])) {
        Ok(pair) => pair,
        Err(msg) => return RpcResponse::Err { error: EngineError::new("SSI_ERROR", msg) },
    };
    let eq1 = mathdraw_cas_worker::protocol::canonical(&expr[0]).unwrap();
    let eq2 = mathdraw_cas_worker::protocol::canonical(&expr[1]).unwrap();
    let def = SsiConfig::default();
    let cfg = SsiConfig {
        bbox_min: DVec3::from_array(bbox_min),
        bbox_max: DVec3::from_array(bbox_max),
        grid_res: grid_res.clamp(8, 64),
        max_newton_iters: max_newton_iters.unwrap_or(def.max_newton_iters),
        tol: tol.unwrap_or(def.tol),
        max_trace_steps: max_trace_steps.unwrap_or(def.max_trace_steps),
    };
    if !cfg.bbox_min.is_finite()
        || !cfg.bbox_max.is_finite()
        || !cfg.bbox_min.cmplt(cfg.bbox_max).all()
        || !cfg.tol.is_finite()
        || cfg.tol <= 0.
    {
        return RpcResponse::Err { error: EngineError::new("SSI_ERROR", "invalid bounds or tolerance") };
    }
    let inputs =
        hash_serde(&(&eq1, &eq2, bbox_min, bbox_max, cfg.grid_res, cfg.max_newton_iters, cfg.tol, cfg.max_trace_steps));
    let cache_key = |client: &CasWorkerClient| OpCacheKey {
        op_name: "intersect_surfaces",
        input_hashes: Vec::new(),
        params_hash: hash_serde(&(inputs, client.identity())),
    };
    let key = cache_key(cas_client);
    if let Some(cached) = cache.lookup_op(&key, pins) {
        if let Some(hit) = cache.get_curve_branches(cached[0]).cloned() {
            eprintln!("[CAS] ssi.singularities cache hit");
            return RpcResponse::CurveBranches { branches: hit.branches, singularities: hit.singularities };
        }
    }

    let custom_timeout = timeout_ms.map(|ms| Duration::from_millis(ms.max(100)));
    let (mut singularities, cacheable) = match cas_client.solve(&expr, custom_timeout, cfg.tol) {
        Ok(result) => result,
        Err(e) => {
            eprintln!("[CAS] Giac failed ({e}), using numerical SSI without anchors");
            (Vec::new(), false)
        }
    };
    singularities.retain(|p| (0..3).all(|i| p[i] >= bbox_min[i] && p[i] <= bbox_max[i]));
    let sing_vecs: Vec<DVec3> = singularities.iter().map(|p| DVec3::from_array(*p)).collect();
    match intersect_implicit_surfaces(&eq1, &eq2, &sing_vecs, cfg) {
        Ok(branches) => {
            let wire: Vec<Vec<[f64; 3]>> =
                branches.into_iter().map(|b| b.into_iter().map(|p| p.to_array()).collect()).collect();
            if cacheable {
                let stored = CachedCurveBranches { branches: wire.clone(), singularities: singularities.clone() };
                // A reconnect can report a different solver version.
                let key = cache_key(cas_client);
                let handle = cache.insert_curve_branches(stored, key.params_hash, pins);
                cache.insert_op_result(key, vec![handle]);
            }
            RpcResponse::CurveBranches { branches: wire, singularities }
        }
        Err(msg) => RpcResponse::Err { error: EngineError::new("SSI_ERROR", msg) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssi_timeout_does_not_cache_fallback_and_retry_reaches_worker() {
        let worker = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/delayed-worker.sh");
        let mut cas = CasWorkerClient::new(worker);
        let mut cache = DaemonCache::new(Default::default());
        let mut pins = HashSet::new();
        let mut query = |timeout| {
            let result = intersect_surfaces(
                SurfaceIntersection {
                    eq1: "x*y==0".into(),
                    eq2: "z==0".into(),
                    bbox_min: [-1.; 3],
                    bbox_max: [1.; 3],
                    grid_res: 8,
                    timeout_ms: Some(timeout),
                    max_newton_iters: None,
                    tol: None,
                    max_trace_steps: None,
                },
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
