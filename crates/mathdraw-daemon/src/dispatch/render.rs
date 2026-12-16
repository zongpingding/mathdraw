use crate::cache::{hash_serde, DaemonCache, OpCacheKey};
use crate::protocol::{CameraRef, Diagram2DRef, Overlay2DLayerRef, RpcResponse, Scene3DRef, ViewSpecRef};
use glam::{DVec2, DVec3};
use mathdraw_core::{Asset2D, GeomHandle, Ink, Paint, ProjectedRaster2D, RasterImage2D, RenderedScene2D, TuningSpec};
use std::collections::HashSet;

use super::scene::{build_scene_from_ref, resolve_camera, resolve_overlay_layer, scene_inputs};

pub(super) fn render_2d(
    viewport_pt: [f64; 2],
    scene_ref: &Scene3DRef,
    view_ref: &ViewSpecRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let options = view_ref.render;
    if options.fog.is_some_and(|f| !f.valid()) {
        return RpcResponse::Err {
            error: crate::protocol::EngineError::new(
                "INVALID_FOG",
                "expected finite ordered depths or nonnegative density",
            ),
        };
    }
    let inputs = match scene_inputs(scene_ref, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };

    let params_hash = hash_serde(&(viewport_pt, scene_ref, view_ref, &inputs.hashes));
    let key = OpCacheKey { op_name: "render_2d", input_hashes: inputs.hashes, params_hash };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Diagram {
            diagram: Diagram2DRef::Panel { id: cached[0].0, width_pt: viewport_pt[0], height_pt: viewport_pt[1] },
        };
    }

    let scene = match build_scene_from_ref(scene_ref, Some(view_ref), cache, inputs.meshes) {
        Ok(s) => s,
        Err(error) => return RpcResponse::Err { error },
    };
    let rendered = scene.render_with((viewport_pt[0], viewport_pt[1]), options);
    let handle = cache.insert_panel(rendered, params_hash, pins);
    cache.insert_op_result(key, vec![handle]);
    RpcResponse::Diagram {
        diagram: Diagram2DRef::Panel { id: handle.0, width_pt: viewport_pt[0], height_pt: viewport_pt[1] },
    }
}

pub(super) fn project_point(camera: CameraRef, viewport_pt: [f64; 2], point: [f64; 3]) -> RpcResponse {
    let cam = resolve_camera(&camera);
    let pt = cam.project_point(DVec3::from_array(point), (viewport_pt[0], viewport_pt[1])).map(|(p2, _)| [p2.x, p2.y]);
    RpcResponse::ProjectedPt { point: pt }
}

fn raster_stamp_to_projected(image: &RasterImage2D, x_pt: f64, y_pt: f64, w_pt: f64, h_pt: f64) -> ProjectedRaster2D {
    let count = image.width as usize * image.height as usize;
    let mut rgb = Vec::with_capacity(count * 3);
    let mut alpha = Vec::with_capacity(count);
    for px in image.rgba.chunks_exact(4) {
        rgb.extend_from_slice(&px[..3]);
        alpha.push(px[3]);
    }
    let min = DVec2::new(x_pt, y_pt);
    let max = DVec2::new(x_pt + w_pt, y_pt + h_pt);
    ProjectedRaster2D {
        interpolate: image.interpolate,
        width: image.width,
        height: image.height,
        rgb: rgb.into(),
        alpha: alpha.into(),
        bbox_min: min,
        bbox_max: max,
        clip_rings: vec![vec![min, DVec2::new(max.x, min.y), max, DVec2::new(min.x, max.y)]],
    }
}

fn extract_overlay_rasters(layer_ref: &Overlay2DLayerRef, cache: &mut DaemonCache) -> (Vec<ProjectedRaster2D>, Vec<Paint>) {
    let mut rasters = Vec::new();
    let mut paint = Vec::new();
    for st in &layer_ref.stamps {
        let Some(Asset2D::Raster { image, .. }) = cache.get_asset(st.asset) else {
            continue;
        };
        let idx = rasters.len();
        rasters.push(raster_stamp_to_projected(image, st.x_pt, st.y_pt, st.width_pt, st.height_pt));
        paint.push(Paint { before: 0, opacity: 1.0, ink: Ink::Raster(idx) });
    }
    (rasters, paint)
}

pub(super) fn render_2d_overlay(
    viewport_pt: [f64; 2],
    layer_ref: &Overlay2DLayerRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let layer = resolve_overlay_layer(layer_ref, cache);
    let (wrapped_rasters, paint) = extract_overlay_rasters(layer_ref, cache);
    let rendered = RenderedScene2D {
        background: None,
        viewport_pt: (viewport_pt[0], viewport_pt[1]),
        meshes: Vec::new(),
        curves: Vec::new(),
        paint,
        wrapped_polys: Vec::new(),
        wrapped_rasters,
        labels: Vec::new(),
        overlays_2d: vec![layer],
        tuning: TuningSpec::default(),
    };
    let h = hash_serde(&(viewport_pt, layer_ref));
    let panel_id = cache.insert_panel(rendered, h, pins);
    RpcResponse::Diagram {
        diagram: Diagram2DRef::Panel { id: panel_id.0, width_pt: viewport_pt[0], height_pt: viewport_pt[1] },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dispatch::raster::build_pixel_asset;
    use crate::protocol::{PixelAssetRequest, StampedAssetRef};

    #[test]
    fn overlay_renders_stamped_pixel_asset() {
        let mut cache = DaemonCache::new(Default::default());
        let mut pins = HashSet::new();
        let req = PixelAssetRequest {
            width: 2,
            height: 1,
            rgba: true,
            interpolate: false,
            pixels: vec![70, 20, 5, 0, 11, 12, 13, 220],
        };
        let RpcResponse::AssetInfo { handle, width_pt, height_pt } = build_pixel_asset(req, &mut cache, &mut pins)
        else {
            panic!("expected pixel asset");
        };
        assert_eq!((width_pt, height_pt), (2.0, 1.0));
        let layer = Overlay2DLayerRef {
            clip_cmds: None,
            items: vec![],
            stamps: vec![StampedAssetRef {
                x_pt: 5.0,
                y_pt: 10.0,
                width_pt: 40.0,
                height_pt: 20.0,
                asset: handle,
                color_override: None,
            }],
        };
        let RpcResponse::Diagram { diagram: Diagram2DRef::Panel { id, .. } } =
            render_2d_overlay([50.0, 40.0], &layer, &mut cache, &mut pins)
        else {
            panic!("expected panel");
        };
        let panel = cache.get_panel(GeomHandle(id)).expect("panel cached");
        assert_eq!(panel.wrapped_rasters.len(), 1);
        assert_eq!(panel.paint.len(), 1);
        assert!(!panel.wrapped_rasters[0].interpolate);
        assert_eq!(&*panel.wrapped_rasters[0].alpha, &[0, 220]);
        assert_eq!(&*panel.wrapped_rasters[0].rgb, &[70, 20, 5, 11, 12, 13]);
    }
}
