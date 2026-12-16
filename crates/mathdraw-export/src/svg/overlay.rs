use mathdraw_core::{flatten_cmd_to_pdf_ops, ColorRgba, Overlay2DLayer, PathCmd};
use std::fmt::Write;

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
pub(super) fn emit_layer(
    out: &mut String,
    panel_idx: usize,
    layer_idx: usize,
    layer: &Overlay2DLayer,
    ox: f32,
    oy: f32,
    page_h: f32,
) {
    if layer.clip_cmds.as_deref().is_some_and(|c| c.is_empty()) {
        return;
    }
    let has_clip = layer.clip_cmds.is_some();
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
                    "stroke=\"{}\" stroke-opacity=\"{:.3}\" {} stroke-linecap=\"round\" stroke-linejoin=\"round\"{}",
                    svg_hex(st.color),
                    st.color.a,
                    super::width_attrs(st.width_pt),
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
