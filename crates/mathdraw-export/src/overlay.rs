use std::fmt::Write;

use mathdraw_core::{flatten_cmd_to_pdf_ops, ColorRgba, Overlay2DLayer, PathCmd, StrokeStyle};
use pdf_writer::Content;

fn emit_pdf_path_cmds(content: &mut Content, cmds: &[PathCmd], ox: f32, oy: f32) {
    let flat = flatten_cmd_to_pdf_ops(cmds);
    for cmd in flat {
        match cmd {
            PathCmd::MoveTo { x, y } => {
                content.move_to(ox + x as f32, oy + y as f32);
            }
            PathCmd::LineTo { x, y } => {
                content.line_to(ox + x as f32, oy + y as f32);
            }
            PathCmd::CubicTo { x1, y1, x2, y2, x, y } => {
                content.cubic_to(
                    ox + x1 as f32,
                    oy + y1 as f32,
                    ox + x2 as f32,
                    oy + y2 as f32,
                    ox + x as f32,
                    oy + y as f32,
                );
            }
            PathCmd::Close => {
                content.close_path();
            }
            PathCmd::QuadTo { .. } | PathCmd::ArcTo { .. } => {}
        }
    }
}

/// Emits native PDF m/l/c/h/W n/f/S operators for a pure-vector Overlay2DLayer.
pub fn draw_pdf_overlay_layer<F>(content: &mut Content, layer: &Overlay2DLayer, ox: f32, oy: f32, mut set_alpha: F)
where
    F: FnMut(&mut Content, f32, f32),
{
    content.save_state();
    if let Some(ref clip_cmds) = layer.clip_cmds {
        if !clip_cmds.is_empty() {
            emit_pdf_path_cmds(content, clip_cmds, ox, oy);
            content.clip_nonzero();
            content.end_path();
        }
    }

    for item in &layer.items {
        if item.cmds.is_empty() {
            continue;
        }
        content.save_state();
        let fa = item.fill.map(|c| c.a).unwrap_or(1.0);
        let sa = item.stroke.as_ref().map(|s| s.color.a).unwrap_or(1.0);
        set_alpha(content, fa, sa);
        if let Some(fill) = item.fill {
            content.set_fill_rgb(fill.r, fill.g, fill.b);
        }
        if let Some(ref st) = item.stroke {
            apply_pdf_stroke(content, st);
        }
        emit_pdf_path_cmds(content, &item.cmds, ox, oy);
        match (item.fill.is_some(), item.stroke.is_some()) {
            (true, true) => {
                content.fill_nonzero_and_stroke();
            }
            (true, false) => {
                content.fill_nonzero();
            }
            (false, true) => {
                content.stroke();
            }
            (false, false) => {
                content.end_path();
            }
        }
        content.restore_state();
    }

    for stamp in &layer.stamped_assets {
        for shape in &stamp.shapes {
            if shape.exterior.len() < 3 {
                continue;
            }
            let Some(fill) = shape.fill else {
                continue;
            };
            content.save_state();
            set_alpha(content, fill.a, 1.0);
            content.set_fill_rgb(fill.r, fill.g, fill.b);
            emit_stamped_ring(
                content,
                &shape.exterior,
                ox,
                oy,
                stamp.x_pt,
                stamp.y_pt,
                stamp.width_pt,
                stamp.height_pt,
            );
            for hole in &shape.holes {
                emit_stamped_ring(content, hole, ox, oy, stamp.x_pt, stamp.y_pt, stamp.width_pt, stamp.height_pt);
            }
            content.fill_even_odd();
            content.restore_state();
        }
    }
    content.restore_state();
}

#[allow(clippy::too_many_arguments)]
fn emit_stamped_ring(
    content: &mut Content,
    ring: &[[f64; 2]],
    ox: f32,
    oy: f32,
    x_pt: f64,
    y_pt: f64,
    w_pt: f64,
    h_pt: f64,
) {
    if ring.len() < 3 {
        return;
    }
    for (i, p) in ring.iter().enumerate() {
        let px = ox + (x_pt + p[0] * w_pt) as f32;
        let py = oy + (y_pt + p[1] * h_pt) as f32;
        if i == 0 {
            content.move_to(px, py);
        } else {
            content.line_to(px, py);
        }
    }
    content.close_path();
}

fn apply_pdf_stroke(content: &mut Content, st: &StrokeStyle) {
    content.set_stroke_rgb(st.color.r, st.color.g, st.color.b);
    content.set_line_width(st.width_pt);
    content.set_line_cap(pdf_writer::types::LineCapStyle::RoundCap);
    content.set_line_join(pdf_writer::types::LineJoinStyle::RoundJoin);
    if !st.dash_pt.is_empty() {
        content.set_dash_pattern(st.dash_pt.iter().copied(), 0.0);
    }
}

fn svg_hex(c: ColorRgba) -> String {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

fn cmds_to_svg_d_flipped(cmds: &[PathCmd], ox: f32, oy: f32, page_h: f32) -> String {
    let flat = flatten_cmd_to_pdf_ops(cmds);
    let mut d = String::new();
    for cmd in flat {
        match cmd {
            PathCmd::MoveTo { x, y } => {
                let _ = write!(d, "M{:.2} {:.2} ", ox + x as f32, page_h - (oy + y as f32));
            }
            PathCmd::LineTo { x, y } => {
                let _ = write!(d, "L{:.2} {:.2} ", ox + x as f32, page_h - (oy + y as f32));
            }
            PathCmd::CubicTo { x1, y1, x2, y2, x, y } => {
                let _ = write!(
                    d,
                    "C{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} ",
                    ox + x1 as f32,
                    page_h - (oy + y1 as f32),
                    ox + x2 as f32,
                    page_h - (oy + y2 as f32),
                    ox + x as f32,
                    page_h - (oy + y as f32)
                );
            }
            PathCmd::Close => d.push_str("Z "),
            PathCmd::QuadTo { .. } | PathCmd::ArcTo { .. } => {}
        }
    }
    d
}

/// Emits pure-vector SVG `<clipPath>` and `<path>` elements for an Overlay2DLayer.
pub fn emit_svg_overlay_layer(
    out: &mut String,
    panel_idx: usize,
    layer_idx: usize,
    layer: &Overlay2DLayer,
    ox: f32,
    oy: f32,
    page_h: f32,
) {
    let has_clip = layer.clip_cmds.as_ref().map(|c| !c.is_empty()).unwrap_or(false);
    if let Some(ref clip_cmds) = layer.clip_cmds {
        if !clip_cmds.is_empty() {
            let cid = format!("ovc_{}_{}", panel_idx, layer_idx);
            let cd = cmds_to_svg_d_flipped(clip_cmds, ox, oy, page_h);
            let _ = writeln!(out, "<clipPath id=\"{}\"><path d=\"{}\"/></clipPath>", cid, cd);
            let _ = writeln!(out, "<g clip-path=\"url(#{})\">", cid);
        }
    }

    for item in &layer.items {
        if item.cmds.is_empty() {
            continue;
        }
        let d = cmds_to_svg_d_flipped(&item.cmds, ox, oy, page_h);
        let fill_str = match item.fill {
            Some(c) => format!("fill=\"{}\" fill-opacity=\"{:.3}\"", svg_hex(c), c.a),
            None => "fill=\"none\"".to_string(),
        };
        let stroke_str = match &item.stroke {
            Some(st) => {
                let dash = if st.dash_pt.is_empty() {
                    String::new()
                } else {
                    let parts: Vec<String> = st.dash_pt.iter().map(|v| format!("{:.2}", v)).collect();
                    format!(" stroke-dasharray=\"{}\"", parts.join(","))
                };
                format!(
                    "stroke=\"{}\" stroke-opacity=\"{:.3}\" stroke-width=\"{:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"{}",
                    svg_hex(st.color),
                    st.color.a,
                    st.width_pt,
                    dash
                )
            }
            None => "stroke=\"none\"".to_string(),
        };
        let _ = writeln!(out, "<path d=\"{}\" {} {}/>", d, fill_str, stroke_str);
    }

    for stamp in &layer.stamped_assets {
        for shape in &stamp.shapes {
            if shape.exterior.len() < 3 {
                continue;
            }
            let Some(fill) = shape.fill else {
                continue;
            };
            let mut d = String::new();
            let mut push_ring = |ring: &[[f64; 2]]| {
                for (i, p) in ring.iter().enumerate() {
                    let px = ox + (stamp.x_pt + p[0] * stamp.width_pt) as f32;
                    let py = page_h - (oy + (stamp.y_pt + p[1] * stamp.height_pt) as f32);
                    let cmd = ["L", "M"][usize::from(i == 0)];
                    let _ = write!(d, "{}{:.2} {:.2} ", cmd, px, py);
                }
                d.push_str("Z ");
            };
            push_ring(&shape.exterior);
            for h in &shape.holes {
                push_ring(h);
            }
            let _ = writeln!(
                out,
                "<path d=\"{}\" fill=\"{}\" fill-opacity=\"{:.3}\" fill-rule=\"evenodd\"/>",
                d,
                svg_hex(fill),
                fill.a
            );
        }
    }

    if has_clip {
        let _ = writeln!(out, "</g>");
    }
}
