//! High-precision, renderer-agnostic 2D display event lowering for `RenderedScene2D`.
//!
//! Preserves the exact draw order, clipping, transparency grouping, cubic Bezier silhouettes,
//! dashed stroke phases, hairline semantics, overlays, and text outlines of the SVG reference
//! backend (`crate::svg`), without modifying existing static PDF or SVG exporters.

use mathdraw_core::clip_contour::ClipContour2D;
use mathdraw_core::scene::{ProjectedMesh2D, ProjectedPoly2D, ProjectedTri2D};
use mathdraw_core::{
    flatten_cmd_to_pdf_ops, ColorRgba, FillRule, Ink, LineCap, LineJoin, Overlay2DLayer, OverlayNode, Paint, PathCmd,
    ProjectedRaster2D, StampContent, StrokeStyle, TransparencyMode, VectorShape2D,
};

use crate::ViewportPanel;

/// Fill rule for 2D paths and clip regions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum DisplayFillRule {
    NonZero = 0,
    EvenOdd = 1,
}

/// Flattened 2D path command in top-left-origin page coordinates (points, +y downward).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DisplayPathCmd {
    MoveTo(f64, f64),
    LineTo(f64, f64),
    CubicTo(f64, f64, f64, f64, f64, f64),
    Close,
}

/// High-precision 2D triangle with straight sRGB RGBA at each corner.
#[derive(Clone, Copy, Debug)]
pub struct DisplayTri {
    pub p: [[f64; 2]; 3],
    pub colors: [ColorRgba; 3],
}

/// Normalized stroke style (excluding per-draw dash phase).
#[derive(Clone, Debug)]
pub struct DisplayStroke {
    pub color: ColorRgba,
    pub width_pt: f32,
    pub hairline: bool,
    pub line_cap: LineCap,
    pub line_join: LineJoin,
    pub miter_limit: f32,
    pub dash_pt: Vec<f32>,
}

impl DisplayStroke {
    pub fn from_style(style: &StrokeStyle) -> Self {
        Self {
            color: style.color,
            width_pt: style.width_pt,
            hairline: style.width_pt == 0.0,
            line_cap: style.line_cap,
            line_join: style.line_join,
            miter_limit: style.miter_limit,
            dash_pt: style.dash_pt.clone(),
        }
    }
}

/// Raster draw event with straight RGBA8 source pixels and optional local clip path.
#[derive(Clone, Debug)]
pub struct DisplayRaster<'a> {
    pub raster: &'a ProjectedRaster2D,
    /// Affine transform `[a, b, c, d, e, f]` mapping unit square `[0,1]x[0,1]` to page pt.
    pub affine: [f32; 6],
    pub opacity: f32,
    pub clip_path: Option<Vec<DisplayPathCmd>>,
    pub source_label: &'static str,
}

/// Resolved page descriptor including full page bounds, page background, and placed panels.
pub struct ResolvedPage<'a> {
    pub width_pt: f32,
    pub height_pt: f32,
    pub background: ColorRgba,
    pub panels: &'a [ViewportPanel<'a>],
}

/// Visitor sink receiving ordered high-precision 2D draw events.
pub trait DisplaySink {
    type Error;

    fn push_clip(&mut self, rule: DisplayFillRule, path: &[DisplayPathCmd]) -> Result<(), Self::Error>;
    fn pop_clip(&mut self) -> Result<(), Self::Error>;
    fn push_group(&mut self, opacity: f32) -> Result<(), Self::Error>;
    fn pop_group(&mut self) -> Result<(), Self::Error>;
    fn tri_batch(&mut self, tris: &[DisplayTri]) -> Result<(), Self::Error>;
    fn path_fill(
        &mut self,
        rule: DisplayFillRule,
        color: ColorRgba,
        path: &[DisplayPathCmd],
    ) -> Result<(), Self::Error>;
    fn path_stroke(
        &mut self,
        style: &DisplayStroke,
        dash_offset_pt: f32,
        path: &[DisplayPathCmd],
    ) -> Result<(), Self::Error>;
    fn polyline_batch(
        &mut self,
        style: &DisplayStroke,
        dash_offset_pt: f32,
        lines: &[Vec<[f64; 2]>],
    ) -> Result<(), Self::Error>;
    fn draw_raster(&mut self, raster: DisplayRaster<'_>) -> Result<(), Self::Error>;
}

/// Owned event enum for test recording and inspection.
#[derive(Clone, Debug)]
pub enum RecordedOp {
    PushClip(DisplayFillRule, Vec<DisplayPathCmd>),
    PopClip,
    PushGroup(f32),
    PopGroup,
    TriBatch(Vec<DisplayTri>),
    PathFill(DisplayFillRule, ColorRgba, Vec<DisplayPathCmd>),
    PathStroke(DisplayStroke, f32, Vec<DisplayPathCmd>),
    PolylineBatch(DisplayStroke, f32, Vec<Vec<[f64; 2]>>),
    DrawRaster {
        width: u32,
        height: u32,
        interpolate: bool,
        affine: [f32; 6],
        opacity: f32,
        has_clip: bool,
        source_label: &'static str,
    },
}

/// Test sink that collects emitted `RecordedOp`s in exact draw order.
#[derive(Default, Debug)]
pub struct RecordingSink {
    pub ops: Vec<RecordedOp>,
}

impl DisplaySink for RecordingSink {
    type Error = std::convert::Infallible;

    fn push_clip(&mut self, rule: DisplayFillRule, path: &[DisplayPathCmd]) -> Result<(), Self::Error> {
        self.ops.push(RecordedOp::PushClip(rule, path.to_vec()));
        Ok(())
    }

    fn pop_clip(&mut self) -> Result<(), Self::Error> {
        self.ops.push(RecordedOp::PopClip);
        Ok(())
    }

    fn push_group(&mut self, opacity: f32) -> Result<(), Self::Error> {
        self.ops.push(RecordedOp::PushGroup(opacity));
        Ok(())
    }

    fn pop_group(&mut self) -> Result<(), Self::Error> {
        self.ops.push(RecordedOp::PopGroup);
        Ok(())
    }

    fn tri_batch(&mut self, tris: &[DisplayTri]) -> Result<(), Self::Error> {
        self.ops.push(RecordedOp::TriBatch(tris.to_vec()));
        Ok(())
    }

    fn path_fill(
        &mut self,
        rule: DisplayFillRule,
        color: ColorRgba,
        path: &[DisplayPathCmd],
    ) -> Result<(), Self::Error> {
        self.ops.push(RecordedOp::PathFill(rule, color, path.to_vec()));
        Ok(())
    }

    fn path_stroke(
        &mut self,
        style: &DisplayStroke,
        dash_offset_pt: f32,
        path: &[DisplayPathCmd],
    ) -> Result<(), Self::Error> {
        self.ops.push(RecordedOp::PathStroke(style.clone(), dash_offset_pt, path.to_vec()));
        Ok(())
    }

    fn polyline_batch(
        &mut self,
        style: &DisplayStroke,
        dash_offset_pt: f32,
        lines: &[Vec<[f64; 2]>],
    ) -> Result<(), Self::Error> {
        self.ops.push(RecordedOp::PolylineBatch(style.clone(), dash_offset_pt, lines.to_vec()));
        Ok(())
    }

    fn draw_raster(&mut self, r: DisplayRaster<'_>) -> Result<(), Self::Error> {
        self.ops.push(RecordedOp::DrawRaster {
            width: r.raster.width,
            height: r.raster.height,
            interpolate: r.raster.interpolate,
            affine: r.affine,
            opacity: r.opacity,
            has_clip: r.clip_path.is_some(),
            source_label: r.source_label,
        });
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct PanelTransform {
    ox: f64,
    oy: f64,
    page_h: f64,
}

impl PanelTransform {
    #[inline]
    fn pt(self, x: f64, y: f64) -> [f64; 2] {
        [self.ox + x, self.page_h - (self.oy + y)]
    }
}

fn rect_path(x: f64, y: f64, w: f64, h: f64) -> Vec<DisplayPathCmd> {
    vec![
        DisplayPathCmd::MoveTo(x, y),
        DisplayPathCmd::LineTo(x + w, y),
        DisplayPathCmd::LineTo(x + w, y + h),
        DisplayPathCmd::LineTo(x, y + h),
        DisplayPathCmd::Close,
    ]
}

fn clip_contours_to_path(contours: &[ClipContour2D], xf: PanelTransform) -> Vec<DisplayPathCmd> {
    let mut cmds = Vec::new();
    for contour in contours {
        if contour.points.len() < 3 {
            continue;
        }
        let p0 = xf.pt(contour.points[0].x, contour.points[0].y);
        cmds.push(DisplayPathCmd::MoveTo(p0[0], p0[1]));
        for &pt in &contour.points[1..] {
            let p = xf.pt(pt.x, pt.y);
            cmds.push(DisplayPathCmd::LineTo(p[0], p[1]));
        }
        cmds.push(DisplayPathCmd::Close);
    }
    cmds
}

fn rings_to_path(rings: &[Vec<glam::DVec2>], xf: PanelTransform) -> Vec<DisplayPathCmd> {
    let mut cmds = Vec::new();
    for ring in rings.iter().filter(|r| r.len() >= 3) {
        let p0 = xf.pt(ring[0].x, ring[0].y);
        cmds.push(DisplayPathCmd::MoveTo(p0[0], p0[1]));
        for &pt in &ring[1..] {
            let p = xf.pt(pt.x, pt.y);
            cmds.push(DisplayPathCmd::LineTo(p[0], p[1]));
        }
        cmds.push(DisplayPathCmd::Close);
    }
    cmds
}

fn path_cmds_flipped(cmds: &[PathCmd], xf: PanelTransform) -> Vec<DisplayPathCmd> {
    let flat = flatten_cmd_to_pdf_ops(cmds);
    let mut out = Vec::with_capacity(flat.len());
    for cmd in flat {
        match cmd {
            PathCmd::MoveTo { x, y } => {
                let p = xf.pt(x, y);
                out.push(DisplayPathCmd::MoveTo(p[0], p[1]));
            }
            PathCmd::LineTo { x, y } => {
                let p = xf.pt(x, y);
                out.push(DisplayPathCmd::LineTo(p[0], p[1]));
            }
            PathCmd::CubicTo { x1, y1, x2, y2, x, y } => {
                let p1 = xf.pt(x1, y1);
                let p2 = xf.pt(x2, y2);
                let p3 = xf.pt(x, y);
                out.push(DisplayPathCmd::CubicTo(p1[0], p1[1], p2[0], p2[1], p3[0], p3[1]));
            }
            PathCmd::Close => out.push(DisplayPathCmd::Close),
            PathCmd::QuadTo { .. } | PathCmd::ArcTo { .. } => {}
        }
    }
    out
}

/// Lowers a resolved page (with full page dimensions, background, and panels) into `sink`
/// in exact SVG-reference draw order.
pub fn lower_page_to_sink<S: DisplaySink>(page: &ResolvedPage<'_>, sink: &mut S) -> Result<(), S::Error> {
    let page_w = f64::from(page.width_pt);
    let page_h = f64::from(page.height_pt);
    if page.background.a > 0.0 {
        let bg_rect = rect_path(0.0, 0.0, page_w, page_h);
        sink.path_fill(DisplayFillRule::NonZero, page.background, &bg_rect)?;
    }
    for panel in page.panels {
        lower_panel(panel, page_h, sink)?;
    }
    Ok(())
}

fn lower_panel<S: DisplaySink>(panel: &ViewportPanel<'_>, page_h: f64, sink: &mut S) -> Result<(), S::Error> {
    let xf = PanelTransform { ox: f64::from(panel.offset_x_pt), oy: f64::from(panel.offset_y_pt), page_h };
    let (vp_w, vp_h) = panel.scene.viewport_pt;
    let y_top = page_h - (xf.oy + vp_h);
    let vp_rect = rect_path(xf.ox, y_top, vp_w, vp_h);

    // 1. Panel background & border (outside viewport clip, matching svg/mod.rs::panel_background)
    if let Some(bg) = panel.scene.background {
        sink.path_fill(DisplayFillRule::NonZero, bg, &vp_rect)?;
    }
    let border_w = panel.scene.tuning.panel_border_width_pt;
    if border_w > 0.0 {
        let border_style = DisplayStroke {
            color: ColorRgba { r: 214.0 / 255.0, g: 219.0 / 255.0, b: 227.0 / 255.0, a: 1.0 },
            width_pt: border_w,
            hairline: false,
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            miter_limit: 4.0,
            dash_pt: Vec::new(),
        };
        sink.path_stroke(&border_style, 0.0, &vp_rect)?;
    }

    // 2. Panel viewport clip
    sink.push_clip(DisplayFillRule::NonZero, &vp_rect)?;

    // 3. Interleaved meshes & paint slots
    for (mi, mesh) in panel.scene.meshes.iter().enumerate() {
        lower_panel_mesh(panel, mi, mesh, xf, sink)?;
    }

    // 4. Final foreground paint slot, 3D labels, and 2D overlay layers
    lower_paint_slot(panel, xf, panel.scene.meshes.len() * 2, sink)?;
    lower_wrapped_polys(&panel.scene.labels, true, xf, sink)?;
    for layer in &panel.scene.overlays_2d {
        lower_overlay_layer(layer, xf, sink)?;
    }

    sink.pop_clip()?;
    Ok(())
}

fn lower_panel_mesh<S: DisplaySink>(
    panel: &ViewportPanel<'_>,
    mi: usize,
    mesh: &ProjectedMesh2D,
    xf: PanelTransform,
    sink: &mut S,
) -> Result<(), S::Error> {
    let whole_obj =
        mesh.material.transparency == TransparencyMode::WholeObjectGroup && mesh.material.base_color.a < 1.0;

    lower_paint_slot(panel, xf, 2 * mi, sink)?;

    if !whole_obj {
        let per_sheet = mesh.material.transparency == TransparencyMode::PerSheetGroup;
        lower_sheet_tris(
            &mesh.back_tris,
            &mesh.back_clip_contours,
            mesh.material.base_color.a,
            per_sheet,
            mesh.material.mesh_edge.as_ref(),
            &mesh.back_mesh_edges,
            xf,
            sink,
        )?;
    }

    if let Some(ref hid) = mesh.hidden_silhouette_stroke {
        lower_chained_beziers(&mesh.hidden_smooth_silhouettes, hid, xf, sink)?;
    }

    lower_paint_slot(panel, xf, 2 * mi + 1, sink)?;

    if whole_obj {
        sink.push_group(mesh.material.base_color.a)?;
        lower_sheet_tris(
            &mesh.back_tris,
            &mesh.back_clip_contours,
            1.0,
            false,
            mesh.material.mesh_edge.as_ref(),
            &mesh.back_mesh_edges,
            xf,
            sink,
        )?;
        lower_sheet_tris(
            &mesh.front_tris,
            &mesh.front_clip_contours,
            1.0,
            false,
            mesh.material.mesh_edge.as_ref(),
            &mesh.front_mesh_edges,
            xf,
            sink,
        )?;
        sink.pop_group()?;
    } else {
        let per_sheet = mesh.material.transparency == TransparencyMode::PerSheetGroup;
        lower_sheet_tris(
            &mesh.front_tris,
            &mesh.front_clip_contours,
            mesh.material.base_color.a,
            per_sheet,
            mesh.material.mesh_edge.as_ref(),
            &mesh.front_mesh_edges,
            xf,
            sink,
        )?;
    }

    if let Some(ref vis) = mesh.silhouette_stroke {
        lower_chained_beziers(&mesh.smooth_silhouettes, vis, xf, sink)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn lower_sheet_tris<S: DisplaySink>(
    tris: &[ProjectedTri2D],
    clip_contours: &[ClipContour2D],
    alpha: f32,
    per_sheet: bool,
    mesh_edge: Option<&mathdraw_core::MeshEdge>,
    edges: &[mathdraw_core::scene::ProjectedEdge2D],
    xf: PanelTransform,
    sink: &mut S,
) -> Result<(), S::Error> {
    if tris.is_empty() {
        return Ok(());
    }
    let clip_path = clip_contours_to_path(clip_contours, xf);
    let has_clip = !clip_path.is_empty();
    let grouped = per_sheet && alpha < 1.0;

    if has_clip {
        sink.push_clip(DisplayFillRule::EvenOdd, &clip_path)?;
    }
    if grouped {
        sink.push_group(alpha)?;
    }

    let tri_alpha = if grouped { 1.0 } else { alpha };
    let mut batch = Vec::with_capacity(tris.len());
    for tri in tris {
        batch.push(DisplayTri {
            p: [xf.pt(tri.p[0].x, tri.p[0].y), xf.pt(tri.p[1].x, tri.p[1].y), xf.pt(tri.p[2].x, tri.p[2].y)],
            colors: tri.vertex_colors.map(|color| ColorRgba { a: tri_alpha, ..color }),
        });
    }
    sink.tri_batch(&batch)?;

    if let Some(edge) = mesh_edge {
        if !edges.is_empty() {
            let st = DisplayStroke::from_style(edge.style());
            let lines: Vec<Vec<[f64; 2]>> =
                edges.iter().map(|e| vec![xf.pt(e.a.x, e.a.y), xf.pt(e.b.x, e.b.y)]).collect();
            sink.polyline_batch(&st, 0.0, &lines)?;
        }
    }

    if grouped {
        sink.pop_group()?;
    }
    if has_clip {
        sink.pop_clip()?;
    }
    Ok(())
}

fn lower_chained_beziers<S: DisplaySink>(
    beziers: &mathdraw_core::silhouette::SilhouettePaths,
    style: &StrokeStyle,
    xf: PanelTransform,
    sink: &mut S,
) -> Result<(), S::Error> {
    if beziers.is_empty() {
        return Ok(());
    }
    let mut cmds = Vec::new();
    for run in beziers.runs() {
        let p0 = xf.pt(run[0].p0.x, run[0].p0.y);
        cmds.push(DisplayPathCmd::MoveTo(p0[0], p0[1]));
        for b in run {
            let p1 = xf.pt(b.p1.x, b.p1.y);
            let p2 = xf.pt(b.p2.x, b.p2.y);
            let p3 = xf.pt(b.p3.x, b.p3.y);
            cmds.push(DisplayPathCmd::CubicTo(p1[0], p1[1], p2[0], p2[1], p3[0], p3[1]));
        }
    }
    if !cmds.is_empty() {
        let st = DisplayStroke::from_style(style);
        sink.path_stroke(&st, 0.0, &cmds)?;
    }
    Ok(())
}

fn lower_paint_slot<S: DisplaySink>(
    panel: &ViewportPanel<'_>,
    xf: PanelTransform,
    slot: usize,
    sink: &mut S,
) -> Result<(), S::Error> {
    lower_paint_layers(panel, xf, panel.scene.paint_at(slot), sink)
}

fn lower_paint_layers<S: DisplaySink>(
    panel: &ViewportPanel<'_>,
    xf: PanelTransform,
    layers: &[Paint],
    sink: &mut S,
) -> Result<(), S::Error> {
    let scene = panel.scene;
    for layer in layers {
        let grouped = layer.opacity < 1.0;
        if grouped {
            sink.push_group(layer.opacity)?;
        }
        match &layer.ink {
            Ink::Polys(range) => {
                let ps = &scene.wrapped_polys[range.clone()];
                if !ps.is_empty() {
                    lower_wrapped_polys(ps, ps[0].front_facing, xf, sink)?;
                }
            }
            Ink::Raster(i) => {
                lower_wrapped_raster(&scene.wrapped_rasters[*i], xf, sink)?;
            }
            Ink::Group(children) => {
                lower_paint_layers(panel, xf, children, sink)?;
            }
            Ink::Curve(i) => {
                lower_curve(&scene.curves[*i], xf, sink)?;
            }
        }
        if grouped {
            sink.pop_group()?;
        }
    }
    Ok(())
}

fn lower_wrapped_polys<S: DisplaySink>(
    polys: &[ProjectedPoly2D],
    front_only: bool,
    xf: PanelTransform,
    sink: &mut S,
) -> Result<(), S::Error> {
    for poly in polys.iter().filter(|p| p.front_facing == front_only && (!p.contours.is_empty() || !p.tris.is_empty()))
    {
        if !poly.contours.is_empty() {
            let path = rings_to_path(&poly.contours, xf);
            if !path.is_empty() {
                sink.path_fill(DisplayFillRule::EvenOdd, poly.color, &path)?;
            }
            continue;
        }
        let grouped = poly.color.a < 1.0;
        if grouped {
            sink.push_group(poly.color.a)?;
        }
        let tri_col = ColorRgba { a: if grouped { 1.0 } else { poly.color.a }, ..poly.color };
        let batch: Vec<DisplayTri> = poly
            .tris
            .iter()
            .map(|t| DisplayTri {
                p: [xf.pt(t[0].x, t[0].y), xf.pt(t[1].x, t[1].y), xf.pt(t[2].x, t[2].y)],
                colors: [tri_col; 3],
            })
            .collect();
        sink.tri_batch(&batch)?;
        if grouped {
            sink.pop_group()?;
        }
    }
    Ok(())
}

fn lower_curve<S: DisplaySink>(
    curve: &mathdraw_core::scene::ProjectedCurve2D,
    xf: PanelTransform,
    sink: &mut S,
) -> Result<(), S::Error> {
    let style = &curve.visible_stroke;
    let clip_path = clip_contours_to_path(&curve.visible_clip, xf);
    let has_clip = !clip_path.is_empty();
    if has_clip {
        sink.push_clip(DisplayFillRule::EvenOdd, &clip_path)?;
    }

    for seg in curve.segments.iter().filter(|s| s.visible) {
        if let Some(cols) = &seg.colors {
            let mut span_err: Option<S::Error> = None;
            crate::colored::spans(seg, cols, style, |points, pen, offset| {
                if span_err.is_some() || points.len() < 2 {
                    return;
                }
                let phase = if pen.dash_pt.is_empty() { 0.0 } else { pen.dash_phase(offset) };
                let st = DisplayStroke::from_style(pen);
                let line: Vec<[f64; 2]> = points.iter().map(|p| xf.pt(p.x, p.y)).collect();
                if let Err(e) = sink.polyline_batch(&st, phase, &[line]) {
                    span_err = Some(e);
                }
            });
            if let Some(e) = span_err {
                return Err(e);
            }
        } else if seg.points.len() >= 2 {
            let phase = if style.dash_pt.is_empty() { 0.0 } else { style.dash_phase(seg.dash_offset_pt) };
            let st = DisplayStroke::from_style(style);
            let line: Vec<[f64; 2]> = seg.points.iter().map(|p| xf.pt(p.x, p.y)).collect();
            sink.polyline_batch(&st, phase, &[line])?;
        }
    }

    if has_clip {
        sink.pop_clip()?;
    }
    Ok(())
}

fn lower_wrapped_raster<S: DisplaySink>(
    wr: &ProjectedRaster2D,
    xf: PanelTransform,
    sink: &mut S,
) -> Result<(), S::Error> {
    if wr.clip_rings.is_empty() || wr.width == 0 || wr.height == 0 {
        return Ok(());
    }
    let clip_path = rings_to_path(&wr.clip_rings, xf);
    if clip_path.is_empty() {
        return Ok(());
    }
    let x = (xf.ox + wr.bbox_min.x) as f32;
    let w = (wr.bbox_max.x - wr.bbox_min.x) as f32;
    let h = (wr.bbox_max.y - wr.bbox_min.y) as f32;
    let y = (xf.page_h - (xf.oy + wr.bbox_max.y)) as f32;
    sink.draw_raster(DisplayRaster {
        raster: wr,
        affine: [w, 0.0, 0.0, h, x, y],
        opacity: 1.0,
        clip_path: Some(clip_path),
        source_label: "wrapped_raster",
    })
}

fn map_fill_rule(rule: FillRule) -> DisplayFillRule {
    match rule {
        FillRule::NonZero => DisplayFillRule::NonZero,
        FillRule::EvenOdd => DisplayFillRule::EvenOdd,
    }
}

fn lower_overlay_layer<S: DisplaySink>(
    layer: &Overlay2DLayer,
    xf: PanelTransform,
    sink: &mut S,
) -> Result<(), S::Error> {
    // Distinguish None (no clip) vs Some([]) (empty clip -> skip entire layer)
    if layer.clip_cmds.as_deref().is_some_and(|c| c.is_empty()) || layer.opacity <= 0.0 {
        return Ok(());
    }
    let grouped = layer.opacity < 1.0;
    if grouped {
        sink.push_group(layer.opacity)?;
    }
    let clip_path = layer.clip_cmds.as_deref().map(|cmds| path_cmds_flipped(cmds, xf));
    let has_clip = clip_path.as_ref().is_some_and(|p| !p.is_empty());
    if let Some(ref cp) = clip_path {
        if !cp.is_empty() {
            sink.push_clip(map_fill_rule(layer.clip_rule), cp)?;
        }
    }

    for node in &layer.nodes {
        lower_overlay_node(node, clip_path.as_deref(), xf, sink)?;
    }

    if has_clip {
        sink.pop_clip()?;
    }
    if grouped {
        sink.pop_group()?;
    }
    Ok(())
}

fn lower_overlay_node<S: DisplaySink>(
    node: &OverlayNode,
    clip_path: Option<&[DisplayPathCmd]>,
    xf: PanelTransform,
    sink: &mut S,
) -> Result<(), S::Error> {
    match node {
        OverlayNode::Path(item) => {
            if item.cmds.is_empty() {
                return Ok(());
            }
            let cmds = path_cmds_flipped(&item.cmds, xf);
            if cmds.is_empty() {
                return Ok(());
            }
            if let Some(fill) = item.fill {
                sink.path_fill(map_fill_rule(item.fill_rule), fill, &cmds)?;
            }
            if let Some(ref stroke) = item.stroke {
                let st = DisplayStroke::from_style(stroke);
                sink.path_stroke(&st, item.dash_offset_pt, &cmds)?;
            }
            Ok(())
        }
        OverlayNode::Stamp(stamp) => match &stamp.content {
            StampContent::Vector(shapes) => lower_vector_shapes(stamp.rect, shapes, xf, sink),
            StampContent::Text(text) => lower_text_asset(stamp.rect, text, xf, sink),
            StampContent::Raster(r) => lower_overlay_raster(stamp.rect, r, clip_path, xf, sink),
        },
        OverlayNode::TriBatch(tris) => {
            if tris.is_empty() {
                return Ok(());
            }
            let batch: Vec<DisplayTri> = tris
                .iter()
                .map(|tri| DisplayTri {
                    p: [xf.pt(tri.p[0].x, tri.p[0].y), xf.pt(tri.p[1].x, tri.p[1].y), xf.pt(tri.p[2].x, tri.p[2].y)],
                    colors: tri.vertex_colors,
                })
                .collect();
            sink.tri_batch(&batch)
        }
        OverlayNode::Group(child) => lower_overlay_layer(child, xf, sink),
    }
}

fn lower_overlay_raster<S: DisplaySink>(
    rect: [f64; 4],
    r: &mathdraw_core::ProjectedRaster2D,
    clip_path: Option<&[DisplayPathCmd]>,
    xf: PanelTransform,
    sink: &mut S,
) -> Result<(), S::Error> {
    if r.width == 0 || r.height == 0 {
        return Ok(());
    }
    let [x, y, w, h] = rect;
    let tx = (xf.ox + x) as f32;
    let ty = (xf.page_h - xf.oy - y - h) as f32;
    let has_clip = clip_path.is_some_and(|cp| !cp.is_empty());
    if let Some(cp) = clip_path.filter(|cp| !cp.is_empty()) {
        sink.push_clip(DisplayFillRule::EvenOdd, cp)?;
    }
    sink.draw_raster(DisplayRaster {
        raster: r,
        affine: [w as f32, 0.0, 0.0, h as f32, tx, ty],
        opacity: 1.0,
        clip_path: None,
        source_label: "overlay_raster",
    })?;
    if has_clip {
        sink.pop_clip()?;
    }
    Ok(())
}

fn lower_text_asset<S: DisplaySink>(
    rect: [f64; 4],
    text: &mathdraw_core::text::TextAsset,
    xf: PanelTransform,
    sink: &mut S,
) -> Result<(), S::Error> {
    let paths = text.paths(rect).expect("validated run and snapshot");
    for path in paths {
        if path.is_empty() {
            continue;
        }
        let cmds = path_cmds_flipped(&path, xf);
        if !cmds.is_empty() {
            sink.path_fill(DisplayFillRule::NonZero, text.color, &cmds)?;
        }
    }
    Ok(())
}

fn lower_vector_shapes<S: DisplaySink>(
    [x, y, w, h]: [f64; 4],
    shapes: &[VectorShape2D],
    xf: PanelTransform,
    sink: &mut S,
) -> Result<(), S::Error> {
    for shape in shapes {
        if shape.exterior.len() < 3 {
            continue;
        }
        let Some(fill) = shape.fill else {
            continue;
        };
        let mut cmds = Vec::new();
        let mut push_ring = |ring: &[[f64; 2]]| {
            if ring.len() < 3 {
                return;
            }
            let p0 = xf.pt(x + ring[0][0] * w, y + ring[0][1] * h);
            cmds.push(DisplayPathCmd::MoveTo(p0[0], p0[1]));
            for p in &ring[1..] {
                let pt = xf.pt(x + p[0] * w, y + p[1] * h);
                cmds.push(DisplayPathCmd::LineTo(pt[0], pt[1]));
            }
            cmds.push(DisplayPathCmd::Close);
        };
        push_ring(&shape.exterior);
        for hole in &shape.holes {
            push_ring(hole);
        }
        if !cmds.is_empty() {
            sink.path_fill(DisplayFillRule::EvenOdd, fill, &cmds)?;
        }
    }
    Ok(())
}

// Keep reference to ProjectedMesh2D import clean.
#[allow(dead_code)]
fn _mesh_marker(_: &ProjectedMesh2D) {}
