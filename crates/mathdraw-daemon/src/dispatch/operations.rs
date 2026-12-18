use crate::cache::{hash_serde, CachedCurveBranches, DaemonCache, OpCacheKey};
use crate::protocol::{EngineError, RpcCutter, RpcResponse, RpcSplitSpec, SurfaceIntersection};
use glam::DVec3;
use mathdraw_cas_worker::{protocol::expression, CasWorkerClient};
use mathdraw_core::{
    boolean_meshes_checked, intersect_implicit_exprs, project_mesh_onto_plane, split_mesh, sweep_profile_with_tangents,
    BoolOp, BoolSpec, Cutter, GeomHandle, GeomInput, GeometrySolver, Profile2D, SplitSpec, SsiSpec, SweepSpec,
};
use std::collections::HashSet;
use std::time::Duration;

use super::geometry::resolve_geom_input;

pub(super) fn split(
    target: &GeomInput,
    cutter: &RpcCutter,
    rpc_spec: RpcSplitSpec,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let solver = match rpc_spec.solver.resolve() {
        Ok(s) => s,
        Err(error) => return RpcResponse::Err { error },
    };
    let spec = SplitSpec { solver, crease_angle_deg: rpc_spec.crease_angle_deg };
    let (ht, hash_t) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };

    let (cutter_handle, input_hashes, params_hash) = match cutter {
        RpcCutter::Plane { plane, spec: options } => {
            let Some(norm_plane) = mathdraw_core::geometry::clip::normalized_plane(*plane) else {
                return RpcResponse::Err {
                    error: EngineError::new("INVALID_PLANE", "expected finite nonzero plane normal"),
                };
            };
            (None, vec![hash_t], hash_serde(&("plane", norm_plane, options, spec)))
        }
        RpcCutter::Mesh { cutter: cutter_in } => {
            let (hc, hash_c) = match resolve_geom_input(cutter_in, cache, pins) {
                Ok(v) => v,
                Err(error) => return RpcResponse::Err { error },
            };
            (Some(hc), vec![hash_t, hash_c], hash_serde(&("mesh", spec)))
        }
        RpcCutter::Implicit { eq, spec: options } => (None, vec![hash_t], hash_serde(&("implicit", eq, options, spec))),
    };

    let key = OpCacheKey { op_name: "split", input_hashes: input_hashes.clone(), params_hash };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::SplitHandles { negative: cached[0], positive: cached[1] };
    }

    let Some(mesh_t) = cache.peek_mesh(ht) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "target handle is not a mesh") };
    };
    let core_cutter = match cutter {
        RpcCutter::Plane { plane, spec } => Cutter::Plane { plane: *plane, spec: *spec },
        RpcCutter::Mesh { .. } => {
            let Some(mesh_c) = cutter_handle.and_then(|h| cache.peek_mesh(h)) else {
                return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "cutter handle is not a mesh") };
            };
            Cutter::Mesh(mesh_c)
        }
        RpcCutter::Implicit { eq, spec } => Cutter::Implicit { eq, spec: *spec },
    };

    let res = match split_mesh(mesh_t, core_cutter, spec) {
        Ok(r) => r,
        Err(err) => return RpcResponse::Err { error: EngineError::new(err.code, err.message) },
    };
    let neg_hash = hash_serde(&(&input_hashes, params_hash, "negative"));
    let pos_hash = hash_serde(&(&input_hashes, params_hash, "positive"));
    let negative = cache.insert_mesh(res.negative, neg_hash, pins);
    let positive = cache.insert_mesh(res.positive, pos_hash, pins);
    cache.insert_op_result(key, vec![negative, positive]);
    RpcResponse::SplitHandles { negative, positive }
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

    match boolean_meshes_checked(BoolSpec { solver, crease_angle_deg: crease_deg }, op, mesh_a, mesh_b) {
        Ok(out_mesh) => {
            let out_hash = hash_serde(&(hash_a, hash_b, params_hash));
            let handle = cache.insert_mesh(out_mesh, out_hash, pins);
            cache.insert_op_result(key, vec![handle]);
            RpcResponse::Handle { handle }
        }
        Err(err) => RpcResponse::Err { error: EngineError::new(err.code, err.message) },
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
        params.require_symbolic,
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
                completeness: Some(hit.completeness),
            };
        }
    }

    let custom_timeout = params.timeout_ms.map(|ms| Duration::from_millis(ms.max(100)));
    let (mut singularities, backend, fallback_reason, completeness, cacheable) =
        match cas_client.solve(&expr, custom_timeout, cfg.tol) {
            Ok(out) => (out.points, Some(out.backend), None, Some(out.completeness), out.cacheable),
            Err(e) if params.require_symbolic => {
                return RpcResponse::Err { error: EngineError::new("SSI_SYMBOLIC_UNAVAILABLE", e) };
            }
            Err(e) => {
                eprintln!("[CAS] Giac failed ({e}), using numerical SSI without anchors");
                (Vec::new(), None, Some(e), None, false)
            }
        };
    singularities.retain(|p| (0..3).all(|i| p[i] >= params.bbox_min[i] && p[i] <= params.bbox_max[i]));
    let sing_vecs: Vec<DVec3> = singularities.iter().map(|p| DVec3::from_array(*p)).collect();
    let branches = match intersect_implicit_exprs(&expr[0], &expr[1], &sing_vecs, cfg) {
        Ok(b) => b,
        Err(msg) => return RpcResponse::Err { error: EngineError::new("SSI_ERROR", msg) },
    };
    let wire: Vec<Vec<[f64; 3]>> =
        branches.into_iter().map(|b| b.into_iter().map(|p| p.to_array()).collect()).collect();
    if let (true, Some(ref bk), Some(comp)) = (cacheable, &backend, completeness) {
        let stored = CachedCurveBranches {
            branches: wire.clone(),
            singularities: singularities.clone(),
            backend: bk.clone(),
            completeness: comp,
        };
        // A reconnect can report a different solver version.
        let key = cache_key(cas_client);
        let handle = cache.insert_curve_branches(stored, key.params_hash, pins);
        cache.insert_op_result(key, vec![handle]);
    }
    RpcResponse::CurveBranches { branches: wire, singularities, backend, fallback_reason, completeness }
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
        let cyl = mathdraw_core::TriMesh3D::cylinder(mathdraw_core::CylinderSpec {
            center: DVec3::new(0.4, 0.0, 0.0),
            radius: 0.7,
            z_min: -2.0,
            z_max: 2.0,
            u_segs: 20,
            v_segs: 4,
            capped: true,
        });
        let h_sph = cache.insert_mesh(sph, 1001, &mut pins);
        let h_cyl = cache.insert_mesh(cyl, 1002, &mut pins);

        let mesh_cutter = RpcCutter::Mesh { cutter: GeomInput::Handle(h_cyl) };
        let r1 = split(&GeomInput::Handle(h_sph), &mesh_cutter, RpcSplitSpec::default(), &mut cache, &mut pins);
        let r2 = split(&GeomInput::Handle(h_sph), &mesh_cutter, RpcSplitSpec::default(), &mut cache, &mut pins);
        match (r1, r2) {
            (
                RpcResponse::SplitHandles { negative: n1, positive: p1 },
                RpcResponse::SplitHandles { negative: n2, positive: p2 },
            ) => assert_eq!((n1, p1), (n2, p2)),
            other => panic!("expected cached SplitHandles, got {other:?}"),
        }

        let bad_spec = RpcSplitSpec { solver: crate::protocol::RpcSolver::LightCut, crease_angle_deg: 32.0 };
        let err = split(&GeomInput::Handle(h_sph), &mesh_cutter, bad_spec, &mut cache, &mut pins);
        assert!(matches!(err, RpcResponse::Err { error } if error.code == "SOLVER_INCOMPATIBLE"));

        let imp_cutter = RpcCutter::Implicit {
            eq: "z - 0.2*sin(2*x)".into(),
            spec: mathdraw_core::ImplicitCutSpec { edge_length: Some(0.2), level: 0.0, tolerance: Some(1e-4) },
        };
        let i1 = split(&GeomInput::Handle(h_sph), &imp_cutter, RpcSplitSpec::default(), &mut cache, &mut pins);
        let i2 = split(&GeomInput::Handle(h_sph), &imp_cutter, RpcSplitSpec::default(), &mut cache, &mut pins);
        match (i1, i2) {
            (
                RpcResponse::SplitHandles { negative: n1, positive: p1 },
                RpcResponse::SplitHandles { negative: n2, positive: p2 },
            ) => assert_eq!((n1, p1), (n2, p2)),
            other => panic!("expected cached implicit SplitHandles, got {other:?}"),
        }
    }
}
