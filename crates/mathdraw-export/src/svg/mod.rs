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

fn width_attrs(width: f32) -> String {
    if width == 0. {
        r#"stroke-width="1px" vector-effect="non-scaling-stroke""#.into()
    } else {
        format!(r#"stroke-width="{width}""#)
    }
}

fn stroke_attrs(style: &StrokeStyle) -> String {
    let mut s = format!(
        "fill=\"none\" stroke=\"{}\" stroke-opacity=\"{}\" {} stroke-linecap=\"round\" stroke-linejoin=\"round\"",
        fmt_rgb(style.color),
        style.color.a,
        width_attrs(style.width_pt)
    );
    if !style.dash_pt.is_empty() {
        let dash_list: Vec<String> = style.dash_pt.iter().map(f32::to_string).collect();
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

struct SvgSheetStyle<'a> {
    clip_id: &'a str,
    alpha: f32,
    per_sheet: bool,
    bevel_pt: f32,
    mesh_edge: Option<&'a mathdraw_core::MeshEdge>,
    edges: &'a [mathdraw_core::scene::ProjectedEdge2D],
}

#[derive(Clone, Copy)]
struct SvgViewport {
    ox: f32,
    oy: f32,
    page_h: f32,
}

fn emit_svg_tris(
    out: &mut String,
    tris: &[ProjectedTri2D],
    clip_contours: &[ClipContour2D],
    style: SvgSheetStyle<'_>,
    vp: SvgViewport,
) {
    if tris.is_empty() {
        return;
    }
    let SvgSheetStyle { clip_id, alpha, per_sheet, bevel_pt, mesh_edge, edges } = style;
    let SvgViewport { ox, oy, page_h } = vp;
    let has_clip = emit_svg_clip_contours(out, clip_id, clip_contours, ox, oy, page_h);
    let grouped = per_sheet && alpha < 1.0;
    if has_clip && grouped {
        let _ = writeln!(out, "<g clip-path=\"url(#{})\" opacity=\"{}\">", clip_id, alpha);
    } else if has_clip {
        let _ = writeln!(out, "<g clip-path=\"url(#{})\">", clip_id);
    } else if grouped {
        let _ = writeln!(out, "<g opacity=\"{}\">", alpha);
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
        if tri_alpha >= 1.0 && bevel_pt > 0.0 {
            let _ = writeln!(
                out,
                "<path d=\"M{:.2} {:.2}L{:.2} {:.2}L{:.2} {:.2}Z\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.3}\" stroke-linejoin=\"bevel\"/>",
                x0, y0, x1, y1, x2, y2, fill, fill, bevel_pt
            );
        } else {
            let _ = writeln!(
                out,
                "<path d=\"M{:.2} {:.2}L{:.2} {:.2}L{:.2} {:.2}Z\" fill=\"{}\" fill-opacity=\"{}\"/>",
                x0, y0, x1, y1, x2, y2, fill, tri_alpha
            );
        }
    }
    if let Some(edge) = mesh_edge {
        let attrs = stroke_attrs(edge.style());
        for e in edges {
            let _ = writeln!(
                out,
                r#"<path d="M{:.3} {:.3}L{:.3} {:.3}" {attrs}/>"#,
                ox + e.a.x as f32,
                page_h - oy - e.a.y as f32,
                ox + e.b.x as f32,
                page_h - oy - e.b.y as f32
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
                    r#"<path d="{}" fill="{}" fill-opacity="{}" fill-rule="evenodd"/>"#,
                    d, fill, poly.color.a
                );
            }
            continue;
        }
        let grouped = poly.color.a < 1.0;
        if grouped {
            let _ = writeln!(out, "<g opacity=\"{}\">", poly.color.a);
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

fn curve_attrs(style: &StrokeStyle, offset: f64) -> String {
    let mut attrs = stroke_attrs(style);
    if !style.dash_pt.is_empty() {
        let _ = write!(attrs, r#" stroke-dashoffset="{}""#, style.dash_phase(offset));
    }
    attrs
}

fn emit_svg_curve(out: &mut String, idx: usize, panel: &ViewportPanel<'_>, ox: f32, oy: f32, page_h: f32, ci: usize) {
    let curve = &panel.scene.curves[ci];
    let style = &curve.visible_stroke;
    let clipped = !curve.visible_clip.is_empty();
    if clipped {
        let id = format!("curve_{idx}_{ci}");
        emit_svg_clip_contours(out, &id, &curve.visible_clip, ox, oy, page_h);
        let _ = writeln!(out, r#"<g clip-path="url(#{id})">"#);
    }
    for seg in curve.segments.iter().filter(|s| s.visible) {
        let mut offset = seg.dash_offset_pt;
        let Some(cols) = &seg.colors else {
            emit_svg_polyline(out, &seg.points, &curve_attrs(style, offset), ox, oy, page_h);
            continue;
        };
        for i in 0..(seg.points.len().saturating_sub(1)) {
            let c0 = cols[i];
            let c1 = cols[i + 1];
            let mut seg_st = style.clone();
            seg_st.color.r = 0.5 * (c0.r + c1.r);
            seg_st.color.g = 0.5 * (c0.g + c1.g);
            seg_st.color.b = 0.5 * (c0.b + c1.b);
            let seg_attrs = curve_attrs(&seg_st, offset);
            offset += seg.points[i].distance(seg.points[i + 1]);
            emit_svg_polyline(out, &seg.points[i..=i + 1], &seg_attrs, ox, oy, page_h);
        }
    }
    if clipped {
        let _ = writeln!(out, "</g>");
    }
}

fn raster_source(rasters: &[ProjectedRaster2D], index: usize) -> usize {
    let wr = &rasters[index];
    rasters[..index]
        .iter()
        .position(|r| {
            r.interpolate == wr.interpolate
                && std::sync::Arc::ptr_eq(&r.rgb, &wr.rgb)
                && std::sync::Arc::ptr_eq(&r.alpha, &wr.alpha)
        })
        .unwrap_or(index)
}

fn define_raster(out: &mut String, panel_idx: usize, rasters: &[ProjectedRaster2D], index: usize) {
    let wr = &rasters[index];
    let first = raster_source(rasters, index);
    let id = format!("img_{panel_idx}_{first}");
    if first == index {
        define_image(out, wr, &id);
    }
}

fn define_image(out: &mut String, wr: &ProjectedRaster2D, id: &str) {
    let rgba =
        wr.rgb.as_chunks::<3>().0.iter().zip(wr.alpha.iter()).flat_map(|(c, &a)| [c[0], c[1], c[2], a]).collect();
    let Some(img) = RgbaImage::from_raw(wr.width, wr.height, rgba) else {
        return;
    };
    let mut bytes = Vec::new();
    if img.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png).is_err() {
        return;
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let mode = if wr.interpolate { "auto" } else { "pixelated" };
    let _ = writeln!(
        out,
        r#"<defs><image id="{id}" image-rendering="{mode}" width="1" height="1" preserveAspectRatio="none" href="data:image/png;base64,{b64}"/></defs>"#
    );
}

fn emit_svg_wrapped_rasters(
    out: &mut String,
    panel_idx: usize,
    rasters: &[ProjectedRaster2D],
    index: usize,
    ox: f32,
    oy: f32,
    page_h: f32,
) {
    let wr = &rasters[index];
    if wr.clip_rings.is_empty() || wr.width == 0 || wr.height == 0 {
        return;
    }
    let first = raster_source(rasters, index);
    let cid = format!("rc_{panel_idx}_{index}");
    let id = format!("img_{panel_idx}_{first}");
    let d = ring_path(&wr.clip_rings, ox, oy, page_h);
    let x = ox + wr.bbox_min.x as f32;
    let w = (wr.bbox_max.x - wr.bbox_min.x) as f32;
    let h = (wr.bbox_max.y - wr.bbox_min.y) as f32;
    let y = page_h - (oy + wr.bbox_max.y as f32);
    let _ = writeln!(
        out,
        r##"<clipPath id="{cid}"><path d="{d}" clip-rule="evenodd"/></clipPath><g clip-path="url(#{cid})"><use href="#{id}" transform="translate({x} {y}) scale({w} {h})"/></g>"##
    );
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
fn paint(out: &mut String, idx: usize, panel: &ViewportPanel<'_>, page: f32, slot: usize) {
    paint_layers(out, idx, panel, page, panel.scene.paint_at(slot));
}

fn paint_layers(out: &mut String, idx: usize, panel: &ViewportPanel<'_>, page: f32, layers: &[mathdraw_core::Paint]) {
    use mathdraw_core::Ink;
    let (ox, oy) = (panel.offset_x_pt, panel.offset_y_pt);
    let scene = panel.scene;
    for layer in layers {
        if layer.opacity < 1. {
            let _ = writeln!(out, r#"<g opacity="{}">"#, layer.opacity);
        }
        match &layer.ink {
            Ink::Polys(r) => {
                let ps = &scene.wrapped_polys[r.clone()];
                emit_svg_wrapped_polys(out, ps, ps[0].front_facing, ox, oy, page, scene.tuning.anti_seam_bevel_pt);
            }
            Ink::Raster(i) => emit_svg_wrapped_rasters(out, idx, &scene.wrapped_rasters, *i, ox, oy, page),
            Ink::Group(children) => paint_layers(out, idx, panel, page, children),
            Ink::Curve(i) => emit_svg_curve(out, idx, panel, ox, oy, page, *i),
        }
        if layer.opacity < 1. {
            out.push_str("</g>");
        }
    }
}

fn panel_background(out: &mut String, idx: usize, panel: &ViewportPanel<'_>, page_h_pt: f32) {
    let ox = panel.offset_x_pt;
    let oy = panel.offset_y_pt;
    if let Some(bg) = panel.scene.background {
        let (w, h) = panel.scene.viewport_pt;
        let _ = writeln!(
            out,
            r#"<rect x="{ox}" y="{}" width="{w}" height="{h}" fill="{}" fill-opacity="{}"/>"#,
            page_h_pt - oy - h as f32,
            fmt_rgb(bg),
            bg.a
        );
    }
    panel_border(out, panel, page_h_pt);
    for i in 0..panel.scene.wrapped_rasters.len() {
        define_raster(out, idx, &panel.scene.wrapped_rasters, i);
    }
}

fn emit_svg_panel(out: &mut String, idx: usize, panel: &ViewportPanel<'_>, page_h_pt: f32) {
    let ox = panel.offset_x_pt;
    let oy = panel.offset_y_pt;
    panel_background(out, idx, panel, page_h_pt);
    let bevel_pt = panel.scene.tuning.anti_seam_bevel_pt.max(0.);
    let vp = SvgViewport { ox, oy, page_h: page_h_pt };
    let _ = writeln!(out, "<g clip-path=\"url(#vp_{})\">", idx);
    for (mi, mesh) in panel.scene.meshes.iter().enumerate() {
        let whole_obj =
            mesh.material.transparency == TransparencyMode::WholeObjectGroup && mesh.material.base_color.a < 1.0;
        paint(out, idx, panel, page_h_pt, 2 * mi);
        if !whole_obj {
            let per_sheet = mesh.material.transparency == TransparencyMode::PerSheetGroup;
            let cid = format!("mc_{}_{}_b", idx, mi);
            emit_svg_tris(
                out,
                &mesh.back_tris,
                &mesh.back_clip_contours,
                SvgSheetStyle {
                    clip_id: &cid,
                    alpha: mesh.material.base_color.a,
                    per_sheet,
                    bevel_pt,
                    edges: &mesh.back_mesh_edges,
                    mesh_edge: mesh.material.mesh_edge.as_ref(),
                },
                vp,
            );
        }
        emit_svg_mesh_hidden_silhouettes(out, mesh, ox, oy, page_h_pt);
        paint(out, idx, panel, page_h_pt, 2 * mi + 1);
        if whole_obj {
            let _ = writeln!(out, "<g opacity=\"{}\">", mesh.material.base_color.a);
            let cid_b = format!("mc_{}_{}_b", idx, mi);
            let cid_f = format!("mc_{}_{}_f", idx, mi);
            emit_svg_tris(
                out,
                &mesh.back_tris,
                &mesh.back_clip_contours,
                SvgSheetStyle {
                    clip_id: &cid_b,
                    alpha: 1.0,
                    per_sheet: false,
                    bevel_pt,
                    edges: &mesh.back_mesh_edges,
                    mesh_edge: mesh.material.mesh_edge.as_ref(),
                },
                vp,
            );
            emit_svg_tris(
                out,
                &mesh.front_tris,
                &mesh.front_clip_contours,
                SvgSheetStyle {
                    clip_id: &cid_f,
                    alpha: 1.0,
                    per_sheet: false,
                    bevel_pt,
                    edges: &mesh.front_mesh_edges,
                    mesh_edge: mesh.material.mesh_edge.as_ref(),
                },
                vp,
            );
            let _ = writeln!(out, "</g>");
        } else {
            let per_sheet = mesh.material.transparency == TransparencyMode::PerSheetGroup;
            let cid = format!("mc_{}_{}_f", idx, mi);
            emit_svg_tris(
                out,
                &mesh.front_tris,
                &mesh.front_clip_contours,
                SvgSheetStyle {
                    clip_id: &cid,
                    alpha: mesh.material.base_color.a,
                    per_sheet,
                    bevel_pt,
                    edges: &mesh.front_mesh_edges,
                    mesh_edge: mesh.material.mesh_edge.as_ref(),
                },
                vp,
            );
        }
        emit_svg_mesh_visible_silhouettes(out, mesh, ox, oy, page_h_pt);
    }
    paint(out, idx, panel, page_h_pt, panel.scene.meshes.len() * 2);
    emit_svg_wrapped_polys(out, &panel.scene.labels, true, ox, oy, page_h_pt, bevel_pt);
    for (li, layer) in panel.scene.overlays_2d.iter().enumerate() {
        overlay::emit_layer(out, idx, li, layer, ox, oy, page_h_pt);
    }
    let _ = writeln!(out, "</g>");
}

// Non-scaling strokes resist SVG transforms, but browser page zoom also
// magnifies CSS pixels. Select the nearest device-pixel width on screen.
// Eight steps per octave bound the width error to about 4.5% (1..16 dppx).
fn emit_hairline_css(out: &mut String) {
    if !out.contains(r#"vector-effect="non-scaling-stroke""#) {
        return;
    }
    out.push_str("<style>\n");
    for step in 1..=32 {
        let density = 2_f64.powf(f64::from(step) / 8.);
        let threshold = density / 2_f64.powf(1. / 16.);
        let width = density.recip();
        let _ = writeln!(
            out,
            r#"@media screen and (min-resolution:{threshold:.4}dppx) {{[vector-effect="non-scaling-stroke"] {{stroke-width:{width:.5}px}}}}"#
        );
    }
    out.push_str("</style>\n");
}

/// Exports physical-pt viewport panels as SVG, with text converted to paths.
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
    let reuse = crate::repeated_panels(panels);
    for (idx, panel) in panels.iter().enumerate() {
        if reuse[idx].is_some_and(|id| id != idx) {
            continue;
        }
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
        match reuse[idx] {
            Some(id) if id != idx => {
                let dx = panel.offset_x_pt - panels[id].offset_x_pt;
                let dy = panels[id].offset_y_pt - panel.offset_y_pt;
                let _ = writeln!(out, r##"<use href="#panel_{id}" x="{dx}" y="{dy}"/>"##);
            }
            Some(_) => {
                let _ = writeln!(out, r#"<g id="panel_{idx}">"#);
                emit_svg_panel(&mut out, idx, panel, page_h_pt);
                out.push_str("</g>\n");
            }
            None => emit_svg_panel(&mut out, idx, panel, page_h_pt),
        }
    }
    emit_hairline_css(&mut out);
    let _ = writeln!(out, "</svg>");
    out
}
