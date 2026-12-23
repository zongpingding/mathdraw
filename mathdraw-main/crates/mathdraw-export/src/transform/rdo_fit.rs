//! Perceptual quantization + Lagrangian RDO (J = D + lambda * R) 2D curve fitter.
//! Models the 2nd-order predictive ZigZag-LEB128 bit cost of MDVA `CAP_PATH_PREDICTIVE`
//! so each smooth span picks the rate-distortion optimal representation (cubic Bezier vs DP polyline).

use glam::DVec2 as V;
use mathdraw_core::tolerance::transform as tol;
use mathdraw_core::PathCmd;
use serde::{Deserialize, Serialize};

use crate::display_list::DisplayPathCmd;

const CORNER_COS: f64 = 0.65;
const CORNER_SPAN: f64 = 4.0;
const DEDUP_DIST_SQ: f64 = 0.16;
const TANGENT_SPAN: f64 = 3.0;
const COORD_SCALE: f64 = 2.0;

/// Perceptual layer profile (analogous to H.264 QP + RDO Lagrange multiplier).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RdoProfile {
    /// Maximum allowed geometric deviation in points.
    pub max_err_pt: f64,
    /// Perceptual coordinate quantization step in points (0 disables quantization).
    pub qp_pt: f64,
    /// Lagrange multiplier weighting estimated encoded bits against squared pt error.
    pub lambda: f64,
}

fn quant(v: V, qp: f64) -> V {
    if qp <= 0.0 {
        return v;
    }
    V::new((v.x / qp).round() * qp, (v.y / qp).round() * qp)
}

fn ln(p: V, qp: f64) -> PathCmd {
    let q = quant(p, qp);
    PathCmd::LineTo { x: q.x, y: q.y }
}

fn cubic(c1: V, c2: V, p3: V, qp: f64) -> PathCmd {
    let (a, b, c) = (quant(c1, qp), quant(c2, qp), quant(p3, qp));
    PathCmd::CubicTo { x1: a.x, y1: a.y, x2: b.x, y2: b.y, x: c.x, y: c.y }
}

fn eval_cubic(p0: V, c1: V, c2: V, p3: V, t: f64) -> V {
    let s = 1.0 - t;
    p0 * (s * s * s) + c1 * (3.0 * s * s * t) + c2 * (3.0 * s * t * t) + p3 * (t * t * t)
}

fn eval_cubic_d1(p0: V, c1: V, c2: V, p3: V, t: f64) -> V {
    let s = 1.0 - t;
    (c1 - p0) * (3.0 * s * s) + (c2 - c1) * (6.0 * s * t) + (p3 - c2) * (3.0 * t * t)
}

fn eval_cubic_d2(p0: V, c1: V, c2: V, p3: V, t: f64) -> V {
    let s = 1.0 - t;
    (c2 - c1 * 2.0 + p0) * (6.0 * s) + (p3 - c2 * 2.0 + c1) * (6.0 * t)
}

fn residual_bits(r: i32) -> f64 {
    let zz = ((r << 1) ^ (r >> 31)) as u32;
    1.5 + (32 - (zz + 1).leading_zeros()) as f64
}

fn to_q(v: V, qp: f64) -> (i32, i32) {
    let q = quant(v, qp);
    ((q.x * COORD_SCALE).round() as i32, (q.y * COORD_SCALE).round() as i32)
}

fn estimate_line_bits(dp: &[V], qp: f64) -> f64 {
    let mut bits = 0.0;
    let (mut cx, mut cy) = to_q(dp[0], qp);
    let (mut pdx, mut pdy) = (0i32, 0i32);
    for &p in &dp[1..] {
        let (qx, qy) = to_q(p, qp);
        let (dx, dy) = (qx - cx, qy - cy);
        bits += 2.0 + residual_bits(dx - pdx) + residual_bits(dy - pdy);
        pdx = dx;
        pdy = dy;
        cx = qx;
        cy = qy;
    }
    bits
}

fn estimate_cubic_bits(p0: V, c1: V, c2: V, p3: V, qp: f64) -> f64 {
    let (q0x, q0y) = to_q(p0, qp);
    let (q1x, q1y) = to_q(c1, qp);
    let (q2x, q2y) = to_q(c2, qp);
    let (q3x, q3y) = to_q(p3, qp);
    let (c1x, c1y) = (q1x - q0x, q1y - q0y);
    let (c2x, c2y) = (q2x - q1x, q2y - q1y);
    let (c3x, c3y) = (q3x - q2x, q3y - q2y);
    2.0 + residual_bits(c1x)
        + residual_bits(c1y)
        + residual_bits(c2x - c1x)
        + residual_bits(c2y - c1y)
        + residual_bits(c3x - c2x)
        + residual_bits(c3y - c2y)
}

fn max_line_error(pts: &[V]) -> (f64, usize) {
    let p0 = pts[0];
    let delta = pts[pts.len() - 1] - p0;
    let denom = delta.length_squared().max(f64::EPSILON);
    let mut best = 0.0;
    let mut split = pts.len() / 2;
    for (i, &p) in pts.iter().enumerate().skip(1).take(pts.len() - 2) {
        let v = p - p0;
        let d = (v - delta * (v.dot(delta) / denom).clamp(0.0, 1.0)).length_squared();
        if d > best {
            best = d;
            split = i;
        }
    }
    (best, split)
}

fn dp_simplify_idx(pts: &[V], err_sq: f64) -> Vec<usize> {
    let mut out = vec![0usize];
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (err, split) = max_line_error(&pts[a..=b]);
        if err > err_sq && b - a > 1 {
            stack.extend([(a + split, b), (a, a + split)]);
        } else {
            out.push(b);
        }
    }
    out
}

fn polyline_distortion(pts: &[V], idxs: &[usize], qp: f64) -> f64 {
    let mut sum_sq = 0.0;
    let mut max_sq = 0.0f64;
    for w in idxs.windows(2) {
        let p0 = quant(pts[w[0]], qp);
        let p1 = quant(pts[w[1]], qp);
        let delta = p1 - p0;
        let denom = delta.length_squared().max(f64::EPSILON);
        for &p in &pts[w[0]..=w[1]] {
            let v = p - p0;
            let d = (v - delta * (v.dot(delta) / denom).clamp(0.0, 1.0)).length_squared();
            sum_sq += d;
            max_sq = max_sq.max(d);
        }
    }
    sum_sq / (pts.len().max(1) as f64) + 0.5 * max_sq
}

fn chord_params(pts: &[V]) -> Vec<f64> {
    let mut u = Vec::with_capacity(pts.len());
    u.push(0.0);
    let mut total = 0.0;
    for w in pts.windows(2) {
        total += (w[1] - w[0]).length();
        u.push(total);
    }
    let inv = if total > f64::EPSILON { 1.0 / total } else { 0.0 };
    for x in &mut u {
        *x *= inv;
    }
    u
}

fn start_tangent(pts: &[V]) -> V {
    let p0 = pts[0];
    for &p in &pts[1..] {
        let d = p - p0;
        if d.length_squared() >= TANGENT_SPAN * TANGENT_SPAN {
            return d.normalize();
        }
    }
    (pts[pts.len() - 1] - p0).normalize_or_zero()
}

fn end_tangent(pts: &[V]) -> V {
    let p3 = pts[pts.len() - 1];
    for &p in pts[..pts.len() - 1].iter().rev() {
        let d = p - p3;
        if d.length_squared() >= TANGENT_SPAN * TANGENT_SPAN {
            return d.normalize();
        }
    }
    (pts[0] - p3).normalize_or_zero()
}

fn solve_cubic(pts: &[V], u: &[f64], t1: V, t2: V) -> (V, V) {
    let (p0, p3) = (pts[0], pts[pts.len() - 1]);
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (&p, &t) in pts.iter().zip(u) {
        let s = 1.0 - t;
        let (b0, b1, b2, b3) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
        let (a1, a2) = (t1 * b1, t2 * b2);
        c00 += a1.dot(a1);
        c01 += a1.dot(a2);
        c11 += a2.dot(a2);
        let rhs = p - (p0 * (b0 + b1) + p3 * (b2 + b3));
        x0 += a1.dot(rhs);
        x1 += a2.dot(rhs);
    }
    let det = c00 * c11 - c01 * c01;
    let fallback = p0.distance(p3) / 3.0;
    let (a1, a2) = if det.abs() > tol::RDO_CHORD_LEN_SQ_MIN {
        let s1 = (c11 * x0 - c01 * x1) / det;
        let s2 = (c00 * x1 - c01 * x0) / det;
        if s1 > tol::RDO_TANGENT_LEN_MIN && s2 > tol::RDO_TANGENT_LEN_MIN {
            (s1, s2)
        } else {
            (fallback, fallback)
        }
    } else {
        (fallback, fallback)
    };
    (p0 + t1 * a1, p3 + t2 * a2)
}

fn reparameterize(pts: &[V], u: &mut [f64], p0: V, c1: V, c2: V, p3: V) {
    for i in 1..pts.len() - 1 {
        let t = u[i];
        let q = eval_cubic(p0, c1, c2, p3, t) - pts[i];
        let q1 = eval_cubic_d1(p0, c1, c2, p3, t);
        let q2 = eval_cubic_d2(p0, c1, c2, p3, t);
        let denom = q1.dot(q1) + q.dot(q2);
        if denom.abs() > tol::RDO_CHORD_LEN_SQ_MIN {
            u[i] = (t - q.dot(q1) / denom).clamp(0.0, 1.0);
        }
    }
}

fn cubic_error_stats(pts: &[V], u: &[f64], p0: V, c1: V, c2: V, p3: V) -> (f64, f64, usize) {
    let mut best = 0.0;
    let mut sum = 0.0;
    let mut split = pts.len() / 2;
    for i in 1..pts.len() - 1 {
        let d = (pts[i] - eval_cubic(p0, c1, c2, p3, u[i])).length_squared();
        sum += d;
        if d > best {
            best = d;
            split = i;
        }
    }
    (best, sum / (pts.len().max(1) as f64) + 0.5 * best, split)
}

fn fit_cubic_rdo(slice: &[V], err_sq: f64, qp: f64) -> Result<(V, V, f64), usize> {
    let mut u = chord_params(slice);
    let (t1, t2) = (start_tangent(slice), end_tangent(slice));
    let (p0, p3) = (slice[0], slice[slice.len() - 1]);
    let mut c = solve_cubic(slice, &u, t1, t2);
    let (mut best, mut dist, mut split) = cubic_error_stats(slice, &u, p0, c.0, c.1, p3);
    if best > err_sq && best < err_sq * 256.0 {
        for _ in 0..6 {
            reparameterize(slice, &mut u, p0, c.0, c.1, p3);
            c = solve_cubic(slice, &u, t1, t2);
            let next = cubic_error_stats(slice, &u, p0, c.0, c.1, p3);
            best = next.0;
            dist = next.1;
            split = next.2;
            if best <= err_sq {
                break;
            }
        }
    }
    if best <= err_sq {
        let (qp0, qc1, qc2, qp3) = (quant(p0, qp), quant(c.0, qp), quant(c.1, qp), quant(p3, qp));
        let (q_max, q_dist, _) = cubic_error_stats(slice, &u, qp0, qc1, qc2, qp3);
        if q_max <= err_sq * 1.44 {
            return Ok((c.0, c.1, q_dist.min(dist + 0.25 * qp * qp)));
        }
    }
    Err(split)
}

fn emit_dp(out: &mut Vec<PathCmd>, dp_pts: &[V], qp: f64) {
    for &p in &dp_pts[1..] {
        out.push(ln(p, qp));
    }
}

fn fit_smooth_span(out: &mut Vec<PathCmd>, pts: &[V], prof: RdoProfile) {
    let err_sq = prof.max_err_pt * prof.max_err_pt;
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let slice = &pts[a..=b];
        if slice.len() <= 2 {
            out.push(ln(slice[slice.len() - 1], prof.qp_pt));
            continue;
        }
        let dp_idx = dp_simplify_idx(slice, err_sq);
        let dp_pts: Vec<V> = dp_idx.iter().map(|&i| slice[i]).collect();
        if dp_pts.len() <= 3 {
            emit_dp(out, &dp_pts, prof.qp_pt);
            continue;
        }
        let j_line =
            polyline_distortion(slice, &dp_idx, prof.qp_pt) + prof.lambda * estimate_line_bits(&dp_pts, prof.qp_pt);
        match fit_cubic_rdo(slice, err_sq, prof.qp_pt) {
            Ok((c1, c2, d_cubic)) => {
                let r_cubic = estimate_cubic_bits(slice[0], c1, c2, slice[slice.len() - 1], prof.qp_pt);
                if d_cubic + prof.lambda * r_cubic <= j_line {
                    out.push(cubic(c1, c2, slice[slice.len() - 1], prof.qp_pt));
                } else {
                    emit_dp(out, &dp_pts, prof.qp_pt);
                }
            }
            Err(_) if dp_pts.len() <= 5 => emit_dp(out, &dp_pts, prof.qp_pt),
            Err(split) => stack.extend([(a + split, b), (a, a + split)]),
        }
    }
}

fn clean_points(pts: &[V], closed: bool) -> Vec<V> {
    let mut out = Vec::with_capacity(pts.len());
    for &v in pts {
        if out.last().is_none_or(|&prev: &V| (v - prev).length_squared() >= DEDUP_DIST_SQ) {
            out.push(v);
        }
    }
    let end = pts[pts.len() - 1];
    if closed {
        if out.len() >= 2 && (*out.last().unwrap() - out[0]).length_squared() < DEDUP_DIST_SQ {
            out.pop();
        }
        if !out.is_empty() {
            out.push(out[0]);
        }
    } else if out.last().is_some_and(|&prev| (end - prev).length_squared() > f64::EPSILON) {
        out.push(end);
    }
    out
}

fn chord_dir(pts: &[V], idx: usize, step: isize) -> V {
    let p = pts[idx];
    let mut j = idx as isize + step;
    let mut last = p;
    while j >= 0 && (j as usize) < pts.len() {
        let q = pts[j as usize];
        last = q;
        let d = q - p;
        if d.length_squared() >= CORNER_SPAN * CORNER_SPAN {
            return d.normalize();
        }
        j += step;
    }
    (last - p).normalize_or_zero()
}

fn find_corners(pts: &[V]) -> Vec<usize> {
    let mut corners = vec![0];
    let mut last_corner = 0usize;
    for i in 1..pts.len() - 1 {
        if (pts[i] - pts[last_corner]).length_squared() < CORNER_SPAN * CORNER_SPAN {
            continue;
        }
        let d_in = -chord_dir(pts, i, -1);
        let d_out = chord_dir(pts, i, 1);
        if d_in.dot(d_out) < CORNER_COS {
            corners.push(i);
            last_corner = i;
        }
    }
    corners.push(pts.len() - 1);
    corners
}

/// Computes unsigned polygon area of a closed 2D ring (first == last or open).
pub fn ring_area_2d(pts: &[V]) -> f64 {
    if pts.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for w in pts.windows(2) {
        sum += w[0].x * w[1].y - w[1].x * w[0].y;
    }
    let last = pts[pts.len() - 1];
    let first = pts[0];
    if (last - first).length_squared() > f64::EPSILON {
        sum += last.x * first.y - first.x * last.y;
    }
    0.5 * sum.abs()
}

/// Appends a 2D polyline or closed ring fitted with perceptual quantization + Lagrangian RDO.
pub fn append_fitted_2d(path: &mut Vec<PathCmd>, pts: &[V], closed: bool, prof: RdoProfile) {
    if pts.len() < 2 {
        return;
    }
    let v = clean_points(pts, closed);
    if v.len() < 2 {
        return;
    }
    let corners = find_corners(&v);
    let q0 = quant(v[0], prof.qp_pt);
    path.push(PathCmd::MoveTo { x: q0.x, y: q0.y });
    if closed && corners.len() == 2 && v.len() > 4 {
        let mid = v.len() / 2;
        fit_smooth_span(path, &v[..=mid], prof);
        fit_smooth_span(path, &v[mid..], prof);
    } else {
        for w in corners.windows(2) {
            fit_smooth_span(path, &v[w[0]..=w[1]], prof);
        }
    }
    if closed {
        path.push(PathCmd::Close);
    }
}

/// Converts top-left display path commands back to bottom-left panel `PathCmd` with optional RDO fitting.
pub fn convert_display_path(cmds: &[DisplayPathCmd], page_h: f64, rdo: Option<RdoProfile>) -> Vec<PathCmd> {
    let Some(prof) = rdo else {
        return cmds
            .iter()
            .map(|&c| match c {
                DisplayPathCmd::MoveTo(x, y) => PathCmd::MoveTo { x, y: page_h - y },
                DisplayPathCmd::LineTo(x, y) => PathCmd::LineTo { x, y: page_h - y },
                DisplayPathCmd::CubicTo(x1, y1, x2, y2, x, y) => {
                    PathCmd::CubicTo { x1, y1: page_h - y1, x2, y2: page_h - y2, x, y: page_h - y }
                }
                DisplayPathCmd::Close => PathCmd::Close,
            })
            .collect();
    };
    let mut out = Vec::new();
    let mut cur: Vec<V> = Vec::new();
    for &c in cmds {
        match c {
            DisplayPathCmd::MoveTo(x, y) => {
                if cur.len() >= 2 {
                    append_fitted_2d(&mut out, &cur, false, prof);
                }
                cur.clear();
                cur.push(V::new(x, page_h - y));
            }
            DisplayPathCmd::LineTo(x, y) => cur.push(V::new(x, page_h - y)),
            DisplayPathCmd::CubicTo(x1, y1, x2, y2, x, y) => {
                let p0 = cur.last().copied().unwrap_or(V::ZERO);
                let c1 = V::new(x1, page_h - y1);
                let c2 = V::new(x2, page_h - y2);
                let p3 = V::new(x, page_h - y);
                for k in 1..=8 {
                    cur.push(eval_cubic(p0, c1, c2, p3, k as f64 / 8.0));
                }
            }
            DisplayPathCmd::Close => {
                if cur.len() >= 2 {
                    append_fitted_2d(&mut out, &cur, true, prof);
                }
                cur.clear();
            }
        }
    }
    if cur.len() >= 2 {
        append_fitted_2d(&mut out, &cur, false, prof);
    }
    out
}
