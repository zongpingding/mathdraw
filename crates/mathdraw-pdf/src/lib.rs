use std::collections::HashMap;

use glam::DVec2;
use mathdraw_core::scene::{ProjectedEdge2D, ProjectedMesh2D, ProjectedTri2D, RenderedScene2D};
use mathdraw_core::{ColorRgba, StrokeStyle, TransparencyMode};
use pdf_writer::types::{LineCapStyle, LineJoinStyle};
use pdf_writer::{Content, Name, Pdf, Rect, Ref};

/// Physical placement (in pt) of a rendered 2D viewport panel on a PDF page.
pub struct ViewportPanel<'a> {
    pub offset_x_pt: f32,
    pub offset_y_pt: f32,
    pub scene: &'a RenderedScene2D,
}

struct PdfRenderCtx {
    next_id: i32,
    alpha_map: HashMap<u16, (String, Ref)>,
    xobjects: Vec<(String, Ref, Rect, Vec<u8>)>,
}

impl PdfRenderCtx {
    fn new(first_dynamic_id: i32) -> Self {
        Self {
            next_id: first_dynamic_id,
            alpha_map: HashMap::new(),
            xobjects: Vec::new(),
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

    fn register_xobject(&mut self, bbox: Rect, stream: Vec<u8>) -> String {
        let name = format!("XO{}", self.xobjects.len());
        let id = self.alloc_ref();
        self.xobjects.push((name.clone(), id, bbox, stream));
        name
    }
}

fn draw_triangles_stream(
    content: &mut Content,
    tris: &[ProjectedTri2D],
    ox: f32,
    oy: f32,
    use_anti_seam_bevel: bool,
) {
    if use_anti_seam_bevel {
        content.set_line_width(0.12);
        content.set_line_join(LineJoinStyle::BevelJoin);
    }

    for tri in tris {
        let c = tri.color;
        content.set_fill_rgb(c.r, c.g, c.b);
        if use_anti_seam_bevel {
            content.set_stroke_rgb(c.r, c.g, c.b);
        }
        content.move_to(ox + tri.p[0].x as f32, oy + tri.p[0].y as f32);
        content.line_to(ox + tri.p[1].x as f32, oy + tri.p[1].y as f32);
        content.line_to(ox + tri.p[2].x as f32, oy + tri.p[2].y as f32);
        content.close_path();
        if use_anti_seam_bevel {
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

fn draw_filled_poly_stream(
    content: &mut Content,
    tris: &[[DVec2; 3]],
    color: ColorRgba,
    ox: f32,
    oy: f32,
    ctx: &mut PdfRenderCtx,
) {
    if tris.is_empty() {
        return;
    }
    let gs = ctx.gs_name_for(color.a);
    let is_opaque = color.a >= 0.999;
    content.save_state();
    content.set_parameters(Name(gs.as_bytes()));
    content.set_fill_rgb(color.r, color.g, color.b);
    if is_opaque {
        content.set_stroke_rgb(color.r, color.g, color.b);
        content.set_line_width(0.18);
        content.set_line_join(LineJoinStyle::BevelJoin);
    }
    for tri in tris {
        content.move_to(ox + tri[0].x as f32, oy + tri[0].y as f32);
        content.line_to(ox + tri[1].x as f32, oy + tri[1].y as f32);
        content.line_to(ox + tri[2].x as f32, oy + tri[2].y as f32);
        content.close_path();
        if is_opaque {
            content.fill_nonzero_and_stroke();
        } else {
            content.fill_nonzero();
        }
    }
    content.restore_state();
}

/// Emits one mesh sheet (back or front) honoring ARCHITECTURE.md section 4.4:
/// - PerSheetGroup (semi-transparent): Isolated Form XObject with opaque fill + 0.12pt bevel.
/// - PerFacet / opaque: direct stream; 0.12pt bevel only when opaque and no meshEdge.
fn emit_sheet_tris(
    page_content: &mut Content,
    mesh: &ProjectedMesh2D,
    tris: &[ProjectedTri2D],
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
    let is_opaque = alpha >= 0.999;
    let gs = ctx.gs_name_for(alpha);

    if mat.transparency == TransparencyMode::PerSheetGroup && !is_opaque {
        let mut x_content = Content::new();
        let use_bevel = mat.mesh_edge.is_none();
        draw_triangles_stream(&mut x_content, tris, 0.0, 0.0, use_bevel);
        let bbox = Rect::new(0.0, 0.0, vp.0, vp.1);
        let x_name = ctx.register_xobject(bbox, x_content.finish());

        page_content.save_state();
        page_content.set_parameters(Name(gs.as_bytes()));
        page_content.transform([1.0, 0.0, 0.0, 1.0, ox, oy]);
        page_content.x_object(Name(x_name.as_bytes()));
        page_content.restore_state();
        return;
    }

    let use_bevel = is_opaque && mat.mesh_edge.is_none();
    page_content.save_state();
    page_content.set_parameters(Name(gs.as_bytes()));
    draw_triangles_stream(page_content, tris, ox, oy, use_bevel);
    page_content.restore_state();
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
        emit_sheet_tris(content, mesh, &mesh.back_tris, ox, oy, vp, ctx);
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
    ctx: &mut PdfRenderCtx,
) {
    for wp in &scene.wrapped_polys {
        if !wp.front_facing {
            draw_filled_poly_stream(content, &wp.tris, wp.color, ox, oy, ctx);
        }
    }
    for curve in &scene.curves {
        let Some(ref h_style) = curve.hidden_stroke else {
            continue;
        };
        let lines: Vec<&[DVec2]> = curve
            .segments
            .iter()
            .filter(|s| !s.visible)
            .map(|s| s.points.as_slice())
            .collect();
        draw_polylines_stream(content, &lines, h_style, ox, oy, ctx);
    }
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
        emit_sheet_tris(content, mesh, &mesh.front_tris, ox, oy, vp, ctx);
        if let Some(ref style) = mesh.material.mesh_edge {
            draw_edges_stream(content, &mesh.front_mesh_edges, style, ox, oy, ctx);
        }
        if let Some(ref sil) = mesh.silhouette_stroke {
            draw_edges_stream(content, &mesh.silhouette_edges, sil, ox, oy, ctx);
        }
    }
}

fn draw_panel_visible_pass(
    content: &mut Content,
    scene: &RenderedScene2D,
    ox: f32,
    oy: f32,
    ctx: &mut PdfRenderCtx,
) {
    for wp in &scene.wrapped_polys {
        if wp.front_facing {
            draw_filled_poly_stream(content, &wp.tris, wp.color, ox, oy, ctx);
        }
    }
    for curve in &scene.curves {
        let lines: Vec<&[DVec2]> = curve
            .segments
            .iter()
            .filter(|s| s.visible)
            .map(|s| s.points.as_slice())
            .collect();
        draw_polylines_stream(content, &lines, &curve.visible_stroke, ox, oy, ctx);
    }
}

fn draw_viewport_panel(
    content: &mut Content,
    panel: &ViewportPanel<'_>,
    ctx: &mut PdfRenderCtx,
) {
    let ox = panel.offset_x_pt;
    let oy = panel.offset_y_pt;
    let vp = (
        panel.scene.viewport_pt.0 as f32,
        panel.scene.viewport_pt.1 as f32,
    );

    // Subtle border delineating the physical pt viewport.
    content.save_state();
    content.set_stroke_rgb(0.84, 0.86, 0.89);
    content.set_line_width(0.5);
    content.rect(ox, oy, vp.0, vp.1);
    content.stroke();
    content.restore_state();

    // Clip all panel geometry to the viewport rectangle.
    content.save_state();
    content.rect(ox, oy, vp.0, vp.1);
    content.clip_nonzero();
    content.end_path();

    draw_panel_back_pass(content, panel.scene, ox, oy, vp, ctx);
    draw_panel_hidden_pass(content, panel.scene, ox, oy, ctx);
    draw_panel_front_pass(content, panel.scene, ox, oy, vp, ctx);
    draw_panel_visible_pass(content, panel.scene, ox, oy, ctx);

    content.restore_state();
}

fn write_page_resources(pdf: &mut Pdf, page_id: Ref, pages_id: Ref, content_id: Ref, page_rect: Rect, ctx: &PdfRenderCtx) {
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
    if !ctx.xobjects.is_empty() {
        let mut xobjs = resources.x_objects();
        for (name, x_ref, _, _) in &ctx.xobjects {
            xobjs.pair(Name(name.as_bytes()), *x_ref);
        }
    }
}

/// Encodes one or more physical-pt viewport panels into a pure-vector PDF byte stream.
pub fn write_vector_pdf(page_w_pt: f32, page_h_pt: f32, panels: &[ViewportPanel<'_>]) -> Vec<u8> {
    let mut pdf = Pdf::new();
    let (catalog_id, pages_id, page_id, content_id) =
        (Ref::new(1), Ref::new(2), Ref::new(3), Ref::new(4));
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
    write_page_resources(
        &mut pdf,
        page_id,
        pages_id,
        content_id,
        Rect::new(0.0, 0.0, page_w_pt, page_h_pt),
        &ctx,
    );

    for (&key, (_, gs_ref)) in &ctx.alpha_map {
        let a = key as f32 / 1000.0;
        let mut gs = pdf.ext_graphics(*gs_ref);
        gs.non_stroking_alpha(a);
        gs.stroking_alpha(a);
    }
    for (_, x_ref, bbox, data) in &ctx.xobjects {
        let mut form = pdf.form_xobject(*x_ref, data);
        form.bbox(*bbox);
        form.group().transparency().isolated(true);
    }

    let page_bytes = page_content.finish();
    pdf.stream(content_id, &page_bytes);
    pdf.finish()
}
