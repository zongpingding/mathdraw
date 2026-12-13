use mathdraw_core::{flatten_cmd_to_pdf_ops, Overlay2DLayer, PathCmd, StrokeStyle};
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
pub(super) fn emit_layer<F>(content: &mut Content, layer: &Overlay2DLayer, ox: f32, oy: f32, mut set_alpha: F)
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
