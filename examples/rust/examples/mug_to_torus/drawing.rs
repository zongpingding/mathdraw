//! Orthographic hidden-line drawing. Depth is affine on each projected
//! triangle, so both line clipping and the wash boundaries stay vector paths.
use crate::surface::Surface;
use glam::DVec3 as P;
use mathdraw_core::{ColorRgba as C, Path2DItem, PathCmd, StrokeStyle};
use std::collections::HashMap;
type Edge = (usize, usize);
type Tri = [usize; 3];
type PtKey = (i64, i64);
const RES: usize = 64;
const TILE: f64 = 16.;
const DEPTH_PT: f64 = 0.00001;
const ELLIPSE_KAPPA: f64 = 0.5522847498307936;
const CHAIN_SNAP: f64 = 1024.;
fn tiles(p: &[P]) -> impl Iterator<Item = usize> {
    let lo = p.iter().copied().reduce(P::min).unwrap() / TILE;
    let hi = p.iter().copied().reduce(P::max).unwrap() / TILE;
    (lo.y as usize..=hi.y as usize).flat_map(move |y| (lo.x as usize..=hi.x as usize).map(move |x| y * RES + x))
}
fn cross(a: P, b: P) -> f64 {
    a.x * b.y - a.y * b.x
}
fn trim(l: &mut f64, h: &mut f64, a: f64, b: f64) -> bool {
    if a < 0. && b < 0. {
        return false;
    }
    if a < 0. {
        *l = l.max(a / (a - b));
    }
    if b < 0. {
        *h = h.min(a / (a - b));
    }
    *l < *h
}
fn occluded(p: P, q: P, [a, b, c]: [P; 3]) -> Option<(f64, f64)> {
    let mut l = 0.;
    let mut h = 1.;
    let n = (b - a).cross(c - a);
    if !trim(&mut l, &mut h, n.dot(a - p) - DEPTH_PT * n.z, n.dot(a - q) - DEPTH_PT * n.z) {
        return None;
    }
    for (u, v) in [(a, b), (b, c), (c, a)] {
        if !trim(&mut l, &mut h, cross(v - u, p - u), cross(v - u, q - u)) {
            return None;
        }
    }
    Some((l, h))
}

pub struct View {
    p: Vec<P>,
    front: Vec<Tri>,
    bins: Vec<Vec<usize>>,
    rim: Vec<Edge>,
}
fn mv(p: P) -> PathCmd {
    PathCmd::MoveTo { x: p.x, y: p.y }
}
fn ln(p: P) -> PathCmd {
    PathCmd::LineTo { x: p.x, y: p.y }
}
fn style(cmds: Vec<PathCmd>, c: C, width: f32) -> Path2DItem {
    Path2DItem { cmds, fill: (width == 0.).then_some(c), stroke: (width > 0.).then(|| StrokeStyle::solid(c, width)) }
}
fn pt_key(p: P) -> PtKey {
    ((p.x * CHAIN_SNAP).round() as i64, (p.y * CHAIN_SNAP).round() as i64)
}
// Simplify a polyline or closed ring with Douglas-Peucker under a screen-space tolerance.
fn append_polyline(path: &mut Vec<PathCmd>, pts: &[P], closed: bool, error_pt: f64) {
    if pts.len() < 2 {
        return;
    }
    let last = pts.len() - 1;
    let mut ranges = vec![(0, last)];
    path.push(mv(pts[0]));
    while let Some((a, b)) = ranges.pop() {
        let start = pts[a].truncate();
        let delta = pts[b].truncate() - start;
        let denom = delta.length_squared().max(f64::EPSILON);
        let distance = |i: usize| {
            let v = pts[i].truncate() - start;
            (v - delta * (v.dot(delta) / denom).clamp(0., 1.)).length_squared()
        };
        let mut best = error_pt * error_pt;
        let mut split = None;
        for i in a + 1..b {
            let d = distance(i);
            if d > best {
                split = Some(i);
                best = d;
            }
        }
        if let Some(i) = split {
            ranges.extend([(i, b), (a, i)]);
        } else if !closed || b < last {
            path.push(ln(pts[b]));
        }
    }
    if closed {
        path.push(PathCmd::Close);
    }
}
fn next_unused(key: PtKey, adj: &HashMap<PtKey, Vec<(usize, bool)>>, used: &[bool]) -> Option<(usize, bool)> {
    adj.get(&key)?.iter().copied().find(|&(idx, _)| !used[idx])
}
fn trace_chain(
    start_seg: usize,
    start_at_a: bool,
    segs: &[(P, P)],
    adj: &HashMap<PtKey, Vec<(usize, bool)>>,
    used: &mut [bool],
) -> (Vec<P>, bool) {
    used[start_seg] = true;
    let (a, b) = segs[start_seg];
    let (first, mut cur) = if start_at_a { (a, b) } else { (b, a) };
    let first_key = pt_key(first);
    let mut chain = vec![first, cur];
    while let Some((idx, is_a)) = next_unused(pt_key(cur), adj, used) {
        used[idx] = true;
        cur = if is_a { segs[idx].1 } else { segs[idx].0 };
        chain.push(cur);
        if pt_key(cur) == first_key {
            return (chain, true);
        }
    }
    (chain, false)
}
// Stitch visible micro-segments into maximal polylines so MoveTo overhead drops sharply.
fn chain_segments(segs: &[(P, P)], error_pt: f64) -> Vec<PathCmd> {
    let mut adj: HashMap<PtKey, Vec<(usize, bool)>> = HashMap::with_capacity(segs.len());
    for (idx, &(a, b)) in segs.iter().enumerate() {
        adj.entry(pt_key(a)).or_default().push((idx, true));
        adj.entry(pt_key(b)).or_default().push((idx, false));
    }
    let mut used = vec![false; segs.len()];
    let mut path = Vec::new();
    for (idx, &(a, b)) in segs.iter().enumerate() {
        if used[idx] {
            continue;
        }
        let deg_a = adj[&pt_key(a)].len();
        let deg_b = adj[&pt_key(b)].len();
        if deg_a != 2 || deg_b != 2 {
            let (chain, closed) = trace_chain(idx, deg_a != 2, segs, &adj, &mut used);
            append_polyline(&mut path, &chain, closed, error_pt);
        }
    }
    for idx in 0..segs.len() {
        if !used[idx] {
            let (chain, closed) = trace_chain(idx, true, segs, &adj, &mut used);
            append_polyline(&mut path, &chain, closed, error_pt);
        }
    }
    path
}
fn ellipse_cmds(cx: f64, cy: f64, rx: f64, ry: f64) -> Vec<PathCmd> {
    let kx = rx * ELLIPSE_KAPPA;
    let ky = ry * ELLIPSE_KAPPA;
    vec![
        PathCmd::MoveTo { x: cx + rx, y: cy },
        PathCmd::CubicTo { x1: cx + rx, y1: cy + ky, x2: cx + kx, y2: cy + ry, x: cx, y: cy + ry },
        PathCmd::CubicTo { x1: cx - kx, y1: cy + ry, x2: cx - rx, y2: cy + ky, x: cx - rx, y: cy },
        PathCmd::CubicTo { x1: cx - rx, y1: cy - ky, x2: cx - kx, y2: cy - ry, x: cx, y: cy - ry },
        PathCmd::CubicTo { x1: cx + kx, y1: cy - ry, x2: cx + rx, y2: cy - ky, x: cx + rx, y: cy },
        PathCmd::Close,
    ]
}
fn shadow(bottom: f64) -> Vec<Path2DItem> {
    let mut items = vec![];
    for j in 0..12 {
        let radius = 210. - j as f64 * 11.;
        let cmds = ellipse_cmds(480., bottom - 13., radius, 0.12 * radius);
        items.push(style(cmds, C::new(0.08, 0.25, 0.31, 0.015), 0.));
    }
    items
}
impl View {
    pub fn new(s: &Surface, p: Vec<P>) -> Self {
        let mut out = Self { p, front: vec![], bins: vec![vec![]; RES * RES], rim: vec![] };
        let mut edges = std::collections::HashSet::new();
        for tri in s.faces.iter().flat_map(|f| [[f[0], f[1], f[2]], [f[2], f[3], f[0]]]) {
            let pts = tri.map(|i| out.p[i]);
            let [a, b, c] = pts;
            if cross(b - a, c - a) <= 0. {
                continue;
            }
            for t in tiles(&pts) {
                out.bins[t].push(out.front.len());
            }
            out.front.push(tri);
            for [i, j] in [[0, 1], [1, 2], [2, 0]] {
                if !edges.remove(&(tri[j], tri[i])) {
                    edges.insert((tri[i], tri[j]));
                }
            }
        }
        out.rim = edges.into_iter().collect();
        out.rim.sort_unstable();
        out
    }
    fn line(&self, a: usize, b: usize, segs: &mut Vec<(P, P)>) {
        let p = self.p[a];
        let q = self.p[b];
        let mut spans = vec![];
        for &i in tiles(&[p, q]).flat_map(|t| &self.bins[t]) {
            let f = self.front[i];
            if f.contains(&a) && f.contains(&b) {
                continue;
            }
            if let Some(interval) = occluded(p, q, f.map(|k| self.p[k])) {
                if interval == (0., 1.) {
                    return;
                }
                spans.push(interval);
            }
        }
        spans.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut start: f64 = 0.;
        for (l, h) in spans.into_iter().chain([(1., 1.)]) {
            if l - start > f64::EPSILON.sqrt() {
                segs.push((p.lerp(q, start), p.lerp(q, l)));
            }
            start = start.max(h);
        }
    }
    // Internal directed edges cancel. For each depth level only the clipped
    // silhouette and triangle/plane intersections survive (nonzero winding).
    fn wash(&self, level: f64, c: C) -> Path2DItem {
        let d: Vec<_> = self.p.iter().map(|p| p.z + 0.42 * (p.y - 360.) - 0.38 * (p.x - 480.) - level).collect();
        let mut nodes = HashMap::new();
        let mut pts = self.p.clone();
        let mut links = vec![];
        let mut cut = |a: usize, b: usize| {
            *nodes.entry((a.min(b), a.max(b))).or_insert_with(|| {
                pts.push(self.p[a].lerp(self.p[b], d[a] / (d[a] - d[b])));
                pts.len() - 1
            })
        };
        for &(a, b) in &self.rim {
            match (d[a] >= 0., d[b] >= 0.) {
                (true, true) => links.push((a, b)),
                (true, false) => links.push((a, cut(a, b))),
                (false, true) => links.push((cut(a, b), b)),
                _ => {}
            }
        }
        for &[a, b, c] in &self.front {
            let mut exit = None;
            let mut enter = None;
            for (i, j) in [(a, b), (b, c), (c, a)] {
                if d[i] >= 0. && d[j] < 0. {
                    exit = Some(cut(i, j));
                }
                if d[i] < 0. && d[j] >= 0. {
                    enter = Some(cut(i, j));
                }
            }
            if let (Some(i), Some(j)) = (exit, enter) {
                links.push((i, j));
            }
        }
        let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
        for &(a, b) in &links {
            next.entry(a).or_default().push(b);
        }
        let mut path = vec![];
        for (a, _) in links {
            if next[&a].is_empty() {
                continue;
            }
            let mut ring = vec![pts[a]];
            let mut i = a;
            loop {
                i = next.get_mut(&i).unwrap().pop().unwrap();
                ring.push(pts[i]);
                if i == a {
                    break;
                }
            }
            append_polyline(&mut path, &ring, true, 0.20);
        }
        style(path, c, 0.)
    }
    pub fn draw(&self, s: &Surface) -> Vec<Path2DItem> {
        let mut items = shadow(self.p.iter().map(|p| p.y).fold(720., f64::min));
        for i in 0..32 {
            let t = i as f32 / 31.;
            let c = C::rgb(0.11 + 0.87 * t, 0.43 + 0.56 * t, 0.58 + 0.37 * t);
            let item = self.wash(if i == 0 { -900. } else { -160. + i as f64 * 14. }, c);
            if !item.cmds.is_empty() {
                items.push(item);
            }
        }
        let mut segs = [vec![], vec![], vec![]];
        for &(a, b, k) in &s.grid {
            self.line(a, b, &mut segs[k]);
        }
        for &(a, b) in &self.rim {
            self.line(a, b, &mut segs[2]);
        }
        let u = chain_segments(&segs[0], 0.10);
        let v = chain_segments(&segs[1], 0.10);
        let r = chain_segments(&segs[2], 0.08);
        items.push(style(u, C::rgb(0.10, 0.41, 0.46), 1.20));
        items.push(style(v, C::rgb(0.055, 0.26, 0.36), 1.25));
        items.push(style(r, C::rgb(0.035, 0.14, 0.22), 2.1));
        items
    }
}
