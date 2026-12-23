//! Semantically faithful RDO stroke optimizer for a 2D overlay layer.
//! Never reorders across distinct styles, never reverses path direction, and
//! never merges dashed or semi-transparent strokes (preserving dash phase and alpha compositing).

use glam::DVec2 as V;
use mathdraw_core::{FillRule, Overlay2DLayer, OverlayNode, Path2DItem, PathCmd, StrokeStyle};

use super::rdo_fit::{append_fitted_2d, RdoProfile};

fn same_stroke(a: &StrokeStyle, b: &StrokeStyle) -> bool {
    a.color.r.to_bits() == b.color.r.to_bits()
        && a.color.g.to_bits() == b.color.g.to_bits()
        && a.color.b.to_bits() == b.color.b.to_bits()
        && a.color.a.to_bits() == b.color.a.to_bits()
        && a.width_pt.to_bits() == b.width_pt.to_bits()
        && a.line_join == b.line_join
        && a.line_cap == b.line_cap
        && a.miter_limit.to_bits() == b.miter_limit.to_bits()
        && a.dash_pt.len() == b.dash_pt.len()
        && a.dash_pt.iter().zip(&b.dash_pt).all(|(x, y)| x.to_bits() == y.to_bits())
}

fn is_mergeable_solid_stroke(item: &Path2DItem) -> bool {
    let Some(ref st) = item.stroke else { return false };
    item.fill.is_none() && st.color.a >= 1.0 && st.dash_pt.is_empty() && item.dash_offset_pt == 0.0
}

fn exact_same_point(a: V, b: V) -> bool {
    a.x.to_bits() == b.x.to_bits() && a.y.to_bits() == b.y.to_bits()
}

fn extract_polylines(cmds: &[PathCmd], polys: &mut Vec<(Vec<V>, bool)>, passthrough: &mut Vec<PathCmd>) {
    let has_curves =
        cmds.iter().any(|c| matches!(c, PathCmd::QuadTo { .. } | PathCmd::CubicTo { .. } | PathCmd::ArcTo { .. }));
    if has_curves {
        passthrough.extend(cmds.iter().cloned());
        return;
    }
    let mut cur: Vec<V> = Vec::new();
    for cmd in cmds {
        match *cmd {
            PathCmd::MoveTo { x, y } => {
                if cur.len() >= 2 {
                    polys.push((std::mem::take(&mut cur), false));
                } else {
                    cur.clear();
                }
                cur.push(V::new(x, y));
            }
            PathCmd::LineTo { x, y } => cur.push(V::new(x, y)),
            PathCmd::Close => {
                if cur.len() >= 2 {
                    polys.push((std::mem::take(&mut cur), true));
                } else {
                    cur.clear();
                }
            }
            _ => {}
        }
    }
    if cur.len() >= 2 {
        polys.push((cur, false));
    }
}

fn emit_forward_stitched(polys: Vec<(Vec<V>, bool)>, rdo: RdoProfile, out: &mut Vec<PathCmd>) {
    let mut active: Option<Vec<V>> = None;
    for (pts, closed) in polys {
        if closed {
            if let Some(chain) = active.take() {
                append_fitted_2d(out, &chain, false, rdo);
            }
            append_fitted_2d(out, &pts, true, rdo);
            continue;
        }
        match active.as_mut() {
            Some(chain) if exact_same_point(*chain.last().unwrap(), pts[0]) => {
                chain.extend_from_slice(&pts[1..]);
            }
            Some(_) => {
                let prev = active.take().unwrap();
                append_fitted_2d(out, &prev, false, rdo);
                active = Some(pts);
            }
            None => active = Some(pts),
        }
    }
    if let Some(chain) = active {
        append_fitted_2d(out, &chain, false, rdo);
    }
}

fn flush_adjacent_solid_run(run: &mut Vec<Path2DItem>, rdo: RdoProfile, out: &mut Vec<OverlayNode>) {
    let Some(style) = run.first().and_then(|i| i.stroke.clone()) else {
        run.clear();
        return;
    };
    let mut polys = Vec::new();
    let mut cmds = Vec::new();
    for item in run.drain(..) {
        extract_polylines(&item.cmds, &mut polys, &mut cmds);
    }
    emit_forward_stitched(polys, rdo, &mut cmds);
    if !cmds.is_empty() {
        out.push(OverlayNode::Path(Path2DItem {
            cmds,
            fill: None,
            fill_rule: FillRule::NonZero,
            stroke: Some(style),
            dash_offset_pt: 0.0,
        }));
    }
}

fn fit_single_stroke_item(item: Path2DItem, rdo: RdoProfile) -> Path2DItem {
    let mut polys = Vec::new();
    let mut cmds = Vec::new();
    extract_polylines(&item.cmds, &mut polys, &mut cmds);
    for (pts, closed) in polys {
        append_fitted_2d(&mut cmds, &pts, closed, rdo);
    }
    Path2DItem { cmds, ..item }
}

/// Applies direction-preserving RDO fitting to stroke paths in a 2D overlay layer.
/// Strictly adjacent identical opaque solid strokes may be forward-joined at exact
/// shared endpoints; z-order, dash phase, and translucent stroke separation are preserved.
pub(super) fn coalesce_layer_strokes(layer: &mut Overlay2DLayer, rdo: RdoProfile) {
    let nodes = std::mem::take(&mut layer.nodes);
    let mut out = Vec::with_capacity(nodes.len());
    let mut run: Vec<Path2DItem> = Vec::new();
    for node in nodes {
        match node {
            OverlayNode::Path(item) if is_mergeable_solid_stroke(&item) => {
                let same = run
                    .last()
                    .and_then(|prev| prev.stroke.as_ref())
                    .zip(item.stroke.as_ref())
                    .is_some_and(|(a, b)| same_stroke(a, b));
                if !run.is_empty() && !same {
                    flush_adjacent_solid_run(&mut run, rdo, &mut out);
                }
                run.push(item);
            }
            OverlayNode::Path(item) if item.fill.is_none() && item.stroke.is_some() => {
                flush_adjacent_solid_run(&mut run, rdo, &mut out);
                out.push(OverlayNode::Path(fit_single_stroke_item(item, rdo)));
            }
            OverlayNode::Group(mut child) => {
                flush_adjacent_solid_run(&mut run, rdo, &mut out);
                coalesce_layer_strokes(&mut child, rdo);
                out.push(OverlayNode::Group(child));
            }
            other => {
                flush_adjacent_solid_run(&mut run, rdo, &mut out);
                out.push(other);
            }
        }
    }
    flush_adjacent_solid_run(&mut run, rdo, &mut out);
    layer.nodes = out;
}
