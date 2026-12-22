//! Iso-band contour extraction (`TriIsoBands`) and iso-line extraction (`TriContourLines`)
//! over HLR-resolved 2D `DisplayTri` batches, with 1D RGB PCA safety guard and RDO curve fitting.

use std::collections::HashMap;

use glam::DVec2 as V;
use mathdraw_core::tolerance::transform as tol;
use mathdraw_core::{ColorRgba, FillRule, OverlayNode, Path2DItem, PathCmd, StrokeStyle};
use serde::{Deserialize, Serialize};

use super::rdo_fit::{append_fitted_2d, ring_area_2d, RdoProfile};

const EDGE_GRID: f64 = 32.0;

/// Scalar projection axis used to convert RGB vertex colors into a 1D field.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum ScalarChannel {
    /// 1D RGB PCA axis; falls back to raw `TriBatch` if principal variance ratio < `min_variance_ratio`.
    AutoPca { min_variance_ratio: f64 },
    /// Rec.709 luminance (`0.2126 R + 0.7152 G + 0.0722 B`).
    Luminance,
    /// HSV hue in `[0, 1)`.
    Hue,
}

/// Configuration for `TriVectorizeMode::IsoBands`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct IsoBandSpec {
    pub bands: usize,
    pub gamma: f64,
    pub channel: ScalarChannel,
    pub min_area_pt2: f64,
    pub rdo: RdoProfile,
}

/// Configuration for `TriVectorizeMode::ContourLines`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ContourSpec {
    pub levels: usize,
    pub gamma: f64,
    pub channel: ScalarChannel,
    pub stroke: StrokeStyle,
    #[serde(default)]
    pub base_fill: Option<ColorRgba>,
    #[serde(default)]
    pub rdo: Option<RdoProfile>,
}

/// Oriented panel-space triangle with extracted per-vertex scalar in `[0, 1]`.
struct ScalarTri {
    p: [V; 3],
    s: [f64; 3],
    c: [ColorRgba; 3],
    s_min: f64,
    s_max: f64,
}

type Key = (i32, i32);

fn qkey(v: V) -> Key {
    ((v.x * EDGE_GRID).round() as i32, (v.y * EDGE_GRID).round() as i32)
}

fn luminance(c: ColorRgba) -> f64 {
    0.2126 * f64::from(c.r) + 0.7152 * f64::from(c.g) + 0.0722 * f64::from(c.b)
}

fn rgb_hue(c: ColorRgba) -> f64 {
    let (r, g, b) = (f64::from(c.r), f64::from(c.g), f64::from(c.b));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    if d < tol::RGB_CHROMA_MIN {
        return 0.0;
    }
    let h = if (max - r).abs() < tol::RGB_CHANNEL_TIE_EPS {
        ((g - b) / d) % 6.0
    } else if (max - g).abs() < tol::RGB_CHANNEL_TIE_EPS {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0).rem_euclid(1.0)
}

fn pca_axis(tris: &[([V; 3], [ColorRgba; 3])], min_ratio: f64) -> Option<([f64; 3], [f64; 3])> {
    let n = (tris.len() * 3) as f64;
    if n < 3.0 {
        return None;
    }
    let mut mean = [0.0; 3];
    for (_, cols) in tris {
        for c in cols {
            mean[0] += f64::from(c.r);
            mean[1] += f64::from(c.g);
            mean[2] += f64::from(c.b);
        }
    }
    mean = [mean[0] / n, mean[1] / n, mean[2] / n];

    let mut cov = [[0.0; 3]; 3];
    for (_, cols) in tris {
        for c in cols {
            let d = [f64::from(c.r) - mean[0], f64::from(c.g) - mean[1], f64::from(c.b) - mean[2]];
            cov[0][0] += d[0] * d[0];
            cov[0][1] += d[0] * d[1];
            cov[0][2] += d[0] * d[2];
            cov[1][0] += d[1] * d[0];
            cov[1][1] += d[1] * d[1];
            cov[1][2] += d[1] * d[2];
            cov[2][0] += d[2] * d[0];
            cov[2][1] += d[2] * d[1];
            cov[2][2] += d[2] * d[2];
        }
    }
    let trace = cov[0][0] + cov[1][1] + cov[2][2];
    if trace < tol::PCA_TRACE_MIN {
        return Some((mean, [0.2126, 0.7152, 0.0722]));
    }
    let mut v = [0.57735, 0.57735, 0.57735];
    let mut lambda = 0.0;
    for _ in 0..16 {
        let mv = [
            cov[0][0] * v[0] + cov[0][1] * v[1] + cov[0][2] * v[2],
            cov[1][0] * v[0] + cov[1][1] * v[1] + cov[1][2] * v[2],
            cov[2][0] * v[0] + cov[2][1] * v[1] + cov[2][2] * v[2],
        ];
        let norm = (mv[0] * mv[0] + mv[1] * mv[1] + mv[2] * mv[2]).sqrt();
        if norm < tol::PCA_NORM_MIN {
            break;
        }
        v = [mv[0] / norm, mv[1] / norm, mv[2] / norm];
        lambda = norm;
    }
    if lambda / trace < min_ratio {
        return None;
    }
    if v[0] * 0.2126 + v[1] * 0.7152 + v[2] * 0.0722 < 0.0 {
        v = [-v[0], -v[1], -v[2]];
    }
    Some((mean, v))
}

fn build_scalar_tris(tris: &[([V; 3], [ColorRgba; 3])], channel: ScalarChannel) -> Option<Vec<ScalarTri>> {
    let pca = match channel {
        ScalarChannel::AutoPca { min_variance_ratio } => Some(pca_axis(tris, min_variance_ratio)?),
        _ => None,
    };
    let mut raw = Vec::with_capacity(tris.len());
    let (mut gmin, mut gmax) = (f64::INFINITY, f64::NEG_INFINITY);
    for &(pts, cols) in tris {
        let area2 = (pts[1] - pts[0]).perp_dot(pts[2] - pts[0]);
        if area2.abs() < tol::SCALAR_SPAN_MIN {
            continue;
        }
        let (p, c) = if area2 > 0.0 { (pts, cols) } else { ([pts[0], pts[2], pts[1]], [cols[0], cols[2], cols[1]]) };
        let s = c.map(|col| match channel {
            ScalarChannel::AutoPca { .. } => {
                let (m, ax) = pca.unwrap();
                (f64::from(col.r) - m[0]) * ax[0]
                    + (f64::from(col.g) - m[1]) * ax[1]
                    + (f64::from(col.b) - m[2]) * ax[2]
            }
            ScalarChannel::Luminance => luminance(col),
            ScalarChannel::Hue => rgb_hue(col),
        });
        for &sv in &s {
            gmin = gmin.min(sv);
            gmax = gmax.max(sv);
        }
        raw.push((p, s, c));
    }
    let span = gmax - gmin;
    let inv = if span > tol::ISO_WEIGHT_MIN { 1.0 / span } else { 0.0 };
    let out = raw
        .into_iter()
        .map(|(p, s, c)| {
            let sn = s.map(|v| ((v - gmin) * inv).clamp(0.0, 1.0));
            let s_min = sn[0].min(sn[1]).min(sn[2]);
            let s_max = sn[0].max(sn[1]).max(sn[2]);
            ScalarTri { p, s: sn, c, s_min, s_max }
        })
        .collect();
    Some(out)
}

fn add_directed_edge(edges: &mut HashMap<(Key, Key), (i32, V, V)>, a: V, b: V) {
    let (ka, kb) = (qkey(a), qkey(b));
    if ka == kb {
        return;
    }
    if let Some(rev) = edges.get_mut(&(kb, ka)) {
        rev.0 -= 1;
        if rev.0 == 0 {
            edges.remove(&(kb, ka));
        }
        return;
    }
    edges.entry((ka, kb)).and_modify(|e| e.0 += 1).or_insert((1, a, b));
}

fn lerp_iso(p0: V, p1: V, s0: f64, s1: f64, level: f64) -> V {
    let (a, b, sa, sb) = if (p0.x, p0.y) <= (p1.x, p1.y) { (p0, p1, s0, s1) } else { (p1, p0, s1, s0) };
    let d = sb - sa;
    let t = if d.abs() > tol::ISO_STEP_EPS { ((level - sa) / d).clamp(0.0, 1.0) } else { 0.5 };
    a + (b - a) * t
}

fn clip_tri_above(tri: &ScalarTri, level: f64, edges: &mut HashMap<(Key, Key), (i32, V, V)>) {
    if tri.s_max < level {
        return;
    }
    if tri.s_min >= level {
        add_directed_edge(edges, tri.p[0], tri.p[1]);
        add_directed_edge(edges, tri.p[1], tri.p[2]);
        add_directed_edge(edges, tri.p[2], tri.p[0]);
        return;
    }
    let mut poly = [V::ZERO; 4];
    let mut len = 0usize;
    for i in 0..3 {
        let j = (i + 1) % 3;
        let (in_i, in_j) = (tri.s[i] >= level, tri.s[j] >= level);
        if in_i {
            poly[len] = tri.p[i];
            len += 1;
        }
        if in_i != in_j {
            poly[len] = lerp_iso(tri.p[i], tri.p[j], tri.s[i], tri.s[j], level);
            len += 1;
        }
    }
    for i in 0..len {
        add_directed_edge(edges, poly[i], poly[(i + 1) % len]);
    }
}

fn chain_closed_loops(edges: HashMap<(Key, Key), (i32, V, V)>) -> Vec<Vec<V>> {
    let mut adj: HashMap<Key, Vec<(Key, V, V)>> = HashMap::new();
    for ((ka, kb), (cnt, a, b)) in edges {
        let entry = adj.entry(ka).or_default();
        for _ in 0..cnt.max(0) {
            entry.push((kb, a, b));
        }
    }
    let mut keys: Vec<Key> = adj.keys().copied().collect();
    keys.sort_unstable();
    let mut loops = Vec::new();
    for start in keys {
        while let Some((mut next, a, b)) = adj.get_mut(&start).and_then(Vec::pop) {
            let mut ring = vec![a, b];
            let mut cur = next;
            while cur != start {
                let Some((nk, _, nb)) = adj.get_mut(&cur).and_then(Vec::pop) else { break };
                ring.push(nb);
                next = nk;
                cur = next;
            }
            if ring.len() >= 3 {
                loops.push(ring);
            }
        }
    }
    loops
}

fn band_color(tris: &[ScalarTri], lo: f64, hi: f64) -> ColorRgba {
    let mid = 0.5 * (lo + hi.min(1.0));
    let bw = (hi - lo).max(0.04);
    let inv_bw = 1.0 / bw;
    let (mut sr, mut sg, mut sb, mut sa, mut wsum) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for t in tris {
        let area = (t.p[1] - t.p[0]).perp_dot(t.p[2] - t.p[0]).abs().max(tol::ISO_BOUNDARY_EPS);
        for k in 0..3 {
            let z = (t.s[k] - mid) * inv_bw;
            let w = area * (-0.5 * z * z).exp();
            let c = t.c[k];
            sr += w * f64::from(c.r);
            sg += w * f64::from(c.g);
            sb += w * f64::from(c.b);
            sa += w * f64::from(c.a);
            wsum += w;
        }
    }
    if wsum <= tol::ISO_WEIGHT_MIN {
        return tris[0].c[0];
    }
    ColorRgba::new((sr / wsum) as f32, (sg / wsum) as f32, (sb / wsum) as f32, (sa / wsum) as f32)
}

/// Extracts nested superlevel iso-band contours fitted with RDO Beziers.
/// Returns `None` when `AutoPca` rejects the batch so callers fall back losslessly to `TriBatch`.
pub fn vectorize_iso_bands(tris: &[([V; 3], [ColorRgba; 3])], spec: &IsoBandSpec) -> Option<Vec<OverlayNode>> {
    if tris.is_empty() || spec.bands == 0 {
        return Some(Vec::new());
    }
    let visible = super::vis2d::clip_visible_tris(tris);
    let stri = build_scalar_tris(&visible, spec.channel)?;
    if stri.is_empty() {
        return Some(Vec::new());
    }
    let bands = spec.bands.max(1);
    let gamma = spec.gamma.max(0.05);
    let mut nodes = Vec::with_capacity(bands);
    let levels: Vec<f64> = (0..=bands).map(|k| (k as f64 / bands as f64).powf(gamma)).collect();

    for k in 0..bands {
        let level = levels[k];
        let mut edges = HashMap::new();
        for t in &stri {
            clip_tri_above(t, level, &mut edges);
        }
        let loops = chain_closed_loops(edges);
        let mut cmds = Vec::new();
        for ring in &loops {
            if ring_area_2d(ring) < spec.min_area_pt2 {
                continue;
            }
            append_fitted_2d(&mut cmds, ring, true, spec.rdo);
        }
        if cmds.is_empty() {
            continue;
        }
        let hi = if k + 1 == bands { 1.01 } else { levels[k + 1] };
        let col = band_color(&stri, level, hi);
        nodes.push(OverlayNode::Path(Path2DItem { cmds, fill: Some(col), fill_rule: FillRule::NonZero, stroke: None }));
    }
    Some(nodes)
}

fn tri_iso_segment(t: &ScalarTri, level: f64) -> Option<(V, V)> {
    if t.s_min >= level || t.s_max < level {
        return None;
    }
    let mut pts = [V::ZERO; 2];
    let mut n = 0usize;
    for i in 0..3 {
        let j = (i + 1) % 3;
        if (t.s[i] >= level) != (t.s[j] >= level) && n < 2 {
            pts[n] = lerp_iso(t.p[i], t.p[j], t.s[i], t.s[j], level);
            n += 1;
        }
    }
    (n == 2 && qkey(pts[0]) != qkey(pts[1])).then_some((pts[0], pts[1]))
}

fn chain_polylines(segs: Vec<(V, V)>) -> Vec<(Vec<V>, bool)> {
    let mut adj: HashMap<Key, Vec<(usize, Key, V, V)>> = HashMap::new();
    for (idx, &(a, b)) in segs.iter().enumerate() {
        let (ka, kb) = (qkey(a), qkey(b));
        adj.entry(ka).or_default().push((idx, kb, a, b));
        adj.entry(kb).or_default().push((idx, ka, b, a));
    }
    let mut used = vec![false; segs.len()];
    let mut out = Vec::new();
    for start in 0..segs.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let (a, b) = segs[start];
        let mut chain = vec![a, b];
        extend_end(&mut chain, &adj, &mut used);
        chain.reverse();
        extend_end(&mut chain, &adj, &mut used);
        let closed = chain.len() >= 3 && qkey(chain[0]) == qkey(*chain.last().unwrap());
        out.push((chain, closed));
    }
    out
}

fn extend_end(chain: &mut Vec<V>, adj: &HashMap<Key, Vec<(usize, Key, V, V)>>, used: &mut [bool]) {
    loop {
        let k = qkey(*chain.last().unwrap());
        let Some(cands) = adj.get(&k) else { break };
        let Some(&(idx, _, _, nb)) = cands.iter().find(|&&(i, ..)| !used[i]) else { break };
        used[idx] = true;
        chain.push(nb);
    }
}

/// Extracts interior iso-contour polylines (plus optional silhouette base fill).
/// Returns `None` when `AutoPca` rejects the batch so callers fall back losslessly to `TriBatch`.
pub fn vectorize_contour_lines(tris: &[([V; 3], [ColorRgba; 3])], spec: &ContourSpec) -> Option<Vec<OverlayNode>> {
    if tris.is_empty() {
        return Some(Vec::new());
    }
    let visible = super::vis2d::clip_visible_tris(tris);
    let stri = build_scalar_tris(&visible, spec.channel)?;
    if stri.is_empty() {
        return Some(Vec::new());
    }
    let mut nodes = Vec::new();
    if let Some(fill) = spec.base_fill {
        let mut edges = HashMap::new();
        for t in &stri {
            clip_tri_above(t, 0.0, &mut edges);
        }
        let mut cmds = Vec::new();
        for ring in chain_closed_loops(edges) {
            append_poly_cmds(&mut cmds, &ring, true, spec.rdo);
        }
        if !cmds.is_empty() {
            nodes.push(OverlayNode::Path(Path2DItem {
                cmds,
                fill: Some(fill),
                fill_rule: FillRule::NonZero,
                stroke: None,
            }));
        }
    }
    let levels = spec.levels.max(1);
    let gamma = spec.gamma.max(0.05);
    let mut stroke_cmds = Vec::new();
    for k in 1..levels {
        let lv = (k as f64 / levels as f64).powf(gamma);
        let segs: Vec<(V, V)> = stri.iter().filter_map(|t| tri_iso_segment(t, lv)).collect();
        for (pts, closed) in chain_polylines(segs) {
            append_poly_cmds(&mut stroke_cmds, &pts, closed, spec.rdo);
        }
    }
    if !stroke_cmds.is_empty() {
        nodes.push(OverlayNode::Path(Path2DItem {
            cmds: stroke_cmds,
            fill: None,
            fill_rule: FillRule::NonZero,
            stroke: Some(spec.stroke.clone()),
        }));
    }
    Some(nodes)
}

fn append_poly_cmds(out: &mut Vec<PathCmd>, pts: &[V], closed: bool, rdo: Option<RdoProfile>) {
    if let Some(prof) = rdo {
        append_fitted_2d(out, pts, closed, prof);
        return;
    }
    if pts.len() < 2 {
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
