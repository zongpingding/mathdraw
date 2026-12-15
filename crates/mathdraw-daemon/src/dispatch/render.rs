use crate::cache::{hash_serde, DaemonCache, OpCacheKey};
use crate::protocol::{CameraRef, Diagram2DRef, Overlay2DLayerRef, RpcResponse, Scene3DRef};
use glam::DVec3;
use mathdraw_core::{GeomHandle, RenderedScene2D, TuningSpec};
use std::collections::HashSet;

use super::scene::{build_scene_from_ref, resolve_camera, resolve_overlay_layer, scene_inputs};

pub(super) fn render_2d(
    viewport_pt: [f64; 2],
    scene_ref: &Scene3DRef,
    options: mathdraw_core::RenderSpec,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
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

    let params_hash = hash_serde(&(viewport_pt, scene_ref, options, &inputs.hashes));
    let key = OpCacheKey { op_name: "render_2d", input_hashes: inputs.hashes, params_hash };
    if let Some(cached) = cache.lookup_op(&key, pins) {
        return RpcResponse::Diagram {
            diagram: Diagram2DRef::Panel { id: cached[0].0, width_pt: viewport_pt[0], height_pt: viewport_pt[1] },
        };
    }

    let scene = match build_scene_from_ref(scene_ref, cache, inputs.meshes) {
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

pub(super) fn render_2d_overlay(
    viewport_pt: [f64; 2],
    layer_ref: &Overlay2DLayerRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let layer = resolve_overlay_layer(layer_ref, cache);
    let rendered = RenderedScene2D {
        background: None,
        viewport_pt: (viewport_pt[0], viewport_pt[1]),
        meshes: Vec::new(),
        curves: Vec::new(),
        paint: vec![],
        wrapped_polys: Vec::new(),
        wrapped_rasters: Vec::new(),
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
