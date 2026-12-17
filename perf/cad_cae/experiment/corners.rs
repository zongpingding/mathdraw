use glam::DVec2;
pub struct CubicBezier2D {
    pub p0: DVec2,
    pub p1: DVec2,
    pub p2: DVec2,
    pub p3: DVec2,
}

struct ScreenTolerancePt; impl ScreenTolerancePt { const SEG_LEN_SQ_MIN_PT2:f64=1e-10; const SIMPLIFY_KEEP_END_PT:f64=1e-3; }
fn polyline_to_linear_beziers(pts: &[DVec2]) -> Vec<CubicBezier2D> {
    let mut out = Vec::with_capacity(pts.len().saturating_sub(1));
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        out.push(CubicBezier2D { p0: a, p1: a.lerp(b, 1.0 / 3.0), p2: a.lerp(b, 2.0 / 3.0), p3: b });
    }
    out
}

fn fit_catmull_rom_beziers(pts: &[DVec2], corner_cos: f64, out: &mut Vec<CubicBezier2D>) {
    let n = pts.len();
    if n < 2 {
        return;
    }
    let closed = n >= 4 && pts[0].distance(pts[n - 1]) < 0.8;
    for i in 0..(n - 1) {
        let p0 = if i > 0 {
            pts[i - 1]
        } else if closed {
            pts[n - 2]
        } else {
            pts[0]
        };
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let p3 = if i + 2 < n {
            pts[i + 2]
        } else if closed {
            pts[1]
        } else {
            pts[n - 1]
        };

        let seg_len = p1.distance(p2);
        let d_seg = (p2 - p1).normalize_or_zero();
        let d_in = (p1 - p0).normalize_or_zero();
        let d_out = (p3 - p2).normalize_or_zero();
        let has_in = (i > 0 || closed) && (p1 - p0).length_squared() > ScreenTolerancePt::SEG_LEN_SQ_MIN_PT2;
        let has_out = (i + 2 < n || closed) && (p3 - p2).length_squared() > ScreenTolerancePt::SEG_LEN_SQ_MIN_PT2;
        let sharp_p1 = has_in && d_in.dot(d_seg) < corner_cos;
        let sharp_p2 = has_out && d_seg.dot(d_out) < corner_cos;
        let h_len = seg_len / 3.0;
        let t1 = if has_in && !sharp_p1 { (d_in + d_seg).normalize_or_zero() } else { d_seg };
        let t2 = if has_out && !sharp_p2 { (d_seg + d_out).normalize_or_zero() } else { d_seg };
        let c1 = p1 + t1 * h_len;
        let c2 = p2 - t2 * h_len;
        out.push(CubicBezier2D { p0: p1, p1: c1, p2: c2, p3: p2 });
    }
}

fn taubin_smooth_step(pts: &[DVec2], lambda: f64, corner_cos: f64, out: &mut [DVec2]) {
    let n = pts.len();
    out[0] = pts[0];
    out[n - 1] = pts[n - 1];
    for i in 1..(n - 1) {
        let (prev, curr, next) = (pts[i - 1], pts[i], pts[i + 1]);
        let d0 = (curr - prev).normalize_or_zero();
        let d1 = (next - curr).normalize_or_zero();
        if d0.dot(d1) < corner_cos {
            out[i] = curr;
        } else {
            let mid = (prev + next) * 0.5;
            out[i] = curr + ((mid - curr) * lambda).clamp_length_max(0.45);
        }
    }
}

fn smooth_crease_run(pts: &[DVec2], corner_cos: f64) -> Vec<DVec2> {
    if pts.len() < 4 {
        return pts.to_vec();
    }
    let mut a = pts.to_vec();
    let mut b = a.clone();
    // Classic shrink-free Taubin pass removes boolean facet ripple while pinning corners.
    taubin_smooth_step(&a, 0.45, corner_cos, &mut b);
    taubin_smooth_step(&b, -0.42, corner_cos, &mut a);
    a
}

fn simplify_crease_run(pts: &[DVec2], min_step_pt: f64, corner_cos: f64) -> Vec<DVec2> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    for i in 1..(pts.len() - 1) {
        let prev = *out.last().unwrap();
        let curr = pts[i];
        let next = pts[i + 1];
        let step = prev.distance(curr);
        if step < 0.15 {
            continue;
        }
        let d0 = (curr - prev) / step;
        let d1 = (next - curr).normalize_or_zero();
        // Drop boolean fold-back hairpins that create thick RoundCap blobs.
        if step < 1.5 && d0.dot(d1) < -0.85 {
            continue;
        }
        let is_corner = d1.length_squared() > 0.5 && d0.dot(d1) < corner_cos;
        if step >= min_step_pt || is_corner {
            out.push(curr);
        }
    }
    let last = *pts.last().unwrap();
    if out.last().unwrap().distance(last) >= ScreenTolerancePt::SIMPLIFY_KEEP_END_PT {
        out.push(last);
    }
    out
}



fn main() {
    for deg in [15_f64, 30., 40., 45., 90.] {
        let theta = deg.to_radians();
        let pts = [DVec2::ZERO,DVec2::X*100.,DVec2::new(1.+theta.cos(),theta.sin())*100.];
        let corner = 41.4_f64.to_radians().cos();
        let mut curves = Vec::new();
        let clean = smooth_crease_run(&simplify_crease_run(&pts,0.35,corner),corner);
        fit_catmull_rom_beziers(&clean,corner,&mut curves);
        let dev = |c:&CubicBezier2D| {
            let t=2.0/3.0;
            let u=1.-t;
            (c.p0*u*u*u + c.p1*3.*u*u*t + c.p2*3.*u*t*t + c.p3*t*t*t).y.abs()
        };
        println!("turn={deg}deg, d993898 deviation={:.4}pt, 74c3c7d deviation={:.4}pt", dev(&polyline_to_linear_beziers(&pts)[0]),dev(&curves[0]));
    }
}
