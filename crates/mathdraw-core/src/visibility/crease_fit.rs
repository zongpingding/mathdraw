use crate::silhouette::CubicBezier2D;
use crate::tolerance::ScreenTolerancePt;
use glam::DVec2;

const MAX_FIT_DEPTH: usize = 12;

fn eval_cubic(b: CubicBezier2D, t: f64) -> DVec2 {
    let u = 1.0 - t;
    let u2 = u * u;
    let t2 = t * t;
    b.p0 * (u2 * u) + b.p1 * (3.0 * u2 * t) + b.p2 * (3.0 * u * t2) + b.p3 * (t2 * t)
}

fn eval_cubic_deriv(b: CubicBezier2D, t: f64) -> DVec2 {
    let u = 1.0 - t;
    (b.p1 - b.p0) * (3.0 * u * u) + (b.p2 - b.p1) * (6.0 * u * t) + (b.p3 - b.p2) * (3.0 * t * t)
}

fn eval_cubic_second(b: CubicBezier2D, t: f64) -> DVec2 {
    let u = 1.0 - t;
    (b.p2 - b.p1 * 2.0 + b.p0) * (6.0 * u) + (b.p3 - b.p2 * 2.0 + b.p1) * (6.0 * t)
}

fn refine_param(b: CubicBezier2D, pt: DVec2, t0: f64) -> f64 {
    let mut t = t0.clamp(0.0, 1.0);
    for _ in 0..2 {
        let diff = eval_cubic(b, t) - pt;
        let d1 = eval_cubic_deriv(b, t);
        let d2 = eval_cubic_second(b, t);
        let denom = d1.dot(d1) + diff.dot(d2);
        if denom.abs() <= ScreenTolerancePt::SEG_LEN_SQ_MIN_PT2 {
            break;
        }
        t = (t - diff.dot(d1) / denom).clamp(0.0, 1.0);
    }
    t
}

fn point_to_seg_dist_sq(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let len_sq = ab.length_squared();
    if len_sq <= ScreenTolerancePt::SEG_LEN_SQ_MIN_PT2 {
        return p.distance_squared(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    p.distance_squared(a + ab * t)
}

fn push_linear(a: DVec2, b: DVec2, out: &mut Vec<CubicBezier2D>) {
    out.push(CubicBezier2D { p0: a, p1: a.lerp(b, 1.0 / 3.0), p2: a.lerp(b, 2.0 / 3.0), p3: b });
}

fn chord_params(pts: &[DVec2]) -> (Vec<f64>, f64) {
    let mut u = Vec::with_capacity(pts.len());
    u.push(0.0);
    let mut total = 0.0;
    for w in pts.windows(2) {
        total += w[0].distance(w[1]);
        u.push(total);
    }
    if total > ScreenTolerancePt::EDGE_LEN_MIN_PT {
        for v in &mut u {
            *v /= total;
        }
    }
    (u, total)
}

fn fit_cubic_span(pts: &[DVec2], t_start: DVec2, t_end: DVec2) -> (CubicBezier2D, Vec<f64>) {
    let (u, total_len) = chord_params(pts);
    let p0 = pts[0];
    let p3 = *pts.last().unwrap();
    let mut c00 = 0.0;
    let mut c01 = 0.0;
    let mut c11 = 0.0;
    let mut x0 = 0.0;
    let mut x1 = 0.0;

    for (i, &pt) in pts.iter().enumerate() {
        let t = u[i];
        let s = 1.0 - t;
        let b0 = s * s * s;
        let b1 = 3.0 * s * s * t;
        let b2 = 3.0 * s * t * t;
        let b3 = t * t * t;
        let a1 = t_start * b1;
        let a2 = -t_end * b2;
        let rhs = pt - (p0 * (b0 + b1) + p3 * (b2 + b3));
        c00 += a1.dot(a1);
        c01 += a1.dot(a2);
        c11 += a2.dot(a2);
        x0 += a1.dot(rhs);
        x1 += a2.dot(rhs);
    }

    let det = c00 * c11 - c01 * c01;
    let fallback = total_len / 3.0;
    let min_h = total_len * ScreenTolerancePt::CREASE_FIT_HANDLE_MIN_RATIO;
    let max_h = total_len * ScreenTolerancePt::CREASE_FIT_HANDLE_MAX_RATIO;
    let (alpha1, alpha2) = if det.abs() > ScreenTolerancePt::INTERSECTION_DET_MIN_PT2 {
        let a1 = (c11 * x0 - c01 * x1) / det;
        let a2 = (c00 * x1 - c01 * x0) / det;
        if (min_h..=max_h).contains(&a1) && (min_h..=max_h).contains(&a2) {
            (a1, a2)
        } else {
            (fallback, fallback)
        }
    } else {
        (fallback, fallback)
    };

    (CubicBezier2D { p0, p1: p0 + t_start * alpha1, p2: p3 - t_end * alpha2, p3 }, u)
}

fn min_dist_sq_to_polyline(q: DVec2, pts: &[DVec2]) -> f64 {
    let mut best = f64::INFINITY;
    for w in pts.windows(2) {
        let d = point_to_seg_dist_sq(q, w[0], w[1]);
        if d < best {
            best = d;
        }
    }
    best
}

/// Checks vertex fit error and sagitta-aware overshoot between candidate Bezier
/// and original polyline without penalizing natural arc curvature across chords.
fn bidirectional_error_sq(b: CubicBezier2D, pts: &[DVec2], u: &[f64]) -> (f64, usize) {
    let n = pts.len();
    let mut max_err = 0.0_f64;
    let mut split_idx = n / 2;

    for i in 1..(n - 1) {
        let t = refine_param(b, pts[i], u[i]);
        let d = pts[i].distance_squared(eval_cubic(b, t));
        if d > max_err {
            max_err = d;
            split_idx = i;
        }
    }
    for step in 1..8 {
        let q = eval_cubic(b, step as f64 / 8.0);
        let d = min_dist_sq_to_polyline(q, pts);
        if d > max_err {
            max_err = d;
        }
    }
    (max_err, split_idx)
}

fn unit_dir(a: DVec2, b: DVec2) -> DVec2 {
    (b - a).normalize_or_zero()
}

fn interior_tangent(prev: DVec2, curr: DVec2, next: DVec2) -> DVec2 {
    let sum = unit_dir(prev, curr) + unit_dir(curr, next);
    let t = sum.normalize_or_zero();
    if t.length_squared() > 0.25 {
        t
    } else {
        unit_dir(prev, next)
    }
}

fn fit_recursive(
    pts: &[DVec2],
    t_start: DVec2,
    t_end: DVec2,
    err_sq_limit: f64,
    depth: usize,
    out: &mut Vec<CubicBezier2D>,
) {
    if pts.len() < 2 {
        return;
    }
    if pts.len() == 2 {
        let seg_len = pts[0].distance(pts[1]);
        let d = unit_dir(pts[0], pts[1]);
        if t_start.dot(d) > 0.5 && t_end.dot(d) > 0.5 {
            let max_sin = t_start.perp_dot(d).abs().max(t_end.perp_dot(d).abs());
            let max_err = err_sq_limit.sqrt();
            let h = if max_sin > ScreenTolerancePt::CREASE_FIT_HANDLE_MIN_RATIO {
                (seg_len / 3.0).min(max_err / (0.75 * max_sin))
            } else {
                seg_len / 3.0
            };
            out.push(CubicBezier2D { p0: pts[0], p1: pts[0] + t_start * h, p2: pts[1] - t_end * h, p3: pts[1] });
        } else {
            push_linear(pts[0], pts[1], out);
        }
        return;
    }

    let (cand, u) = fit_cubic_span(pts, t_start, t_end);
    let (err_sq, split) = bidirectional_error_sq(cand, pts, &u);
    if err_sq <= err_sq_limit {
        out.push(cand);
        return;
    }
    if depth >= MAX_FIT_DEPTH {
        for w in pts.windows(2) {
            push_linear(w[0], w[1], out);
        }
        return;
    }

    let t_mid = interior_tangent(pts[split - 1], pts[split], pts[split + 1]);
    fit_recursive(&pts[..=split], t_start, t_mid, err_sq_limit, depth + 1, out);
    fit_recursive(&pts[split..], t_mid, t_end, err_sq_limit, depth + 1, out);
}

fn find_corner_splits(pts: &[DVec2], corner_cos: f64) -> Vec<usize> {
    let mut splits = vec![0];
    for i in 1..(pts.len() - 1) {
        let d_in = unit_dir(pts[i - 1], pts[i]);
        let d_out = unit_dir(pts[i], pts[i + 1]);
        if d_in.dot(d_out) < corner_cos {
            splits.push(i);
        }
    }
    splits.push(pts.len() - 1);
    splits
}

/// Adaptively fits cubic Bezier curves to a verified smooth curved cut polyline,
/// strictly locking endpoints and sharp corners while bounding bidirectional
/// screen deviation to `max_err_pt`.
/// Drops redundant collinear interior samples (e.g. flat quad-diagonal cuts)
/// so smooth curve fitting isn't pinned flat onto coarse chord midpoints.
fn strip_collinear_interior(pts: &[DVec2]) -> Vec<DVec2> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(pts.len());
    out.push(pts[0]);
    for i in 1..(pts.len() - 1) {
        let prev = *out.last().unwrap();
        let curr = pts[i];
        let next = pts[i + 1];
        let d_in = unit_dir(prev, curr);
        let d_out = unit_dir(curr, next);
        if d_in.dot(d_out) > 0.9995
            && point_to_seg_dist_sq(curr, prev, next) <= ScreenTolerancePt::CREASE_COLLINEAR_DIST_SQ_PT2
        {
            continue;
        }
        out.push(curr);
    }
    out.push(*pts.last().unwrap());
    out
}

pub(crate) fn fit_error_bounded_beziers(pts: &[DVec2], corner_cos: f64, max_err_pt: f64, out: &mut Vec<CubicBezier2D>) {
    let cleaned = strip_collinear_interior(pts);
    let pts = cleaned.as_slice();
    let n = pts.len();
    if n < 2 {
        return;
    }
    let err_sq_limit = max_err_pt * max_err_pt;
    let splits = find_corner_splits(pts, corner_cos);
    let closed = n >= 4 && pts[0].distance(pts[n - 1]) <= ScreenTolerancePt::CONTOUR_SNAP_PT;
    let smooth_seam = closed && unit_dir(pts[n - 2], pts[n - 1]).dot(unit_dir(pts[0], pts[1])) >= corner_cos;
    let seam_tan = if smooth_seam { interior_tangent(pts[n - 2], pts[0], pts[1]) } else { DVec2::ZERO };

    for w in splits.windows(2) {
        let (s, e) = (w[0], w[1]);
        let sub = &pts[s..=e];
        if sub.len() < 2 {
            continue;
        }
        let t_start = if s == 0 && smooth_seam { seam_tan } else { unit_dir(sub[0], sub[1]) };
        let t_end = if e == n - 1 && smooth_seam { seam_tan } else { unit_dir(sub[sub.len() - 2], sub[sub.len() - 1]) };
        fit_recursive(sub, t_start, t_end, err_sq_limit, 0, out);
    }
}
