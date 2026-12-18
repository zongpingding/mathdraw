use crate::cache::{hash_serde, DaemonCache, OpCacheKey};
use crate::protocol::{CameraRef, Diagram2DRef, Overlay2DLayerRef, RpcResponse, Scene3DRef, SceneMeshRef, ViewSpecRef};
use glam::{DVec2, DVec3};
use mathdraw_core::{
    region_bool, region_from_path, Asset2D, AssetFlattenSpec, FillRule, GeomHandle, Ink, Paint, ProfileRegion,
    ProjectedRaster2D, RasterImage2D, Region2Data, RegionOp, RenderedScene2D, TuningSpec,
};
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
    let mut rendered = match scene.render_with((viewport_pt[0], viewport_pt[1]), options) {
        Ok(scene) => scene,
        Err(e) => {
            return RpcResponse::Err { error: crate::protocol::EngineError::new("INVALID_TRANSFORM", e.to_string()) }
        }
    };
    append_overlay_rasters(&mut rendered, &scene_ref.overlays_2d, cache);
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

struct MeasureAcc {
    vm: glam::DMat4,
    proj: glam::DMat4,
    w: f64,
    h: f64,
    is_ortho: bool,
    has_any: bool,
    behind_camera: bool,
    z_min: f64,
    z_max: f64,
    ink_min: [f64; 2],
    ink_max: [f64; 2],
}

impl MeasureAcc {
    fn new(cam: &mathdraw_core::CameraSpec, viewport_pt: [f64; 2]) -> Self {
        let (w, h) = (viewport_pt[0], viewport_pt[1]);
        Self {
            vm: cam.view_matrix(),
            proj: cam.proj_matrix(w / h),
            w,
            h,
            is_ortho: cam.is_orthographic(),
            has_any: false,
            behind_camera: false,
            z_min: f64::INFINITY,
            z_max: f64::NEG_INFINITY,
            ink_min: [f64::INFINITY; 2],
            ink_max: [f64::NEG_INFINITY; 2],
        }
    }

    fn project_cam(&mut self, cam_p: DVec3) -> Option<(f64, f64)> {
        if !cam_p.is_finite() {
            return None;
        }
        self.has_any = true;
        let z = -cam_p.z;
        self.z_min = self.z_min.min(z);
        self.z_max = self.z_max.max(z);
        if !self.is_ortho && z <= mathdraw_core::WorldTolerance::NEAR_PLANE_MIN {
            self.behind_camera = true;
            return None;
        }
        let clip = self.proj * glam::DVec4::new(cam_p.x, cam_p.y, cam_p.z, 1.0);
        if !clip.is_finite() || clip.w.abs() < mathdraw_core::WorldTolerance::PROJECTION_W_MIN {
            return None;
        }
        Some(((clip.x / clip.w * 0.5 + 0.5) * self.w, (clip.y / clip.w * 0.5 + 0.5) * self.h))
    }

    fn expand(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.ink_min[0] = self.ink_min[0].min(x0.min(x1));
        self.ink_min[1] = self.ink_min[1].min(y0.min(y1));
        self.ink_max[0] = self.ink_max[0].max(x0.max(x1));
        self.ink_max[1] = self.ink_max[1].max(y0.max(y1));
    }

    fn visit_point(&mut self, cam_p: DVec3, pad: f64) {
        if let Some((sx, sy)) = self.project_cam(cam_p) {
            self.expand(sx - pad, sy - pad, sx + pad, sy + pad);
        }
    }

    fn visit_meshes(&mut self, nodes: &[SceneMeshRef], handles: &[GeomHandle], cache: &mut DaemonCache) {
        for (sm, &handle) in nodes.iter().zip(handles) {
            let Some(base_mesh) = cache.get_mesh(handle) else { continue };
            let mv = self.vm * glam::DMat4::from_cols_array(&sm.transform);
            let pad = sm.silhouette_stroke.as_ref().map(|s| s.width_pt as f64 * 0.5).unwrap_or(0.0);
            for v in &base_mesh.vertices {
                self.visit_point(mv.transform_point3(v.pos), pad);
            }
        }
    }

    fn visit_curves_and_annotations(&mut self, scene_ref: &Scene3DRef) {
        for c in &scene_ref.curves {
            let mut pad = c.visible_stroke.width_pt as f64 * 0.5;
            for m in &c.markers {
                if let crate::protocol::MarkerKindRef::ScreenAsset { width_pt, height_pt, .. } = m.kind {
                    pad = pad.max(0.5 * width_pt.hypot(height_pt));
                }
            }
            for &p in &c.points {
                self.visit_point(self.vm.transform_point3(DVec3::from_array(p)), pad);
            }
        }
        for l in &scene_ref.labels {
            if let Some((sx, sy)) = self.project_cam(self.vm.transform_point3(DVec3::from_array(l.anchor))) {
                let (x0, y0) = (sx + l.offset_pt[0], sy + l.offset_pt[1]);
                self.expand(x0, y0, x0 + l.width_pt, y0 + l.height_pt);
            }
        }
        for m in &scene_ref.markers_3d {
            if let Some((sx, sy)) = self.project_cam(self.vm.transform_point3(DVec3::from_array(m.position))) {
                let (hw, hh) = (0.5 * m.width_pt, 0.5 * m.height_pt);
                self.expand(sx - hw, sy - hh, sx + hw, sy + hh);
            }
        }
    }
}

pub(super) fn measure_scene(
    camera: CameraRef,
    viewport_pt: [f64; 2],
    scene_ref: &Scene3DRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    if !viewport_pt[0].is_finite() || !viewport_pt[1].is_finite() || viewport_pt[0] <= 0.0 || viewport_pt[1] <= 0.0 {
        return RpcResponse::Err {
            error: crate::protocol::EngineError::new("INVALID_VIEWPORT", "expected positive finite viewport"),
        };
    }
    let inputs = match scene_inputs(scene_ref, cache, pins) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    measure_nodes(camera, viewport_pt, scene_ref, &scene_ref.meshes, &inputs.meshes, cache)
}

pub(super) fn measure_nodes(
    camera: CameraRef,
    viewport_pt: [f64; 2],
    scene_ref: &Scene3DRef,
    nodes: &[SceneMeshRef],
    handles: &[GeomHandle],
    cache: &mut DaemonCache,
) -> RpcResponse {
    let cam = resolve_camera(&camera);
    let mut acc = MeasureAcc::new(&cam, viewport_pt);
    acc.visit_meshes(nodes, handles, cache);
    acc.visit_curves_and_annotations(scene_ref);
    if !acc.has_any || !acc.ink_min[0].is_finite() {
        return RpcResponse::SceneMeasure {
            empty: !acc.has_any,
            ink_min: [0.0, 0.0],
            ink_max: [0.0, 0.0],
            z_min: if acc.has_any { acc.z_min } else { 0.0 },
            z_max: if acc.has_any { acc.z_max } else { 0.0 },
            behind_camera: acc.behind_camera,
        };
    }
    RpcResponse::SceneMeasure {
        empty: false,
        ink_min: acc.ink_min,
        ink_max: acc.ink_max,
        z_min: acc.z_min,
        z_max: acc.z_max,
        behind_camera: acc.behind_camera,
    }
}

fn clip_rings_for_rect(min: DVec2, max: DVec2, clip_region: Option<&Region2Data>) -> Vec<Vec<DVec2>> {
    let rect_ring = vec![min, DVec2::new(max.x, min.y), max, DVec2::new(min.x, max.y)];
    let Some(clip) = clip_region else {
        return vec![rect_ring];
    };
    let rect_reg = Region2Data {
        components: vec![ProfileRegion { outer: rect_ring.iter().map(|p| p.to_array()).collect(), holes: Vec::new() }],
    };
    let clipped = region_bool(RegionOp::Intersect, &rect_reg, clip);
    let mut rings = Vec::new();
    for comp in &clipped.components {
        rings.push(comp.outer.iter().map(|&p| DVec2::from_array(p)).collect());
        for hole in &comp.holes {
            rings.push(hole.iter().map(|&p| DVec2::from_array(p)).collect());
        }
    }
    rings
}

fn raster_stamp_to_projected(
    image: &RasterImage2D,
    x_pt: f64,
    y_pt: f64,
    w_pt: f64,
    h_pt: f64,
    clip_region: Option<&Region2Data>,
) -> ProjectedRaster2D {
    let count = image.width as usize * image.height as usize;
    let mut rgb = Vec::with_capacity(count * 3);
    let mut alpha = Vec::with_capacity(count);
    for px in image.rgba.as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
        alpha.push(px[3]);
    }
    let min = DVec2::new(x_pt, y_pt);
    let max = DVec2::new(x_pt + w_pt, y_pt + h_pt);
    let clip_rings = clip_rings_for_rect(min, max, clip_region);
    ProjectedRaster2D {
        interpolate: image.interpolate,
        width: image.width,
        height: image.height,
        rgb: rgb.into(),
        alpha: alpha.into(),
        bbox_min: min,
        bbox_max: max,
        clip_rings,
    }
}

pub(super) fn append_overlay_rasters(
    rendered: &mut RenderedScene2D,
    overlays: &[Overlay2DLayerRef],
    cache: &mut DaemonCache,
) {
    let before = rendered.meshes.len() * 2;
    for layer_ref in overlays {
        if layer_ref.clip_cmds.as_deref().is_some_and(|c| c.is_empty()) {
            continue;
        }
        let clip_region = layer_ref
            .clip_cmds
            .as_deref()
            .and_then(|cmds| region_from_path(FillRule::EvenOdd, AssetFlattenSpec::default(), cmds).ok());
        for st in &layer_ref.stamps {
            let Some(Asset2D::Raster { image, .. }) = cache.get_asset(st.asset) else {
                continue;
            };
            let idx = rendered.wrapped_rasters.len();
            let proj =
                raster_stamp_to_projected(image, st.x_pt, st.y_pt, st.width_pt, st.height_pt, clip_region.as_ref());
            rendered.wrapped_rasters.push(proj);
            rendered.paint.push(Paint { before, opacity: 1.0, ink: Ink::Raster(idx) });
        }
    }
}

pub(super) fn render_2d_overlay(
    viewport_pt: [f64; 2],
    layer_ref: &Overlay2DLayerRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let layer = resolve_overlay_layer(layer_ref, cache);
    let mut rendered = RenderedScene2D {
        background: None,
        viewport_pt: (viewport_pt[0], viewport_pt[1]),
        meshes: Vec::new(),
        curves: Vec::new(),
        paint: Vec::new(),
        wrapped_polys: Vec::new(),
        wrapped_rasters: Vec::new(),
        labels: Vec::new(),
        overlays_2d: vec![layer],
        tuning: TuningSpec::default(),
    };
    append_overlay_rasters(&mut rendered, std::slice::from_ref(layer_ref), cache);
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

    #[test]
    fn measure_scene_handles_empty_and_behind_camera() {
        let mut cache = DaemonCache::new(crate::cache::DaemonCacheConfig { max_bytes: 1 << 20 });
        let mut pins = HashSet::new();
        let cam = CameraRef {
            eye: [0.0, -5.0, 0.0],
            target: [0.0, 0.0, 0.0],
            fov_y_deg: 35.0,
            ortho_half_height: None,
            near: None,
            far: None,
        };
        let empty_scene = Scene3DRef {
            meshes: Vec::new(),
            curves: Vec::new(),
            decals: Vec::new(),
            labels: Vec::new(),
            markers_3d: Vec::new(),
            overlays_2d: Vec::new(),
        };
        let RpcResponse::SceneMeasure { empty, .. } =
            measure_scene(cam, [200.0, 200.0], &empty_scene, &mut cache, &mut pins)
        else {
            panic!("expected SceneMeasure");
        };
        assert!(empty);

        let behind_scene = Scene3DRef {
            curves: vec![crate::protocol::Curve3DRef {
                points: vec![[0.0, -8.0, 0.0], [0.0, 1.0, 0.0]],
                visible_stroke: mathdraw_core::StrokeStyle {
                    color: mathdraw_core::ColorRgba::new(0.0, 0.0, 0.0, 1.0),
                    width_pt: 1.0,
                    dash_pt: Vec::new(),
                },
                hidden_stroke: None,
                engineering_lines: false,
                vertex_colors: None,
                markers: Vec::new(),
            }],
            ..empty_scene
        };
        let RpcResponse::SceneMeasure { empty, z_min, z_max, behind_camera, .. } =
            measure_scene(cam, [200.0, 200.0], &behind_scene, &mut cache, &mut pins)
        else {
            panic!("expected SceneMeasure");
        };
        assert!(!empty);
        assert!(behind_camera);
        assert!(z_min < 0.0 && z_max > 0.0);
    }

    #[test]
    fn overlay_clips_raster_with_holed_and_multi_island_path_in_pdf_and_svg() {
        use mathdraw_core::PathCmd;
        use mathdraw_export::{write_vector_pdf, write_vector_svg, ViewportPanel};

        let mut cache = DaemonCache::new(Default::default());
        let mut pins = HashSet::new();
        let req = PixelAssetRequest {
            width: 2,
            height: 2,
            rgba: true,
            interpolate: false,
            pixels: vec![220, 40, 40, 255, 40, 220, 40, 255, 40, 40, 220, 255, 220, 220, 40, 255],
        };
        let RpcResponse::AssetInfo { handle, .. } = build_pixel_asset(req, &mut cache, &mut pins) else {
            panic!("expected pixel asset");
        };
        // Outer square [10,90]^2 with hole [30,70]^2 and inner island [40,60]^2.
        let clip_cmds = vec![
            PathCmd::MoveTo { x: 10.0, y: 10.0 },
            PathCmd::LineTo { x: 90.0, y: 10.0 },
            PathCmd::LineTo { x: 90.0, y: 90.0 },
            PathCmd::LineTo { x: 10.0, y: 90.0 },
            PathCmd::Close,
            PathCmd::MoveTo { x: 30.0, y: 30.0 },
            PathCmd::LineTo { x: 70.0, y: 30.0 },
            PathCmd::LineTo { x: 70.0, y: 70.0 },
            PathCmd::LineTo { x: 30.0, y: 70.0 },
            PathCmd::Close,
            PathCmd::MoveTo { x: 40.0, y: 40.0 },
            PathCmd::LineTo { x: 60.0, y: 40.0 },
            PathCmd::LineTo { x: 60.0, y: 60.0 },
            PathCmd::LineTo { x: 40.0, y: 60.0 },
            PathCmd::Close,
        ];
        let layer = Overlay2DLayerRef {
            clip_cmds: Some(clip_cmds),
            items: vec![],
            stamps: vec![StampedAssetRef {
                x_pt: 0.0,
                y_pt: 0.0,
                width_pt: 100.0,
                height_pt: 100.0,
                asset: handle,
                color_override: None,
            }],
        };
        let RpcResponse::Diagram { diagram: Diagram2DRef::Panel { id, .. } } =
            render_2d_overlay([100.0, 100.0], &layer, &mut cache, &mut pins)
        else {
            panic!("expected panel");
        };
        let panel = cache.get_panel(GeomHandle(id)).expect("panel cached");
        assert_eq!(panel.wrapped_rasters.len(), 1);
        assert_eq!(panel.wrapped_rasters[0].clip_rings.len(), 3);

        let panels = [ViewportPanel { scene: panel, offset_x_pt: 0.0, offset_y_pt: 0.0 }];
        let pdf_bytes = write_vector_pdf(100.0, 100.0, &panels);
        assert!(pdf_bytes.starts_with(b"%PDF-"));
        let svg_text = write_vector_svg(100.0, 100.0, &panels);
        assert!(svg_text.contains("clip-rule=\"evenodd\""));
    }

    #[test]
    fn scene_overlay_preserves_raster_stamps_and_respects_empty_clip() {
        use mathdraw_export::{write_vector_pdf, write_vector_svg, ViewportPanel};
        let mut cache = DaemonCache::new(Default::default());
        let mut pins = HashSet::new();
        let req = PixelAssetRequest { width: 1, height: 1, rgba: false, interpolate: false, pixels: vec![255, 0, 0] };
        let RpcResponse::AssetInfo { handle, .. } = build_pixel_asset(req, &mut cache, &mut pins) else {
            panic!("expected pixel asset");
        };
        let stamp = StampedAssetRef {
            x_pt: 0.0,
            y_pt: 0.0,
            width_pt: 80.0,
            height_pt: 80.0,
            asset: handle,
            color_override: None,
        };
        let view = ViewSpecRef {
            camera: CameraRef {
                eye: [4.0, 3.0, 2.0],
                target: [0.0, 0.0, 0.0],
                fov_y_deg: 35.0,
                ortho_half_height: None,
                near: None,
                far: None,
            },
            lighting: crate::protocol::LightingRef { dir: [1.0, 1.0, 2.0], ambient: 0.35, diffuse: 0.65 },
            render: mathdraw_core::RenderSpec::default(),
            tuning: None,
        };
        let scene_ref = Scene3DRef {
            meshes: vec![],
            curves: vec![],
            decals: vec![],
            labels: vec![],
            markers_3d: vec![],
            overlays_2d: vec![Overlay2DLayerRef { clip_cmds: None, items: vec![], stamps: vec![stamp.clone()] }],
        };
        let RpcResponse::Diagram { diagram: Diagram2DRef::Panel { id, .. } } =
            render_2d([100.0, 100.0], &scene_ref, &view, &mut cache, &mut pins)
        else {
            panic!("expected scene panel");
        };
        let panel = cache.get_panel(GeomHandle(id)).expect("scene panel cached");
        assert_eq!(panel.wrapped_rasters.len(), 1);
        let panels = [ViewportPanel { scene: panel, offset_x_pt: 0.0, offset_y_pt: 0.0 }];
        let pdf = write_vector_pdf(100.0, 100.0, &panels);
        assert!(String::from_utf8_lossy(&pdf).contains("/Subtype /Image"));
        let svg = write_vector_svg(100.0, 100.0, &panels);
        assert!(svg.contains("<image "));

        let empty_clip_layer = Overlay2DLayerRef { clip_cmds: Some(vec![]), items: vec![], stamps: vec![stamp] };
        let RpcResponse::Diagram { diagram: Diagram2DRef::Panel { id: eid, .. } } =
            render_2d_overlay([100.0, 100.0], &empty_clip_layer, &mut cache, &mut pins)
        else {
            panic!("expected empty-clip panel");
        };
        let epanel = cache.get_panel(GeomHandle(eid)).expect("empty-clip panel cached");
        assert!(epanel.wrapped_rasters.is_empty());
    }
}
