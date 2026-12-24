mod overlay;

use std::io::Cursor;

use base64::Engine;
use image::{ImageFormat, RgbaImage};
use mathdraw_core::ProjectedRaster2D;
use std::fmt::Write as FmtWrite;

use mathdraw_core::clip_contour::ClipContour2D;
use mathdraw_core::scene::{ProjectedMesh2D, ProjectedPoly2D, ProjectedTri2D};
use mathdraw_core::{ColorRgba, StrokeStyle, TransparencyMode};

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
    format!("fill=\"none\" {}", pen_attrs(style))
}

fn pen_attrs(style: &StrokeStyle) -> String {
    format!(
        r#"stroke="{}" stroke-opacity="{}" {} {}"#,
        fmt_rgb(style.color),
        style.color.a,
        width_attrs(style.width_pt),
        style.svg_pen_attrs()
    )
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

#[derive(Clone, Copy)]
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

fn quantize_c2(v: f32) -> i64 {
    (v * 100.0).round() as i64
}

fn push_i2(out: &mut String, v: i64, need_sep: bool) {
    if v < 0 {
        out.push('-');
    } else if need_sep {
        out.push(' ');
    }
    let a = v.unsigned_abs();
    let int_part = a / 100;
    let frac = a % 100;
    if frac == 0 {
        let _ = write!(out, "{int_part}");
    } else if int_part == 0 {
        if frac.is_multiple_of(10) {
            let _ = write!(out, ".{}", frac / 10);
        } else {
            let _ = write!(out, ".{frac:02}");
        }
    } else if frac.is_multiple_of(10) {
        let _ = write!(out, "{int_part}.{}", frac / 10);
    } else {
        let _ = write!(out, "{int_part}.{frac:02}");
    }
}

fn push_tri_subpath_rel(
    out: &mut String,
    tri: &ProjectedTri2D,
    vp: SvgViewport,
    canonical_winding: bool,
    cur: &mut Option<(i64, i64)>,
) {
    let x0 = vp.ox + tri.p[0].x as f32;
    let y0 = vp.page_h - (vp.oy + tri.p[0].y as f32);
    let mut x1 = vp.ox + tri.p[1].x as f32;
    let mut y1 = vp.page_h - (vp.oy + tri.p[1].y as f32);
    let mut x2 = vp.ox + tri.p[2].x as f32;
    let mut y2 = vp.page_h - (vp.oy + tri.p[2].y as f32);
    if canonical_winding && (x1 - x0) * (y2 - y0) - (y1 - y0) * (x2 - x0) < 0.0 {
        std::mem::swap(&mut x1, &mut x2);
        std::mem::swap(&mut y1, &mut y2);
    }
    let (ix0, iy0) = (quantize_c2(x0), quantize_c2(y0));
    let (ix1, iy1) = (quantize_c2(x1), quantize_c2(y1));
    let (ix2, iy2) = (quantize_c2(x2), quantize_c2(y2));
    match *cur {
        None => {
            out.push('M');
            push_i2(out, ix0, false);
            push_i2(out, iy0, true);
        }
        Some((cx, cy)) => {
            out.push('m');
            push_i2(out, ix0 - cx, false);
            push_i2(out, iy0 - cy, true);
        }
    }
    out.push('l');
    push_i2(out, ix1 - ix0, false);
    push_i2(out, iy1 - iy0, true);
    push_i2(out, ix2 - ix1, true);
    push_i2(out, iy2 - iy1, true);
    out.push('z');
    // SVG spec: `z` resets current point to the closed subpath's initial point.
    *cur = Some((ix0, iy0));
}

fn emit_svg_opaque_tri_refs(out: &mut String, tris: &[&ProjectedTri2D], bevel_pt: f32, vp: SvgViewport) {
    if tris.is_empty() {
        return;
    }
    let use_bevel = bevel_pt > 0.0;
    if use_bevel {
        let _ = writeln!(
            out,
            "<g fill=\"currentColor\" stroke=\"currentColor\" stroke-width=\"{:.3}\" stroke-linejoin=\"bevel\">",
            bevel_pt
        );
    }
    let mut i = 0;
    while i < tris.len() {
        let fill = fmt_rgb(avg_tri_color(tris[i]));
        let mut j = i + 1;
        while j < tris.len() && fmt_rgb(avg_tri_color(tris[j])) == fill {
            j += 1;
        }
        out.push_str("<path d=\"");
        let merge = j - i > 1;
        let mut cur = None;
        for tri in &tris[i..j] {
            push_tri_subpath_rel(out, tri, vp, merge, &mut cur);
        }
        if use_bevel {
            let _ = writeln!(out, "\" color=\"{fill}\"/>");
        } else {
            let _ = writeln!(out, "\" fill=\"{fill}\"/>");
        }
        i = j;
    }
    if use_bevel {
        let _ = writeln!(out, "</g>");
    }
}

fn emit_svg_translucent_tris(out: &mut String, tris: &[&ProjectedTri2D], alpha: f32, vp: SvgViewport) {
    if tris.is_empty() {
        return;
    }
    // Keep per-facet translucent triangles as separate paths to preserve exact overlap alpha compositing.
    let _ = writeln!(out, "<g fill-opacity=\"{alpha}\">");
    for tri in tris {
        let fill = fmt_rgb(avg_tri_color(tri));
        out.push_str("<path d=\"");
        let mut cur = None;
        push_tri_subpath_rel(out, tri, vp, false, &mut cur);
        let _ = writeln!(out, "\" fill=\"{fill}\"/>");
    }
    let _ = writeln!(out, "</g>");
}

fn emit_svg_mesh_edges(
    out: &mut String,
    mesh_edge: Option<&mathdraw_core::MeshEdge>,
    edges: &[mathdraw_core::scene::ProjectedEdge2D],
    vp: SvgViewport,
) {
    let Some(edge) = mesh_edge else { return };
    if edges.is_empty() {
        return;
    }
    let attrs = stroke_attrs(edge.style());
    out.push_str("<path d=\"");
    let mut cur: Option<(i64, i64)> = None;
    for e in edges {
        let (ax, ay) = (quantize_c2(vp.ox + e.a.x as f32), quantize_c2(vp.page_h - vp.oy - e.a.y as f32));
        let (bx, by) = (quantize_c2(vp.ox + e.b.x as f32), quantize_c2(vp.page_h - vp.oy - e.b.y as f32));
        match cur {
            None => {
                out.push('M');
                push_i2(out, ax, false);
                push_i2(out, ay, true);
            }
            Some((cx, cy)) if cx == ax && cy == ay => {}
            Some((cx, cy)) => {
                out.push('m');
                push_i2(out, ax - cx, false);
                push_i2(out, ay - cy, true);
            }
        }
        out.push('l');
        push_i2(out, bx - ax, false);
        push_i2(out, by - ay, true);
        cur = Some((bx, by));
    }
    let _ = writeln!(out, "\" {attrs}/>");
}

fn emit_svg_tris(
    out: &mut String,
    tris: &[ProjectedTri2D],
    clip_contours: &[ClipContour2D],
    style: SvgSheetStyle<'_>,
    vp: SvgViewport,
) {
    let real_tris: Vec<&ProjectedTri2D> = tris.iter().filter(|t| !t.is_skirt()).collect();
    if real_tris.is_empty() && style.edges.is_empty() {
        return;
    }
    let SvgSheetStyle { clip_id, alpha, per_sheet, bevel_pt, mesh_edge, edges } = style;
    let SvgViewport { ox, oy, page_h } = vp;
    let grouped = per_sheet && alpha < 1.0;
    let has_clip = grouped && emit_svg_clip_contours(out, clip_id, clip_contours, ox, oy, page_h);
    if has_clip && grouped {
        let _ = writeln!(out, "<g clip-path=\"url(#{})\" opacity=\"{}\">", clip_id, alpha);
    } else if has_clip {
        let _ = writeln!(out, "<g clip-path=\"url(#{})\">", clip_id);
    } else if grouped {
        let _ = writeln!(out, "<g opacity=\"{}\">", alpha);
    }
    let tri_alpha = if grouped { 1.0 } else { alpha };
    if tri_alpha >= 1.0 {
        emit_svg_opaque_tri_refs(out, &real_tris, bevel_pt, vp);
    } else {
        emit_svg_translucent_tris(out, &real_tris, tri_alpha, vp);
    }
    emit_svg_mesh_edges(out, mesh_edge, edges, vp);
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
    beziers: &mathdraw_core::silhouette::SilhouettePaths,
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
    for run in beziers.runs() {
        let _ = write!(d, "M{:.4} {:.4}", ox + run[0].p0.x as f32, page_h - (oy + run[0].p0.y as f32));
        for b in run {
            let _ = write!(
                d,
                "C{:.4} {:.4} {:.4} {:.4} {:.4} {:.4}",
                ox + b.p1.x as f32,
                page_h - (oy + b.p1.y as f32),
                ox + b.p2.x as f32,
                page_h - (oy + b.p2.y as f32),
                ox + b.p3.x as f32,
                page_h - (oy + b.p3.y as f32),
            );
        }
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
        let _ = write!(d, "{}{:.4} {:.4}", cmd, ox + p.x as f32, page_h - (oy + p.y as f32));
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
        if let Some(cols) = &seg.colors {
            crate::colored::spans(seg, cols, style, |points, pen, offset| {
                emit_svg_polyline(out, points, &curve_attrs(pen, offset), ox, oy, page_h);
            });
        } else {
            emit_svg_polyline(out, &seg.points, &curve_attrs(style, seg.dash_offset_pt), ox, oy, page_h);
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
            "<rect x=\"{:.4}\" y=\"{:.4}\" width=\"{:.4}\" height=\"{:.4}\" fill=\"none\" stroke=\"#d6dbe3\" stroke-width=\"{:.3}\"/>",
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

fn flush_svg_opaque(out: &mut String, buf: &mut Vec<&ProjectedTri2D>, bevel_pt: f32, vp: SvgViewport) {
    if !buf.is_empty() {
        emit_svg_opaque_tri_refs(out, buf, bevel_pt, vp);
        buf.clear();
    }
}

fn emit_svg_whole_obj(out: &mut String, idx: usize, mi: usize, mesh: &ProjectedMesh2D, bevel_pt: f32, vp: SvgViewport) {
    let _ = writeln!(out, "<g opacity=\"{}\">", mesh.material.base_color.a);
    let (cid_b, cid_f) = (format!("mc_{idx}_{mi}_b"), format!("mc_{idx}_{mi}_f"));
    let st_b = SvgSheetStyle {
        clip_id: &cid_b,
        alpha: 1.0,
        per_sheet: false,
        bevel_pt,
        edges: &mesh.back_mesh_edges,
        mesh_edge: mesh.material.mesh_edge.as_ref(),
    };
    let st_f = SvgSheetStyle {
        clip_id: &cid_f,
        alpha: 1.0,
        per_sheet: false,
        bevel_pt,
        edges: &mesh.front_mesh_edges,
        mesh_edge: mesh.material.mesh_edge.as_ref(),
    };
    emit_svg_tris(out, &mesh.back_tris, &mesh.back_clip_contours, st_b, vp);
    emit_svg_tris(out, &mesh.front_tris, &mesh.front_clip_contours, st_f, vp);
    let _ = writeln!(out, "</g>");
}

#[allow(clippy::too_many_arguments)]
fn emit_svg_sheet_side<'a>(
    out: &mut String,
    cid: &str,
    mesh: &'a ProjectedMesh2D,
    tris: &'a [ProjectedTri2D],
    clips: &'a [ClipContour2D],
    edges: &'a [mathdraw_core::scene::ProjectedEdge2D],
    bevel_pt: f32,
    vp: SvgViewport,
    opaque_buf: &mut Vec<&'a ProjectedTri2D>,
) {
    let alpha = mesh.material.base_color.a;
    if alpha >= 1.0 {
        opaque_buf.extend(tris.iter().filter(|t| !t.is_skirt()));
        if mesh.material.mesh_edge.is_some() && !edges.is_empty() {
            flush_svg_opaque(out, opaque_buf, bevel_pt, vp);
            emit_svg_mesh_edges(out, mesh.material.mesh_edge.as_ref(), edges, vp);
        }
        return;
    }
    flush_svg_opaque(out, opaque_buf, bevel_pt, vp);
    let per_sheet = mesh.material.transparency == TransparencyMode::PerSheetGroup;
    let st =
        SvgSheetStyle { clip_id: cid, alpha, per_sheet, bevel_pt, edges, mesh_edge: mesh.material.mesh_edge.as_ref() };
    emit_svg_tris(out, tris, clips, st, vp);
}

#[allow(clippy::too_many_arguments)]
fn emit_svg_mesh_slot<'a>(
    out: &mut String,
    idx: usize,
    mi: usize,
    mesh: &'a ProjectedMesh2D,
    panel: &'a ViewportPanel<'_>,
    bevel_pt: f32,
    vp: SvgViewport,
    opaque_buf: &mut Vec<&'a ProjectedTri2D>,
) {
    let whole_obj =
        mesh.material.transparency == TransparencyMode::WholeObjectGroup && mesh.material.base_color.a < 1.0;
    if panel.scene.paint.iter().any(|p| p.before == 2 * mi) {
        flush_svg_opaque(out, opaque_buf, bevel_pt, vp);
        paint(out, idx, panel, vp.page_h, 2 * mi);
    }
    if !whole_obj {
        let cid = format!("mc_{idx}_{mi}_b");
        emit_svg_sheet_side(
            out,
            &cid,
            mesh,
            &mesh.back_tris,
            &mesh.back_clip_contours,
            &mesh.back_mesh_edges,
            bevel_pt,
            vp,
            opaque_buf,
        );
    }
    if mesh.hidden_silhouette_stroke.is_some() && !mesh.hidden_smooth_silhouettes.is_empty() {
        flush_svg_opaque(out, opaque_buf, bevel_pt, vp);
        emit_svg_mesh_hidden_silhouettes(out, mesh, vp.ox, vp.oy, vp.page_h);
    }
    if panel.scene.paint.iter().any(|p| p.before == 2 * mi + 1) {
        flush_svg_opaque(out, opaque_buf, bevel_pt, vp);
        paint(out, idx, panel, vp.page_h, 2 * mi + 1);
    }
    if whole_obj {
        flush_svg_opaque(out, opaque_buf, bevel_pt, vp);
        emit_svg_whole_obj(out, idx, mi, mesh, bevel_pt, vp);
    } else {
        let cid = format!("mc_{idx}_{mi}_f");
        emit_svg_sheet_side(
            out,
            &cid,
            mesh,
            &mesh.front_tris,
            &mesh.front_clip_contours,
            &mesh.front_mesh_edges,
            bevel_pt,
            vp,
            opaque_buf,
        );
    }
    if mesh.silhouette_stroke.is_some() && !mesh.smooth_silhouettes.is_empty() {
        flush_svg_opaque(out, opaque_buf, bevel_pt, vp);
        emit_svg_mesh_visible_silhouettes(out, mesh, vp.ox, vp.oy, vp.page_h);
    }
}

fn emit_svg_panel(out: &mut String, idx: usize, panel: &ViewportPanel<'_>, page_h_pt: f32) {
    let ox = panel.offset_x_pt;
    let oy = panel.offset_y_pt;
    panel_background(out, idx, panel, page_h_pt);
    let bevel_pt = panel.scene.tuning.anti_seam_bevel_pt.max(0.);
    let vp = SvgViewport { ox, oy, page_h: page_h_pt };
    let _ = writeln!(out, "<g clip-path=\"url(#vp_{})\">", idx);
    let mut opaque_buf: Vec<&ProjectedTri2D> = Vec::new();
    for (mi, mesh) in panel.scene.meshes.iter().enumerate() {
        emit_svg_mesh_slot(out, idx, mi, mesh, panel, bevel_pt, vp, &mut opaque_buf);
    }
    flush_svg_opaque(out, &mut opaque_buf, bevel_pt, vp);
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
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.4}pt\" height=\"{:.4}pt\" viewBox=\"0 0 {:.4} {:.4}\">",
        page_w_pt, page_h_pt, page_w_pt, page_h_pt
    );
    let _ = writeln!(
        out,
        "<rect x=\"0\" y=\"0\" width=\"{:.4}\" height=\"{:.4}\" fill=\"#ffffff\"/>",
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
            "<clipPath id=\"vp_{}\"><rect x=\"{:.4}\" y=\"{:.4}\" width=\"{:.4}\" height=\"{:.4}\"/></clipPath>",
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

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec2;
    use mathdraw_core::scene::ProjectedTri2D;

    fn sample_tri(p: [DVec2; 3], color: ColorRgba) -> ProjectedTri2D {
        ProjectedTri2D::from_display(p, [color; 3])
    }

    #[test]
    fn svg_lossless_compression_respects_bevel_and_translucent_semantics() {
        let vp = SvgViewport { ox: 0.0, oy: 0.0, page_h: 100.0 };
        let c = ColorRgba::rgb(0.5, 0.25, 0.75);
        let t1 = sample_tri([DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0), DVec2::new(0.0, 10.0)], c);
        let t2 = sample_tri([DVec2::new(10.0, 0.0), DVec2::new(0.0, 10.0), DVec2::new(10.0, 10.0)], c);
        let tris = [t1, t2];

        // 1. Beveled opaque: hoist style to <g> and merge contiguous same-color triangles.
        let mut out_bevel = String::new();
        let st_bevel =
            SvgSheetStyle { clip_id: "c0", alpha: 1.0, per_sheet: false, bevel_pt: 0.18, mesh_edge: None, edges: &[] };
        emit_svg_tris(&mut out_bevel, &tris, &[], st_bevel, vp);
        assert_eq!(out_bevel.matches(r#"stroke-linejoin="bevel""#).count(), 1);
        assert_eq!(out_bevel.matches("<path ").count(), 1);
        assert!(out_bevel.contains("M0 100l"));

        // 2. Unbeveled opaque: merge contiguous same-color triangles into one <path>.
        let mut out_flat = String::new();
        let st_flat = SvgSheetStyle { bevel_pt: 0.0, ..st_bevel };
        emit_svg_tris(&mut out_flat, &tris, &[], st_flat, vp);
        assert_eq!(out_flat.matches("<path ").count(), 1);

        // 3. Per-facet translucent: never merge into a single fill path.
        let mut out_alpha = String::new();
        let st_alpha = SvgSheetStyle { alpha: 0.5, per_sheet: false, bevel_pt: 0.0, ..st_bevel };
        emit_svg_tris(&mut out_alpha, &tris, &[], st_alpha, vp);
        assert_eq!(out_alpha.matches(r#"fill-opacity="0.5""#).count(), 1);
        assert_eq!(out_alpha.matches("<path ").count(), 2);
    }

    #[test]
    fn svg_merges_beveled_same_color_runs_and_batches_mesh_edges() {
        let vp = SvgViewport { ox: 0.0, oy: 0.0, page_h: 100.0 };
        let c = ColorRgba::rgb(0.5, 0.25, 0.75);
        let t1 = sample_tri([DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0), DVec2::new(0.0, 10.0)], c);
        let t2 = sample_tri([DVec2::new(10.0, 0.0), DVec2::new(0.0, 10.0), DVec2::new(10.0, 10.0)], c);
        let tris = [t1, t2];
        let edge_style = mathdraw_core::MeshEdge::ParameterGrid(mathdraw_core::StrokeStyle::solid(c, 0.5));
        let edges = [
            mathdraw_core::scene::ProjectedEdge2D {
                a: DVec2::new(0.0, 0.0),
                b: DVec2::new(10.0, 0.0),
                depth: 0.0,
                source_face: 0,
            },
            mathdraw_core::scene::ProjectedEdge2D {
                a: DVec2::new(10.0, 0.0),
                b: DVec2::new(10.0, 10.0),
                depth: 0.0,
                source_face: 0,
            },
        ];
        let mut out = String::new();
        let st = SvgSheetStyle {
            clip_id: "c0",
            alpha: 1.0,
            per_sheet: false,
            bevel_pt: 0.18,
            mesh_edge: Some(&edge_style),
            edges: &edges,
        };
        emit_svg_tris(&mut out, &tris, &[], st, vp);
        // 1 merged beveled triangle <path> + 1 merged mesh_edge <path> = 2 paths total.
        assert_eq!(out.matches("<path ").count(), 2, "expected 1 merged tri path + 1 merged edge path, got:\n{out}");
    }
}
