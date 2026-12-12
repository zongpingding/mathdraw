use std::collections::HashSet;

use glam::DVec3;
use mathdraw_core::{
    load_mesh_file, MeshImportOpts,
    build_cone_with_apex_eps, build_extrude, build_instanced_mesh, build_loft,
    build_path2d_asset, build_polyhedron, build_revolve_with_opts, parse_svg_path_asset_with_opts,
    Asset2D, AssetFlattenOpts, CameraSpec, RevolveOptions, TuningSpec,
    ColorRgba, Colormap, CurveMarker, GeomHandle, GeomInput, Marker3D, MarkerKind, Overlay2DLayer,
    Path2DItem, RenderedScene2D, StampedAsset2D, StrokeStyle, TriMesh3D,
};

use crate::cache::{hash_bytes, DaemonCache, OpCacheKey};
use crate::dispatch::resolve_geom_input;
use crate::protocol::{
    CameraRef, CurveMarkerRef, Diagram2DRef, EngineError, Marker3DRef, MarkerKindRef,
    Overlay2DLayerRef, RpcResponse,
};

fn hash_serde<T: serde::Serialize>(val: &T) -> u64 {
    let bytes = rmp_serde::to_vec(val).unwrap_or_default();
    hash_bytes(&bytes)
}

fn asset_dims(asset: &Asset2D) -> (f64, f64) {
    match asset {
        Asset2D::Vector {
            width_pt,
            height_pt,
            ..
        } => (*width_pt, *height_pt),
        Asset2D::Raster { width_pt, height_pt, .. } => (*width_pt, *height_pt),
    }
}

fn cache_mesh_with_key(
    op_name: &'static str,
    input_hashes: Vec<u64>,
    params_hash: u64,
    build_fn: impl FnOnce() -> Result<TriMesh3D, String>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let key = OpCacheKey {
        op_name,
        input_hashes,
        params_hash,
    };
    if let Some(handles) = cache.lookup_op(&key, pins) {
        if let Some(&h) = handles.first() {
            return RpcResponse::Handle { handle: h };
        }
    }
    match build_fn() {
        Ok(mesh) => {
            let content_hash = hash_serde(&(op_name, &key.input_hashes, params_hash));
            let h = cache.insert_mesh(mesh, content_hash, pins);
            cache.insert_op_result(key, vec![h]);
            RpcResponse::Handle { handle: h }
        }
        Err(msg) => RpcResponse::Err {
            error: EngineError::new("SOLIDS_ERROR", msg),
        },
    }
}

fn cache_asset_with_key(
    op_name: &'static str,
    params_hash: u64,
    build_fn: impl FnOnce() -> Result<Asset2D, String>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let key = OpCacheKey {
        op_name,
        input_hashes: Vec::new(),
        params_hash,
    };
    if let Some(handles) = cache.lookup_op(&key, pins) {
        if let Some(&h) = handles.first() {
            if let Some(asset) = cache.get_asset(h) {
                let (w, ht) = asset_dims(asset);
                return RpcResponse::AssetInfo {
                    handle: h,
                    width_pt: w,
                    height_pt: ht,
                };
            }
        }
    }
    match build_fn() {
        Ok(asset) => {
            let (w, ht) = asset_dims(&asset);
            let h = cache.insert_asset(asset, params_hash, pins);
            cache.insert_op_result(key, vec![h]);
            RpcResponse::AssetInfo {
                handle: h,
                width_pt: w,
                height_pt: ht,
            }
        }
        Err(msg) => RpcResponse::Err {
            error: EngineError::new("PATH2D_ERROR", msg),
        },
    }
}

pub fn handle_build_path2d(
    items: &[Path2DItem],
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let params_hash = hash_serde(&items);
    cache_asset_with_key("BuildPath2D", params_hash, || build_path2d_asset(items), cache, pins)
}

pub fn handle_parse_svg_path(
    d: &str,
    fill: Option<ColorRgba>,
    stroke: Option<StrokeStyle>,
    flatten_opts: Option<AssetFlattenOpts>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let opts = flatten_opts.unwrap_or_default();
    let params_hash = hash_serde(&(d, fill, &stroke, opts));
    cache_asset_with_key(
        "ParseSvgPath",
        params_hash,
        || parse_svg_path_asset_with_opts(d, fill, stroke, &opts),
        cache,
        pins,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn handle_register_cone(
    center: [f64; 3],
    r_bottom: f64,
    r_top: f64,
    height: f64,
    u_segs: usize,
    v_segs: usize,
    capped: bool,
    apex_eps_ratio: Option<f64>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let eps = apex_eps_ratio.unwrap_or(1e-4);
    let params_hash = hash_serde(&(center, r_bottom, r_top, height, u_segs, v_segs, capped, eps));
    cache_mesh_with_key(
        "RegisterCone",
        Vec::new(),
        params_hash,
        || {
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

pub fn handle_register_loft(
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
        || {
            let secs: Vec<Vec<DVec3>> = sections
                .iter()
                .map(|s| s.iter().map(|&p| DVec3::from_array(p)).collect())
                .collect();
            build_loft(&secs, u_segs, v_subdivs, closed_u, smooth_v)
        },
        cache,
        pins,
    )
}

pub fn handle_register_polyhedron(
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
        || {
            let verts: Vec<DVec3> = vertices.iter().map(|&p| DVec3::from_array(p)).collect();
            build_polyhedron(&verts, faces)
        },
        cache,
        pins,
    )
}

pub fn handle_register_revolve(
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
        || {
            let prof: Vec<(f64, f64)> = profile_rz.iter().map(|p| (p[0], p[1])).collect();
            build_revolve_with_opts(&prof, angle_range, u_segs, opts)
        },
        cache,
        pins,
    )
}

pub fn handle_register_extrude(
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
        || {
            let prof: Vec<(f64, f64)> = profile_xy.iter().map(|p| (p[0], p[1])).collect();
            build_extrude(&prof, height, v_segs, capped)
        },
        cache,
        pins,
    )
}

pub fn handle_build_instanced_mesh(
    target: &GeomInput,
    instances: &[([f64; 16], Option<[f32; 3]>)],
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (h_in, hash_in) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(e) => return RpcResponse::Err { error: e },
    };
    let Some(proto) = cache.get_mesh(h_in).cloned() else {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_HANDLE", "prototype mesh not found"),
        };
    };
    let params_hash = hash_serde(&instances);
    cache_mesh_with_key(
        "BuildInstancedMesh",
        vec![hash_in],
        params_hash,
        || Ok(build_instanced_mesh(&proto, instances)),
        cache,
        pins,
    )
}

pub fn handle_apply_scalar_colormap(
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
    let Some(mesh) = cache.get_mesh(h_in).cloned() else {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_HANDLE", "target mesh not found"),
        };
    };
    let params_hash = hash_serde(&(scalars, palette, range));
    cache_mesh_with_key(
        "ApplyScalarColormap",
        vec![hash_in],
        params_hash,
        || Ok(mesh.with_scalar_colormap_range(scalars, range, palette)),
        cache,
        pins,
    )
}

pub fn handle_set_vertex_colors(
    target: &GeomInput,
    colors: &[[f32; 3]],
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (h_in, hash_in) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(e) => return RpcResponse::Err { error: e },
    };
    let Some(mesh) = cache.get_mesh(h_in).cloned() else {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_HANDLE", "target mesh not found"),
        };
    };
    let params_hash = hash_serde(&colors);
    cache_mesh_with_key(
        "SetVertexColors",
        vec![hash_in],
        params_hash,
        || Ok(mesh.with_vertex_colors(colors.to_vec())),
        cache,
        pins,
    )
}

pub fn handle_bounding_box(
    target: &GeomInput,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (h_in, _) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(e) => return RpcResponse::Err { error: e },
    };
    let Some(mesh) = cache.get_mesh(h_in) else {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_HANDLE", "target mesh not found"),
        };
    };
    let (min, max) = mesh.bounding_box();
    RpcResponse::BBox { min, max }
}

pub fn handle_project_point(
    camera: CameraRef,
    viewport_pt: [f64; 2],
    point: [f64; 3],
) -> RpcResponse {
    let eye = DVec3::from_array(camera.eye);
    let target = DVec3::from_array(camera.target);
    let near = camera.near.unwrap_or(0.05);
    let far = camera.far.unwrap_or(500.0);
    let cam = match camera.ortho_half_height {
        Some(hh) => CameraSpec::orthographic_with_clip(eye, target, hh, near, far),
        None => CameraSpec::perspective_with_clip(eye, target, camera.fov_y_deg, near, far),
    };
    let pt = cam
        .project_point(DVec3::from_array(point), (viewport_pt[0], viewport_pt[1]))
        .map(|(p2, _)| [p2.x, p2.y]);
    RpcResponse::ProjectedPt { point: pt }
}

pub fn resolve_overlay_layer(
    layer_ref: &Overlay2DLayerRef,
    cache: &mut DaemonCache,
) -> Overlay2DLayer {
    let mut stamped_assets = Vec::new();
    for st in &layer_ref.stamps {
        if let Some(Asset2D::Vector { shapes, .. }) = cache.get_asset(st.asset) {
            let mut cloned = shapes.clone();
            if let Some(col) = st.color_override {
                for sh in &mut cloned {
                    if sh.fill.is_some() {
                        sh.fill = Some(col);
                    }
                }
            }
            stamped_assets.push(StampedAsset2D {
                x_pt: st.x_pt,
                y_pt: st.y_pt,
                width_pt: st.width_pt,
                height_pt: st.height_pt,
                shapes: cloned,
            });
        }
    }
    Overlay2DLayer {
        clip_cmds: layer_ref.clip_cmds.clone(),
        items: layer_ref.items.clone(),
        stamped_assets,
    }
}

pub fn resolve_curve_markers(
    markers: &[CurveMarkerRef],
    cache: &mut DaemonCache,
) -> Vec<CurveMarker> {
    let mut out = Vec::new();
    for m in markers {
        match &m.kind {
            MarkerKindRef::ScreenAsset {
                asset,
                width_pt,
                height_pt,
                color,
            } => {
                if let Some(a) = cache.get_asset(*asset) {
                    out.push(CurveMarker {
                        position: m.position,
                        kind: MarkerKind::ScreenAsset {
                            asset: a.clone(),
                            width_pt: *width_pt,
                            height_pt: *height_pt,
                            color: *color,
                        },
                    });
                }
            }
            MarkerKindRef::Cone3D {
                radius,
                length,
                color,
                align,
            } => {
                let core_align = match align {
                    crate::protocol::ConeAlignRef::Chord => mathdraw_core::markers::ConeAlign::Chord,
                    crate::protocol::ConeAlignRef::BaseTangent => {
                        mathdraw_core::markers::ConeAlign::BaseTangent
                    }
                };
                out.push(CurveMarker {
                    position: m.position,
                    kind: MarkerKind::Cone3D {
                        radius: *radius,
                        length: *length,
                        color: *color,
                        align: core_align,
                    },
                });
            }
        }
    }
    out
}

pub fn resolve_markers_3d(markers: &[Marker3DRef], cache: &mut DaemonCache) -> Vec<Marker3D> {
    let mut out = Vec::new();
    for m in markers {
        if let Some(a) = cache.get_asset(m.asset) {
            out.push(Marker3D {
                position: DVec3::from_array(m.position),
                asset: a.clone(),
                width_pt: m.width_pt,
                height_pt: m.height_pt,
                color: m.color,
                depth_test: m.depth_test,
            });
        }
    }
    out
}

pub fn handle_render_2d_overlay(
    viewport_pt: [f64; 2],
    layer_ref: &Overlay2DLayerRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let layer = resolve_overlay_layer(layer_ref, cache);
    let rendered = RenderedScene2D {
        viewport_pt: (viewport_pt[0], viewport_pt[1]),
        meshes: Vec::new(),
        curves: Vec::new(),
        wrapped_polys: Vec::new(),
        wrapped_rasters: Vec::new(),
        labels: Vec::new(),
        hidden_markers: Vec::new(),
        overlays_2d: vec![layer],
        tuning: TuningSpec::default(),
    };
    let h = hash_serde(&(viewport_pt, layer_ref));
    let panel_id = cache.insert_panel(rendered, h, pins);
    RpcResponse::Diagram {
        diagram: Diagram2DRef::Panel {
            id: panel_id.0,
            width_pt: viewport_pt[0],
            height_pt: viewport_pt[1],
        },
    }
}

pub fn handle_import_mesh3d(
    path: &str,
    opts: MeshImportOpts,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let p_ref = std::path::Path::new(path);
    let mtime_ns = std::fs::metadata(p_ref)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut buf = Vec::new();
    buf.extend_from_slice(path.as_bytes());
    buf.extend_from_slice(&mtime_ns.to_le_bytes());
    buf.extend_from_slice(&opts.crease_angle_deg.to_le_bytes());
    buf.push(u8::from(opts.recompute_normals));
    buf.push(u8::from(opts.normalize_unit));
    let params_hash = hash_bytes(&buf);
    cache_mesh_with_key(
        "ImportMesh3D",
        Vec::new(),
        params_hash,
        || load_mesh_file(p_ref, opts),
        cache,
        pins,
    )
}
