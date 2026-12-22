//! Coalesces contiguous same-style stroke paths inside a 2D overlay layer and stitches
//! connected open polyline segments into maximal chains before RDO curve fitting.

use std::collections::HashMap;

use glam::DVec2 as V;
use mathdraw_core::{FillRule, Overlay2DLayer, OverlayNode, Path2DItem, PathCmd, StrokeStyle};

use super::rdo_fit::{append_fitted_2d, RdoProfile};

const STITCH_GRID: f64 = 16.0;

type Key = (i32, i32);

fn skey(v: V) -> Key {
    ((v.x * STITCH_GRID).round() as i32, (v.y * STITCH_GRID).round() as i32)
}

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

fn extract_polylines(cmds: &[PathCmd], polys: &mut Vec<Vec<V>>, passthrough: &mut Vec<PathCmd>) {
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
                    polys.push(std::mem::take(&mut cur));
                } else {
                    cur.clear();
                }
                cur.push(V::new(x, y));
            }
            PathCmd::LineTo { x, y } => cur.push(V::new(x, y)),
            PathCmd::Close => {
                if let Some(&first) = cur.first() {
                    cur.push(first);
                }
                if cur.len() >= 2 {
                    polys.push(std::mem::take(&mut cur));
                }
            }
            _ => {}
        }
    }
    if cur.len() >= 2 {
        polys.push(cur);
    }
}

fn extend_chain(chain: &mut Vec<V>, polys: &[Vec<V>], adj: &HashMap<Key, Vec<(usize, bool)>>, used: &mut [bool]) {
    loop {
        let end_k = skey(*chain.last().unwrap());
        let Some(cands) = adj.get(&end_k) else { break };
        let Some(&(idx, is_start)) = cands.iter().find(|&&(i, _)| !used[i]) else { break };
        used[idx] = true;
        if is_start {
            chain.extend_from_slice(&polys[idx][1..]);
        } else {
            chain.extend(polys[idx].iter().rev().skip(1).copied());
        }
    }
}

fn stitch_polylines(polys: Vec<Vec<V>>, rdo: Option<RdoProfile>, out: &mut Vec<PathCmd>) {
    if polys.is_empty() {
        return;
    }
    let mut adj: HashMap<Key, Vec<(usize, bool)>> = HashMap::with_capacity(polys.len() * 2);
    for (i, poly) in polys.iter().enumerate() {
        adj.entry(skey(poly[0])).or_default().push((i, true));
        adj.entry(skey(*poly.last().unwrap())).or_default().push((i, false));
    }
    let mut used = vec![false; polys.len()];
    for i in 0..polys.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut chain = polys[i].clone();
        extend_chain(&mut chain, &polys, &adj, &mut used);
        chain.reverse();
        extend_chain(&mut chain, &polys, &adj, &mut used);
        let closed = chain.len() >= 3 && skey(chain[0]) == skey(*chain.last().unwrap());
        if closed {
            chain.pop();
        }
        emit_chain(out, &chain, closed, rdo);
    }
}

fn emit_chain(out: &mut Vec<PathCmd>, pts: &[V], closed: bool, rdo: Option<RdoProfile>) {
    if pts.len() < 2 {
        return;
    }
    if let Some(prof) = rdo {
        append_fitted_2d(out, pts, closed, prof);
        return;
    }
    out.push(PathCmd::MoveTo { x: pts[0].x, y: pts[0].y });
    for &p in &pts[1..] {
        out.push(PathCmd::LineTo { x: p.x, y: p.y });
    }
    if closed {
        out.push(PathCmd::Close);
    }
}

fn flush_stroke_run(run: &mut Vec<Path2DItem>, rdo: Option<RdoProfile>, out: &mut Vec<OverlayNode>) {
    if run.is_empty() {
        return;
    }
    let mut groups: Vec<(StrokeStyle, Vec<Vec<V>>, Vec<PathCmd>)> = Vec::new();
    for item in run.drain(..) {
        let Some(st) = item.stroke else { continue };
        let pos = groups.iter().position(|(s, ..)| same_stroke(s, &st));
        let idx = match pos {
            Some(i) => i,
            None => {
                groups.push((st, Vec::new(), Vec::new()));
                groups.len() - 1
            }
        };
        let (_, ref mut polys, ref mut pass) = groups[idx];
        extract_polylines(&item.cmds, polys, pass);
    }
    for (style, polys, mut cmds) in groups {
        stitch_polylines(polys, rdo, &mut cmds);
        if !cmds.is_empty() {
            out.push(OverlayNode::Path(Path2DItem {
                cmds,
                fill: None,
                fill_rule: FillRule::NonZero,
                stroke: Some(style),
            }));
        }
    }
}

/// Coalesces contiguous stroke-only paths by style and stitches connected polylines.
/// Preserves exact z-order relative to fills, stamps, tri batches, and nested groups.
pub(super) fn coalesce_layer_strokes(layer: &mut Overlay2DLayer, rdo: Option<RdoProfile>) {
    let nodes = std::mem::take(&mut layer.nodes);
    let mut out = Vec::with_capacity(nodes.len());
    let mut run: Vec<Path2DItem> = Vec::new();
    for node in nodes {
        match node {
            OverlayNode::Path(item) if item.fill.is_none() && item.stroke.is_some() => run.push(item),
            OverlayNode::Group(mut child) => {
                flush_stroke_run(&mut run, rdo, &mut out);
                coalesce_layer_strokes(&mut child, rdo);
                out.push(OverlayNode::Group(child));
            }
            other => {
                flush_stroke_run(&mut run, rdo, &mut out);
                out.push(other);
            }
        }
    }
    flush_stroke_run(&mut run, rdo, &mut out);
    layer.nodes = out;
}
