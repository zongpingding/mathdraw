use crate::cache::{hash_bytes, hash_serde, DaemonCache, OpCacheKey};
use crate::protocol::{EngineError, PixelAssetRequest, RpcResponse};
use mathdraw_core::{Asset2D, GeomHandle, RasterImage2D};
use std::collections::HashSet;

const MAX_PIXEL_BYTES: usize = 128 * 1024 * 1024;

fn valid(r: &PixelAssetRequest) -> bool {
    let bytes =
        (r.width as usize).checked_mul(r.height as usize).and_then(|n| n.checked_mul(if r.rgba { 4 } else { 3 }));
    bytes == Some(r.pixels.len()) && (1..=MAX_PIXEL_BYTES).contains(&r.pixels.len())
}

fn to_rgba_asset(r: PixelAssetRequest) -> Asset2D {
    let width_pt = r.width as f64;
    let height_pt = r.height as f64;
    let rgba = if r.rgba {
        r.pixels
    } else {
        let count = r.width as usize * r.height as usize;
        let mut out = Vec::with_capacity(count * 4);
        for pixel in r.pixels.as_chunks::<3>().0 {
            out.extend_from_slice(pixel);
            out.push(255);
        }
        out
    };
    Asset2D::Raster {
        width_pt,
        height_pt,
        image: RasterImage2D { width: r.width, height: r.height, rgba, interpolate: r.interpolate },
    }
}

pub(super) fn build_pixel_asset(
    r: PixelAssetRequest,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    if !valid(&r) {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_RASTER", "Check dimensions, pixel format and 128 MiB pixel limit"),
        };
    }
    let width_pt = r.width as f64;
    let height_pt = r.height as f64;
    let params_hash = hash_serde(&(r.width, r.height, r.rgba, r.interpolate, hash_bytes(&r.pixels)));
    let key = OpCacheKey { op_name: "build_pixel_asset", input_hashes: vec![], params_hash };
    if let Some(ids) = cache.lookup_op(&key, pins) {
        return RpcResponse::AssetInfo { handle: ids[0], width_pt, height_pt };
    }
    let handle = cache.insert_asset(to_rgba_asset(r), params_hash, pins);
    cache.insert_op_result(key, vec![handle]);
    RpcResponse::AssetInfo { handle, width_pt, height_pt }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::RpcRequest;

    #[test]
    fn binary_straight_alpha_and_size_limits() {
        let r = PixelAssetRequest {
            width: 2,
            height: 1,
            rgba: true,
            interpolate: false,
            pixels: vec![70, 20, 5, 0, 11, 12, 13, 220],
        };
        let bytes = rmp_serde::to_vec_named(&RpcRequest::BuildPixelAsset(r)).unwrap();
        let RpcRequest::BuildPixelAsset(mut r) = rmp_serde::from_slice(&bytes).unwrap() else { panic!() };
        assert!(valid(&r));
        let Asset2D::Raster { width_pt, height_pt, image } = to_rgba_asset(r.clone()) else { panic!() };
        assert_eq!((width_pt, height_pt), (2.0, 1.0));
        assert!(!image.interpolate);
        assert_eq!(image.rgba, vec![70, 20, 5, 0, 11, 12, 13, 220]);

        let rgb_req =
            PixelAssetRequest { width: 2, height: 1, rgba: false, interpolate: true, pixels: vec![1, 2, 3, 4, 5, 6] };
        let Asset2D::Raster { image: rgb_img, .. } = to_rgba_asset(rgb_req) else { panic!() };
        assert!(rgb_img.interpolate);
        assert_eq!(rgb_img.rgba, vec![1, 2, 3, 255, 4, 5, 6, 255]);

        r.pixels.pop();
        assert!(!valid(&r));
        r.width = u32::MAX;
        r.height = u32::MAX;
        assert!(!valid(&r));
    }
}
