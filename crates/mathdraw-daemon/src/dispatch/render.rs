use crate::cache::{hash_serde, DaemonCache, OpCacheKey};
use crate::protocol::{CameraRef, Diagram2DRef, Overlay2DLayerRef, RpcResponse, Scene3DRef, SceneMeshRef, ViewSpecRef};
use glam::DVec3;
use mathdraw_core::{GeomHandle, RenderedScene2D, TuningSpec};
use std::collections::HashSet;

use super::scene::{build_scene_from_ref, resolve_camera, resolve_overlay_layer, scene_inputs};

fn validate_viewport(viewport_pt: [f64; 2]) -> Result<(), crate::protocol::EngineError> {
    if !viewport_pt[0].is_finite() || !viewport_pt[1].is_finite() || viewport_pt[0] <= 0.0 || viewport_pt[1] <= 0.0 {
        return Err(crate::protocol::EngineError::new("INVALID_VIEWPORT", "expected positive finite viewport"));
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn render_2d(
    viewport_pt: [f64; 2],
    scene_ref: &Scene3DRef,
    view_ref: &ViewSpecRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    if let Err(error) = validate_viewport(viewport_pt) {
        return RpcResponse::Err { error };
    }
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
    let rendered = match scene.render_with((viewport_pt[0], viewport_pt[1]), options) {
        Ok(scene) => scene,
        Err(e) => {
            return RpcResponse::Err { error: crate::protocol::EngineError::new("INVALID_TRANSFORM", e.to_string()) }
        }
    };
    let handle = match cache.insert_panel(rendered, params_hash, pins) {
        Ok(h) => h,
        Err(error) => return RpcResponse::Err { error },
    };
    cache.insert_op_result(key, vec![handle]);
    RpcResponse::Diagram {
        diagram: Diagram2DRef::Panel { id: handle.0, width_pt: viewport_pt[0], height_pt: viewport_pt[1] },
    }
}

pub(super) fn project_point(camera: CameraRef, viewport_pt: [f64; 2], point: [f64; 3]) -> RpcResponse {
    if let Err(error) = validate_viewport(viewport_pt) {
        return RpcResponse::Err { error };
    }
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
    if let Err(error) = validate_viewport(viewport_pt) {
        return RpcResponse::Err { error };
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

pub(super) fn render_2d_overlay(
    viewport_pt: [f64; 2],
    layer_ref: &Overlay2DLayerRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    if let Err(error) = validate_viewport(viewport_pt) {
        return RpcResponse::Err { error };
    }
    let mut handles = Vec::new();
    super::scene::collect_overlay_asset_handles(layer_ref, &mut handles);
    if handles.iter().any(|&h| cache.asset_ref(h).is_none()) {
        return RpcResponse::Err {
            error: crate::protocol::EngineError::new("INVALID_HANDLE", "expected Asset2D stamp"),
        };
    }
    let layer = resolve_overlay_layer(layer_ref, cache);
    let rendered = RenderedScene2D {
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
    let h = hash_serde(&(viewport_pt, layer_ref));
    let panel_id = match cache.insert_panel(rendered, h, pins) {
        Ok(h) => h,
        Err(error) => return RpcResponse::Err { error },
    };
    RpcResponse::Diagram {
        diagram: Diagram2DRef::Panel { id: panel_id.0, width_pt: viewport_pt[0], height_pt: viewport_pt[1] },
    }
}

struct ActiveJobGuard<'a>(&'a std::sync::atomic::AtomicUsize);

impl Drop for ActiveJobGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

pub(super) fn render_2d_concurrent(
    viewport_pt: [f64; 2],
    scene_ref: &Scene3DRef,
    view_ref: &ViewSpecRef,
    cache: &std::sync::Mutex<DaemonCache>,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    if let Err(error) = validate_viewport(viewport_pt) {
        return RpcResponse::Err { error };
    }
    let options = view_ref.render;
    if options.fog.is_some_and(|f| !f.valid()) {
        return RpcResponse::Err {
            error: crate::protocol::EngineError::new(
                "INVALID_FOG",
                "expected finite ordered depths or nonnegative density",
            ),
        };
    }
    let (scene, params_hash, key) = {
        let mut guard = cache.lock().unwrap();
        let inputs = match scene_inputs(scene_ref, &mut guard, pins) {
            Ok(v) => v,
            Err(error) => return RpcResponse::Err { error },
        };
        let params_hash = hash_serde(&(viewport_pt, scene_ref, view_ref, &inputs.hashes));
        let key = OpCacheKey { op_name: "render_2d", input_hashes: inputs.hashes, params_hash };
        if let Some(cached) = guard.lookup_op(&key, pins) {
            return RpcResponse::Diagram {
                diagram: Diagram2DRef::Panel { id: cached[0].0, width_pt: viewport_pt[0], height_pt: viewport_pt[1] },
            };
        }
        let scene = match build_scene_from_ref(scene_ref, Some(view_ref), &mut guard, inputs.meshes) {
            Ok(s) => s,
            Err(error) => return RpcResponse::Err { error },
        };
        (scene, params_hash, key)
    };
    let rendered = match scene.render_with((viewport_pt[0], viewport_pt[1]), options) {
        Ok(scene) => scene,
        Err(e) => {
            return RpcResponse::Err { error: crate::protocol::EngineError::new("INVALID_TRANSFORM", e.to_string()) }
        }
    };
    let mut guard = cache.lock().unwrap();
    let handle = match guard.insert_panel(rendered, params_hash, pins) {
        Ok(h) => h,
        Err(error) => return RpcResponse::Err { error },
    };
    guard.insert_op_result(key, vec![handle]);
    RpcResponse::Diagram {
        diagram: Diagram2DRef::Panel { id: handle.0, width_pt: viewport_pt[0], height_pt: viewport_pt[1] },
    }
}

fn transform_diagram_concurrent_rec(
    diagram: &Diagram2DRef,
    spec: &mathdraw_export::BoxTransformSpec,
    max_threads: usize,
    cache: &std::sync::Mutex<DaemonCache>,
    pins: &mut HashSet<GeomHandle>,
) -> Result<Diagram2DRef, crate::protocol::EngineError> {
    match diagram {
        Diagram2DRef::Panel { id, width_pt, height_pt } => {
            let scene = {
                let mut guard = cache.lock().unwrap();
                guard.touch(GeomHandle(*id));
                guard.panel_arc(GeomHandle(*id)).ok_or_else(|| {
                    crate::protocol::EngineError::new("INVALID_PANEL", format!("missing panel handle {id}"))
                })?
            };
            let out = mathdraw_export::transform_scene_with_threads(&scene, spec, max_threads)
                .map_err(|e| crate::protocol::EngineError::new("TRANSFORM_ERROR", e))?;
            let h = hash_serde(&("transform_box", id, spec));
            let new_id = cache.lock().unwrap().insert_panel(out, h, pins)?;
            Ok(Diagram2DRef::Panel { id: new_id.0, width_pt: *width_pt, height_pt: *height_pt })
        }
        Diagram2DRef::HCat { items } => {
            let mut out = Vec::with_capacity(items.len());
            for c in items {
                out.push(transform_diagram_concurrent_rec(c, spec, max_threads, cache, pins)?);
            }
            Ok(Diagram2DRef::HCat { items: out })
        }
        Diagram2DRef::VCat { items } => {
            let mut out = Vec::with_capacity(items.len());
            for c in items {
                out.push(transform_diagram_concurrent_rec(c, spec, max_threads, cache, pins)?);
            }
            Ok(Diagram2DRef::VCat { items: out })
        }
        Diagram2DRef::StrutX { .. } | Diagram2DRef::StrutY { .. } => Ok(diagram.clone()),
    }
}

pub(super) fn transform_box_concurrent(
    diagram: &Diagram2DRef,
    spec: &mathdraw_export::BoxTransformSpec,
    active_jobs: &std::sync::atomic::AtomicUsize,
    cache: &std::sync::Mutex<DaemonCache>,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let jobs = active_jobs.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
    let _guard = ActiveJobGuard(active_jobs);
    let cores = mathdraw_export::transform::default_transform_threads();
    let max_threads = (cores / jobs.max(1)).max(1);
    match transform_diagram_concurrent_rec(diagram, spec, max_threads, cache, pins) {
        Ok(diagram) => RpcResponse::Diagram { diagram },
        Err(error) => RpcResponse::Err { error },
    }
}

pub(super) fn stack_boxes_concurrent(
    diagrams: &[Diagram2DRef],
    cache: &std::sync::Mutex<DaemonCache>,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let mut ids = Vec::with_capacity(diagrams.len());
    for d in diagrams {
        match d {
            Diagram2DRef::Panel { id, .. } => ids.push(*id),
            _ => {
                return RpcResponse::Err {
                    error: crate::protocol::EngineError::new(
                        "INVALID_PANEL",
                        "stackBoxes expects single-panel Box2D items",
                    ),
                };
            }
        }
    }
    let arcs = {
        let mut guard = cache.lock().unwrap();
        let mut arcs = Vec::with_capacity(ids.len());
        for &id in &ids {
            guard.touch(GeomHandle(id));
            let Some(scene) = guard.panel_arc(GeomHandle(id)) else {
                return RpcResponse::Err {
                    error: crate::protocol::EngineError::new("INVALID_PANEL", format!("missing panel handle {id}")),
                };
            };
            arcs.push(scene);
        }
        arcs
    };
    let refs: Vec<&RenderedScene2D> = arcs.iter().map(|a| a.as_ref()).collect();
    let stacked = match mathdraw_export::stack_scenes(&refs) {
        Ok(s) => s,
        Err(msg) => return RpcResponse::Err { error: crate::protocol::EngineError::new("STACK_ERROR", msg) },
    };
    let (width_pt, height_pt) = stacked.viewport_pt;
    let h = hash_serde(&("stack_boxes", &ids));
    match cache.lock().unwrap().insert_panel(stacked, h, pins) {
        Ok(panel_id) => RpcResponse::Diagram { diagram: Diagram2DRef::Panel { id: panel_id.0, width_pt, height_pt } },
        Err(error) => RpcResponse::Err { error },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dispatch::raster::build_pixel_asset;
    use crate::protocol::{OverlayNodeRef, PixelAssetRequest, StampedAssetRef};

    #[test]
    fn rejects_non_positive_or_non_finite_viewport() {
        let mut cache = DaemonCache::new(Default::default());
        let mut pins = HashSet::new();
        let layer = Overlay2DLayerRef::default();
        for vp in [[0.0, 100.0], [100.0, -5.0], [f64::NAN, 100.0]] {
            let RpcResponse::Err { error } = render_2d_overlay(vp, &layer, &mut cache, &mut pins) else {
                panic!("expected INVALID_VIEWPORT for {vp:?}");
            };
            assert_eq!(error.code, "INVALID_VIEWPORT");
        }
    }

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
            nodes: vec![OverlayNodeRef::Stamp {
                stamp: StampedAssetRef {
                    x_pt: 5.0,
                    y_pt: 10.0,
                    width_pt: 40.0,
                    height_pt: 20.0,
                    asset: handle,
                    color_override: None,
                },
            }],
            ..Default::default()
        };
        let RpcResponse::Diagram { diagram: Diagram2DRef::Panel { id, .. } } =
            render_2d_overlay([50.0, 40.0], &layer, &mut cache, &mut pins)
        else {
            panic!("expected panel");
        };
        let panel = cache.get_panel(GeomHandle(id)).expect("panel cached");
        assert!(panel.wrapped_rasters.is_empty() && panel.paint.is_empty());
        let mathdraw_core::StampContent::Raster(r) = &match &panel.overlays_2d[0].nodes[0] {
            mathdraw_core::OverlayNode::Stamp(st) => st,
            _ => panic!("expected stamp"),
        }
        .content
        else {
            panic!("missing ordered image")
        };
        assert!(!r.interpolate);
        assert_eq!(&*r.alpha, &[0, 220]);
        assert_eq!(&*r.rgb, &[70, 20, 5, 11, 12, 13]);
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
                visible_stroke: mathdraw_core::StrokeStyle::solid(
                    mathdraw_core::ColorRgba::new(0.0, 0.0, 0.0, 1.0),
                    1.0,
                ),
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
            nodes: vec![OverlayNodeRef::Stamp {
                stamp: StampedAssetRef {
                    x_pt: 0.0,
                    y_pt: 0.0,
                    width_pt: 100.0,
                    height_pt: 100.0,
                    asset: handle,
                    color_override: None,
                },
            }],
            ..Default::default()
        };
        let RpcResponse::Diagram { diagram: Diagram2DRef::Panel { id, .. } } =
            render_2d_overlay([100.0, 100.0], &layer, &mut cache, &mut pins)
        else {
            panic!("expected panel");
        };
        let panel = cache.get_panel(GeomHandle(id)).expect("panel cached");
        assert!(panel.wrapped_rasters.is_empty());
        assert!(
            matches!(panel.overlays_2d[0].nodes[0], mathdraw_core::OverlayNode::Stamp(ref st) if matches!(st.content, mathdraw_core::StampContent::Raster(_)))
        );
        assert_eq!(
            panel.overlays_2d[0].clip_cmds.as_ref().unwrap().iter().filter(|cmd| matches!(cmd, PathCmd::Close)).count(),
            3
        );

        let panels = [ViewportPanel { scene: panel, offset_x_pt: 0.0, offset_y_pt: 0.0 }];
        let pdf_bytes =
            write_vector_pdf(100.0, 100.0, &panels, mathdraw_export::PdfTextMode::PdfOutlines).expect("PDF export").0;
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
            overlays_2d: vec![Overlay2DLayerRef {
                nodes: vec![OverlayNodeRef::Stamp { stamp: stamp.clone() }],
                ..Default::default()
            }],
        };
        let RpcResponse::Diagram { diagram: Diagram2DRef::Panel { id, .. } } =
            render_2d([100.0, 100.0], &scene_ref, &view, &mut cache, &mut pins)
        else {
            panic!("expected scene panel");
        };
        let panel = cache.get_panel(GeomHandle(id)).expect("scene panel cached");
        assert!(panel.wrapped_rasters.is_empty());
        assert!(
            matches!(panel.overlays_2d[0].nodes[0], mathdraw_core::OverlayNode::Stamp(ref st) if matches!(st.content, mathdraw_core::StampContent::Raster(_)))
        );
        let panels = [ViewportPanel { scene: panel, offset_x_pt: 0.0, offset_y_pt: 0.0 }];
        let pdf =
            write_vector_pdf(100.0, 100.0, &panels, mathdraw_export::PdfTextMode::PdfOutlines).expect("PDF export").0;
        assert!(String::from_utf8_lossy(&pdf).contains("/Subtype /Image"));
        let svg = write_vector_svg(100.0, 100.0, &panels);
        assert!(svg.contains("<image "));

        let empty_clip_layer = Overlay2DLayerRef {
            clip_cmds: Some(vec![]),
            nodes: vec![OverlayNodeRef::Stamp { stamp }],
            ..Default::default()
        };
        let RpcResponse::Diagram { diagram: Diagram2DRef::Panel { id: eid, .. } } =
            render_2d_overlay([100.0, 100.0], &empty_clip_layer, &mut cache, &mut pins)
        else {
            panic!("expected empty-clip panel");
        };
        let epanel = cache.get_panel(GeomHandle(eid)).expect("empty-clip panel cached");
        let empty = [ViewportPanel { scene: epanel, offset_x_pt: 0., offset_y_pt: 0. }];
        assert!(!write_vector_svg(100., 100., &empty).contains("<image "));
        assert!(!String::from_utf8_lossy(
            &write_vector_pdf(100., 100., &empty, mathdraw_export::PdfTextMode::PdfOutlines).expect("PDF export").0
        )
        .contains("/Subtype /Image"));
    }
}
