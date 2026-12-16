use crate::cache::{hash_serde, CachedCurveBranches, DaemonCache, OpCacheKey};
use crate::protocol::{EngineError, RpcCutSpec, RpcResponse, SurfaceIntersection};
use glam::DVec3;
use mathdraw_cas_worker::{protocol::expression, CasWorkerClient};
use mathdraw_core::{
    boolean_meshes_with, intersect_implicit_surfaces, project_mesh_onto_plane, split_by_implicit_with,
    split_by_mesh_with, split_by_plane_manifold, sweep_profile_with_tangents, BoolOp, BoolSpec, CutSpec, GeomHandle,
    GeomInput, GeometrySolver, ImplicitSplitSpec, Profile2D, SsiSpec, SweepSpec,
};
use std::collections::HashSet;
use std::time::Duration;

use super::geometry::resolve_geom_input;

pub(super) fn cut_by_plane(
    target: &GeomInput,
    plane: [f64; 4],
    solver: crate::protocol::RpcSolver,
    opts: RpcCutSpec,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let solver = match solver.resolve() {
        Ok(s) => s,
        Err(error) => return RpcResponse::Err { error },
    };

    let defaults = CutSpec::default();
    if solver == GeometrySolver::Manifold
        && (!opts.cut_cap || opts.plane_eps != defaults.plane_eps || opts.cap_weld_eps != defaults.cap_weld_eps)
    {
        return RpcResponse::Err {
            error: EngineError::new("SOLVER_INCOMPATIBLE", "Manifold cannot apply LightCut cap or tolerance overrides"),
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
            CutSpec { cut_cap: opts.cut_cap, plane_eps: opts.plane_eps, cap_weld_eps: opts.cap_weld_eps },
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
    solver: crate::protocol::RpcSolver,
    crease_angle_deg: Option<f64>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let solver = match solver.resolve() {
        Ok(s) => s,
        Err(error) => return RpcResponse::Err { error },
    };
    if solver == GeometrySolver::LightCut {
        return RpcResponse::Err {
            error: EngineError::new("SOLVER_INCOMPATIBLE", "LightCut only supports plane cuts"),
        };
    }
    if crease_angle_deg.is_some_and(|a| !(0.0..=180.).contains(&a)) {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_ANGLE", "expected a crease angle in [0,180] degrees"),
        };
    }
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

    match boolean_meshes_with(BoolSpec { solver, crease_angle_deg: crease_deg }, op, mesh_a, mesh_b) {
        Ok(out_mesh) => {
            let out_hash = hash_serde(&(hash_a, hash_b, params_hash));
            let handle = cache.insert_mesh(out_mesh, out_hash, pins);
            cache.insert_op_result(key, vec![handle]);
            RpcResponse::Handle { handle }
        }
        Err(msg) => RpcResponse::Err { error: EngineError::new("BOOLEAN_ERROR", msg) },
    }
}

fn split_error_code(msg: &str) -> &'static str {
    if msg.starts_with("SOLVER_INCOMPATIBLE") {
        "SOLVER_INCOMPATIBLE"
    } else if msg.starts_with("INVALID_ANGLE") {
        "INVALID_ANGLE"
    } else if msg.starts_with("INVALID_IMPLICIT_SPLIT") {
        "INVALID_IMPLICIT_SPLIT"
    } else if msg.starts_with("IMPLICIT_SPLIT_GRID_TOO_FINE") {
        "IMPLICIT_SPLIT_GRID_TOO_FINE"
    } else if msg.starts_with("NON_FINITE_IMPLICIT") {
        "NON_FINITE_IMPLICIT"
    } else {
        "MANIFOLD_SPLIT_ERROR"
    }
}

pub(super) fn split_by_mesh(
    target: &GeomInput,
    cutter: &GeomInput,
    solver: crate::protocol::RpcSolver,
    crease_angle_deg: Option<f64>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let solver = match solver.resolve() {
        Ok(s) => s,
        Err(error) => return RpcResponse::Err { error },
    };
    if solver == GeometrySolver::LightCut {
        return RpcResponse::Err {
            error: EngineError::new("SOLVER_INCOMPATIBLE", "LightCut only supports plane cuts"),
        };
    }
    if crease_angle_deg.is_some_and(|a| !(0.0..=180.0).contains(&a)) {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_ANGLE", "expected a crease angle in [0,180] degrees"),
        };
    }
    let (ht, hash_t) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let (hc, hash_c) = match resolve_geom_input(cutter, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let crease_deg = crease_angle_deg.unwrap_or(32.0);
    let params_hash = hash_serde(&(solver, crease_deg));
    let key = OpCacheKey { op_name: "split_by_mesh", input_hashes: vec![hash_t, hash_c], params_hash };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::CutHandles { lower: cached[0], upper: cached[1] };
    }
    let (Some(mesh_t), Some(mesh_c)) = (cache.peek_mesh(ht), cache.peek_mesh(hc)) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "split operand is not a mesh") };
    };
    let spec = BoolSpec { solver, crease_angle_deg: crease_deg };
    let cut = match split_by_mesh_with(spec, mesh_t, mesh_c) {
        Ok(c) => c,
        Err(msg) => return RpcResponse::Err { error: EngineError::new(split_error_code(&msg), msg) },
    };
    let lower_hash = hash_serde(&(hash_t, hash_c, params_hash, "lower"));
    let upper_hash = hash_serde(&(hash_t, hash_c, params_hash, "upper"));
    let lower = cache.insert_mesh(cut.lower, lower_hash, pins);
    let upper = cache.insert_mesh(cut.upper, upper_hash, pins);
    cache.insert_op_result(key, vec![lower, upper]);
    RpcResponse::CutHandles { lower, upper }
}

pub(super) fn split_by_implicit(
    target: &GeomInput,
    eq: &str,
    opts: ImplicitSplitSpec,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (ht, hash_t) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let params_hash = hash_serde(&(eq, opts));
    let key = OpCacheKey { op_name: "split_by_implicit", input_hashes: vec![hash_t], params_hash };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::CutHandles { lower: cached[0], upper: cached[1] };
    }
    let Some(mesh_t) = cache.get_mesh(ht) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "target handle is not a mesh") };
    };
    let cut = match split_by_implicit_with(opts, eq, mesh_t) {
        Ok(c) => c,
        Err(msg) => return RpcResponse::Err { error: EngineError::new(split_error_code(&msg), msg) },
    };
    let lower_hash = hash_serde(&(hash_t, params_hash, "lower"));
    let upper_hash = hash_serde(&(hash_t, params_hash, "upper"));
    let lower = cache.insert_mesh(cut.lower, lower_hash, pins);
    let upper = cache.insert_mesh(cut.upper, upper_hash, pins);
    cache.insert_op_result(key, vec![lower, upper]);
    RpcResponse::CutHandles { lower, upper }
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

pub(super) fn sweep(
    spine: &[[f64; 3]],
    tangents: &[[f64; 3]],
    profile: &Profile2D,
    opts: SweepSpec,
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

fn build_ssi_cfg(params: &SurfaceIntersection) -> Result<SsiSpec, EngineError> {
    let def = SsiSpec::default();
    let cfg = SsiSpec {
        bbox_min: DVec3::from_array(params.bbox_min),
        bbox_max: DVec3::from_array(params.bbox_max),
        grid_res: params.grid_res.clamp(8, 64),
        max_newton_iters: params.max_newton_iters.unwrap_or(def.max_newton_iters),
        tol: params.tol.unwrap_or(def.tol),
        max_trace_steps: params.max_trace_steps.unwrap_or(def.max_trace_steps),
    };
    if !cfg.bbox_min.is_finite()
        || !cfg.bbox_max.is_finite()
        || !cfg.bbox_min.cmplt(cfg.bbox_max).all()
        || !cfg.tol.is_finite()
        || cfg.tol <= 0.
    {
        return Err(EngineError::new("SSI_ERROR", "invalid bounds or tolerance"));
    }
    Ok(cfg)
}

pub(super) fn intersect_surfaces(
    params: SurfaceIntersection,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
    cas_client: &mut CasWorkerClient,
) -> RpcResponse {
    let cfg = match build_ssi_cfg(&params) {
        Ok(c) => c,
        Err(error) => return RpcResponse::Err { error },
    };
    let expr = match expression(&params.eq1).and_then(|a| expression(&params.eq2).map(|b| [a, b])) {
        Ok(pair) => pair,
        Err(msg) => return RpcResponse::Err { error: EngineError::new("SSI_ERROR", msg) },
    };
    let eq1 = mathdraw_cas_worker::protocol::canonical(&expr[0]).unwrap();
    let eq2 = mathdraw_cas_worker::protocol::canonical(&expr[1]).unwrap();
    let inputs = hash_serde(&(
        &eq1,
        &eq2,
        params.bbox_min,
        params.bbox_max,
        cfg.grid_res,
        cfg.max_newton_iters,
        cfg.tol,
        cfg.max_trace_steps,
    ));
    let cache_key = |client: &CasWorkerClient| OpCacheKey {
        op_name: "intersect_surfaces",
        input_hashes: Vec::new(),
        params_hash: hash_serde(&(inputs, client.identity())),
    };
    let key = cache_key(cas_client);
    if let Some(cached) = cache.lookup_op(&key, pins) {
        if let Some(hit) = cache.get_curve_branches(cached[0]).cloned() {
            eprintln!("[CAS] ssi.singularities cache hit");
            return RpcResponse::CurveBranches {
                branches: hit.branches,
                singularities: hit.singularities,
                backend: Some(hit.backend),
                fallback_reason: None,
            };
        }
    }

    let custom_timeout = params.timeout_ms.map(|ms| Duration::from_millis(ms.max(100)));
    let (mut singularities, backend, fallback_reason, cacheable) =
        match cas_client.solve(&expr, custom_timeout, cfg.tol) {
            Ok(out) => (out.points, Some(out.backend), None, out.cacheable),
            Err(e) if params.require_symbolic => {
                return RpcResponse::Err { error: EngineError::new("SSI_SYMBOLIC_UNAVAILABLE", e) };
            }
            Err(e) => {
                eprintln!("[CAS] Giac failed ({e}), using numerical SSI without anchors");
                (Vec::new(), None, Some(e), false)
            }
        };
    singularities.retain(|p| (0..3).all(|i| p[i] >= params.bbox_min[i] && p[i] <= params.bbox_max[i]));
    let sing_vecs: Vec<DVec3> = singularities.iter().map(|p| DVec3::from_array(*p)).collect();
    let branches = match intersect_implicit_surfaces(&eq1, &eq2, &sing_vecs, cfg) {
        Ok(b) => b,
        Err(msg) => return RpcResponse::Err { error: EngineError::new("SSI_ERROR", msg) },
    };
    let wire: Vec<Vec<[f64; 3]>> =
        branches.into_iter().map(|b| b.into_iter().map(|p| p.to_array()).collect()).collect();
    if let (true, Some(ref bk)) = (cacheable, &backend) {
        let stored =
            CachedCurveBranches { branches: wire.clone(), singularities: singularities.clone(), backend: bk.clone() };
        // A reconnect can report a different solver version.
        let key = cache_key(cas_client);
        let handle = cache.insert_curve_branches(stored, key.params_hash, pins);
        cache.insert_op_result(key, vec![handle]);
    }
    RpcResponse::CurveBranches { branches: wire, singularities, backend, fallback_reason }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ssi_req(timeout_ms: Option<u64>, require_symbolic: bool) -> SurfaceIntersection {
        SurfaceIntersection {
            eq1: "x*y==0".into(),
            eq2: "z==0".into(),
            bbox_min: [-1.; 3],
            bbox_max: [1.; 3],
            grid_res: 8,
            timeout_ms,
            max_newton_iters: None,
            tol: None,
            max_trace_steps: None,
            require_symbolic,
        }
    }

    fn delayed_worker_path() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/delayed-worker.sh")
    }

    #[test]
    fn ssi_timeout_does_not_cache_fallback_and_retry_reaches_worker() {
        let mut cas = CasWorkerClient::new(delayed_worker_path());
        let mut cache = DaemonCache::new(Default::default());
        let mut pins = HashSet::new();

        let first = intersect_surfaces(ssi_req(Some(100), false), &mut cache, &mut pins, &mut cas);
        let RpcResponse::CurveBranches { singularities, backend, fallback_reason, .. } = first else {
            panic!("expected numerical fallback CurveBranches");
        };
        assert!(singularities.is_empty());
        assert_eq!(backend, None);
        assert!(fallback_reason.as_deref().is_some_and(|s| !s.is_empty()));

        let second = intersect_surfaces(ssi_req(Some(3000), false), &mut cache, &mut pins, &mut cas);
        let RpcResponse::CurveBranches { singularities, backend, fallback_reason, .. } = second else {
            panic!("expected symbolic CurveBranches");
        };
        assert_eq!(singularities, vec![[0.; 3]]);
        assert_eq!(backend.as_deref(), Some("fixture 1"));
        assert_eq!(fallback_reason, None);

        // Cached symbolic hit preserves backend identity even under a tight timeout.
        let third = intersect_surfaces(ssi_req(Some(100), false), &mut cache, &mut pins, &mut cas);
        let RpcResponse::CurveBranches { singularities, backend, fallback_reason, .. } = third else {
            panic!("expected cached CurveBranches");
        };
        assert_eq!(singularities, vec![[0.; 3]]);
        assert_eq!(backend.as_deref(), Some("fixture 1"));
        assert_eq!(fallback_reason, None);
    }

    #[test]
    fn ssi_require_symbolic_rejects_timeout_and_broken_worker() {
        let mut cas = CasWorkerClient::new(delayed_worker_path());
        let mut cache = DaemonCache::new(Default::default());
        let mut pins = HashSet::new();

        let err_resp = intersect_surfaces(ssi_req(Some(100), true), &mut cache, &mut pins, &mut cas);
        let RpcResponse::Err { error } = err_resp else {
            panic!("expected SSI_SYMBOLIC_UNAVAILABLE on timeout");
        };
        assert_eq!(error.code, "SSI_SYMBOLIC_UNAVAILABLE");
        assert!(!error.message.is_empty());

        let mut broken = CasWorkerClient::new("/bin/false".into());
        let broken_resp = intersect_surfaces(ssi_req(Some(1000), true), &mut cache, &mut pins, &mut broken);
        let RpcResponse::Err { error } = broken_resp else {
            panic!("expected SSI_SYMBOLIC_UNAVAILABLE on broken worker");
        };
        assert_eq!(error.code, "SSI_SYMBOLIC_UNAVAILABLE");

        // Succeeding with sufficient timeout succeeds and caches for later strict calls.
        let ok_resp = intersect_surfaces(ssi_req(Some(3000), true), &mut cache, &mut pins, &mut cas);
        let RpcResponse::CurveBranches { singularities, backend, fallback_reason, .. } = ok_resp else {
            panic!("expected symbolic CurveBranches");
        };
        assert_eq!(singularities, vec![[0.; 3]]);
        assert_eq!(backend.as_deref(), Some("fixture 1"));
        assert_eq!(fallback_reason, None);

        let cached_strict = intersect_surfaces(ssi_req(Some(100), true), &mut cache, &mut pins, &mut cas);
        let RpcResponse::CurveBranches { backend, fallback_reason, .. } = cached_strict else {
            panic!("expected cached symbolic hit under require_symbolic");
        };
        assert_eq!(backend.as_deref(), Some("fixture 1"));
        assert_eq!(fallback_reason, None);
    }

    #[test]
    fn ssi_fallback_never_satisfies_subsequent_require_symbolic() {
        let mut cas = CasWorkerClient::new(delayed_worker_path());
        let mut cache = DaemonCache::new(Default::default());
        let mut pins = HashSet::new();

        let loose = intersect_surfaces(ssi_req(Some(100), false), &mut cache, &mut pins, &mut cas);
        let RpcResponse::CurveBranches { backend, fallback_reason, .. } = loose else {
            panic!("expected fallback");
        };
        assert_eq!(backend, None);
        assert!(fallback_reason.is_some());

        let strict = intersect_surfaces(ssi_req(Some(100), true), &mut cache, &mut pins, &mut cas);
        let RpcResponse::Err { error } = strict else {
            panic!("expected SSI_SYMBOLIC_UNAVAILABLE");
        };
        assert_eq!(error.code, "SSI_SYMBOLIC_UNAVAILABLE");
    }

    #[test]
    fn ssi_adapter_fallback_to_primary_reports_primary_backend_and_skips_cache() {
        let mut cas = CasWorkerClient::new(delayed_worker_path());
        cas.attach(CasWorkerClient::new("/bin/false".into()));
        let mut cache = DaemonCache::new(Default::default());
        let mut pins = HashSet::new();

        let resp = intersect_surfaces(ssi_req(Some(3000), true), &mut cache, &mut pins, &mut cas);
        let RpcResponse::CurveBranches { singularities, backend, fallback_reason, .. } = resp else {
            panic!("expected primary symbolic fallback");
        };
        assert_eq!(singularities, vec![[0.; 3]]);
        assert_eq!(backend.as_deref(), Some("fixture 1"));
        assert_eq!(fallback_reason, None);

        // Because custom adapter failed, result must not be cached.
        let strict_short = intersect_surfaces(ssi_req(Some(100), true), &mut cache, &mut pins, &mut cas);
        let RpcResponse::Err { error } = strict_short else {
            panic!("expected uncached retry to time out under require_symbolic");
        };
        assert_eq!(error.code, "SSI_SYMBOLIC_UNAVAILABLE");
    }

    #[test]
    fn split_by_mesh_and_implicit_cache_and_validate() {
        let mut cache = DaemonCache::new(crate::cache::DaemonCacheConfig::default());
        let mut pins = HashSet::new();
        let sph = mathdraw_core::TriMesh3D::sphere(mathdraw_core::SphereSpec {
            center: DVec3::ZERO,
            radius: 1.4,
            u_segs: 20,
            v_segs: 12,
        });
        let cyl = mathdraw_core::TriMesh3D::cylinder(
            mathdraw_core::CylinderSpec {
                center: DVec3::new(0.4, 0.0, 0.0),
                radius: 0.7,
                z_min: -2.0,
                z_max: 2.0,
                u_segs: 20,
                v_segs: 4,
                capped: true,
            },
            1,
        );
        let h_sph = cache.insert_mesh(sph, 1001, &mut pins);
        let h_cyl = cache.insert_mesh(cyl, 1002, &mut pins);

        let r1 = split_by_mesh(
            &GeomInput::Handle(h_sph),
            &GeomInput::Handle(h_cyl),
            crate::protocol::RpcSolver::Auto,
            Some(32.0),
            &mut cache,
            &mut pins,
        );
        let r2 = split_by_mesh(
            &GeomInput::Handle(h_sph),
            &GeomInput::Handle(h_cyl),
            crate::protocol::RpcSolver::Auto,
            Some(32.0),
            &mut cache,
            &mut pins,
        );
        match (r1, r2) {
            (RpcResponse::CutHandles { lower: l1, upper: u1 }, RpcResponse::CutHandles { lower: l2, upper: u2 }) => {
                assert_eq!((l1, u1), (l2, u2));
            }
            other => panic!("expected cached CutHandles, got {other:?}"),
        }

        let err = split_by_mesh(
            &GeomInput::Handle(h_sph),
            &GeomInput::Handle(h_cyl),
            crate::protocol::RpcSolver::LightCut,
            None,
            &mut cache,
            &mut pins,
        );
        assert!(matches!(err, RpcResponse::Err { error } if error.code == "SOLVER_INCOMPATIBLE"));

        let opts =
            ImplicitSplitSpec { edge_length: Some(0.2), level: 0.0, tolerance: Some(1e-4), crease_angle_deg: 32.0 };
        let i1 = split_by_implicit(&GeomInput::Handle(h_sph), "z - 0.2*sin(2*x)", opts, &mut cache, &mut pins);
        let i2 = split_by_implicit(&GeomInput::Handle(h_sph), "z - 0.2*sin(2*x)", opts, &mut cache, &mut pins);
        match (i1, i2) {
            (RpcResponse::CutHandles { lower: l1, upper: u1 }, RpcResponse::CutHandles { lower: l2, upper: u2 }) => {
                assert_eq!((l1, u1), (l2, u2));
            }
            other => panic!("expected cached implicit CutHandles, got {other:?}"),
        }
    }
}
