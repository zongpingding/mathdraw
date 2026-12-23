//! Box2D display-list vectorization (`transform_scene`) and same-viewport z-stacking (`stack_scenes`).
//!
//! Lowers any `RenderedScene2D` through `DisplaySink`, safely preserves isolated transparency groups,
//! `EvenOdd`/`NonZero` clips, native `StampContent::Text`, and `wrapped_raster` draw order, and emits
//! a unified `Overlay2DLayer` tree compatible with PDF, SVG, and MDVA.

pub mod iso_bands;
pub mod rdo_fit;
mod stitch;
mod vis2d;

use glam::DVec2 as V;
use mathdraw_core::tolerance::transform as tol;
use mathdraw_core::{
    ColorRgba, FillRule, Overlay2DLayer, OverlayNode, Path2DItem, PathCmd, ProjectedTri2D, RenderedScene2D,
    StampContent, StampedAsset2D, StrokeStyle,
};
use serde::{Deserialize, Serialize};

use crate::display_list::{
    lower_page_to_sink, DisplayFillRule, DisplayPathCmd, DisplayRaster, DisplaySink, DisplayStroke, DisplayTri,
    ResolvedPage,
};
use crate::ViewportPanel;

pub use iso_bands::{ContourSpec, IsoBandSpec, ScalarChannel};
pub use rdo_fit::RdoProfile;

/// Default thread budget for standalone `transform_scene` calls.
pub fn default_transform_threads() -> usize {
    std::thread::available_parallelism().map(usize::from).unwrap_or(1)
}

/// How `DisplayTri` batches are processed during `transform_scene`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum TriVectorizeMode {
    KeepRaw,
    IsoBands(IsoBandSpec),
    ContourLines(ContourSpec),
}

/// How raster draws (`wrapped_raster` and `overlay_raster`) are handled during `transform_scene`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RasterPolicy {
    #[default]
    Keep,
    DropAll,
    DropWrappedOnly,
}

/// Declarative specification for `transform_scene`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BoxTransformSpec {
    pub tri_mode: TriVectorizeMode,
    #[serde(default)]
    pub stroke_rdo: Option<RdoProfile>,
    #[serde(default)]
    pub poly_rdo: Option<RdoProfile>,
    #[serde(default)]
    pub raster_policy: RasterPolicy,
}

fn unmap_fill_rule(rule: DisplayFillRule) -> FillRule {
    match rule {
        DisplayFillRule::NonZero => FillRule::NonZero,
        DisplayFillRule::EvenOdd => FillRule::EvenOdd,
    }
}

fn stroke_from_display(st: &DisplayStroke) -> StrokeStyle {
    StrokeStyle {
        color: st.color,
        width_pt: if st.hairline { 0.0 } else { st.width_pt },
        dash_pt: st.dash_pt.clone(),
        line_join: st.line_join,
        line_cap: st.line_cap,
        miter_limit: st.miter_limit,
    }
}

fn validate_tri_mode(tri_mode: &TriVectorizeMode, tri_count: usize) -> Result<(), String> {
    match tri_mode {
        TriVectorizeMode::KeepRaw => Ok(()),
        TriVectorizeMode::IsoBands(iso) => iso_bands::validate_iso_band_spec(iso, tri_count),
        TriVectorizeMode::ContourLines(cl) => iso_bands::validate_contour_spec(cl, tri_count),
    }
}

struct TransformSink<'a> {
    page_h: f64,
    spec: &'a BoxTransformSpec,
    max_threads: usize,
    stack: Vec<Overlay2DLayer>,
    /// Tracks whether the outer panel viewport clip pushed by `lower_page_to_sink` is active.
    depth: usize,
}

impl<'a> TransformSink<'a> {
    fn new(page_h: f64, spec: &'a BoxTransformSpec, max_threads: usize) -> Self {
        Self { page_h, spec, max_threads: max_threads.max(1), stack: vec![Overlay2DLayer::default()], depth: 0 }
    }

    fn current(&mut self) -> &mut Overlay2DLayer {
        self.stack.last_mut().expect("non-empty layer stack")
    }

    fn finish(mut self) -> Overlay2DLayer {
        while self.stack.len() > 1 {
            let child = self.stack.pop().unwrap();
            self.current().nodes.push(OverlayNode::Group(child));
        }
        self.stack.pop().unwrap()
    }
}

impl DisplaySink for TransformSink<'_> {
    type Error = String;

    fn push_clip(&mut self, rule: DisplayFillRule, path: &[DisplayPathCmd]) -> Result<(), Self::Error> {
        self.depth += 1;
        if self.depth == 1 {
            // Skip the redundant outer viewport clip emitted by `lower_page_to_sink`.
            return Ok(());
        }
        let cmds = rdo_fit::convert_display_path(path, self.page_h, None);
        self.stack.push(Overlay2DLayer {
            clip_cmds: Some(cmds),
            clip_rule: unmap_fill_rule(rule),
            opacity: 1.0,
            nodes: Vec::new(),
        });
        Ok(())
    }

    fn pop_clip(&mut self) -> Result<(), Self::Error> {
        if self.depth == 0 {
            return Err("pop_clip underflow".into());
        }
        self.depth -= 1;
        if self.depth == 0 {
            return Ok(());
        }
        let child = self.stack.pop().ok_or_else(|| "clip stack underflow".to_string())?;
        if !child.nodes.is_empty() {
            self.current().nodes.push(OverlayNode::Group(child));
        }
        Ok(())
    }

    fn push_group(&mut self, opacity: f32) -> Result<(), Self::Error> {
        self.stack.push(Overlay2DLayer {
            clip_cmds: None,
            clip_rule: FillRule::NonZero,
            opacity: opacity.clamp(0.0, 1.0),
            nodes: Vec::new(),
        });
        Ok(())
    }

    fn pop_group(&mut self) -> Result<(), Self::Error> {
        let child = self.stack.pop().ok_or_else(|| "group stack underflow".to_string())?;
        if !child.nodes.is_empty() {
            self.current().nodes.push(OverlayNode::Group(child));
        }
        Ok(())
    }

    fn tri_batch(&mut self, tris: &[DisplayTri]) -> Result<(), Self::Error> {
        if tris.is_empty() {
            return Ok(());
        }
        validate_tri_mode(&self.spec.tri_mode, tris.len())?;
        let panel_tris: Vec<([V; 3], [ColorRgba; 3])> = tris
            .iter()
            .map(|t| {
                (
                    [
                        V::new(t.p[0][0], self.page_h - t.p[0][1]),
                        V::new(t.p[1][0], self.page_h - t.p[1][1]),
                        V::new(t.p[2][0], self.page_h - t.p[2][1]),
                    ],
                    t.colors,
                )
            })
            .collect();
        let converted = match &self.spec.tri_mode {
            TriVectorizeMode::KeepRaw => None,
            TriVectorizeMode::IsoBands(iso) => iso_bands::vectorize_iso_bands_par(&panel_tris, iso, self.max_threads),
            TriVectorizeMode::ContourLines(cl) => {
                iso_bands::vectorize_contour_lines_par(&panel_tris, cl, self.max_threads)
            }
        };
        if let Some(nodes) = converted {
            self.current().nodes.extend(nodes);
        } else {
            let raw: Vec<ProjectedTri2D> =
                panel_tris.into_iter().map(|(p, c)| ProjectedTri2D::from_display(p, c)).collect();
            self.current().nodes.push(OverlayNode::TriBatch(raw));
        }
        Ok(())
    }

    fn path_fill(
        &mut self,
        rule: DisplayFillRule,
        color: ColorRgba,
        path: &[DisplayPathCmd],
    ) -> Result<(), Self::Error> {
        let cmds = rdo_fit::convert_display_path(path, self.page_h, None);
        if !cmds.is_empty() {
            self.current().nodes.push(OverlayNode::Path(Path2DItem {
                cmds,
                fill: Some(color),
                fill_rule: unmap_fill_rule(rule),
                stroke: None,
                dash_offset_pt: 0.0,
            }));
        }
        Ok(())
    }

    fn path_stroke(
        &mut self,
        style: &DisplayStroke,
        dash_offset_pt: f32,
        path: &[DisplayPathCmd],
    ) -> Result<(), Self::Error> {
        let cmds = rdo_fit::convert_display_path(path, self.page_h, None);
        if !cmds.is_empty() {
            self.current().nodes.push(OverlayNode::Path(Path2DItem {
                cmds,
                fill: None,
                fill_rule: FillRule::NonZero,
                stroke: Some(stroke_from_display(style)),
                dash_offset_pt,
            }));
        }
        Ok(())
    }

    fn polyline_batch(
        &mut self,
        style: &DisplayStroke,
        dash_offset_pt: f32,
        lines: &[Vec<[f64; 2]>],
    ) -> Result<(), Self::Error> {
        let mut cmds = Vec::new();
        for line in lines {
            if line.len() < 2 {
                continue;
            }
            let pts: Vec<V> = line.iter().map(|&p| V::new(p[0], self.page_h - p[1])).collect();
            if let Some(prof) = self.spec.poly_rdo {
                rdo_fit::append_fitted_2d(&mut cmds, &pts, false, prof);
            } else {
                cmds.push(PathCmd::MoveTo { x: pts[0].x, y: pts[0].y });
                for &p in &pts[1..] {
                    cmds.push(PathCmd::LineTo { x: p.x, y: p.y });
                }
            }
        }
        if !cmds.is_empty() {
            self.current().nodes.push(OverlayNode::Path(Path2DItem {
                cmds,
                fill: None,
                fill_rule: FillRule::NonZero,
                stroke: Some(stroke_from_display(style)),
                dash_offset_pt,
            }));
        }
        Ok(())
    }

    fn draw_raster(&mut self, raster: DisplayRaster<'_>) -> Result<(), Self::Error> {
        let drop = match self.spec.raster_policy {
            RasterPolicy::Keep => false,
            RasterPolicy::DropAll => true,
            RasterPolicy::DropWrappedOnly => raster.source_label == "wrapped_raster",
        };
        if drop {
            return Ok(());
        }
        let w = f64::from(raster.affine[0]);
        let h = f64::from(raster.affine[3]);
        let x = f64::from(raster.affine[4]);
        let y = self.page_h - f64::from(raster.affine[5]) - h;
        let stamp = OverlayNode::Stamp(StampedAsset2D {
            rect: [x, y, w, h],
            content: StampContent::Raster(Box::new(raster.raster.clone())),
        });
        if let Some(clip) = raster.clip_path {
            let clip_cmds = rdo_fit::convert_display_path(&clip, self.page_h, None);
            self.current().nodes.push(OverlayNode::Group(Overlay2DLayer {
                clip_cmds: Some(clip_cmds),
                clip_rule: FillRule::EvenOdd,
                opacity: raster.opacity,
                nodes: vec![stamp],
            }));
        } else {
            self.current().nodes.push(stamp);
        }
        Ok(())
    }
}

fn transform_overlay_layer(
    layer: &Overlay2DLayer,
    spec: &BoxTransformSpec,
    max_threads: usize,
) -> Result<Overlay2DLayer, String> {
    if layer.clip_cmds.as_deref().is_some_and(|c| c.is_empty()) || layer.opacity <= 0.0 {
        return Ok(Overlay2DLayer { clip_cmds: Some(Vec::new()), ..Overlay2DLayer::default() });
    }
    let mut nodes = Vec::with_capacity(layer.nodes.len());
    for node in &layer.nodes {
        match node {
            OverlayNode::Path(item) => nodes.push(OverlayNode::Path(transform_path_item(item, spec))),
            OverlayNode::Stamp(stamp) => {
                let drop =
                    matches!(stamp.content, StampContent::Raster(_)) && spec.raster_policy == RasterPolicy::DropAll;
                if !drop {
                    nodes.push(OverlayNode::Stamp(stamp.clone()));
                }
            }
            OverlayNode::TriBatch(tris) => {
                validate_tri_mode(&spec.tri_mode, tris.len())?;
                let panel_tris: Vec<([V; 3], [ColorRgba; 3])> = tris.iter().map(|t| (t.p, t.vertex_colors)).collect();
                let converted = match &spec.tri_mode {
                    TriVectorizeMode::KeepRaw => None,
                    TriVectorizeMode::IsoBands(iso) => {
                        iso_bands::vectorize_iso_bands_par(&panel_tris, iso, max_threads)
                    }
                    TriVectorizeMode::ContourLines(cl) => {
                        iso_bands::vectorize_contour_lines_par(&panel_tris, cl, max_threads)
                    }
                };
                if let Some(out) = converted {
                    nodes.extend(out);
                } else {
                    nodes.push(OverlayNode::TriBatch(tris.clone()));
                }
            }
            OverlayNode::Group(child) => {
                let transformed = transform_overlay_layer(child, spec, max_threads)?;
                if !transformed.nodes.is_empty() {
                    nodes.push(OverlayNode::Group(transformed));
                }
            }
        }
    }
    Ok(Overlay2DLayer { clip_cmds: layer.clip_cmds.clone(), clip_rule: layer.clip_rule, opacity: layer.opacity, nodes })
}

fn transform_path_item(item: &Path2DItem, spec: &BoxTransformSpec) -> Path2DItem {
    let Some(prof) = spec.stroke_rdo.filter(|_| item.fill.is_none() && item.stroke.is_some()) else {
        return item.clone();
    };
    let display: Vec<DisplayPathCmd> = mathdraw_core::flatten_cmd_to_pdf_ops(&item.cmds)
        .into_iter()
        .filter_map(|c| match c {
            PathCmd::MoveTo { x, y } => Some(DisplayPathCmd::MoveTo(x, -y)),
            PathCmd::LineTo { x, y } => Some(DisplayPathCmd::LineTo(x, -y)),
            PathCmd::CubicTo { x1, y1, x2, y2, x, y } => Some(DisplayPathCmd::CubicTo(x1, -y1, x2, -y2, x, -y)),
            PathCmd::Close => Some(DisplayPathCmd::Close),
            _ => None,
        })
        .collect();
    Path2DItem {
        cmds: rdo_fit::convert_display_path(&display, 0.0, Some(prof)),
        fill: item.fill,
        fill_rule: item.fill_rule,
        stroke: item.stroke.clone(),
        dash_offset_pt: item.dash_offset_pt,
    }
}

/// Transforms any `RenderedScene2D` into a pure unified `Overlay2DLayer`-backed `RenderedScene2D`,
/// bounding intra-frame parallelism to `max_threads` worker threads.
pub fn transform_scene_with_threads(
    scene: &RenderedScene2D,
    spec: &BoxTransformSpec,
    max_threads: usize,
) -> Result<RenderedScene2D, String> {
    validate_tri_mode(&spec.tri_mode, 0)?;
    let max_threads = max_threads.max(1);
    let mut out = RenderedScene2D::empty(scene.viewport_pt);
    out.background = scene.background;
    out.tuning = scene.tuning;

    let has_3d = !scene.meshes.is_empty()
        || !scene.curves.is_empty()
        || !scene.paint.is_empty()
        || !scene.wrapped_polys.is_empty()
        || !scene.wrapped_rasters.is_empty()
        || !scene.labels.is_empty();

    if has_3d {
        let mut scene_3d = scene.clone();
        scene_3d.overlays_2d.clear();
        scene_3d.background = None;
        let panels = [ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &scene_3d }];
        let page = ResolvedPage {
            width_pt: scene.viewport_pt.0 as f32,
            height_pt: scene.viewport_pt.1 as f32,
            background: ColorRgba::new(0.0, 0.0, 0.0, 0.0),
            panels: &panels,
        };
        let mut sink = TransformSink::new(scene.viewport_pt.1, spec, max_threads);
        lower_page_to_sink(&page, &mut sink)?;
        let mut layer = sink.finish();
        if let Some(rdo) = spec.stroke_rdo {
            stitch::coalesce_layer_strokes(&mut layer, rdo);
        }
        if !layer.nodes.is_empty() {
            out.overlays_2d.push(layer);
        }
    }

    for layer in &scene.overlays_2d {
        let transformed = transform_overlay_layer(layer, spec, max_threads)?;
        if !transformed.nodes.is_empty() {
            out.overlays_2d.push(transformed);
        }
    }
    Ok(out)
}

/// Transforms any `RenderedScene2D` into a pure unified `Overlay2DLayer`-backed `RenderedScene2D`.
/// Preserves isolated transparency groups, clip rules, `StampContent::Text`, and `wrapped_raster` order.
pub fn transform_scene(scene: &RenderedScene2D, spec: &BoxTransformSpec) -> Result<RenderedScene2D, String> {
    transform_scene_with_threads(scene, spec, default_transform_threads())
}

/// Stacks multiple same-viewport `RenderedScene2D` panels in z-order into one unified `RenderedScene2D`.
pub fn stack_scenes(scenes: &[&RenderedScene2D]) -> Result<RenderedScene2D, String> {
    let Some((&first, rest)) = scenes.split_first() else {
        return Err("stack_scenes requires at least one panel".into());
    };
    let (w, h) = first.viewport_pt;
    for (idx, s) in rest.iter().enumerate() {
        if (s.viewport_pt.0 - w).abs() > tol::VIEWPORT_MATCH_EPS
            || (s.viewport_pt.1 - h).abs() > tol::VIEWPORT_MATCH_EPS
        {
            return Err(format!(
                "stack_scenes viewport mismatch at index {}: expected {}x{}, got {}x{}",
                idx + 1,
                w,
                h,
                s.viewport_pt.0,
                s.viewport_pt.1
            ));
        }
    }
    let keep = BoxTransformSpec {
        tri_mode: TriVectorizeMode::KeepRaw,
        stroke_rdo: None,
        poly_rdo: None,
        raster_policy: RasterPolicy::Keep,
    };
    let mut out = RenderedScene2D::empty((w, h));
    out.tuning = first.tuning;
    out.tuning.panel_border_width_pt =
        scenes.iter().map(|s| s.tuning.panel_border_width_pt).fold(first.tuning.panel_border_width_pt, f32::min);
    for &s in scenes {
        if let Some(bg) = s.background {
            if out.overlays_2d.is_empty() && out.background.is_none() {
                out.background = Some(bg);
            } else {
                out.overlays_2d.push(Overlay2DLayer::from_nodes(vec![OverlayNode::Path(Path2DItem {
                    cmds: vec![
                        PathCmd::MoveTo { x: 0.0, y: 0.0 },
                        PathCmd::LineTo { x: w, y: 0.0 },
                        PathCmd::LineTo { x: w, y: h },
                        PathCmd::LineTo { x: 0.0, y: h },
                        PathCmd::Close,
                    ],
                    fill: Some(bg),
                    fill_rule: FillRule::NonZero,
                    stroke: None,
                    dash_offset_pt: 0.0,
                })]));
            }
        }
        let lowered = transform_scene_with_threads(s, &keep, 1)?;
        out.overlays_2d.extend(lowered.overlays_2d);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mathdraw_core::{
        CameraSpec, LightingSpec, MaterialSpec, Scene3D, SceneMesh, ShadingMode, SphereSpec, TransparencyMode,
        TriMesh3D,
    };

    fn sphere_scene(alpha: f32) -> RenderedScene2D {
        let mesh = TriMesh3D::sphere(SphereSpec { center: glam::DVec3::ZERO, radius: 1.0, u_segs: 24, v_segs: 14 });
        let mat = MaterialSpec {
            base_color: ColorRgba::new(0.55, 0.82, 0.90, alpha),
            back_color: None,
            specular: 0.25,
            shininess: 32.0,
            crease_angle_deg: 35.0,
            cel_bands: None,
            mesh_edge: None,
            shading: ShadingMode::Gouraud,
            transparency: TransparencyMode::WholeObjectGroup,
        };
        let scene = Scene3D {
            meshes: vec![SceneMesh { mesh, material: mat, silhouette_stroke: None, hidden_silhouette_stroke: None }],
            curves: vec![],
            decals: vec![],
            labels: vec![],
            markers_3d: vec![],
            overlays_2d: vec![],
            lighting: LightingSpec::default(),
            camera: CameraSpec::perspective(glam::DVec3::new(0.0, 0.0, 4.0), glam::DVec3::ZERO, 40.0),
            tuning: Default::default(),
        };
        scene.render_2d((200.0, 200.0)).expect("render sphere")
    }

    #[test]
    fn iso_bands_and_contour_lines_vectorize_sphere_and_preserve_transparency_group() {
        let raw = sphere_scene(0.6);
        let iso_spec = BoxTransformSpec {
            tri_mode: TriVectorizeMode::IsoBands(IsoBandSpec {
                bands: 10,
                gamma: 0.9,
                channel: ScalarChannel::AutoPca { min_variance_ratio: 0.95 },
                min_area_pt2: 1.0,
                rdo: RdoProfile { max_err_pt: 0.6, qp_pt: 0.5, lambda: 0.03 },
            }),
            stroke_rdo: None,
            poly_rdo: None,
            raster_policy: RasterPolicy::Keep,
        };
        let iso = transform_scene(&raw, &iso_spec).expect("iso transform");
        assert!(iso.meshes.is_empty());
        assert!(!iso.overlays_2d.is_empty());
        // WholeObjectGroup(0.6) must survive as an isolated transparency group node!
        let has_group = iso.overlays_2d.iter().any(contains_translucent_group);
        assert!(has_group, "expected isolated transparency group to be preserved");

        let cl_spec = BoxTransformSpec {
            tri_mode: TriVectorizeMode::ContourLines(ContourSpec {
                levels: 8,
                gamma: 1.0,
                channel: ScalarChannel::Luminance,
                stroke: StrokeStyle::solid(ColorRgba::rgb(0.1, 0.1, 0.2), 0.8),
                base_fill: Some(ColorRgba::rgb(0.95, 0.95, 0.95)),
                rdo: Some(RdoProfile { max_err_pt: 0.4, qp_pt: 0.5, lambda: 0.015 }),
            }),
            stroke_rdo: None,
            poly_rdo: None,
            raster_policy: RasterPolicy::Keep,
        };
        let cl = transform_scene(&raw, &cl_spec).expect("contour transform");
        assert!(!cl.overlays_2d.is_empty());

        // Stack both scenes and verify PDF/SVG export cleanly.
        let stacked = stack_scenes(&[&iso, &cl]).expect("stack");
        let panels = [ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &stacked }];
        let (pdf, _) = crate::write_vector_pdf(200.0, 200.0, &panels, crate::PdfTextMode::PdfOutlines).expect("pdf");
        assert!(String::from_utf8_lossy(&pdf).contains("/S /Transparency"));
        let svg = crate::write_vector_svg(200.0, 200.0, &panels);
        assert!(svg.contains("opacity=\"0.6000\""));
    }

    #[test]
    fn iso_bands_and_contours_match_single_and_multi_thread() {
        let raw = sphere_scene(0.6);
        let iso_spec = BoxTransformSpec {
            tri_mode: TriVectorizeMode::IsoBands(IsoBandSpec {
                bands: 12,
                gamma: 0.9,
                channel: ScalarChannel::Luminance,
                min_area_pt2: 0.5,
                rdo: RdoProfile { max_err_pt: 0.6, qp_pt: 0.5, lambda: 0.03 },
            }),
            stroke_rdo: None,
            poly_rdo: None,
            raster_policy: RasterPolicy::Keep,
        };
        let seq = transform_scene_with_threads(&raw, &iso_spec, 1).expect("seq iso");
        let par = transform_scene_with_threads(&raw, &iso_spec, 4).expect("par iso");
        let svg_seq =
            crate::write_vector_svg(200.0, 200.0, &[ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &seq }]);
        let svg_par =
            crate::write_vector_svg(200.0, 200.0, &[ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &par }]);
        assert_eq!(svg_seq, svg_par, "parallel iso-bands must be bit-for-bit identical to single-threaded");

        let cl_spec = BoxTransformSpec {
            tri_mode: TriVectorizeMode::ContourLines(ContourSpec {
                levels: 10,
                gamma: 1.0,
                channel: ScalarChannel::Luminance,
                stroke: StrokeStyle::solid(ColorRgba::rgb(0.1, 0.1, 0.2), 0.8),
                base_fill: Some(ColorRgba::rgb(0.95, 0.95, 0.95)),
                rdo: Some(RdoProfile { max_err_pt: 0.4, qp_pt: 0.5, lambda: 0.015 }),
            }),
            stroke_rdo: None,
            poly_rdo: None,
            raster_policy: RasterPolicy::Keep,
        };
        let cl_seq = transform_scene_with_threads(&raw, &cl_spec, 1).expect("seq cl");
        let cl_par = transform_scene_with_threads(&raw, &cl_spec, 4).expect("par cl");
        let cl_svg_seq = crate::write_vector_svg(
            200.0,
            200.0,
            &[ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &cl_seq }],
        );
        let cl_svg_par = crate::write_vector_svg(
            200.0,
            200.0,
            &[ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &cl_par }],
        );
        assert_eq!(cl_svg_seq, cl_svg_par, "parallel contours must be bit-for-bit identical to single-threaded");
    }

    #[test]
    fn auto_pca_safely_falls_back_to_tribatch_on_multihue_heatmap() {
        let mut scene = RenderedScene2D::empty((100.0, 100.0));
        let tri = ProjectedTri2D::from_display(
            [V::new(10.0, 10.0), V::new(90.0, 10.0), V::new(50.0, 90.0)],
            [ColorRgba::rgb(1.0, 0.0, 0.0), ColorRgba::rgb(0.0, 1.0, 0.0), ColorRgba::rgb(0.0, 0.0, 1.0)],
        );
        scene.overlays_2d.push(Overlay2DLayer::from_nodes(vec![OverlayNode::TriBatch(vec![tri])]));
        let spec = BoxTransformSpec {
            tri_mode: TriVectorizeMode::IsoBands(IsoBandSpec {
                bands: 8,
                gamma: 1.0,
                channel: ScalarChannel::AutoPca { min_variance_ratio: 0.98 },
                min_area_pt2: 1.0,
                rdo: RdoProfile { max_err_pt: 0.5, qp_pt: 0.5, lambda: 0.02 },
            }),
            stroke_rdo: None,
            poly_rdo: None,
            raster_policy: RasterPolicy::Keep,
        };
        let out = transform_scene(&scene, &spec).expect("transform");
        let kept_tri = out
            .overlays_2d
            .iter()
            .any(|l| l.nodes.iter().any(|n| matches!(n, OverlayNode::TriBatch(ts) if ts.len() == 1)));
        assert!(kept_tri, "multi-hue RGB triangle must fall back to lossless TriBatch");
    }

    fn contains_translucent_group(layer: &Overlay2DLayer) -> bool {
        if layer.opacity < 0.99 {
            return true;
        }
        layer.nodes.iter().any(|n| matches!(n, OverlayNode::Group(c) if contains_translucent_group(c)))
    }

    #[test]
    fn iso_bands_clips_hidden_bright_back_triangle_behind_dark_front_triangle() {
        let back_bright = (
            [glam::DVec2::new(10.0, 10.0), glam::DVec2::new(90.0, 10.0), glam::DVec2::new(50.0, 90.0)],
            [ColorRgba::rgb(1.0, 1.0, 1.0); 3],
        );
        let front_dark = (
            [glam::DVec2::new(0.0, 0.0), glam::DVec2::new(100.0, 0.0), glam::DVec2::new(50.0, 100.0)],
            [ColorRgba::rgb(0.1, 0.2, 0.3); 3],
        );
        let spec = IsoBandSpec {
            bands: 8,
            gamma: 1.0,
            channel: ScalarChannel::Luminance,
            min_area_pt2: 0.5,
            rdo: RdoProfile { max_err_pt: 0.72, qp_pt: 1.0, lambda: 0.045 },
        };
        let nodes = iso_bands::vectorize_iso_bands(&[back_bright, front_dark], &spec).expect("iso bands");
        assert!(!nodes.is_empty());
        for node in &nodes {
            if let OverlayNode::Path(p) = node {
                let c = p.fill.expect("fill color");
                assert!(c.r < 0.25 && c.g < 0.35 && c.b < 0.45, "occluded bright back leaked: {:?}", c);
            }
        }
    }

    #[test]
    fn transform_scene_rejects_zero_or_excessive_iso_levels_and_bad_gamma() {
        let raw = RenderedScene2D::empty((100.0, 100.0));
        let bad_iso_zero = BoxTransformSpec {
            tri_mode: TriVectorizeMode::IsoBands(IsoBandSpec {
                bands: 0,
                gamma: 1.0,
                channel: ScalarChannel::Luminance,
                min_area_pt2: 1.0,
                rdo: RdoProfile { max_err_pt: 0.5, qp_pt: 0.5, lambda: 0.02 },
            }),
            stroke_rdo: None,
            poly_rdo: None,
            raster_policy: RasterPolicy::Keep,
        };
        assert!(transform_scene(&raw, &bad_iso_zero).is_err());

        let bad_iso_many = BoxTransformSpec {
            tri_mode: TriVectorizeMode::IsoBands(IsoBandSpec {
                bands: iso_bands::MAX_ISO_LEVELS + 1,
                gamma: 1.0,
                channel: ScalarChannel::Luminance,
                min_area_pt2: 1.0,
                rdo: RdoProfile { max_err_pt: 0.5, qp_pt: 0.5, lambda: 0.02 },
            }),
            stroke_rdo: None,
            poly_rdo: None,
            raster_policy: RasterPolicy::Keep,
        };
        assert!(transform_scene(&raw, &bad_iso_many).is_err());

        let bad_cl_zero = BoxTransformSpec {
            tri_mode: TriVectorizeMode::ContourLines(ContourSpec {
                levels: 0,
                gamma: 1.0,
                channel: ScalarChannel::Luminance,
                stroke: StrokeStyle::solid(ColorRgba::rgb(0.1, 0.1, 0.1), 1.0),
                base_fill: None,
                rdo: None,
            }),
            stroke_rdo: None,
            poly_rdo: None,
            raster_policy: RasterPolicy::Keep,
        };
        assert!(transform_scene(&raw, &bad_cl_zero).is_err());
    }

    #[test]
    fn transform_scene_preserves_interleaved_stroke_order_and_dash_phase() {
        use mathdraw_core::Curve3D;
        let blue = StrokeStyle::solid(ColorRgba::rgb(0.0, 0.2, 0.9), 4.0);
        let orange = StrokeStyle::solid(ColorRgba::rgb(0.95, 0.4, 0.0), 4.0);
        let mut dashed = StrokeStyle::solid(ColorRgba::rgb(0.1, 0.1, 0.1), 2.0);
        dashed.dash_pt = vec![11.0, 5.0];
        let mk = |pts: Vec<glam::DVec3>, st: StrokeStyle| Curve3D {
            points: pts,
            visible_stroke: st,
            hidden_stroke: None,
            engineering_lines: false,
            vertex_colors: None,
            markers: vec![],
        };

        let scene = Scene3D {
            meshes: vec![],
            curves: vec![
                mk(vec![glam::DVec3::new(-1.0, 0.0, 0.0), glam::DVec3::new(0.0, 0.0, 0.0)], blue.clone()),
                mk(vec![glam::DVec3::new(0.0, -1.0, 0.0), glam::DVec3::new(0.0, 1.0, 0.0)], orange.clone()),
                mk(vec![glam::DVec3::new(0.0, 0.0, 0.0), glam::DVec3::new(1.0, 0.0, 0.0)], blue.clone()),
                mk(vec![glam::DVec3::new(-1.0, 0.5, 0.0), glam::DVec3::new(1.0, 0.5, 0.0)], dashed),
            ],
            decals: vec![],
            labels: vec![],
            markers_3d: vec![],
            overlays_2d: vec![],
            lighting: LightingSpec::default(),
            camera: CameraSpec::perspective(glam::DVec3::new(0.0, 0.0, 4.0), glam::DVec3::ZERO, 40.0),
            tuning: Default::default(),
        };
        let mut raw = scene.render_2d((200.0, 200.0)).expect("render curves");
        raw.tuning.panel_border_width_pt = 0.0;
        let keep = BoxTransformSpec {
            tri_mode: TriVectorizeMode::KeepRaw,
            stroke_rdo: None,
            poly_rdo: None,
            raster_policy: RasterPolicy::Keep,
        };
        let transformed = transform_scene(&raw, &keep).expect("transform");
        let strokes: Vec<&Path2DItem> = transformed.overlays_2d[0]
            .nodes
            .iter()
            .filter_map(|n| match n {
                OverlayNode::Path(p) if p.stroke.is_some() => Some(p),
                _ => None,
            })
            .collect();
        assert!(strokes.len() >= 4);
        let rgba = |p: &Path2DItem| {
            let c = p.stroke.as_ref().unwrap().color;
            [c.r, c.g, c.b, c.a]
        };
        assert_eq!(rgba(strokes[0]), [blue.color.r, blue.color.g, blue.color.b, blue.color.a]);
        assert_eq!(rgba(strokes[1]), [orange.color.r, orange.color.g, orange.color.b, orange.color.a]);
        assert_eq!(rgba(strokes[2]), [blue.color.r, blue.color.g, blue.color.b, blue.color.a]);
        // Dashed stroke must keep its original left-to-right direction (not reversed).
        if let [PathCmd::MoveTo { x: x0, .. }, PathCmd::LineTo { x: x1, .. }, ..] = strokes[3].cmds.as_slice() {
            assert!(x0 < x1, "dashed stroke direction was reversed: {x0} -> {x1}");
        } else {
            panic!("expected MoveTo + LineTo for dashed stroke, got {:?}", strokes[3].cmds);
        }
    }
}
