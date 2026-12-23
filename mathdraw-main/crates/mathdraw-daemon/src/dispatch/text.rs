use crate::cache::{hash_serde, DaemonCache, OpCacheKey};
use crate::protocol::{EngineError, RpcRequest, RpcResponse};
use mathdraw_core::text::{GlyphRun, TextError};
use mathdraw_core::{ColorRgba, GeomHandle};
use std::collections::HashSet;
use std::sync::Arc;

impl From<TextError> for EngineError {
    fn from(e: TextError) -> Self {
        Self::new(e.code, e.message)
    }
}

type Pins = HashSet<GeomHandle>;
type Reply = Result<RpcResponse, EngineError>;

fn cached_run(
    cache: &mut DaemonCache,
    pins: &mut Pins,
    hash: u64,
    build: impl FnOnce() -> Result<GlyphRun, TextError>,
) -> Reply {
    let key = OpCacheKey { op_name: "glyph_run", input_hashes: vec![], params_hash: hash };
    let handle = if let Some(hit) = cache.lookup_op(&key, pins) {
        hit[0]
    } else {
        let h = cache.insert_run(Arc::new(build()?), hash, pins)?;
        cache.insert_op_result(key, vec![h]);
        h
    };
    Ok(RpcResponse::GlyphRunInfo { handle, metrics: cache.run(handle)?.metrics })
}

fn asset(cache: &mut DaemonCache, pins: &mut Pins, run: GeomHandle, color: ColorRgba) -> Reply {
    let glyphs = cache.run(run)?;
    if ![color.r, color.g, color.b, color.a].into_iter().all(f32::is_finite) {
        return Err(EngineError::new("INVALID_COLOR", "assetGlyphRun requires finite components"));
    }
    let id = cache.content_hash_of(run).ok_or_else(|| EngineError::new("INVALID_HANDLE", "missing run hash"))?;
    let key = OpCacheKey { op_name: "glyph_asset", input_hashes: vec![id], params_hash: hash_serde(&color) };
    let handle = if let Some(hit) = cache.lookup_op(&key, pins) {
        hit[0]
    } else {
        let h = cache.insert_text_asset(&glyphs, color, hash_serde(&(id, color)), pins)?;
        cache.insert_op_result(key, vec![h]);
        h
    };
    let (width_pt, height_pt) = glyphs.asset(color).size_pt();
    Ok(RpcResponse::AssetInfo { handle, width_pt, height_pt })
}

pub(super) fn dispatch(req: RpcRequest, cache: &mut DaemonCache, pins: &mut Pins) -> Reply {
    use RpcRequest::*;
    match req {
        ShapeText { text_spec: s, text } => {
            let font = cache.font(&s.font)?;
            let hash = hash_serde(&("shape", font.key(), s.size_pt, &s.shaping, &text));
            cached_run(cache, pins, hash, || font.shape(&s.shaping, s.size_pt, &text))
        }
        BuildPositionedGlyphRun { spec: s, items } => {
            let font = cache.font(&s.font)?;
            let hash = hash_serde(&("positioned", font.key(), s.size_pt, s.advance, &s.text, &items));
            cached_run(cache, pins, hash, || font.positioned(s.size_pt, s.advance, s.text, items))
        }
        GetGlyphRunItems { run } => Ok(RpcResponse::GlyphItems { items: cache.run(run)?.items.clone() }),
        BuildGlyphRunAsset { run, color } => asset(cache, pins, run, color),
        GetGlyphOutline { font, gid } => {
            Ok(RpcResponse::GlyphPaths { paths: vec![cache.font(&font)?.glyph_outline(gid)?] })
        }
        GetRunOutlines { run } => Ok(RpcResponse::GlyphPaths { paths: cache.run(run)?.outlines()? }),
        _ => Err(EngineError::new("INVALID_REQUEST", "expected text request")),
    }
}
