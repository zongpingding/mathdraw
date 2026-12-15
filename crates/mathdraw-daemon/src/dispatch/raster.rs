use crate::cache::{hash_bytes, hash_serde, DaemonCache, OpCacheKey};
use crate::protocol::{Diagram2DRef, EngineError, RasterRequest, RpcResponse};
use glam::DVec2;
use mathdraw_core::{GeomHandle, Ink, Paint, ProjectedRaster2D, RenderedScene2D};
use std::collections::HashSet;

const MAX_PIXEL_BYTES: usize = 128 * 1024 * 1024;

fn valid(r: &RasterRequest) -> bool {
    let bytes =
        (r.width as usize).checked_mul(r.height as usize).and_then(|n| n.checked_mul(if r.rgba { 4 } else { 3 }));
    bytes == Some(r.pixels.len())
        && (1..=MAX_PIXEL_BYTES).contains(&r.pixels.len())
        && r.viewport_pt.iter().all(|&v| v > 0.0 && (v as f32).is_finite() && v as f32 > 0.0)
}

fn panel(r: RasterRequest) -> RenderedScene2D {
    let [w, h] = r.viewport_pt;
    let mut result = RenderedScene2D::empty((w, h));
    let count = r.width as usize * r.height as usize;
    let (rgb, alpha) = if r.rgba {
        let mut rgb = Vec::with_capacity(count * 3);
        let mut alpha = Vec::with_capacity(count);
        for pixel in r.pixels.as_chunks::<4>().0 {
            rgb.extend_from_slice(&pixel[..3]);
            alpha.push(pixel[3]);
        }
        (rgb, alpha)
    } else {
        (r.pixels, vec![255; count])
    };
    let max = DVec2::new(w, h);
    result.tuning.panel_border_width_pt = 0.0;
    result.wrapped_rasters.push(ProjectedRaster2D {
        interpolate: r.interpolate,
        width: r.width,
        height: r.height,
        rgb: rgb.into(),
        alpha: alpha.into(),
        bbox_min: DVec2::ZERO,
        bbox_max: max,
        clip_rings: vec![vec![DVec2::ZERO, DVec2::new(w, 0.0), max, DVec2::new(0.0, h)]],
    });
    result.paint.push(Paint { before: 0, opacity: 1., ink: Ink::Raster(0) });
    result
}

pub(super) fn render(r: RasterRequest, cache: &mut DaemonCache, pins: &mut HashSet<GeomHandle>) -> RpcResponse {
    if !valid(&r) {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_RASTER", "Check dimensions, pixel format and 128 MiB pixel limit"),
        };
    }
    let [width_pt, height_pt] = r.viewport_pt;
    let params_hash = hash_serde(&(r.viewport_pt, r.width, r.height, r.rgba, r.interpolate, hash_bytes(&r.pixels)));
    let key = OpCacheKey { op_name: "render_raster", input_hashes: vec![], params_hash };
    let id = if let Some(ids) = cache.lookup_op(&key, pins) {
        ids[0]
    } else {
        let id = cache.insert_panel(panel(r), params_hash, pins);
        cache.insert_op_result(key, vec![id]);
        id
    };
    RpcResponse::Diagram { diagram: Diagram2DRef::Panel { id: id.0, width_pt, height_pt } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::RpcRequest;

    #[test]
    fn binary_straight_alpha_and_size_limits() {
        let r = RasterRequest {
            viewport_pt: [9., 3.],
            width: 2,
            height: 1,
            rgba: true,
            interpolate: true,
            pixels: vec![70, 20, 5, 0, 11, 12, 13, 220],
        };
        let bytes = rmp_serde::to_vec_named(&RpcRequest::RenderRaster(r)).unwrap();
        let RpcRequest::RenderRaster(mut r) = rmp_serde::from_slice(&bytes).unwrap() else { panic!() };
        assert!(valid(&r));
        let p = panel(r.clone());
        let image = &p.wrapped_rasters[0];
        assert_eq!(&*image.alpha, &[0, 220]);
        assert_eq!(&*image.rgb, &[70, 20, 5, 11, 12, 13]);
        r.pixels.pop();
        assert!(!valid(&r));
        r.width = u32::MAX;
        r.height = u32::MAX;
        assert!(!valid(&r));
    }
}
