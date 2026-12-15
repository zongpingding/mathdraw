use crate::cache::{hash_bytes, hash_serde, DaemonCache, OpCacheKey};
use crate::protocol::{AssetImportKind, EngineError, RpcResponse};
use mathdraw_core::{
    build_path2d_asset, layout_plain_text, layout_plain_text_with, load_asset_auto, load_mesh_file, load_pdf_doc,
    load_raster_image, load_svg_file, parse_svg_path_asset_with, Asset2D, AssetFlattenSpec, ColorRgba, FormulaBackend,
    GeomHandle, MeshImportSpec, Path2DItem, StrokeStyle,
};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

use super::geometry::cache_mesh_with_key;

pub(super) fn extrude_asset(
    asset: GeomHandle,
    height: f64,
    extrusion: mathdraw_core::ExtrudeSpec,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let Some(hash) = cache.content_hash_of(asset).filter(|_| cache.get_asset(asset).is_some()) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "unknown vector asset") };
    };
    cache_mesh_with_key(
        "ExtrudeAsset",
        vec![hash],
        hash_serde(&(height, extrusion)),
        |cache| {
            let source = cache.asset_ref(asset).ok_or("expected a vector asset")?;
            source.extrude(height, extrusion)
        },
        cache,
        pins,
    )
}

fn file_mtime_hash(path: &Path) -> u64 {
    let meta = fs::metadata(path).ok();
    let len = meta.as_ref().map_or(0, |m| m.len());
    let secs = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64);
    hash_serde(&(path.to_string_lossy().as_ref(), len, secs))
}

pub(super) fn import_asset(
    path_str: &str,
    kind: &AssetImportKind,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let path = Path::new(path_str);
    let mtime_h = file_mtime_hash(path);
    let key = OpCacheKey { op_name: "import_asset", input_hashes: vec![mtime_h], params_hash: hash_serde(kind) };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        if let Some(asset) = cache.get_asset(cached[0]) {
            let (width_pt, height_pt) = asset.size_pt();
            return RpcResponse::AssetInfo { handle: cached[0], width_pt, height_pt };
        }
    }

    let loaded = match kind {
        AssetImportKind::Auto => load_asset_auto(path),
        AssetImportKind::Svg => load_svg_file(path).map_err(|m| ("ASSET_PARSE_ERROR".to_string(), m)),
        AssetImportKind::Image => load_raster_image(path).map_err(|m| ("ASSET_PARSE_ERROR".to_string(), m)),
        AssetImportKind::PdfPage { page } => load_pdf_doc(path)
            .and_then(|doc| mathdraw_core::extract_pdf_page(&doc, *page))
            .map_err(|m| ("ASSET_PARSE_ERROR".to_string(), m)),
    };

    match loaded {
        Ok(asset) => {
            let (width_pt, height_pt) = asset.size_pt();
            let ch = key.params_hash ^ key.input_hashes.first().copied().unwrap_or(0);
            let handle = cache.insert_asset(asset, ch, pins);
            cache.insert_op_result(key, vec![handle]);
            RpcResponse::AssetInfo { handle, width_pt, height_pt }
        }
        Err((code, msg)) => RpcResponse::Err { error: EngineError::new(&code, msg) },
    }
}

pub(super) fn import_pdf_doc(path_str: &str, cache: &mut DaemonCache, pins: &mut HashSet<GeomHandle>) -> RpcResponse {
    let path = Path::new(path_str);
    let mtime_h = file_mtime_hash(path);
    let key = OpCacheKey { op_name: "import_pdf_doc", input_hashes: vec![mtime_h], params_hash: 0 };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        if let Some(doc) = cache.get_pdf_doc(cached[0]) {
            return RpcResponse::PdfDocInfo { handle: cached[0], page_count: doc.page_count };
        }
    }
    match load_pdf_doc(path) {
        Ok(doc) => {
            let page_count = doc.page_count;
            let handle = cache.insert_pdf_doc(doc, mtime_h, pins);
            cache.insert_op_result(key, vec![handle]);
            RpcResponse::PdfDocInfo { handle, page_count }
        }
        Err(msg) => RpcResponse::Err { error: EngineError::new("PDF_IMPORT_ERROR", msg) },
    }
}

pub(super) fn extract_pdf_page(
    doc_handle: GeomHandle,
    page: usize,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let Some(doc_hash) = cache.content_hash_of(doc_handle) else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "missing PdfDoc handle") };
    };
    let key = OpCacheKey { op_name: "extract_pdf_page", input_hashes: vec![doc_hash], params_hash: hash_serde(&page) };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        if let Some(asset) = cache.get_asset(cached[0]) {
            let (width_pt, height_pt) = asset.size_pt();
            return RpcResponse::AssetInfo { handle: cached[0], width_pt, height_pt };
        }
    }
    let Some(doc) = cache.get_pdf_doc(doc_handle).cloned() else {
        return RpcResponse::Err { error: EngineError::new("INVALID_HANDLE", "handle is not a PdfDoc") };
    };
    match mathdraw_core::extract_pdf_page(&doc, page) {
        Ok(asset) => {
            let (width_pt, height_pt) = asset.size_pt();
            let ch = key.params_hash ^ key.input_hashes.first().copied().unwrap_or(0);
            let handle = cache.insert_asset(asset, ch, pins);
            cache.insert_op_result(key, vec![handle]);
            RpcResponse::AssetInfo { handle, width_pt, height_pt }
        }
        Err(msg) => RpcResponse::Err { error: EngineError::new("PDF_PAGE_ERROR", msg) },
    }
}

pub(super) fn text_layout(
    text: &str,
    font_size_pt: f64,
    font_path: Option<&str>,
    color: ColorRgba,
    flatten_opts: Option<AssetFlattenSpec>,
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
            return RpcResponse::AssetInfo { handle: cached[0], width_pt, height_pt };
        }
    }
    let res = match flatten_opts {
        Some(opts) => layout_plain_text_with(text, font_size_pt, font_path.map(Path::new), color, &opts),
        None => layout_plain_text(text, font_size_pt, font_path.map(Path::new), color),
    };
    match res {
        Ok(asset) => {
            let (width_pt, height_pt) = asset.size_pt();
            let ch = key.params_hash ^ key.input_hashes.first().copied().unwrap_or(0);
            let handle = cache.insert_asset(asset, ch, pins);
            cache.insert_op_result(key, vec![handle]);
            RpcResponse::AssetInfo { handle, width_pt, height_pt }
        }
        Err(msg) => RpcResponse::Err { error: EngineError::new("TEXT_LAYOUT_ERROR", msg) },
    }
}

pub(super) fn formula(
    backend: FormulaBackend,
    source: &str,
    as_asset: bool,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let fail =
        |msg: String| RpcResponse::Err { error: EngineError::new("FORMULA_ERROR", format!("{backend:?}: {msg}")) };
    let stamp = match backend.fingerprint() {
        Ok(s) => s,
        Err(e) => return fail(e),
    };
    let params_hash = hash_serde(&(stamp, source));
    let key = OpCacheKey { op_name: "formula", input_hashes: Vec::new(), params_hash };
    let (asset, layout) = match cache.lookup_op(&key, pins) {
        Some(pair) => (pair[0], pair[1]),
        None => {
            let compiled = match backend.provider().compile(source) {
                Ok(c) => c,
                Err(e) => return fail(e),
            };
            let a = cache.insert_asset(compiled.asset, hash_serde(&(params_hash, "asset")), pins);
            let l = cache.insert_formula(compiled.layout, hash_serde(&(params_hash, "layout")), pins);
            cache.insert_op_result(key, vec![a, l]);
            (a, l)
        }
    };
    if as_asset {
        let Some(a) = cache.get_asset(asset) else { return fail("missing formula asset".into()) };
        let (width_pt, height_pt) = a.size_pt();
        return RpcResponse::AssetInfo { handle: asset, width_pt, height_pt };
    }
    let Some(l) = cache.get_formula(layout) else { return fail("missing formula layout".into()) };
    RpcResponse::FormulaLayout { width_pt: l.width_pt, height_pt: l.height_pt, paths: l.paths.clone() }
}

fn asset_dims(asset: &Asset2D) -> (f64, f64) {
    match asset {
        Asset2D::Vector { width_pt, height_pt, .. } => (*width_pt, *height_pt),
        Asset2D::Raster { width_pt, height_pt, .. } => (*width_pt, *height_pt),
    }
}

fn cache_asset_with_key(
    op_name: &'static str,
    params_hash: u64,
    build_fn: impl FnOnce() -> Result<Asset2D, String>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let key = OpCacheKey { op_name, input_hashes: Vec::new(), params_hash };
    if let Some(handles) = cache.lookup_op(&key, pins) {
        if let Some(&h) = handles.first() {
            if let Some(asset) = cache.get_asset(h) {
                let (w, ht) = asset_dims(asset);
                return RpcResponse::AssetInfo { handle: h, width_pt: w, height_pt: ht };
            }
        }
    }
    match build_fn() {
        Ok(asset) => {
            let (w, ht) = asset_dims(&asset);
            let h = cache.insert_asset(asset, params_hash, pins);
            cache.insert_op_result(key, vec![h]);
            RpcResponse::AssetInfo { handle: h, width_pt: w, height_pt: ht }
        }
        Err(msg) => RpcResponse::Err { error: EngineError::new("PATH2D_ERROR", msg) },
    }
}

pub(super) fn build_path2d(
    items: &[Path2DItem],
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let params_hash = hash_serde(&items);
    cache_asset_with_key("BuildPath2D", params_hash, || build_path2d_asset(items), cache, pins)
}

pub(super) fn parse_svg_path(
    d: &str,
    fill: Option<ColorRgba>,
    stroke: Option<StrokeStyle>,
    flatten_opts: Option<AssetFlattenSpec>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let opts = flatten_opts.unwrap_or_default();
    let params_hash = hash_serde(&(d, fill, &stroke, opts));
    cache_asset_with_key("ParseSvgPath", params_hash, || parse_svg_path_asset_with(d, fill, stroke, &opts), cache, pins)
}

pub(super) fn import_mesh3d(
    path: &str,
    opts: MeshImportSpec,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let p_ref = Path::new(path);
    let mtime_ns = fs::metadata(p_ref)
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
    cache_mesh_with_key("ImportMesh3D", Vec::new(), params_hash, |_| load_mesh_file(p_ref, opts), cache, pins)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formula_handles_are_shared_within_a_backend() {
        let mut cache = DaemonCache::new(crate::cache::DaemonCacheConfig { max_bytes: 1 << 20 });
        let mut pins = HashSet::new();
        let mut assets = HashSet::new();
        for backend in [FormulaBackend::LaTeX, FormulaBackend::Typst] {
            if backend.fingerprint().is_err() {
                continue;
            }
            assert!(matches!(formula(backend, "x", false, &mut cache, &mut pins), RpcResponse::FormulaLayout { .. }));
            let old = pins.clone();
            let RpcResponse::AssetInfo { handle, .. } = formula(backend, "x", true, &mut cache, &mut pins) else {
                panic!("expected asset")
            };
            assert_eq!(pins, old);
            assert!(assets.insert(handle));
        }
    }
}
