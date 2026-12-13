mod drawing;
mod mesh_shading;
mod overlay;
mod resources;

use crate::ViewportPanel;
use glam::DVec2;
use mathdraw_core::scene::RenderedScene2D;
use mathdraw_core::TransparencyMode;
use pdf_writer::{Content, Filter, Name, Pdf, Rect, Ref};

use self::drawing::{
    draw_beziers_stream, draw_colored_curve_segment, draw_edges_stream, draw_filled_poly_stream, draw_polylines_stream,
    draw_wrapped_raster_stream, emit_clip_contours_pdf, emit_sheet_tris, whole_object,
};
use self::resources::{compress_zlib, write_page_resources, write_pdf_indirect_objects, PdfRenderCtx};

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

fn draw_panel_front_pass(
    content: &mut Content,
    scene: &RenderedScene2D,
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    for mesh in &scene.meshes {
        for poly in &mesh.underlays {
            draw_filled_poly_stream(content, poly, ox, oy, vp, ctx);
        }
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
        overlay::emit_layer(content, layer, ox, oy, |c, fa, sa| {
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
