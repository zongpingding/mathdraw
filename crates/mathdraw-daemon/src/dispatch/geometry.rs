use crate::cache::{hash_serde, DaemonCache, OpCacheKey};
use crate::protocol::{ConeParams, EngineError, RpcResponse};
use glam::{DMat4, DVec3};
use mathdraw_core::{
    build_cone_with_apex_eps, build_extrude, build_loft, build_polyhedron, build_revolve_with_opts, Colormap,
    CylinderSpec, GeomHandle, GeomInput, ParamSurfaceGrid, PrimitiveSpec, RevolveOptions, SphereSpec, TriMesh3D,
};
use std::collections::HashSet;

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
pub(super) fn resolve_geom_input(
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

pub(super) fn register_primitive(
    spec: PrimitiveSpec,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    match resolve_geom_input(&GeomInput::Inline(spec), cache, pins) {
        Ok((handle, _)) => RpcResponse::Handle { handle },
        Err(error) => RpcResponse::Err { error },
    }
}

pub(super) fn register_param_surface(
    grid: ParamSurfaceGrid,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let params_hash = hash_serde(&(
        grid.u_count,
        grid.v_count,
        grid.u_range,
        grid.v_range,
        &grid.points,
        &grid.normals,
        grid.u_periodic,
        grid.v_periodic,
    ));
    let key = OpCacheKey { op_name: "param_surface", input_hashes: Vec::new(), params_hash };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Handle { handle: cached[0] };
    }
    let mesh = TriMesh3D::from_param_grid(grid, params_hash);
    let handle = cache.insert_mesh(mesh, params_hash, pins);
    cache.insert_op_result(key, vec![handle]);
    RpcResponse::Handle { handle }
}

pub(super) fn transform_mesh(
    target: &GeomInput,
    matrix: [f64; 16],
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (h, h_hash) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let key = OpCacheKey { op_name: "transform_mesh", input_hashes: vec![h_hash], params_hash: hash_serde(&matrix) };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Handle { handle: cached[0] };
    }
    let Some(base) = cache.get_mesh(h) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "missing target mesh for transform") };
    };
    let mat = DMat4::from_cols_array(&matrix);
    if !mat.inverse().is_finite() || mat.row(3) != glam::DVec4::W {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_TRANSFORM", "expected an invertible affine matrix"),
        };
    }
    let transformed = base.transform_affine(mat);
    let ch = hash_serde(&(h_hash, matrix));
    let handle = cache.insert_mesh(transformed, ch, pins);
    cache.insert_op_result(key, vec![handle]);
    RpcResponse::Handle { handle }
}

pub(super) fn cache_mesh_with_key(
    op_name: &'static str,
    input_hashes: Vec<u64>,
    params_hash: u64,
    build_fn: impl FnOnce(&DaemonCache) -> Result<TriMesh3D, String>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let key = OpCacheKey { op_name, input_hashes, params_hash };
    if let Some(handles) = cache.lookup_op(&key, pins) {
        if let Some(&h) = handles.first() {
            return RpcResponse::Handle { handle: h };
        }
    }
    match build_fn(cache) {
        Ok(mesh) => {
            let content_hash = hash_serde(&(op_name, &key.input_hashes, params_hash));
            let h = cache.insert_mesh(mesh, content_hash, pins);
            cache.insert_op_result(key, vec![h]);
            RpcResponse::Handle { handle: h }
        }
        Err(msg) => RpcResponse::Err { error: EngineError::new("SOLIDS_ERROR", msg) },
    }
}

pub(super) fn register_cone(
    params: ConeParams,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let ConeParams { center, r_bottom, r_top, height, u_segs, v_segs, capped, apex_eps_ratio } = params;
    let eps = apex_eps_ratio.unwrap_or(0.);
    if !center.iter().chain([&height, &r_bottom, &r_top, &eps]).all(|x| x.is_finite())
        || height <= 0.
        || r_bottom.min(r_top) < 0.
        || r_bottom.max(r_top) == 0.
        || !(0.0..=0.1).contains(&eps)
    {
        return RpcResponse::Err { error: EngineError::new("SOLIDS_ERROR", "invalid cone dimensions or apex ratio") };
    }
    let params_hash = hash_serde(&(center, r_bottom, r_top, height, u_segs, v_segs, capped, eps));
    cache_mesh_with_key(
        "RegisterCone",
        Vec::new(),
        params_hash,
        |_| {
            Ok(build_cone_with_apex_eps(
                DVec3::from_array(center),
                r_bottom,
                r_top,
                height,
                u_segs,
                v_segs,
                capped,
                eps,
            ))
        },
        cache,
        pins,
    )
}

pub(super) fn register_loft(
    sections: &[Vec<[f64; 3]>],
    u_segs: usize,
    v_subdivs: usize,
    closed_u: bool,
    smooth_v: bool,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let params_hash = hash_serde(&(sections, u_segs, v_subdivs, closed_u, smooth_v));
    cache_mesh_with_key(
        "RegisterLoft",
        Vec::new(),
        params_hash,
        |_| {
            let secs: Vec<Vec<DVec3>> =
                sections.iter().map(|s| s.iter().map(|&p| DVec3::from_array(p)).collect()).collect();
            build_loft(&secs, u_segs, v_subdivs, closed_u, smooth_v)
        },
        cache,
        pins,
    )
}

pub(super) fn register_polyhedron(
    vertices: &[[f64; 3]],
    faces: &[Vec<usize>],
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let params_hash = hash_serde(&(vertices, faces));
    cache_mesh_with_key(
        "RegisterPolyhedron",
        Vec::new(),
        params_hash,
        |_| {
            let verts: Vec<DVec3> = vertices.iter().map(|&p| DVec3::from_array(p)).collect();
            build_polyhedron(&verts, faces)
        },
        cache,
        pins,
    )
}

pub(super) fn register_revolve(
    profile_rz: &[[f64; 2]],
    angle_range: (f64, f64),
    u_segs: usize,
    opts: RevolveOptions,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let params_hash = hash_serde(&(profile_rz, angle_range, u_segs, opts));
    cache_mesh_with_key(
        "RegisterRevolve",
        Vec::new(),
        params_hash,
        |_| {
            let prof: Vec<(f64, f64)> = profile_rz.iter().map(|p| (p[0], p[1])).collect();
            build_revolve_with_opts(&prof, angle_range, u_segs, opts)
        },
        cache,
        pins,
    )
}

pub(super) fn register_extrude(
    profile_xy: &[[f64; 2]],
    height: f64,
    v_segs: usize,
    capped: bool,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let params_hash = hash_serde(&(profile_xy, height, v_segs, capped));
    cache_mesh_with_key(
        "RegisterExtrude",
        Vec::new(),
        params_hash,
        |_| {
            let prof: Vec<(f64, f64)> = profile_xy.iter().map(|p| (p[0], p[1])).collect();
            build_extrude(&prof, height, v_segs, capped)
        },
        cache,
        pins,
    )
}

pub(super) fn build_instanced_mesh(
    target: &GeomInput,
    instances: &[([f64; 16], Option<[f32; 3]>)],
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (h_in, hash_in) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(e) => return RpcResponse::Err { error: e },
    };
    let params_hash = hash_serde(&instances);
    cache_mesh_with_key(
        "BuildInstancedMesh",
        vec![hash_in],
        params_hash,
        |c| {
            c.peek_mesh(h_in)
                .map(|proto| mathdraw_core::build_instanced_mesh(proto, instances))
                .ok_or_else(|| "invalid mesh handle".into())
        },
        cache,
        pins,
    )
}

pub(super) fn apply_scalar_colormap(
    target: &GeomInput,
    scalars: &[f64],
    palette: Colormap,
    range: Option<(f64, f64)>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (h_in, hash_in) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(e) => return RpcResponse::Err { error: e },
    };
    let params_hash = hash_serde(&(scalars, palette, range));
    cache_mesh_with_key(
        "ApplyScalarColormap",
        vec![hash_in],
        params_hash,
        |c| {
            c.peek_mesh(h_in)
                .map(|mesh| mesh.with_scalar_colormap_range(scalars, range, palette))
                .ok_or_else(|| "invalid mesh handle".into())
        },
        cache,
        pins,
    )
}

pub(super) fn set_vertex_colors(
    target: &GeomInput,
    colors: &[[f32; 3]],
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (h_in, hash_in) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(e) => return RpcResponse::Err { error: e },
    };
    let params_hash = hash_serde(&colors);
    cache_mesh_with_key(
        "SetVertexColors",
        vec![hash_in],
        params_hash,
        |c| {
            c.peek_mesh(h_in)
                .map(|mesh| mesh.with_vertex_colors(colors.to_vec()))
                .ok_or_else(|| "invalid mesh handle".into())
        },
        cache,
        pins,
    )
}

pub(super) fn bounding_box(target: &GeomInput, cache: &mut DaemonCache, pins: &mut HashSet<GeomHandle>) -> RpcResponse {
    let (h_in, _) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(e) => return RpcResponse::Err { error: e },
    };
    let Some(mesh) = cache.get_mesh(h_in) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "target mesh not found") };
    };
    let (min, max) = mesh.bounding_box();
    RpcResponse::BBox { min, max }
}
