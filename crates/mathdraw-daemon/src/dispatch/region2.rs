use std::collections::HashSet;

use mathdraw_core::{
    mesh_extrude, mesh_from_region, region_bool, region_from_asset, region_from_field, region_from_path, region_sign,
    region_signed_distance, AssetFlattenSpec, ExtrudeSpec, Field2Spec, FillRule, GeomHandle, PathCmd, Region2Data,
    RegionOp,
};

use crate::cache::{hash_bytes, hash_serde, DaemonCache, OpCacheKey};
use crate::protocol::{EngineError, RpcResponse};

use super::geometry::cache_mesh_with_key;

fn cache_region_with_key(
    op_name: &'static str,
    input_hashes: Vec<u64>,
    params_hash: u64,
    err_code: &'static str,
    build_fn: impl FnOnce(&DaemonCache) -> Result<Region2Data, String>,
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
        Ok(region) => {
            let content_hash = hash_serde(&(op_name, &key.input_hashes, params_hash));
            let h = cache.insert_region2(region, content_hash, pins);
            cache.insert_op_result(key, vec![h]);
            RpcResponse::Handle { handle: h }
        }
        Err(msg) => RpcResponse::Err { error: EngineError::new(err_code, msg) },
    }
}

pub(super) fn from_path(
    fill_rule: FillRule,
    flatten: AssetFlattenSpec,
    cmds: &[PathCmd],
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let params_hash = hash_serde(&(fill_rule, flatten, cmds));
    cache_region_with_key(
        "RegionFromPath",
        Vec::new(),
        params_hash,
        "INVALID_REGION",
        |_| region_from_path(fill_rule, flatten, cmds),
        cache,
        pins,
    )
}

pub(super) fn from_asset(
    asset: GeomHandle,
    height_world: f64,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let Some(hash) = cache.content_hash_of(asset).filter(|_| cache.get_asset(asset).is_some()) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "unknown vector asset") };
    };
    cache_region_with_key(
        "RegionFromAsset",
        vec![hash],
        hash_serde(&(height_world, mathdraw_core::AssetFlattenSpec::default())),
        "INVALID_ASSET",
        |c| {
            let source = c.asset_ref(asset).ok_or("expected a vector asset")?;
            region_from_asset(height_world, source)
        },
        cache,
        pins,
    )
}

pub(super) fn from_field(
    spec: Field2Spec,
    level: f64,
    values_le: &[u8],
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let values_hash = hash_bytes(values_le);
    let params_hash = hash_serde(&(spec, level, values_hash));
    cache_region_with_key(
        "RegionFromField",
        Vec::new(),
        params_hash,
        "INVALID_FIELD",
        |_| region_from_field(spec, level, values_le),
        cache,
        pins,
    )
}

pub(super) fn bool_op(
    op: RegionOp,
    a: GeomHandle,
    b: GeomHandle,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let Some(ha) = cache.content_hash_of(a).filter(|_| cache.get_region2(a).is_some()) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "unknown Region2 handle a") };
    };
    let Some(hb) = cache.content_hash_of(b).filter(|_| cache.get_region2(b).is_some()) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "unknown Region2 handle b") };
    };
    cache_region_with_key(
        "RegionBool",
        vec![ha, hb],
        hash_serde(&op),
        "INVALID_REGION",
        |c| {
            let ra = c.peek_region2(a).ok_or("missing Region2 a")?;
            let rb = c.peek_region2(b).ok_or("missing Region2 b")?;
            Ok(region_bool(op, ra, rb))
        },
        cache,
        pins,
    )
}

pub(super) fn components(region: GeomHandle, cache: &mut DaemonCache) -> RpcResponse {
    let Some(r) = cache.get_region2(region) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "unknown Region2 handle") };
    };
    RpcResponse::RegionComponents { components: r.components.clone() }
}

pub(super) fn sign(region: GeomHandle, points: &[[f64; 2]], cache: &mut DaemonCache) -> RpcResponse {
    let Some(r) = cache.get_region2(region) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "unknown Region2 handle") };
    };
    let classes = region_sign(r, points).into_iter().map(|c| c.to_u8()).collect();
    RpcResponse::PointClasses { classes }
}

pub(super) fn signed_distance(region: GeomHandle, points: &[[f64; 2]], cache: &mut DaemonCache) -> RpcResponse {
    let Some(r) = cache.get_region2(region) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "unknown Region2 handle") };
    };
    let dists = region_signed_distance(r, points);
    let mut distances_le = Vec::with_capacity(dists.len() * 8);
    for d in dists {
        distances_le.extend_from_slice(&d.to_le_bytes());
    }
    RpcResponse::SignedDistances { distances_le }
}

pub(super) fn register_region_mesh(
    region: GeomHandle,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let Some(hr) = cache.content_hash_of(region).filter(|_| cache.get_region2(region).is_some()) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "unknown Region2 handle") };
    };
    cache_mesh_with_key(
        "RegisterRegion",
        vec![hr],
        0,
        |c| {
            let r = c.peek_region2(region).ok_or("missing Region2")?;
            mesh_from_region(r)
        },
        cache,
        pins,
    )
}

pub(super) fn register_extrude_mesh(
    region: GeomHandle,
    extrusion: ExtrudeSpec,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let Some(hr) = cache.content_hash_of(region).filter(|_| cache.get_region2(region).is_some()) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "unknown Region2 handle") };
    };
    cache_mesh_with_key(
        "RegisterExtrude",
        vec![hr],
        hash_serde(&extrusion),
        |c| {
            let r = c.peek_region2(region).ok_or("missing Region2")?;
            mesh_extrude(r, extrusion)
        },
        cache,
        pins,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::DaemonCache;

    fn rect_cmds(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<PathCmd> {
        vec![
            PathCmd::MoveTo { x: x0, y: y0 },
            PathCmd::LineTo { x: x1, y: y0 },
            PathCmd::LineTo { x: x1, y: y1 },
            PathCmd::LineTo { x: x0, y: y1 },
            PathCmd::Close,
        ]
    }

    #[test]
    fn region2_daemon_lifecycle_bool_classify_and_mesh_register() {
        let mut cache = DaemonCache::new(Default::default());
        let mut pins = HashSet::new();
        let fl = AssetFlattenSpec::default();

        let RpcResponse::Handle { handle: h_out } =
            from_path(FillRule::NonZero, fl, &rect_cmds(-3.0, -3.0, 3.0, 3.0), &mut cache, &mut pins)
        else {
            panic!("expected handle");
        };
        let RpcResponse::Handle { handle: h_hole } =
            from_path(FillRule::NonZero, fl, &rect_cmds(-1.5, -1.5, 1.5, 1.5), &mut cache, &mut pins)
        else {
            panic!("expected handle");
        };
        let RpcResponse::Handle { handle: h_isl } =
            from_path(FillRule::NonZero, fl, &rect_cmds(-0.5, -0.5, 0.5, 0.5), &mut cache, &mut pins)
        else {
            panic!("expected handle");
        };
        let RpcResponse::Handle { handle: h_ring } =
            bool_op(RegionOp::Difference, h_out, h_hole, &mut cache, &mut pins)
        else {
            panic!("expected handle");
        };
        let RpcResponse::Handle { handle: h_nested } = bool_op(RegionOp::Union, h_ring, h_isl, &mut cache, &mut pins)
        else {
            panic!("expected handle");
        };

        let RpcResponse::RegionComponents { components: comps } = components(h_nested, &mut cache) else {
            panic!("expected RegionComponents");
        };
        assert_eq!(comps.len(), 2);

        let RpcResponse::PointClasses { classes } =
            sign(h_nested, &[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [3.0, 0.0], [5.0, 0.0]], &mut cache)
        else {
            panic!("expected PointClasses");
        };
        assert_eq!(classes, vec![2, 0, 2, 1, 0]);

        let RpcResponse::Handle { handle: h_planar } = register_region_mesh(h_nested, &mut cache, &mut pins) else {
            panic!("expected planar mesh handle");
        };
        let RpcResponse::Handle { handle: h_planar_hit } = register_region_mesh(h_nested, &mut cache, &mut pins) else {
            panic!("expected cached planar mesh handle");
        };
        assert_eq!(h_planar, h_planar_hit);

        let RpcResponse::Handle { handle: h_mesh } =
            register_extrude_mesh(h_nested, ExtrudeSpec::default(), &mut cache, &mut pins)
        else {
            panic!("expected extruded mesh handle");
        };
        assert_ne!(h_planar, h_mesh, "RegisterRegion and RegisterExtrude must not collide in cache");
        let mesh = cache.get_mesh(h_mesh).expect("extruded mesh cached");
        assert!(mathdraw_core::is_watertight_mesh(mesh));

        assert!(matches!(
            register_region_mesh(GeomHandle(999_999), &mut cache, &mut pins),
            RpcResponse::Err { error } if error.code == "INVALID_HANDLE"
        ));
        assert!(matches!(
            register_extrude_mesh(GeomHandle(999_999), ExtrudeSpec::default(), &mut cache, &mut pins),
            RpcResponse::Err { error } if error.code == "INVALID_HANDLE"
        ));
    }
}
