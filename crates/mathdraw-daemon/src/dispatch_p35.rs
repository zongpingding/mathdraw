use std::collections::HashSet;
use std::path::Path;

use glam::{DMat4, DVec3};
use mathdraw_core::{
    extract_pdf_page, intersect_curve_surface, layout_plain_text, layout_plain_text_with_opts,
    AssetFlattenOpts,
    load_asset_auto, load_pdf_doc, load_raster_image, load_svg_file, wrap_asset_onto_host,
    ColorRgba, DvisvgmProvider, GeomHandle, GeomInput, ParamSurfaceGrid,
    TriMesh3D, UVRect, WrapOptions,
};

use crate::cache::{hash_bytes, DaemonCache, OpCacheKey};
use crate::dispatch::resolve_geom_input;
use crate::protocol::{AssetImportKind, EngineError, RpcResponse, RpcWrapOptions};

fn hash_serde<T: serde::Serialize>(val: &T) -> u64 {
    let bytes = rmp_serde::to_vec(val).unwrap_or_default();
    hash_bytes(&bytes)
}

fn file_mtime_hash(path: &Path) -> u64 {
    let meta = std::fs::metadata(path).ok();
    let len = meta.as_ref().map_or(0, |m| m.len());
    let secs = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64);
    hash_serde(&(path.to_string_lossy().as_ref(), len, secs))
}

pub fn handle_register_param_surface(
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
    let key = OpCacheKey {
        op_name: "param_surface",
        input_hashes: Vec::new(),
        params_hash,
    };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Handle { handle: cached[0] };
    }
    let mesh = TriMesh3D::from_param_grid(grid, params_hash);
    let handle = cache.insert_mesh(mesh, params_hash, pins);
    cache.insert_op_result(key, vec![handle]);
    RpcResponse::Handle { handle }
}

pub fn handle_transform_mesh(
    target: &GeomInput,
    matrix: [f64; 16],
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (h, h_hash) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let key = OpCacheKey {
        op_name: "transform_mesh",
        input_hashes: vec![h_hash],
        params_hash: hash_serde(&matrix),
    };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Handle { handle: cached[0] };
    }
    let Some(base) = cache.get_mesh(h).cloned() else {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_HANDLE", "missing target mesh for transform"),
        };
    };
    let mat = DMat4::from_cols_array(&matrix);
    let transformed = base.transform_affine(mat);
    let ch = hash_serde(&(h_hash, matrix));
    let handle = cache.insert_mesh(transformed, ch, pins);
    cache.insert_op_result(key, vec![handle]);
    RpcResponse::Handle { handle }
}

pub fn handle_intersect_curve_surface(
    curve: &[[f64; 3]],
    target: &GeomInput,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let (h, _) = match resolve_geom_input(target, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let Some(mesh) = cache.get_mesh(h).cloned() else {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_HANDLE", "missing target mesh for intersection"),
        };
    };
    let pts: Vec<DVec3> = curve.iter().map(|p| DVec3::from_array(*p)).collect();
    let hits: Vec<[f64; 3]> = intersect_curve_surface(&pts, &mesh)
        .into_iter()
        .map(|p| p.to_array())
        .collect();
    RpcResponse::Points3D { points: hits }
}

pub fn handle_import_asset(
    path_str: &str,
    kind: &AssetImportKind,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let path = Path::new(path_str);
    let mtime_h = file_mtime_hash(path);
    let key = OpCacheKey {
        op_name: "import_asset",
        input_hashes: vec![mtime_h],
        params_hash: hash_serde(kind),
    };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        if let Some(asset) = cache.get_asset(cached[0]) {
            let (width_pt, height_pt) = asset.size_pt();
            return RpcResponse::AssetInfo {
                handle: cached[0],
                width_pt,
                height_pt,
            };
        }
    }

    let loaded = match kind {
        AssetImportKind::Auto => load_asset_auto(path),
        AssetImportKind::Svg => {
            load_svg_file(path).map_err(|m| ("ASSET_PARSE_ERROR".to_string(), m))
        }
        AssetImportKind::Image => {
            load_raster_image(path).map_err(|m| ("ASSET_PARSE_ERROR".to_string(), m))
        }
        AssetImportKind::PdfPage { page } => load_pdf_doc(path)
            .and_then(|doc| extract_pdf_page(&doc, *page))
            .map_err(|m| ("ASSET_PARSE_ERROR".to_string(), m)),
    };

    match loaded {
        Ok(asset) => {
            let (width_pt, height_pt) = asset.size_pt();
            let ch = key.params_hash ^ key.input_hashes.first().copied().unwrap_or(0);
            let handle = cache.insert_asset(asset, ch, pins);
            cache.insert_op_result(key, vec![handle]);
            RpcResponse::AssetInfo {
                handle,
                width_pt,
                height_pt,
            }
        }
        Err((code, msg)) => RpcResponse::Err {
            error: EngineError::new(&code, msg),
        },
    }
}

pub fn handle_import_pdf_doc(
    path_str: &str,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let path = Path::new(path_str);
    let mtime_h = file_mtime_hash(path);
    let key = OpCacheKey {
        op_name: "import_pdf_doc",
        input_hashes: vec![mtime_h],
        params_hash: 0,
    };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        if let Some(doc) = cache.get_pdf_doc(cached[0]) {
            return RpcResponse::PdfDocInfo {
                handle: cached[0],
                page_count: doc.page_count,
            };
        }
    }
    match load_pdf_doc(path) {
        Ok(doc) => {
            let page_count = doc.page_count;
            let handle = cache.insert_pdf_doc(doc, mtime_h, pins);
            cache.insert_op_result(key, vec![handle]);
            RpcResponse::PdfDocInfo { handle, page_count }
        }
        Err(msg) => RpcResponse::Err {
            error: EngineError::new("PDF_IMPORT_ERROR", msg),
        },
    }
}

pub fn handle_extract_pdf_page(
    doc_handle: GeomHandle,
    page: usize,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let Some(doc_hash) = cache.content_hash_of(doc_handle) else {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_HANDLE", "missing PdfDoc handle"),
        };
    };
    let key = OpCacheKey {
        op_name: "extract_pdf_page",
        input_hashes: vec![doc_hash],
        params_hash: hash_serde(&page),
    };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        if let Some(asset) = cache.get_asset(cached[0]) {
            let (width_pt, height_pt) = asset.size_pt();
            return RpcResponse::AssetInfo {
                handle: cached[0],
                width_pt,
                height_pt,
            };
        }
    }
    let Some(doc) = cache.get_pdf_doc(doc_handle).cloned() else {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_HANDLE", "handle is not a PdfDoc"),
        };
    };
    match extract_pdf_page(&doc, page) {
        Ok(asset) => {
            let (width_pt, height_pt) = asset.size_pt();
            let ch = key.params_hash ^ key.input_hashes.first().copied().unwrap_or(0);
            let handle = cache.insert_asset(asset, ch, pins);
            cache.insert_op_result(key, vec![handle]);
            RpcResponse::AssetInfo {
                handle,
                width_pt,
                height_pt,
            }
        }
        Err(msg) => RpcResponse::Err {
            error: EngineError::new("PDF_PAGE_ERROR", msg),
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub fn handle_text_layout(
    text: &str,
    font_size_pt: f64,
    font_path: Option<&str>,
    color: ColorRgba,
    flatten_opts: Option<AssetFlattenOpts>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let key = OpCacheKey {
        op_name: "text_layout",
        input_hashes: Vec::new(),
        params_hash: hash_serde(&(text, font_size_pt, font_path, color, flatten_opts)),
    };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        if let Some(asset) = cache.get_asset(cached[0]) {
            let (width_pt, height_pt) = asset.size_pt();
            return RpcResponse::AssetInfo {
                handle: cached[0],
                width_pt,
                height_pt,
            };
        }
    }
    let res = match flatten_opts {
        Some(opts) => layout_plain_text_with_opts(text, font_size_pt, font_path.map(Path::new), color, &opts),
        None => layout_plain_text(text, font_size_pt, font_path.map(Path::new), color),
    };
    match res {
        Ok(asset) => {
            let (width_pt, height_pt) = asset.size_pt();
            let ch = key.params_hash ^ key.input_hashes.first().copied().unwrap_or(0);
            let handle = cache.insert_asset(asset, ch, pins);
            cache.insert_op_result(key, vec![handle]);
            RpcResponse::AssetInfo {
                handle,
                width_pt,
                height_pt,
            }
        }
        Err(msg) => RpcResponse::Err {
            error: EngineError::new("TEXT_LAYOUT_ERROR", msg),
        },
    }
}

pub fn handle_tex_asset(
    source: &str,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let key = OpCacheKey {
        op_name: "tex_asset",
        input_hashes: Vec::new(),
        params_hash: hash_serde(&source),
    };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        if let Some(asset) = cache.get_asset(cached[0]) {
            let (width_pt, height_pt) = asset.size_pt();
            return RpcResponse::AssetInfo {
                handle: cached[0],
                width_pt,
                height_pt,
            };
        }
    }
    match DvisvgmProvider.layout_tex_asset(source) {
        Ok(asset) => {
            let (width_pt, height_pt) = asset.size_pt();
            let ch = key.params_hash;
            let handle = cache.insert_asset(asset, ch, pins);
            cache.insert_op_result(key, vec![handle]);
            RpcResponse::AssetInfo {
                handle,
                width_pt,
                height_pt,
            }
        }
        Err(msg) => RpcResponse::Err {
            error: EngineError::new("FORMULA_ERROR", msg),
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub fn handle_wrap_asset_onto(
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
        return RpcResponse::Err {
            error: EngineError::new("INVALID_HANDLE", "missing Asset2D handle"),
        };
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
        return RpcResponse::Err {
            error: EngineError::new("INVALID_HANDLE", "handle is not an Asset2D"),
        };
    };
    let wrapped = wrap_asset_onto_host(
        &host,
        rect,
        WrapOptions {
            wrap_lift: opts.wrap_lift,
            max_subdiv_step: opts.max_subdiv_step,
        },
        &asset,
        fill_visible,
        fill_hidden,
    );
    let ch = key.params_hash ^ h_hash ^ a_hash;
    let handle = cache.insert_wrapped_asset(wrapped, ch, pins);
    cache.insert_op_result(key, vec![handle]);
    RpcResponse::Handle { handle }
}
