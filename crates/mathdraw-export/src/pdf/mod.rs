mod drawing;
mod mesh_shading;
mod overlay;
mod resources;
mod text;
pub use text::{PdfError, PdfFont, PdfOccurrence, PdfReport, PdfTextMode};

use crate::ViewportPanel;
use mathdraw_core::scene::RenderedScene2D;
use mathdraw_core::TransparencyMode;
use pdf_writer::{Content, Filter, Name, Pdf, Rect, Ref};

use self::drawing::{
    draw_beziers_stream, draw_colored_curve_segment, draw_edges_stream, draw_filled_poly_stream, draw_polylines_stream,
    draw_wrapped_raster_stream, emit_clip_contours_pdf, emit_sheet_tris, whole_object, PdfPanelFrame,
};
use self::resources::{compress_zlib, write_page_resources, write_pdf_indirect_objects, PdfRenderCtx};

fn draw_panel_meshes(
    content: &mut Content,
    scene: &RenderedScene2D,
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    for (i, mesh) in scene.meshes.iter().enumerate() {
        let whole = mesh.material.transparency == TransparencyMode::WholeObjectGroup && mesh.material.base_color.a < 1.;
        paint(content, scene, 2 * i, ox, oy, vp, ctx);
        if !whole {
            emit_sheet_tris(
                content,
                mesh,
                &mesh.back_tris,
                &mesh.back_clip_contours,
                PdfPanelFrame { ox, oy, vp },
                ctx,
            );
            if let Some(ref style) = mesh.material.mesh_edge {
                draw_edges_stream(content, &mesh.back_mesh_edges, style.style(), ox, oy, ctx);
            }
        }
        if let Some(ref hid_sil) = mesh.hidden_silhouette_stroke {
            draw_beziers_stream(content, &mesh.hidden_smooth_silhouettes, hid_sil, ox, oy, ctx);
        }
        paint(content, scene, 2 * i + 1, ox, oy, vp, ctx);
        if whole {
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
            emit_sheet_tris(
                content,
                mesh,
                &mesh.front_tris,
                &mesh.front_clip_contours,
                PdfPanelFrame { ox, oy, vp },
                ctx,
            );
        }
        if let Some(ref style) = mesh.material.mesh_edge {
            draw_edges_stream(content, &mesh.front_mesh_edges, style.style(), ox, oy, ctx);
        }
        if let Some(ref sil) = mesh.silhouette_stroke {
            draw_beziers_stream(content, &mesh.smooth_silhouettes, sil, ox, oy, ctx);
        }
    }
}

fn paint_curve(
    content: &mut Content,
    curve: &mathdraw_core::ProjectedCurve2D,
    ox: f32,
    oy: f32,
    ctx: &mut PdfRenderCtx,
) {
    if !curve.visible_clip.is_empty() {
        content.save_state();
        emit_clip_contours_pdf(content, &curve.visible_clip, ox, oy);
    }
    let mut plain_lines = Vec::new();
    for seg in curve.segments.iter().filter(|s| s.visible) {
        if let Some(ref cols) = seg.colors {
            draw_colored_curve_segment(content, seg, cols, &curve.visible_stroke, ox, oy, ctx);
        } else {
            plain_lines.push(seg);
        }
    }
    draw_polylines_stream(content, &plain_lines, &curve.visible_stroke, ox, oy, ctx);
    if !curve.visible_clip.is_empty() {
        content.restore_state();
    }
}

fn paint(
    content: &mut Content,
    scene: &RenderedScene2D,
    slot: usize,
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    paint_layers(content, scene, scene.paint_at(slot), ox, oy, vp, ctx);
}

fn paint_layers(
    content: &mut Content,
    scene: &RenderedScene2D,
    layers: &[mathdraw_core::Paint],
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    use mathdraw_core::Ink;
    for layer in layers {
        match &layer.ink {
            Ink::Polys(r) => paint_polys(content, &scene.wrapped_polys[r.clone()], layer.opacity, ox, oy, vp, ctx),
            Ink::Raster(i) => {
                content.save_state();
                let gs = ctx.gs_name_for(layer.opacity);
                content.set_parameters(Name(gs.as_bytes()));
                draw_wrapped_raster_stream(content, &scene.wrapped_rasters[*i], ox, oy, ctx);
                content.restore_state();
            }
            Ink::Group(children) => {
                let mut group = Content::new();
                ctx.begin_group();
                paint_layers(&mut group, scene, children, 0., 0., vp, ctx);
                composite(content, group, layer.opacity, ox, oy, vp, ctx);
            }
            Ink::Curve(i) => paint_curve(content, &scene.curves[*i], ox, oy, ctx),
        }
    }
}

fn paint_polys(
    content: &mut Content,
    polys: &[mathdraw_core::ProjectedPoly2D],
    opacity: f32,
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    if opacity >= 1. {
        for poly in polys {
            draw_filled_poly_stream(content, poly, ox, oy, vp, ctx);
        }
        return;
    }
    ctx.begin_group();
    let mut group = Content::new();
    for poly in polys {
        draw_filled_poly_stream(&mut group, poly, 0., 0., vp, ctx);
    }
    composite(content, group, opacity, ox, oy, vp, ctx);
}

fn composite(
    content: &mut Content,
    group: Content,
    opacity: f32,
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    let name = ctx.finish_group(Rect::new(0., 0., vp.0, vp.1), group.finish());
    let gs = ctx.gs_name_for(opacity);
    content.save_state();
    content.set_parameters(Name(gs.as_bytes()));
    content.transform([1., 0., 0., 1., ox, oy]);
    content.x_object(Name(name.as_bytes()));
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
    paint(content, scene, scene.meshes.len() * 2, ox, oy, vp, ctx);
    for lbl in &scene.labels {
        draw_filled_poly_stream(content, lbl, ox, oy, vp, ctx);
    }
    for layer in &scene.overlays_2d {
        overlay::emit_layer(content, layer, ox, oy, vp, ctx);
    }
}

fn draw_viewport_panel(content: &mut Content, panel: &ViewportPanel<'_>, ctx: &mut PdfRenderCtx) {
    let ox = panel.offset_x_pt;
    let oy = panel.offset_y_pt;
    let vp = (panel.scene.viewport_pt.0 as f32, panel.scene.viewport_pt.1 as f32);

    ctx.anti_seam_bevel_pt = panel.scene.tuning.anti_seam_bevel_pt.max(0.0);

    if let Some(bg) = panel.scene.background {
        content.save_state();
        let gs = ctx.gs_name_for(bg.a);
        content.set_parameters(Name(gs.as_bytes()));
        content.set_fill_rgb(bg.r, bg.g, bg.b);
        content.rect(ox, oy, vp.0, vp.1);
        content.fill_nonzero();
        content.restore_state();
    }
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

    draw_panel_meshes(content, panel.scene, ox, oy, vp, ctx);
    draw_panel_visible_pass(content, panel.scene, ox, oy, vp, ctx);

    content.restore_state();
}

/// Encodes one or more physical-pt viewport panels into a pure-vector PDF byte stream.
pub fn write_vector_pdf(
    page_w_pt: f32,
    page_h_pt: f32,
    panels: &[ViewportPanel<'_>],
    mode: PdfTextMode,
) -> Result<(Vec<u8>, PdfReport), PdfError> {
    let mut pdf = Pdf::new();
    let (catalog_id, pages_id, page_id, content_id) = (Ref::new(1), Ref::new(2), Ref::new(3), Ref::new(4));
    let mut ctx = PdfRenderCtx::new(5);
    ctx.text = text::TextPlan::prepare(panels, mode, &mut pdf, &mut ctx)?;
    let mut page_content = Content::new();

    // Pure white page background.
    page_content.save_state();
    page_content.set_fill_rgb(1.0, 1.0, 1.0);
    page_content.rect(0.0, 0.0, page_w_pt, page_h_pt);
    page_content.fill_nonzero();
    page_content.restore_state();

    let mut forms = std::collections::HashMap::new();
    for (panel, source) in panels.iter().zip(crate::repeated_panels(panels)) {
        let Some(id) = source else {
            draw_viewport_panel(&mut page_content, panel, &mut ctx);
            continue;
        };
        let name = forms.entry(id).or_insert_with(|| {
            let scene = panel.scene;
            let (w, h) = scene.viewport_pt;
            // Round the form bounds outwards to preserve antialiased border pixels.
            let pad = (scene.tuning.panel_border_width_pt.max(0.) / 2.).ceil();
            ctx.panel_form(Rect::new(-pad, -pad, w as f32 + pad, h as f32 + pad), |ctx| {
                let mut content = Content::new();
                let local = ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene };
                draw_viewport_panel(&mut content, &local, ctx);
                content.finish()
            })
        });
        page_content.save_state();
        page_content.transform([1., 0., 0., 1., panel.offset_x_pt, panel.offset_y_pt]);
        page_content.x_object(Name(name.as_bytes()));
        page_content.restore_state();
    }

    if let Some(error) = ctx.failure.take() {
        return Err(error);
    }
    pdf.catalog(catalog_id).pages(pages_id);
    pdf.pages(pages_id).kids([page_id]).count(1);
    write_page_resources(&mut pdf, page_id, pages_id, content_id, Rect::new(0.0, 0.0, page_w_pt, page_h_pt), &ctx);
    write_pdf_indirect_objects(&mut pdf, &ctx);

    let page_bytes = compress_zlib(&page_content.finish());
    pdf.stream(content_id, &page_bytes).filter(Filter::FlateDecode);
    Ok((pdf.finish(), ctx.text.report))
}
