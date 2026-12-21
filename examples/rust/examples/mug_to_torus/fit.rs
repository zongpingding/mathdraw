//! Hybrid polyline / cubic Bezier fitter: uses Schneider cubic Beziers when a
//! smooth span replaces enough polyline vertices to beat I32PlanarDelta LineTo cost,
//! and falls back to Douglas-Peucker LineTo segments on short spans.
use glam::{DVec2 as V, DVec3 as P};
use mathdraw_core::PathCmd;

const CORNER_COS: f64 = 0.65;
const CORNER_SPAN: f64 = 4.0;
const DEDUP_DIST_SQ: f64 = 0.16;
const TANGENT_SPAN: f64 = 3.0;
const MIN_DP_FOR_CUBIC: usize = 5;

fn ln(p: V) -> PathCmd {
    PathCmd::LineTo { x: p.x, y: p.y }
}

fn cubic(c1: V, c2: V, p3: V) -> PathCmd {
    PathCmd::CubicTo { x1: c1.x, y1: c1.y, x2: c2.x, y2: c2.y, x: p3.x, y: p3.y }
}

fn eval_cubic(p0: V, c1: V, c2: V, p3: V, t: f64) -> V {
    let s = 1. - t;
    p0 * (s * s * s) + c1 * (3. * s * s * t) + c2 * (3. * s * t * t) + p3 * (t * t * t)
}

fn eval_cubic_d1(p0: V, c1: V, c2: V, p3: V, t: f64) -> V {
    let s = 1. - t;
    (c1 - p0) * (3. * s * s) + (c2 - c1) * (6. * s * t) + (p3 - c2) * (3. * t * t)
}

fn eval_cubic_d2(p0: V, c1: V, c2: V, p3: V, t: f64) -> V {
    let s = 1. - t;
    (c2 - c1 * 2. + p0) * (6. * s) + (p3 - c2 * 2. + c1) * (6. * t)
}

fn max_line_error(pts: &[V]) -> (f64, usize) {
    let p0 = pts[0];
    let delta = pts[pts.len() - 1] - p0;
    let denom = delta.length_squared().max(f64::EPSILON);
    let mut best = 0.;
    let mut split = pts.len() / 2;
    for (i, &p) in pts.iter().enumerate().skip(1).take(pts.len() - 2) {
        let v = p - p0;
        let d = (v - delta * (v.dot(delta) / denom).clamp(0., 1.)).length_squared();
        if d > best {
            best = d;
            split = i;
        }
    }
    (best, split)
}

fn dp_simplify(pts: &[V], err_sq: f64) -> Vec<V> {
    let mut out = vec![pts[0]];
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (err, split) = max_line_error(&pts[a..=b]);
        if err > err_sq && b - a > 1 {
            stack.extend([(a + split, b), (a, a + split)]);
        } else {
            out.push(pts[b]);
        }
    }
    out
}

fn chord_params(pts: &[V]) -> Vec<f64> {
    let mut u = Vec::with_capacity(pts.len());
    u.push(0.);
    let mut total = 0.;
    for w in pts.windows(2) {
        total += (w[1] - w[0]).length();
        u.push(total);
    }
    let inv = if total > f64::EPSILON { 1. / total } else { 0. };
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
    let p0 = pts[0];
    let p3 = pts[pts.len() - 1];
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0., 0., 0., 0., 0.);
    for (&p, &t) in pts.iter().zip(u) {
        let s = 1. - t;
        let b0 = s * s * s;
        let b1 = 3. * s * s * t;
        let b2 = 3. * s * t * t;
        let b3 = t * t * t;
        let a1 = t1 * b1;
        let a2 = t2 * b2;
        c00 += a1.dot(a1);
        c01 += a1.dot(a2);
        c11 += a2.dot(a2);
        let rhs = p - (p0 * (b0 + b1) + p3 * (b2 + b3));
        x0 += a1.dot(rhs);
        x1 += a2.dot(rhs);
    }
    let det = c00 * c11 - c01 * c01;
    let fallback = p0.distance(p3) / 3.;
    let (alpha1, alpha2) = if det.abs() > 1e-12 {
        let a1 = (c11 * x0 - c01 * x1) / det;
        let a2 = (c00 * x1 - c01 * x0) / det;
        if a1 > 1e-6 && a2 > 1e-6 {
            (a1, a2)
        } else {
            (fallback, fallback)
        }
    } else {
        (fallback, fallback)
    };
    (p0 + t1 * alpha1, p3 + t2 * alpha2)
}

fn reparameterize(pts: &[V], u: &mut [f64], p0: V, c1: V, c2: V, p3: V) {
    for i in 1..pts.len() - 1 {
        let t = u[i];
        let q = eval_cubic(p0, c1, c2, p3, t) - pts[i];
        let q1 = eval_cubic_d1(p0, c1, c2, p3, t);
        let q2 = eval_cubic_d2(p0, c1, c2, p3, t);
        let denom = q1.dot(q1) + q.dot(q2);
        if denom.abs() > 1e-12 {
            u[i] = (t - q.dot(q1) / denom).clamp(0., 1.);
        }
    }
}

fn max_cubic_error(pts: &[V], u: &[f64], p0: V, c1: V, c2: V, p3: V) -> (f64, usize) {
    let mut best = 0.;
    let mut split = pts.len() / 2;
    for i in 1..pts.len() - 1 {
        let d = (pts[i] - eval_cubic(p0, c1, c2, p3, u[i])).length_squared();
        if d > best {
            best = d;
            split = i;
        }
    }
    (best, split)
}

fn fit_cubic_candidate(slice: &[V], err_sq: f64) -> Result<(V, V), usize> {
    let mut u = chord_params(slice);
    let t1 = start_tangent(slice);
    let t2 = end_tangent(slice);
    let (p0, p3) = (slice[0], slice[slice.len() - 1]);
    let mut c = solve_cubic(slice, &u, t1, t2);
    let (mut best, mut split) = max_cubic_error(slice, &u, p0, c.0, c.1, p3);
    if best <= err_sq {
        return Ok(c);
    }
    if best < err_sq * 256. {
        for _ in 0..6 {
            reparameterize(slice, &mut u, p0, c.0, c.1, p3);
            c = solve_cubic(slice, &u, t1, t2);
            let next = max_cubic_error(slice, &u, p0, c.0, c.1, p3);
            best = next.0;
            split = next.1;
            if best <= err_sq {
                return Ok(c);
            }
        }
    }
    Err(split)
}

fn fit_smooth_span(out: &mut Vec<PathCmd>, pts: &[V], err_sq: f64) {
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let slice = &pts[a..=b];
        if slice.len() <= 2 {
            out.push(ln(slice[slice.len() - 1]));
            continue;
        }
        let dp = dp_simplify(slice, err_sq);
        if dp.len() <= MIN_DP_FOR_CUBIC {
            for &p in &dp[1..] {
                out.push(ln(p));
            }
            continue;
        }
        match fit_cubic_candidate(slice, err_sq) {
            Ok((c1, c2)) => out.push(cubic(c1, c2, slice[slice.len() - 1])),
            Err(split) => stack.extend([(a + split, b), (a, a + split)]),
        }
    }
}

fn clean_points(pts: &[P], closed: bool) -> Vec<V> {
    let mut out = Vec::with_capacity(pts.len());
    for &p in pts {
        let v = p.truncate();
        if out.last().is_none_or(|&prev: &V| (v - prev).length_squared() >= DEDUP_DIST_SQ) {
            out.push(v);
        }
    }
    let end = pts[pts.len() - 1].truncate();
    if closed {
        if out.len() >= 2 && (*out.last().unwrap() - out[0]).length_squared() < DEDUP_DIST_SQ {
            out.pop();
        }
        out.push(out[0]);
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

pub fn ring_area(pts: &[P]) -> f64 {
    let mut sum = 0.;
    for w in pts.windows(2) {
        sum += w[0].x * w[1].y - w[1].x * w[0].y;
    }
    0.5 * sum.abs()
}

/// Append a polyline or closed ring fitted with hybrid DP / cubic Beziers under `error_pt`.
pub fn append_fitted(path: &mut Vec<PathCmd>, pts: &[P], closed: bool, error_pt: f64) {
    if pts.len() < 2 {
        return;
    }
    let v = clean_points(pts, closed);
    if v.len() < 2 {
        return;
    }
    let corners = find_corners(&v);
    let err_sq = error_pt * error_pt;
    path.push(PathCmd::MoveTo { x: v[0].x, y: v[0].y });
    if closed && corners.len() == 2 && v.len() > 4 {
        let mid = v.len() / 2;
        fit_smooth_span(path, &v[..=mid], err_sq);
        fit_smooth_span(path, &v[mid..], err_sq);
    } else {
        for w in corners.windows(2) {
            fit_smooth_span(path, &v[w[0]..=w[1]], err_sq);
        }
    }
    if closed {
        path.push(PathCmd::Close);
    }
}
