pub mod gltf_export;
mod gouraud;
mod overlay;
pub mod svg;

pub use gltf_export::write_scene_glb;
pub use svg::write_vector_svg;

use std::collections::HashMap;

use glam::DVec2;
use mathdraw_core::clip_contour::ClipContour2D;
use mathdraw_core::scene::{ProjectedEdge2D, ProjectedMesh2D, ProjectedTri2D, RenderedScene2D};
use mathdraw_core::ProjectedRaster2D;
use mathdraw_core::{ColorRgba, CubicBezier2D, ShadingMode, StrokeStyle, TransparencyMode};
use pdf_writer::types::{LineCapStyle, LineJoinStyle};
use pdf_writer::{Content, Filter, Name, Pdf, Rect, Ref};

use crate::gouraud::{compress_zlib, encode_gouraud_stream, write_gouraud_object, GouraudShadingStream};

/// Physical placement (in pt) of a rendered 2D viewport panel on a PDF page.
pub struct ViewportPanel<'a> {
    pub offset_x_pt: f32,
    pub offset_y_pt: f32,
    pub scene: &'a RenderedScene2D,
}

struct FormXObjEntry {
    name: String,
    obj_ref: Ref,
    bbox: Rect,
    stream: Vec<u8>,
    shading_refs: Vec<(String, Ref)>,
}

struct ImageXObjEntry {
    name: String,
    obj_ref: Ref,
    width: u32,
    height: u32,
    rgb: Vec<u8>,
    mask: Option<(Ref, Vec<u8>)>,
}

struct ShadingEntry {
    name: String,
    obj_ref: Ref,
    data: GouraudShadingStream,
    page_level: bool,
}

struct PdfRenderCtx {
    next_id: i32,
    alpha_map: HashMap<u16, (String, Ref)>,
    xobjects: Vec<FormXObjEntry>,
    images: Vec<ImageXObjEntry>,
    shadings: Vec<ShadingEntry>,
    anti_seam_bevel_pt: f32,
}

impl PdfRenderCtx {
    fn new(first_dynamic_id: i32) -> Self {
        Self {
            next_id: first_dynamic_id,
            alpha_map: HashMap::new(),
            xobjects: Vec::new(),
            images: Vec::new(),
            shadings: Vec::new(),
            anti_seam_bevel_pt: 0.18,
        }
    }

    fn alloc_ref(&mut self) -> Ref {
        let id = Ref::new(self.next_id);
        self.next_id += 1;
        id
    }

    fn gs_name_for(&mut self, alpha: f32) -> String {
        let key = (alpha.clamp(0.0, 1.0) * 1000.0).round() as u16;
        if let Some((name, _)) = self.alpha_map.get(&key) {
            return name.clone();
        }
        let name = format!("GS{}", key);
        let id = self.alloc_ref();
        self.alpha_map.insert(key, (name.clone(), id));
        name
    }

    fn register_xobject(&mut self, bbox: Rect, stream: Vec<u8>, shading_refs: Vec<(String, Ref)>) -> String {
        let name = format!("XO{}", self.xobjects.len());
        let obj_ref = self.alloc_ref();
        self.xobjects.push(FormXObjEntry { name: name.clone(), obj_ref, bbox, stream, shading_refs });
        name
    }

    fn register_image(&mut self, width: u32, height: u32, rgb: Vec<u8>, alpha: &[u8]) -> String {
        let name = format!("IM{}", self.images.len());
        let obj_ref = self.alloc_ref();
        let mask = alpha.iter().any(|a| *a != 255).then(|| (self.alloc_ref(), alpha.to_vec()));
        self.images.push(ImageXObjEntry { mask, name: name.clone(), obj_ref, width, height, rgb });
        name
    }

    fn register_shading(&mut self, data: GouraudShadingStream, page_level: bool) -> (String, Ref) {
        let name = format!("SH{}", self.shadings.len());
        let obj_ref = self.alloc_ref();
        self.shadings.push(ShadingEntry { name: name.clone(), obj_ref, data, page_level });
        (name, obj_ref)
    }
}

/// Underpaint adjacent facets in a single mesh so subpixel antialiasing
/// blends with the local surface color. Apply transparency only outside the form.
fn draw_triangles_stream(
    content: &mut Content,
    tris: &[ProjectedTri2D],
    offset: (f32, f32),
    bevel_pt: f32,
    ctx: &mut PdfRenderCtx,
    form: Option<&mut Vec<(String, Ref)>>,
) {
    let (ox, oy) = offset;
    if bevel_pt > 0. && tris.len() > 1 {
        let sh = ctx.register_shading(gouraud::encode_flat_stream(tris, ox, oy), form.is_none());
        content.shading(Name(sh.0.as_bytes()));
        if let Some(refs) = form {
            refs.push(sh);
        }
    }
    let use_bevel = bevel_pt > 0.0;
    if use_bevel {
        content.set_line_width(bevel_pt);
        content.set_line_join(LineJoinStyle::BevelJoin);
    }

    for tri in tris {
        let c = tri.color;
        content.set_fill_rgb(c.r, c.g, c.b);
        if use_bevel {
            content.set_stroke_rgb(c.r, c.g, c.b);
        }
        content.move_to(ox + tri.p[0].x as f32, oy + tri.p[0].y as f32);
        content.line_to(ox + tri.p[1].x as f32, oy + tri.p[1].y as f32);
        content.line_to(ox + tri.p[2].x as f32, oy + tri.p[2].y as f32);
        content.close_path();
        if use_bevel {
            content.fill_nonzero_and_stroke();
        } else {
            content.fill_nonzero();
        }
    }
}

fn apply_stroke_style(content: &mut Content, style: &StrokeStyle, gs_name: &str) {
    content.set_parameters(Name(gs_name.as_bytes()));
    content.set_stroke_rgb(style.color.r, style.color.g, style.color.b);
    content.set_line_width(style.width_pt);
    content.set_line_cap(LineCapStyle::RoundCap);
    content.set_line_join(LineJoinStyle::RoundJoin);
    if !style.dash_pt.is_empty() {
        content.set_dash_pattern(style.dash_pt.iter().copied(), 0.0);
    }
}

fn draw_edges_stream(
    content: &mut Content,
    edges: &[ProjectedEdge2D],
    style: &StrokeStyle,
    ox: f32,
    oy: f32,
    ctx: &mut PdfRenderCtx,
) {
    if edges.is_empty() {
        return;
    }
    let gs = ctx.gs_name_for(style.color.a);
    content.save_state();
    apply_stroke_style(content, style, &gs);
    for e in edges {
        content.move_to(ox + e.a.x as f32, oy + e.a.y as f32);
        content.line_to(ox + e.b.x as f32, oy + e.b.y as f32);
    }
    content.stroke();
    content.restore_state();
}

fn draw_beziers_stream(
    content: &mut Content,
    beziers: &[CubicBezier2D],
    style: &StrokeStyle,
    ox: f32,
    oy: f32,
    ctx: &mut PdfRenderCtx,
) {
    if beziers.is_empty() {
        return;
    }
    let gs = ctx.gs_name_for(style.color.a);
    content.save_state();
    apply_stroke_style(content, style, &gs);
    let mut prev_end: Option<DVec2> = None;
    for b in beziers {
        let contiguous = prev_end.is_some_and(|e| e.distance_squared(b.p0) < 1e-3);
        if !contiguous {
            content.move_to(ox + b.p0.x as f32, oy + b.p0.y as f32);
        }
        content.cubic_to(
            ox + b.p1.x as f32,
            oy + b.p1.y as f32,
            ox + b.p2.x as f32,
            oy + b.p2.y as f32,
            ox + b.p3.x as f32,
            oy + b.p3.y as f32,
        );
        prev_end = Some(b.p3);
    }
    content.stroke();
    content.restore_state();
}

fn draw_polylines_stream(
    content: &mut Content,
    polylines: &[&[DVec2]],
    style: &StrokeStyle,
    ox: f32,
    oy: f32,
    ctx: &mut PdfRenderCtx,
) {
    if polylines.is_empty() {
        return;
    }
    let gs = ctx.gs_name_for(style.color.a);
    content.save_state();
    apply_stroke_style(content, style, &gs);
    for pts in polylines {
        if pts.len() < 2 {
            continue;
        }
        content.move_to(ox + pts[0].x as f32, oy + pts[0].y as f32);
        for p in &pts[1..] {
            content.line_to(ox + p.x as f32, oy + p.y as f32);
        }
    }
    content.stroke();
    content.restore_state();
}

fn emit_solid_poly_tris(content: &mut Content, tris: &[[DVec2; 3]], color: ColorRgba, ox: f32, oy: f32, bevel_pt: f32) {
    let use_bevel = bevel_pt > 0.0;
    content.set_fill_rgb(color.r, color.g, color.b);
    if use_bevel {
        content.set_stroke_rgb(color.r, color.g, color.b);
        content.set_line_width(bevel_pt);
        content.set_line_join(LineJoinStyle::BevelJoin);
    }
    for tri in tris {
        content.move_to(ox + tri[0].x as f32, oy + tri[0].y as f32);
        content.line_to(ox + tri[1].x as f32, oy + tri[1].y as f32);
        content.line_to(ox + tri[2].x as f32, oy + tri[2].y as f32);
        content.close_path();
        if use_bevel {
            content.fill_nonzero_and_stroke();
        } else {
            content.fill_nonzero();
        }
    }
}

fn emit_poly_contours(content: &mut Content, contours: &[Vec<DVec2>], color: ColorRgba, ox: f32, oy: f32) {
    content.set_fill_rgb(color.r, color.g, color.b);
    let mut has_any = false;
    for ring in contours {
        if ring.len() < 3 {
            continue;
        }
        content.move_to(ox + ring[0].x as f32, oy + ring[0].y as f32);
        for p in &ring[1..] {
            content.line_to(ox + p.x as f32, oy + p.y as f32);
        }
        content.close_path();
        has_any = true;
    }
    if has_any {
        content.fill_even_odd();
    }
}

fn draw_filled_poly_stream(
    content: &mut Content,
    poly: &mathdraw_core::ProjectedPoly2D,
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    if !poly.contours.is_empty() {
        let gs = ctx.gs_name_for(poly.color.a);
        content.save_state();
        content.set_parameters(Name(gs.as_bytes()));
        emit_poly_contours(content, &poly.contours, poly.color, ox, oy);
        content.restore_state();
        return;
    }
    if poly.tris.is_empty() {
        return;
    }
    let gs = ctx.gs_name_for(poly.color.a);
    if poly.color.a >= 0.999 {
        content.save_state();
        content.set_parameters(Name(gs.as_bytes()));
        emit_solid_poly_tris(content, &poly.tris, poly.color, ox, oy, ctx.anti_seam_bevel_pt);
        content.restore_state();
        return;
    }
    let mut x_content = Content::new();
    emit_solid_poly_tris(&mut x_content, &poly.tris, poly.color, 0.0, 0.0, ctx.anti_seam_bevel_pt);
    let bbox = Rect::new(0.0, 0.0, vp.0, vp.1);
    let x_name = ctx.register_xobject(bbox, x_content.finish(), Vec::new());

    content.save_state();
    content.set_parameters(Name(gs.as_bytes()));
    content.transform([1.0, 0.0, 0.0, 1.0, ox, oy]);
    content.x_object(Name(x_name.as_bytes()));
    content.restore_state();
}

fn emit_clip_contours_pdf(content: &mut Content, contours: &[ClipContour2D], ox: f32, oy: f32) {
    let mut has_path = false;
    for contour in contours {
        if contour.points.len() < 3 {
            continue;
        }
        let first = contour.points[0];
        content.move_to(ox + first.x as f32, oy + first.y as f32);
        for &pt in &contour.points[1..] {
            content.line_to(ox + pt.x as f32, oy + pt.y as f32);
        }
        content.close_path();
        has_path = true;
    }
    if has_path {
        content.clip_even_odd();
        content.end_path();
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_gouraud_sheet(
    page_content: &mut Content,
    tris: &[ProjectedTri2D],
    clip_contours: &[ClipContour2D],
    alpha: f32,
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    let is_opaque = alpha >= 0.999;
    let gs = ctx.gs_name_for(alpha);
    if is_opaque {
        let data = encode_gouraud_stream(tris, ox, oy);
        let (sh_name, _) = ctx.register_shading(data, true);
        page_content.save_state();
        page_content.set_parameters(Name(gs.as_bytes()));
        emit_clip_contours_pdf(page_content, clip_contours, ox, oy);
        page_content.shading(Name(sh_name.as_bytes()));
        page_content.restore_state();
        return;
    }

    let data = encode_gouraud_stream(tris, 0.0, 0.0);
    let (sh_name, sh_ref) = ctx.register_shading(data, false);
    let mut x_content = Content::new();
    emit_clip_contours_pdf(&mut x_content, clip_contours, 0.0, 0.0);
    x_content.shading(Name(sh_name.as_bytes()));
    let bbox = Rect::new(0.0, 0.0, vp.0, vp.1);
    let x_name = ctx.register_xobject(bbox, x_content.finish(), vec![(sh_name, sh_ref)]);

    page_content.save_state();
    page_content.set_parameters(Name(gs.as_bytes()));
    page_content.transform([1.0, 0.0, 0.0, 1.0, ox, oy]);
    page_content.x_object(Name(x_name.as_bytes()));
    page_content.restore_state();
}

/// Emits one mesh sheet (back or front) honoring ARCHITECTURE.md section 4.4:
/// - Gouraud: single PDF Shading Type 4 stream (Isolated XObject if semi-transparent).
/// - Faceted PerSheetGroup (semi-transparent): Isolated Form XObject + 0.18pt bevel.
/// - Faceted PerFacet / opaque: direct stream; 0.18pt bevel only when opaque without meshEdge.
#[allow(clippy::too_many_arguments)]
fn emit_sheet_tris(
    page_content: &mut Content,
    mesh: &ProjectedMesh2D,
    tris: &[ProjectedTri2D],
    clip_contours: &[ClipContour2D],
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    if tris.is_empty() {
        return;
    }
    let mat = &mesh.material;
    let alpha = mat.base_color.a;
    if mat.shading == ShadingMode::Gouraud {
        emit_gouraud_sheet(page_content, tris, clip_contours, alpha, ox, oy, vp, ctx);
        return;
    }

    let is_opaque = alpha >= 0.999;
    let gs = ctx.gs_name_for(alpha);
    if mat.transparency == TransparencyMode::PerSheetGroup && !is_opaque {
        let mut x_content = Content::new();
        let bevel = if mat.mesh_edge.is_none() { ctx.anti_seam_bevel_pt } else { 0.0 };
        let mut refs = Vec::new();
        draw_triangles_stream(&mut x_content, tris, (0., 0.), bevel, ctx, Some(&mut refs));
        let bbox = Rect::new(0.0, 0.0, vp.0, vp.1);
        let x_name = ctx.register_xobject(bbox, x_content.finish(), refs);

        page_content.save_state();
        page_content.set_parameters(Name(gs.as_bytes()));
        page_content.transform([1.0, 0.0, 0.0, 1.0, ox, oy]);
        page_content.x_object(Name(x_name.as_bytes()));
        page_content.restore_state();
        return;
    }

    let bevel = if is_opaque && mat.mesh_edge.is_none() { ctx.anti_seam_bevel_pt } else { 0.0 };
    page_content.save_state();
    page_content.set_parameters(Name(gs.as_bytes()));
    draw_triangles_stream(page_content, tris, (ox, oy), bevel, ctx, None);
    page_content.restore_state();
}

fn draw_colored_curve_segment(
    content: &mut Content,
    pts: &[DVec2],
    cols: &[ColorRgba],
    style: &StrokeStyle,
    ox: f32,
    oy: f32,
    ctx: &mut PdfRenderCtx,
) {
    if pts.len() < 2 || cols.len() != pts.len() {
        return;
    }
    content.save_state();
    let gs = ctx.gs_name_for(style.color.a);
    content.set_parameters(Name(gs.as_bytes()));
    content.set_line_width(style.width_pt);
    content.set_line_cap(LineCapStyle::RoundCap);
    content.set_line_join(LineJoinStyle::RoundJoin);
    if !style.dash_pt.is_empty() {
        content.set_dash_pattern(style.dash_pt.iter().copied(), 0.0);
    }
    for i in 0..(pts.len() - 1) {
        let c0 = cols[i];
        let c1 = cols[i + 1];
        let r = 0.5 * (c0.r + c1.r);
        let g = 0.5 * (c0.g + c1.g);
        let b = 0.5 * (c0.b + c1.b);
        content.set_stroke_rgb(r, g, b);
        content.move_to(ox + pts[i].x as f32, oy + pts[i].y as f32);
        content.line_to(ox + pts[i + 1].x as f32, oy + pts[i + 1].y as f32);
        content.stroke();
    }
    content.restore_state();
}

fn draw_panel_back_pass(
    content: &mut Content,
    scene: &RenderedScene2D,
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    for mesh in &scene.meshes {
        if mesh.material.transparency == TransparencyMode::WholeObjectGroup && mesh.material.base_color.a < 0.999 {
            continue;
        }
        emit_sheet_tris(content, mesh, &mesh.back_tris, &mesh.back_clip_contours, ox, oy, vp, ctx);
        if let Some(ref style) = mesh.material.mesh_edge {
            draw_edges_stream(content, &mesh.back_mesh_edges, style, ox, oy, ctx);
        }
    }
}

fn draw_panel_hidden_pass(
    content: &mut Content,
    scene: &RenderedScene2D,
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    for mesh in &scene.meshes {
        if let Some(ref hid_sil) = mesh.hidden_silhouette_stroke {
            draw_beziers_stream(content, &mesh.hidden_smooth_silhouettes, hid_sil, ox, oy, ctx);
        }
    }
    for wp in &scene.wrapped_polys {
        if !wp.front_facing {
            draw_filled_poly_stream(content, wp, ox, oy, vp, ctx);
        }
    }
    for hm in &scene.hidden_markers {
        draw_filled_poly_stream(content, hm, ox, oy, vp, ctx);
    }
    for curve in &scene.curves {
        let Some(ref h_style) = curve.hidden_stroke else {
            continue;
        };
        let mut plain_lines: Vec<&[DVec2]> = Vec::new();
        for seg in curve.segments.iter().filter(|s| !s.visible) {
            if let Some(ref cols) = seg.colors {
                draw_colored_curve_segment(content, &seg.points, cols, h_style, ox, oy, ctx);
            } else {
                plain_lines.push(seg.points.as_slice());
            }
        }
        draw_polylines_stream(content, &plain_lines, h_style, ox, oy, ctx);
    }
}

fn whole_object(mesh: &ProjectedMesh2D, vp: (f32, f32), ctx: &mut PdfRenderCtx) -> String {
    let mut content = Content::new();
    let mut refs = Vec::new();
    for (tris, clip) in [(&mesh.back_tris, &mesh.back_clip_contours), (&mesh.front_tris, &mesh.front_clip_contours)] {
        if tris.is_empty() {
            continue;
        }
        if mesh.material.shading == ShadingMode::Gouraud {
            let sh = ctx.register_shading(encode_gouraud_stream(tris, 0., 0.), false);
            content.save_state();
            emit_clip_contours_pdf(&mut content, clip, 0., 0.);
            content.shading(Name(sh.0.as_bytes()));
            content.restore_state();
            refs.push(sh);
        } else {
            let bevel = if mesh.material.mesh_edge.is_none() { ctx.anti_seam_bevel_pt } else { 0. };
            draw_triangles_stream(&mut content, tris, (0., 0.), bevel, ctx, Some(&mut refs));
        }
    }
    ctx.register_xobject(Rect::new(0., 0., vp.0, vp.1), content.finish(), refs)
}

fn draw_panel_front_pass(
    content: &mut Content,
    scene: &RenderedScene2D,
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    for mesh in &scene.meshes {
        if mesh.material.transparency == TransparencyMode::WholeObjectGroup && mesh.material.base_color.a < 0.999 {
            if !mesh.front_tris.is_empty() || !mesh.back_tris.is_empty() {
                let x_name = whole_object(mesh, vp, ctx);
                let gs = ctx.gs_name_for(mesh.material.base_color.a);
                content.save_state();
                content.set_parameters(Name(gs.as_bytes()));
                content.transform([1.0, 0.0, 0.0, 1.0, ox, oy]);
                content.x_object(Name(x_name.as_bytes()));
                content.restore_state();
            }
        } else {
            emit_sheet_tris(content, mesh, &mesh.front_tris, &mesh.front_clip_contours, ox, oy, vp, ctx);
        }
        if let Some(ref style) = mesh.material.mesh_edge {
            draw_edges_stream(content, &mesh.front_mesh_edges, style, ox, oy, ctx);
        }
        if let Some(ref sil) = mesh.silhouette_stroke {
            draw_edges_stream(content, &mesh.silhouette_edges, sil, ox, oy, ctx);
            draw_beziers_stream(content, &mesh.smooth_silhouettes, sil, ox, oy, ctx);
        }
    }
}

fn draw_wrapped_raster_stream(content: &mut Content, wr: &ProjectedRaster2D, ox: f32, oy: f32, ctx: &mut PdfRenderCtx) {
    if wr.clip_rings.is_empty() || wr.width == 0 || wr.height == 0 {
        return;
    }
    let img_name = ctx.register_image(wr.width, wr.height, wr.rgb.clone(), &wr.alpha);
    let bw = (wr.bbox_max.x - wr.bbox_min.x) as f32;
    let bh = (wr.bbox_max.y - wr.bbox_min.y) as f32;
    if bw <= 1e-4 || bh <= 1e-4 {
        return;
    }
    content.save_state();
    for ring in &wr.clip_rings {
        if ring.len() < 3 {
            continue;
        }
        content.move_to(ox + ring[0].x as f32, oy + ring[0].y as f32);
        for p in &ring[1..] {
            content.line_to(ox + p.x as f32, oy + p.y as f32);
        }
        content.close_path();
    }
    content.clip_nonzero();
    content.end_path();
    content.transform([bw, 0.0, 0.0, bh, ox + wr.bbox_min.x as f32, oy + wr.bbox_min.y as f32]);
    content.x_object(Name(img_name.as_bytes()));
    content.restore_state();
}

fn draw_panel_visible_pass(
    content: &mut Content,
    scene: &RenderedScene2D,
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    for wr in &scene.wrapped_rasters {
        draw_wrapped_raster_stream(content, wr, ox, oy, ctx);
    }
    for wp in &scene.wrapped_polys {
        if wp.front_facing {
            draw_filled_poly_stream(content, wp, ox, oy, vp, ctx);
        }
    }
    for curve in &scene.curves {
        if !curve.visible_clip.is_empty() {
            content.save_state();
            emit_clip_contours_pdf(content, &curve.visible_clip, ox, oy);
        }
        let mut plain_lines: Vec<&[DVec2]> = Vec::new();
        for seg in curve.segments.iter().filter(|s| s.visible) {
            if let Some(ref cols) = seg.colors {
                draw_colored_curve_segment(content, &seg.points, cols, &curve.visible_stroke, ox, oy, ctx);
            } else {
                plain_lines.push(seg.points.as_slice());
            }
        }
        draw_polylines_stream(content, &plain_lines, &curve.visible_stroke, ox, oy, ctx);
        if !curve.visible_clip.is_empty() {
            content.restore_state();
        }
    }
    for lbl in &scene.labels {
        draw_filled_poly_stream(content, lbl, ox, oy, vp, ctx);
    }
    for layer in &scene.overlays_2d {
        overlay::draw_pdf_overlay_layer(content, layer, ox, oy, |c, fa, sa| {
            let gs = ctx.gs_name_for(fa.min(sa));
            c.set_parameters(Name(gs.as_bytes()));
        });
    }
}

fn draw_viewport_panel(content: &mut Content, panel: &ViewportPanel<'_>, ctx: &mut PdfRenderCtx) {
    let ox = panel.offset_x_pt;
    let oy = panel.offset_y_pt;
    let vp = (panel.scene.viewport_pt.0 as f32, panel.scene.viewport_pt.1 as f32);

    ctx.anti_seam_bevel_pt = panel.scene.tuning.anti_seam_bevel_pt.max(0.0);

    // Subtle border delineating the physical pt viewport (disabled when <= 0).
    let border_w = panel.scene.tuning.panel_border_width_pt;
    if border_w > 0.0 {
        content.save_state();
        content.set_stroke_rgb(0.84, 0.86, 0.89);
        content.set_line_width(border_w);
        content.rect(ox, oy, vp.0, vp.1);
        content.stroke();
        content.restore_state();
    }

    // Clip all panel geometry to the viewport rectangle.
    content.save_state();
    content.rect(ox, oy, vp.0, vp.1);
    content.clip_nonzero();
    content.end_path();

    draw_panel_back_pass(content, panel.scene, ox, oy, vp, ctx);
    draw_panel_hidden_pass(content, panel.scene, ox, oy, vp, ctx);
    draw_panel_front_pass(content, panel.scene, ox, oy, vp, ctx);
    draw_panel_visible_pass(content, panel.scene, ox, oy, vp, ctx);

    content.restore_state();
}

fn write_page_resources(
    pdf: &mut Pdf,
    page_id: Ref,
    pages_id: Ref,
    content_id: Ref,
    page_rect: Rect,
    ctx: &PdfRenderCtx,
) {
    let mut page = pdf.page(page_id);
    page.parent(pages_id);
    page.media_box(page_rect);
    page.contents(content_id);
    let mut resources = page.resources();
    {
        let mut ext_gs = resources.ext_g_states();
        for (name, gs_ref) in ctx.alpha_map.values() {
            ext_gs.pair(Name(name.as_bytes()), *gs_ref);
        }
    }
    if !ctx.xobjects.is_empty() || !ctx.images.is_empty() {
        let mut xobjs = resources.x_objects();
        for xo in &ctx.xobjects {
            xobjs.pair(Name(xo.name.as_bytes()), xo.obj_ref);
        }
        for im in &ctx.images {
            xobjs.pair(Name(im.name.as_bytes()), im.obj_ref);
        }
    }
    if ctx.shadings.iter().any(|s| s.page_level) {
        let mut shs = resources.shadings();
        for sh in ctx.shadings.iter().filter(|s| s.page_level) {
            shs.pair(Name(sh.name.as_bytes()), sh.obj_ref);
        }
    }
}

fn write_pdf_indirect_objects(pdf: &mut Pdf, ctx: &PdfRenderCtx) {
    for (&key, (_, gs_ref)) in &ctx.alpha_map {
        let a = key as f32 / 1000.0;
        let mut gs = pdf.ext_graphics(*gs_ref);
        gs.non_stroking_alpha(a);
        gs.stroking_alpha(a);
    }
    for sh in &ctx.shadings {
        write_gouraud_object(pdf, sh.obj_ref, &sh.data);
    }
    for im in &ctx.images {
        if let Some((id, alpha)) = &im.mask {
            let bytes = compress_zlib(alpha);
            let mut mask = pdf.image_xobject(*id, &bytes);
            mask.filter(Filter::FlateDecode);
            mask.width(im.width as i32);
            mask.height(im.height as i32);
            mask.color_space().device_gray();
            mask.bits_per_component(8);
        }
        let img_z = compress_zlib(&im.rgb);
        let mut img = pdf.image_xobject(im.obj_ref, &img_z);
        if let Some((id, _)) = &im.mask {
            img.s_mask(*id);
        }
        img.filter(Filter::FlateDecode);
        img.width(im.width as i32);
        img.height(im.height as i32);
        img.color_space().device_rgb();
        img.bits_per_component(8);
    }
    for xo in &ctx.xobjects {
        let xo_z = compress_zlib(&xo.stream);
        let mut form = pdf.form_xobject(xo.obj_ref, &xo_z);
        form.filter(Filter::FlateDecode);
        form.bbox(xo.bbox);
        form.group().transparency().isolated(true);
        if !xo.shading_refs.is_empty() {
            let mut res = form.resources();
            let mut shs = res.shadings();
            for (name, sref) in &xo.shading_refs {
                shs.pair(Name(name.as_bytes()), *sref);
            }
        }
    }
}

/// Encodes one or more physical-pt viewport panels into a pure-vector PDF byte stream.
pub fn write_vector_pdf(page_w_pt: f32, page_h_pt: f32, panels: &[ViewportPanel<'_>]) -> Vec<u8> {
    let mut pdf = Pdf::new();
    let (catalog_id, pages_id, page_id, content_id) = (Ref::new(1), Ref::new(2), Ref::new(3), Ref::new(4));
    let mut ctx = PdfRenderCtx::new(5);
    let mut page_content = Content::new();

    // Pure white page background.
    page_content.save_state();
    page_content.set_fill_rgb(1.0, 1.0, 1.0);
    page_content.rect(0.0, 0.0, page_w_pt, page_h_pt);
    page_content.fill_nonzero();
    page_content.restore_state();

    for panel in panels {
        draw_viewport_panel(&mut page_content, panel, &mut ctx);
    }

    pdf.catalog(catalog_id).pages(pages_id);
    pdf.pages(pages_id).kids([page_id]).count(1);
    write_page_resources(&mut pdf, page_id, pages_id, content_id, Rect::new(0.0, 0.0, page_w_pt, page_h_pt), &ctx);
    write_pdf_indirect_objects(&mut pdf, &ctx);

    let page_bytes = compress_zlib(&page_content.finish());
    pdf.stream(content_id, &page_bytes).filter(Filter::FlateDecode);
    pdf.finish()
}
