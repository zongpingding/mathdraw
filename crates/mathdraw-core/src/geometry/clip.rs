//! Half-space operations in world coordinates. Positive signed distance is inside.
use glam::DVec3;

pub fn normalized_plane(p: [f64; 4]) -> Option<[f64; 4]> {
    let scale = p[..3].iter().fold(0.0_f64, |m, x| m.max(x.abs()));
    if scale == 0. || !p.iter().all(|v| v.is_finite()) {
        return None;
    }
    let q = p.map(|x| x / scale);
    let len = DVec3::new(q[0], q[1], q[2]).length();
    q[3].is_finite().then(|| q.map(|x| x / len))
}

pub(crate) fn distance(p: [f64; 4], x: DVec3) -> f64 {
    DVec3::new(p[0], p[1], p[2]).dot(x) + p[3]
}

pub(crate) fn interval(a: DVec3, b: DVec3, planes: &[[f64; 4]]) -> Option<(f64, f64)> {
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    for &p in planes {
        let (u, v) = (distance(p, a), distance(p, b));
        if u < 0. && v < 0. {
            return None;
        }
        if u < 0. {
            lo = lo.max(u / (u - v));
        }
        if v < 0. {
            hi = hi.min(u / (u - v));
        }
    }
    (lo < hi).then_some((lo, hi))
}

/// Clip a convex polygon, keeping barycentric weights for every interpolated attribute.
pub(crate) fn clip_weights(poly: &mut Vec<DVec3>, d: DVec3) {
    let Some(&last) = poly.last() else { return };
    let mut prev = last;
    let mut a = prev.dot(d);
    if poly.iter().all(|p| p.dot(d) >= 0.) {
        return;
    }
    let src = std::mem::take(poly);
    for cur in src {
        let b = cur.dot(d);
        if (a < 0. && b > 0.) || (a > 0. && b < 0.) {
            poly.push(prev.lerp(cur, a / (a - b)));
        }
        if b >= 0. {
            poly.push(cur);
        }
        prev = cur;
        a = b;
    }
}

pub(crate) fn mix(p: [DVec3; 3], w: DVec3) -> DVec3 {
    p[0] * w.x + p[1] * w.y + p[2] * w.z
}
