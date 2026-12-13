mod overlay;

use std::io::Cursor;

use base64::Engine;
use image::{ImageFormat, RgbaImage};
use mathdraw_core::ProjectedRaster2D;
use std::fmt::Write as FmtWrite;

use mathdraw_core::clip_contour::ClipContour2D;
use mathdraw_core::scene::{ProjectedMesh2D, ProjectedPoly2D, ProjectedTri2D};
use mathdraw_core::{ColorRgba, CubicBezier2D, StrokeStyle, TransparencyMode};

use crate::ViewportPanel;

fn fmt_rgb(c: ColorRgba) -> String {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

fn avg_tri_color(tri: &ProjectedTri2D) -> ColorRgba {
    let c0 = tri.vertex_colors[0];
    let c1 = tri.vertex_colors[1];
    let c2 = tri.vertex_colors[2];
    ColorRgba {
        r: (c0.r + c1.r + c2.r) / 3.0,
        g: (c0.g + c1.g + c2.g) / 3.0,
        b: (c0.b + c1.b + c2.b) / 3.0,
        a: tri.color.a,
    }
}

fn stroke_attrs(style: &StrokeStyle) -> String {
    let mut s = format!(
        "fill=\"none\" stroke=\"{}\" stroke-opacity=\"{:.3}\" stroke-width=\"{:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"",
        fmt_rgb(style.color),
        style.color.a,
        style.width_pt
    );
    if !style.dash_pt.is_empty() {
        let dash_list: Vec<String> = style.dash_pt.iter().map(|d| format!("{:.2}", d)).collect();
        let _ = write!(s, " stroke-dasharray=\"{}\"", dash_list.join(" "));
    }
    s
}

fn emit_svg_clip_contours(
    out: &mut String,
    clip_id: &str,
    contours: &[ClipContour2D],
    ox: f32,
    oy: f32,
    page_h: f32,
) -> bool {
    let mut d = String::new();
    for contour in contours {
        if contour.points.len() < 3 {
            continue;
        }
        let first = contour.points[0];
        let _ = write!(d, "M{:.2} {:.2}", ox + first.x as f32, page_h - (oy + first.y as f32));
        for &pt in &contour.points[1..] {
            let _ = write!(d, "L{:.2} {:.2}", ox + pt.x as f32, page_h - (oy + pt.y as f32));
        }
        d.push('Z');
    }
    if d.is_empty() {
        return false;
    }
    let _ = writeln!(out, "<clipPath id=\"{}\"><path d=\"{}\" clip-rule=\"evenodd\"/></clipPath>", clip_id, d);
    true
}

#[allow(clippy::too_many_arguments)]
fn emit_svg_tris(
    out: &mut String,
    tris: &[ProjectedTri2D],
    clip_contours: &[ClipContour2D],
    clip_id: &str,
    alpha: f32,
    per_sheet: bool,
    mesh_edge: Option<&StrokeStyle>,
    ox: f32,
    oy: f32,
    page_h: f32,
    bevel_pt: f32,
) {
    if tris.is_empty() {
        return;
    }
    let has_clip = emit_svg_clip_contours(out, clip_id, clip_contours, ox, oy, page_h);
    let grouped = per_sheet && alpha < 0.999;
    if has_clip && grouped {
        let _ = writeln!(out, "<g clip-path=\"url(#{})\" opacity=\"{:.3}\">", clip_id, alpha);
    } else if has_clip {
        let _ = writeln!(out, "<g clip-path=\"url(#{})\">", clip_id);
    } else if grouped {
        let _ = writeln!(out, "<g opacity=\"{:.3}\">", alpha);
    }
    let tri_alpha = if grouped { 1.0 } else { alpha };
    for tri in tris {
        let c = avg_tri_color(tri);
        let fill = fmt_rgb(c);
        let x0 = ox + tri.p[0].x as f32;
        let y0 = page_h - (oy + tri.p[0].y as f32);
        let x1 = ox + tri.p[1].x as f32;
        let y1 = page_h - (oy + tri.p[1].y as f32);
        let x2 = ox + tri.p[2].x as f32;
        let y2 = page_h - (oy + tri.p[2].y as f32);
        if let Some(edge) = mesh_edge {
            let e_col = fmt_rgb(edge.color);
            let e_op =
                if edge.color.a < 0.999 { format!(" stroke-opacity=\"{:.3}\"", edge.color.a) } else { String::new() };
            let f_op = if tri_alpha < 0.999 { format!(" fill-opacity=\"{:.3}\"", tri_alpha) } else { String::new() };
            let _ = writeln!(
                out,
                "<path d=\"M{:.2} {:.2}L{:.2} {:.2}L{:.2} {:.2}Z\" fill=\"{}\"{} stroke=\"{}\" stroke-width=\"{:.3}\"{} stroke-linejoin=\"bevel\"/>",
                x0, y0, x1, y1, x2, y2, fill, f_op, e_col, edge.width_pt, e_op
            );
        } else if tri_alpha >= 0.999 && bevel_pt > 0.0 {
            let _ = writeln!(
                out,
                "<path d=\"M{:.2} {:.2}L{:.2} {:.2}L{:.2} {:.2}Z\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.3}\" stroke-linejoin=\"bevel\"/>",
                x0, y0, x1, y1, x2, y2, fill, fill, bevel_pt
            );
        } else {
            let _ = writeln!(
                out,
                "<path d=\"M{:.2} {:.2}L{:.2} {:.2}L{:.2} {:.2}Z\" fill=\"{}\" fill-opacity=\"{:.3}\"/>",
                x0, y0, x1, y1, x2, y2, fill, tri_alpha
            );
        }
    }
    if has_clip || grouped {
        let _ = writeln!(out, "</g>");
    }
}

fn ring_path(rings: &[Vec<glam::DVec2>], ox: f32, oy: f32, page_h: f32) -> String {
    let mut d = String::new();
    for ring in rings.iter().filter(|r| r.len() >= 3) {
        for (i, p) in ring.iter().enumerate() {
            let cmd = if i == 0 { "M" } else { "L" };
            let _ = write!(d, "{}{:0.2} {:0.2}", cmd, ox + p.x as f32, page_h - (oy + p.y as f32));
        }
        d.push('Z');
    }
    d
}

fn emit_svg_wrapped_polys(
    out: &mut String,
    polys: &[ProjectedPoly2D],
    front_only: bool,
    ox: f32,
    oy: f32,
    page_h: f32,
    bevel_pt: f32,
) {
    for poly in polys.iter().filter(|p| p.front_facing == front_only && (!p.contours.is_empty() || !p.tris.is_empty()))
    {
        let fill = fmt_rgb(poly.color);
        if !poly.contours.is_empty() {
            let d = ring_path(&poly.contours, ox, oy, page_h);
            if !d.is_empty() {
                let _ = writeln!(
                    out,
                    r#"<path d="{}" fill="{}" fill-opacity="{:.3}" fill-rule="evenodd"/>"#,
                    d, fill, poly.color.a
                );
            }
            continue;
        }
        let grouped = poly.color.a < 0.999;
        if grouped {
            let _ = writeln!(out, "<g opacity=\"{:.3}\">", poly.color.a);
        }
        let mut d = String::new();
        for tri in &poly.tris {
            let x0 = ox + tri[0].x as f32;
            let y0 = page_h - (oy + tri[0].y as f32);
            let x1 = ox + tri[1].x as f32;
            let y1 = page_h - (oy + tri[1].y as f32);
            let x2 = ox + tri[2].x as f32;
            let y2 = page_h - (oy + tri[2].y as f32);
            let _ = write!(d, "M{:.2} {:.2}L{:.2} {:.2}L{:.2} {:.2}Z", x0, y0, x1, y1, x2, y2);
        }
        if bevel_pt > 0.0 {
            let _ = writeln!(
                out,
                "<path d=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.3}\" stroke-linejoin=\"bevel\"/>",
                d, fill, fill, bevel_pt
            );
        } else {
            let _ = writeln!(out, "<path d=\"{}\" fill=\"{}\"/>", d, fill);
        }
        if grouped {
            let _ = writeln!(out, "</g>");
        }
    }
}

fn emit_svg_chained_beziers(
    out: &mut String,
    beziers: &[CubicBezier2D],
    style: &StrokeStyle,
    ox: f32,
    oy: f32,
    page_h: f32,
) {
    if beziers.is_empty() {
        return;
    }
    let attrs = stroke_attrs(style);
    let mut d = String::new();
    let mut prev_end: Option<glam::DVec2> = None;
    for b in beziers {
        let contiguous = prev_end.is_some_and(|e| e.distance(b.p0) < 0.25);
        if !contiguous {
            let _ = write!(d, "M{:.2} {:.2}", ox + b.p0.x as f32, page_h - (oy + b.p0.y as f32));
        }
        let _ = write!(
            d,
            "C{:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
            ox + b.p1.x as f32,
            page_h - (oy + b.p1.y as f32),
            ox + b.p2.x as f32,
            page_h - (oy + b.p2.y as f32),
            ox + b.p3.x as f32,
            page_h - (oy + b.p3.y as f32),
        );
        prev_end = Some(b.p3);
    }
    let _ = writeln!(out, "<path d=\"{}\" {}/>", d, attrs);
}

fn emit_svg_mesh_visible_silhouettes(out: &mut String, mesh: &ProjectedMesh2D, ox: f32, oy: f32, page_h: f32) {
    let Some(ref sil) = mesh.silhouette_stroke else {
        return;
    };
    let attrs = stroke_attrs(sil);
    for e in &mesh.silhouette_edges {
        let _ = writeln!(
            out,
            "<path d=\"M{:.2} {:.2}L{:.2} {:.2}\" {}/>",
            ox + e.a.x as f32,
            page_h - (oy + e.a.y as f32),
            ox + e.b.x as f32,
            page_h - (oy + e.b.y as f32),
            attrs
        );
    }
    emit_svg_chained_beziers(out, &mesh.smooth_silhouettes, sil, ox, oy, page_h);
}

fn emit_svg_mesh_hidden_silhouettes(out: &mut String, mesh: &ProjectedMesh2D, ox: f32, oy: f32, page_h: f32) {
    if let Some(ref hid_style) = mesh.hidden_silhouette_stroke {
        emit_svg_chained_beziers(out, &mesh.hidden_smooth_silhouettes, hid_style, ox, oy, page_h);
    }
}

fn emit_svg_polyline(out: &mut String, points: &[glam::DVec2], attrs: &str, ox: f32, oy: f32, page_h: f32) {
    if points.len() < 2 {
        return;
    }
    let mut d = String::new();
    for (i, p) in points.iter().enumerate() {
        let cmd = if i == 0 { "M" } else { "L" };
        let _ = write!(d, "{}{:.2} {:.2}", cmd, ox + p.x as f32, page_h - (oy + p.y as f32));
    }
    let _ = writeln!(out, "<path d=\"{}\" {}/>", d, attrs);
}

fn emit_svg_curves(
    out: &mut String,
    idx: usize,
    panel: &ViewportPanel<'_>,
    ox: f32,
    oy: f32,
    page_h: f32,
    visible_only: bool,
) {
    for (ci, curve) in panel.scene.curves.iter().enumerate() {
        let style = if visible_only {
            &curve.visible_stroke
        } else if let Some(ref h) = curve.hidden_stroke {
            h
        } else {
            continue;
        };
        let clipped = visible_only && !curve.visible_clip.is_empty();
        if clipped {
            let id = format!("curve_{idx}_{ci}");
            emit_svg_clip_contours(out, &id, &curve.visible_clip, ox, oy, page_h);
            let _ = writeln!(out, r#"<g clip-path="url(#{id})">"#);
        }
        let attrs = stroke_attrs(style);
        for seg in curve.segments.iter().filter(|s| s.visible == visible_only) {
            let Some(cols) = &seg.colors else {
                emit_svg_polyline(out, &seg.points, &attrs, ox, oy, page_h);
                continue;
            };
            for i in 0..(seg.points.len().saturating_sub(1)) {
                let c0 = cols[i];
                let c1 = cols[i + 1];
                let mut seg_st = style.clone();
                seg_st.color.r = 0.5 * (c0.r + c1.r);
                seg_st.color.g = 0.5 * (c0.g + c1.g);
                seg_st.color.b = 0.5 * (c0.b + c1.b);
                let seg_attrs = stroke_attrs(&seg_st);
                emit_svg_polyline(out, &seg.points[i..=i + 1], &seg_attrs, ox, oy, page_h);
            }
        }
        if clipped {
            let _ = writeln!(out, "</g>");
        }
    }
}

fn emit_svg_wrapped_rasters(
    out: &mut String,
    panel_idx: usize,
    rasters: &[ProjectedRaster2D],
    ox: f32,
    oy: f32,
    page_h: f32,
) {
    for (ri, wr) in rasters.iter().enumerate() {
        if wr.clip_rings.is_empty() || wr.width == 0 || wr.height == 0 {
            continue;
        }
        let rgba = wr.rgb.as_chunks::<3>().0.iter().zip(&wr.alpha).flat_map(|(c, &a)| [c[0], c[1], c[2], a]).collect();
        let Some(img_buf) = RgbaImage::from_raw(wr.width, wr.height, rgba) else {
            continue;
        };
        let mut png_bytes = Vec::new();
        if img_buf.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png).is_err() {
            continue;
        }
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
        let cid = format!("rc_{}_{}", panel_idx, ri);
        let d = ring_path(&wr.clip_rings, ox, oy, page_h);
        let x = ox + wr.bbox_min.x as f32;
        let w = (wr.bbox_max.x - wr.bbox_min.x) as f32;
        let h = (wr.bbox_max.y - wr.bbox_min.y) as f32;
        let y = page_h - (oy + wr.bbox_max.y as f32);
        let _ = writeln!(out, "<clipPath id=\"{}\"><path d=\"{}\"/></clipPath>", cid, d);
        let _ = writeln!(
            out,
            "<image x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" preserveAspectRatio=\"none\" clip-path=\"url(#{})\" href=\"data:image/png;base64,{}\"/>",
            x, y, w, h, cid, b64
        );
    }
}

fn panel_border(out: &mut String, panel: &ViewportPanel<'_>, page_h_pt: f32) {
    let (ox, oy) = (panel.offset_x_pt, panel.offset_y_pt);
    let vp_w = panel.scene.viewport_pt.0 as f32;
    let vp_h = panel.scene.viewport_pt.1 as f32;
    let y_top = page_h_pt - (oy + vp_h);

    let border_w = panel.scene.tuning.panel_border_width_pt;
    if border_w > 0.0 {
        let _ = writeln!(
            out,
            "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"none\" stroke=\"#d6dbe3\" stroke-width=\"{:.3}\"/>",
            ox, y_top, vp_w, vp_h, border_w
        );
    }
}
fn emit_svg_panel(out: &mut String, idx: usize, panel: &ViewportPanel<'_>, page_h_pt: f32) {
    let ox = panel.offset_x_pt;
    let oy = panel.offset_y_pt;
    panel_border(out, panel, page_h_pt);
    let bevel_pt = panel.scene.tuning.anti_seam_bevel_pt.max(0.);
    let _ = writeln!(out, "<g clip-path=\"url(#vp_{})\">", idx);
    for (mi, mesh) in panel.scene.meshes.iter().enumerate() {
        if mesh.material.transparency == TransparencyMode::WholeObjectGroup && mesh.material.base_color.a < 0.999 {
            continue;
        }
        let per_sheet = mesh.material.transparency == TransparencyMode::PerSheetGroup;
        let cid = format!("mc_{}_{}_b", idx, mi);
        emit_svg_tris(
            out,
            &mesh.back_tris,
            &mesh.back_clip_contours,
            &cid,
            mesh.material.base_color.a,
            per_sheet,
            mesh.material.mesh_edge.as_ref(),
            ox,
            oy,
            page_h_pt,
            bevel_pt,
        );
    }
    for mesh in &panel.scene.meshes {
        emit_svg_mesh_hidden_silhouettes(out, mesh, ox, oy, page_h_pt);
    }
    emit_svg_wrapped_polys(out, &panel.scene.wrapped_polys, false, ox, oy, page_h_pt, bevel_pt);
    emit_svg_wrapped_polys(out, &panel.scene.hidden_markers, false, ox, oy, page_h_pt, bevel_pt);
    emit_svg_curves(out, idx, panel, ox, oy, page_h_pt, false);
    for (mi, mesh) in panel.scene.meshes.iter().enumerate() {
        emit_svg_wrapped_polys(out, &mesh.underlays, true, ox, oy, page_h_pt, bevel_pt);
        let whole_obj =
            mesh.material.transparency == TransparencyMode::WholeObjectGroup && mesh.material.base_color.a < 0.999;
        if whole_obj {
            let _ = writeln!(out, "<g opacity=\"{:.3}\">", mesh.material.base_color.a);
            let cid_b = format!("mc_{}_{}_b", idx, mi);
            let cid_f = format!("mc_{}_{}_f", idx, mi);
            emit_svg_tris(
                out,
                &mesh.back_tris,
                &mesh.back_clip_contours,
                &cid_b,
                1.0,
                false,
                mesh.material.mesh_edge.as_ref(),
                ox,
                oy,
                page_h_pt,
                bevel_pt,
            );
            emit_svg_tris(
                out,
                &mesh.front_tris,
                &mesh.front_clip_contours,
                &cid_f,
                1.0,
                false,
                mesh.material.mesh_edge.as_ref(),
                ox,
                oy,
                page_h_pt,
                bevel_pt,
            );
            let _ = writeln!(out, "</g>");
        } else {
            let per_sheet = mesh.material.transparency == TransparencyMode::PerSheetGroup;
            let cid = format!("mc_{}_{}_f", idx, mi);
            emit_svg_tris(
                out,
                &mesh.front_tris,
                &mesh.front_clip_contours,
                &cid,
                mesh.material.base_color.a,
                per_sheet,
                mesh.material.mesh_edge.as_ref(),
                ox,
                oy,
                page_h_pt,
                bevel_pt,
            );
        }
        emit_svg_mesh_visible_silhouettes(out, mesh, ox, oy, page_h_pt);
    }
    emit_svg_wrapped_rasters(out, idx, &panel.scene.wrapped_rasters, ox, oy, page_h_pt);
    emit_svg_wrapped_polys(out, &panel.scene.wrapped_polys, true, ox, oy, page_h_pt, bevel_pt);
    emit_svg_curves(out, idx, panel, ox, oy, page_h_pt, true);
    emit_svg_wrapped_polys(out, &panel.scene.labels, true, ox, oy, page_h_pt, bevel_pt);
    for (li, layer) in panel.scene.overlays_2d.iter().enumerate() {
        overlay::emit_layer(out, idx, li, layer, ox, oy, page_h_pt);
    }
    let _ = writeln!(out, "</g>");
}

/// Exports physical-pt viewport panels as pure-vector SVG using only <path> geometry (zero fonts).
pub fn write_vector_svg(page_w_pt: f32, page_h_pt: f32, panels: &[ViewportPanel<'_>]) -> String {
    let mut out = String::with_capacity(16384);
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.2}pt\" height=\"{:.2}pt\" viewBox=\"0 0 {:.2} {:.2}\">",
        page_w_pt, page_h_pt, page_w_pt, page_h_pt
    );
    let _ = writeln!(
        out,
        "<rect x=\"0\" y=\"0\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#ffffff\"/>",
        page_w_pt, page_h_pt
    );
    let _ = writeln!(out, "<defs>");
    for (idx, panel) in panels.iter().enumerate() {
        let vp_w = panel.scene.viewport_pt.0 as f32;
        let vp_h = panel.scene.viewport_pt.1 as f32;
        let y_top = page_h_pt - (panel.offset_y_pt + vp_h);
        let _ = writeln!(
            out,
            "<clipPath id=\"vp_{}\"><rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\"/></clipPath>",
            idx, panel.offset_x_pt, y_top, vp_w, vp_h
        );
    }
    let _ = writeln!(out, "</defs>");
    for (idx, panel) in panels.iter().enumerate() {
        emit_svg_panel(&mut out, idx, panel, page_h_pt);
    }
    let _ = writeln!(out, "</svg>");
    out
}
