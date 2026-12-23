//! A balanced hierarchy of parameter-cell bounds for bilinear inversion.
use crate::tolerance::{angular, parametric, WorldTolerance};
use glam::{DMat3, DVec2, DVec3};

#[derive(Debug)]
pub struct GridIndex {
    lo: DVec3,
    hi: DVec3,
    cells: Cells,
}
#[derive(Debug)]
enum Cells {
    Leaf(Vec<usize>),
    Pair(Box<[GridIndex; 2]>),
}

fn corners(p: &[[f64; 3]], n: usize, i: usize) -> [DVec3; 4] {
    [i, i + 1, i + n, i + n + 1].map(|j| DVec3::from_array(p[j]))
}

impl GridIndex {
    pub(super) fn build(p: &[[f64; 3]], n: usize) -> Self {
        let mut ids: Vec<_> = (0..p.len() - n).filter(|i| i % n != n - 1).collect();
        Self::partition(p, n, &mut ids)
    }

    fn partition(p: &[[f64; 3]], n: usize, ids: &mut [usize]) -> Self {
        let mut lo = DVec3::splat(f64::INFINITY);
        let mut hi = -lo;
        for &i in ids.iter() {
            for pt in corners(p, n, i) {
                lo = lo.min(pt);
                hi = hi.max(pt);
            }
        }
        let cells = if ids.len() <= 8 {
            Cells::Leaf(ids.to_vec())
        } else {
            let span = hi - lo;
            let axis = if span.x >= span.y && span.x >= span.z { 0 } else { usize::from(span.z > span.y) + 1 };
            let mid = ids.len() / 2;
            ids.select_nth_unstable_by(mid, |a, b| p[*a][axis].total_cmp(&p[*b][axis]));
            let (a, b) = ids.split_at_mut(mid);
            Cells::Pair(Box::new([Self::partition(p, n, a), Self::partition(p, n, b)]))
        };
        Self { lo, hi, cells }
    }

    fn distance(&self, x: DVec3) -> f64 {
        x.distance_squared(x.clamp(self.lo, self.hi))
    }

    pub(super) fn nearest(&self, points: &[[f64; 3]], n: usize, x: DVec3, hint: Option<DVec2>) -> (f64, DVec2) {
        let mut best = hint.map_or((f64::INFINITY, DVec2::ZERO), |cell| Self::seed(points, n, x, cell));
        self.search(points, n, x, &mut best);
        best
    }

    fn seed(p: &[[f64; 3]], n: usize, x: DVec3, cell: DVec2) -> (f64, DVec2) {
        let col = (cell.x as usize).min(n - 2);
        let row = (cell.y as usize).min(p.len() / n - 2);
        let (err, uv) = solve(corners(p, n, row * n + col), x);
        (err, uv + DVec2::new(col as f64, row as f64))
    }

    // Look for a second, non-equivalent parameter at the same nearest distance.
    fn has_alternative(
        &self,
        p: &[[f64; 3]],
        n: usize,
        x: DVec3,
        limit: f64,
        distinct: &mut impl FnMut(DVec2) -> bool,
    ) -> bool {
        if self.distance(x) > limit {
            return false;
        }
        match &self.cells {
            Cells::Leaf(ids) => ids.iter().any(|&i| {
                let (err, uv) = solve(corners(p, n, i), x);
                err <= limit && distinct(uv + DVec2::new((i % n) as f64, (i / n) as f64))
            }),
            Cells::Pair(pair) => pair.iter().any(|node| node.has_alternative(p, n, x, limit, distinct)),
        }
    }

    fn search(&self, p: &[[f64; 3]], n: usize, x: DVec3, best: &mut (f64, DVec2)) {
        if self.distance(x) >= best.0 {
            return;
        }
        match &self.cells {
            Cells::Leaf(ids) => {
                for &i in ids {
                    let (err, uv) = solve(corners(p, n, i), x);
                    let candidate = (err, uv + DVec2::new((i % n) as f64, (i / n) as f64));
                    if candidate.0 < best.0 {
                        *best = candidate;
                    }
                }
            }
            Cells::Pair(pair) => {
                let first = usize::from(pair[0].distance(x) > pair[1].distance(x));
                pair[first].search(p, n, x, best);
                pair[1 - first].search(p, n, x, best);
            }
        }
    }
}

pub(super) struct CurveGrid<'a> {
    pub points: &'a [[f64; 3]],
    pub normals: &'a [[f64; 3]],
    pub n: usize,
    pub periodic: [bool; 2],
}

impl CurveGrid<'_> {
    // A lifted curve can be equidistant from two adjacent facets of a smooth
    // patch. Only accept that tie if both normal projections recover one UV.
    pub fn resolve(&self, tree: &GridIndex, x: DVec3, (err, best): (f64, DVec2)) -> Result<DVec2, &'static str> {
        let size = DVec2::new((self.n - 1) as f64, (self.points.len() / self.n - 1) as f64);
        let delta = |a: DVec2, b: DVec2| {
            let mut d = (a - b) / size;
            for (i, periodic) in self.periodic.iter().enumerate() {
                if *periodic {
                    d[i] -= d[i].round();
                }
            }
            d.abs()
        };
        let scale = tree.hi.distance(tree.lo);
        let eps = WorldTolerance::GRID_INVERSE_REL_EPS * scale;
        let roundoff = 32. * f64::EPSILON * (x.length() + scale);
        let limit = (err.sqrt() + roundoff).powi(2) + eps * eps;
        let mut resolved = None;
        let ambiguous = tree.has_alternative(self.points, self.n, x, limit, &mut |other| {
            let diff = delta(best, other);
            if diff.max_element() <= parametric::UV_SEAM_EPS {
                return false;
            }
            if err <= eps * eps || (diff * size).max_element() >= 1. {
                return true;
            }
            let Some(a) = resolved.or_else(|| self.normal_projection(x, best)) else { return true };
            let Some(b) = self.normal_projection(x, other) else { return true };
            if (delta(a, best) * size).max_element() >= 1. || (delta(b, other) * size).max_element() >= 1. {
                return true;
            }
            resolved = Some(a);
            delta(a, b).max_element() > parametric::UV_SEAM_EPS
        });
        if ambiguous {
            Err("AMBIGUOUS_UV")
        } else {
            Ok(resolved.unwrap_or(best))
        }
    }

    // Solve x = surface(u,v) + h * normal(u,v). A nearest point on a
    // cell boundary can take a Newton step into either incident cell.
    fn normal_projection(&self, x: DVec3, cell: DVec2) -> Option<DVec2> {
        if self.normals.len() != self.points.len() {
            return None;
        }
        let size = DVec2::new((self.n - 1) as f64, (self.points.len() / self.n - 1) as f64);
        let mut uv = cell;
        let mut h = 0.;
        for _ in 0..12 {
            let base = uv.floor().min(size - DVec2::ONE);
            let i = base.y as usize * self.n + base.x as usize;
            let q = uv - base;
            let p = corners(self.points, self.n, i);
            let [na, nb, nc, nd] = corners(self.normals, self.n, i);
            let [a, b, c, d] = [p[0] + h * na, p[1] + h * nb, p[2] + h * nc, p[3] + h * nd];
            let u = (b - a).lerp(d - c, q.y);
            let v = (c - a).lerp(d - b, q.x);
            let n = na.lerp(nb, q.x).lerp(nc.lerp(nd, q.x), q.y);
            let jac = DMat3::from_cols(u, v, n);
            if jac.determinant().abs() <= angular::JACOBIAN_REL_DET_EPS * u.length() * v.length() * n.length() {
                return None;
            }
            let step = jac.inverse() * (x - a.lerp(b, q.x).lerp(c.lerp(d, q.x), q.y));
            if !step.is_finite() || step.truncate().abs().max_element() >= 1. {
                return None;
            }
            h += step.z;
            uv += step.truncate();
            for (k, periodic) in self.periodic.iter().enumerate() {
                if *periodic {
                    uv[k] = uv[k].rem_euclid(size[k]);
                }
            }
            uv = uv.clamp(DVec2::ZERO, size);
            if step.truncate().length_squared() < parametric::NEWTON_STEP_SQ_EPS {
                return Some(uv);
            }
        }
        None
    }
}

fn solve([a, b, c, d]: [DVec3; 4], x: DVec3) -> (f64, DVec2) {
    let mut uv = DVec2::splat(0.5);
    let pos = |q: DVec2| a.lerp(b, q.x).lerp(c.lerp(d, q.x), q.y);
    for _ in 0..12 {
        let u = (b - a).lerp(d - c, uv.y);
        let v = (c - a).lerp(d - b, uv.x);
        let r = x - pos(uv);
        let (aa, ab, bb) = (u.dot(u), u.dot(v), v.dot(v));
        let det = aa * bb - ab * ab;
        if det <= f64::EPSILON * aa * bb {
            break;
        }
        let step = DVec2::new(bb * u.dot(r) - ab * v.dot(r), aa * v.dot(r) - ab * u.dot(r)) / det;
        let next = (uv + step).clamp(DVec2::ZERO, DVec2::ONE);
        let done = next.distance_squared(uv) < parametric::NEWTON_STEP_SQ_EPS;
        uv = next;
        if done {
            break;
        }
    }
    let mut best = (pos(uv).distance_squared(x), uv);
    for (i, j) in [(DVec2::ZERO, DVec2::X), (DVec2::ZERO, DVec2::Y), (DVec2::X, DVec2::ONE), (DVec2::Y, DVec2::ONE)] {
        let e = pos(j) - pos(i);
        let t = (x - pos(i)).dot(e) / e.length_squared().max(f64::MIN_POSITIVE);
        let q = i.lerp(j, t.clamp(0., 1.));
        let err = pos(q).distance_squared(x);
        if err < best.0 {
            best = (err, q);
        }
    }
    best
}
