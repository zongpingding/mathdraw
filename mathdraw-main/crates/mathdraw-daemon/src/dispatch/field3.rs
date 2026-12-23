use mathdraw_core::{
    mesh_from_field3_par, mesh_from_implicit_par, mesh_signed_distance3_grid_par, mesh_signed_distance3_points_par,
    Field3Spec, FieldBoundaryMode, GeomHandle, GeomInput, SdfSignMode, MAX_SDF_QUERY_POINTS,
};
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::cache::{hash_bytes, hash_serde, DaemonCache, OpCacheKey};
use crate::dispatch::geometry::resolve_geom_input;
use crate::protocol::{EngineError, RpcResponse, SdfQuery3D};

struct ActiveJobGuard<'a>(&'a AtomicUsize);

impl Drop for ActiveJobGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn thread_budget(active_jobs: &AtomicUsize) -> (ActiveJobGuard<'_>, usize) {
    let active = active_jobs.fetch_add(1, Ordering::AcqRel) + 1;
    let cores = std::thread::available_parallelism().map(usize::from).unwrap_or(1);
    (ActiveJobGuard(active_jobs), (cores / active).max(1))
}

pub(super) fn mesh_from_field3_concurrent(
    spec: Field3Spec,
    level: f64,
    boundary: FieldBoundaryMode,
    values_le: &[u8],
    active_jobs: &AtomicUsize,
    cache_mtx: &Mutex<DaemonCache>,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let params_hash = hash_serde(&(spec, level.to_bits(), boundary, hash_bytes(values_le)));
    let key = OpCacheKey { op_name: "MeshFromField3D", input_hashes: Vec::new(), params_hash };
    if let Some(handles) = cache_mtx.lock().unwrap().lookup_op(&key, pins) {
        return RpcResponse::Handle { handle: handles[0] };
    }
    let (_guard, threads) = thread_budget(active_jobs);
    let mesh = match mesh_from_field3_par(spec, level, boundary, values_le, threads) {
        Ok(m) => m,
        Err(e) => return RpcResponse::Err { error: EngineError::new(e.code, e.message) },
    };
    let content_hash = hash_serde(&("MeshFromField3D", params_hash));
    let mut guard = cache_mtx.lock().unwrap();
    let h = guard.insert_mesh(mesh, content_hash, pins);
    guard.insert_op_result(key, vec![h]);
    RpcResponse::Handle { handle: h }
}

pub(super) struct ImplicitParams<'a> {
    pub(super) eq: &'a str,
    pub(super) spec: Field3Spec,
    pub(super) level: f64,
    pub(super) boundary: FieldBoundaryMode,
    pub(super) project_steps: u8,
}

pub(super) fn mesh_from_implicit_concurrent(
    params: ImplicitParams<'_>,
    active_jobs: &AtomicUsize,
    cache_mtx: &Mutex<DaemonCache>,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let ImplicitParams { eq, spec, level, boundary, project_steps } = params;
    let params_hash = hash_serde(&(eq, spec, level.to_bits(), boundary, project_steps));
    let key = OpCacheKey { op_name: "MeshFromImplicit", input_hashes: Vec::new(), params_hash };
    if let Some(handles) = cache_mtx.lock().unwrap().lookup_op(&key, pins) {
        return RpcResponse::Handle { handle: handles[0] };
    }
    let (_guard, threads) = thread_budget(active_jobs);
    let mesh = match mesh_from_implicit_par(eq, spec, level, boundary, project_steps, threads) {
        Ok(m) => m,
        Err(e) => return RpcResponse::Err { error: EngineError::new(e.code, e.message) },
    };
    let content_hash = hash_serde(&("MeshFromImplicit", params_hash));
    let mut guard = cache_mtx.lock().unwrap();
    let h = guard.insert_mesh(mesh, content_hash, pins);
    guard.insert_op_result(key, vec![h]);
    RpcResponse::Handle { handle: h }
}

fn decode_points_le(points_le: &[u8]) -> Result<Vec<[f64; 3]>, EngineError> {
    if !points_le.len().is_multiple_of(24) {
        return Err(EngineError::new("INVALID_FIELD", "points_le byte length must be a multiple of 24"));
    }
    let count = points_le.len() / 24;
    if count > MAX_SDF_QUERY_POINTS {
        return Err(EngineError::new(
            "SDF_QUERY_LIMIT_EXCEEDED",
            format!("SDF query point count {count} exceeds limit {MAX_SDF_QUERY_POINTS}"),
        ));
    }
    let mut pts = Vec::with_capacity(count);
    for chunk in points_le.as_chunks::<24>().0 {
        let x = f64::from_le_bytes(chunk[0..8].try_into().unwrap());
        let y = f64::from_le_bytes(chunk[8..16].try_into().unwrap());
        let z = f64::from_le_bytes(chunk[16..24].try_into().unwrap());
        pts.push([x, y, z]);
    }
    Ok(pts)
}

pub(super) fn mesh_signed_distance3_concurrent(
    target: &GeomInput,
    sign_mode: SdfSignMode,
    query: &SdfQuery3D,
    active_jobs: &AtomicUsize,
    cache_mtx: &Mutex<DaemonCache>,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let mesh_arc = {
        let mut guard = cache_mtx.lock().unwrap();
        let (h_in, _) = match resolve_geom_input(target, &mut guard, pins) {
            Ok(v) => v,
            Err(e) => return RpcResponse::Err { error: e },
        };
        match guard.mesh_arc(h_in) {
            Some(arc) => arc,
            None => return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "invalid mesh handle") },
        }
    };
    let (_guard, threads) = thread_budget(active_jobs);
    let dists = match query {
        SdfQuery3D::Points { points_le } => match decode_points_le(points_le) {
            Ok(pts) => mesh_signed_distance3_points_par(&mesh_arc, &pts, sign_mode, threads),
            Err(e) => return RpcResponse::Err { error: e },
        },
        SdfQuery3D::Grid { spec } => mesh_signed_distance3_grid_par(&mesh_arc, *spec, sign_mode, threads),
    };
    match dists {
        Ok(vals) => {
            let mut distances_le = Vec::with_capacity(vals.len() * 8);
            for d in vals {
                distances_le.extend_from_slice(&d.to_le_bytes());
            }
            RpcResponse::SignedDistances { distances_le }
        }
        Err(e) => RpcResponse::Err { error: EngineError::new(e.code, e.message) },
    }
}
