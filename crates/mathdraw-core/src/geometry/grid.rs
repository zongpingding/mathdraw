//! A balanced hierarchy of parameter-cell bounds for bilinear inversion.
use glam::{DVec2, DVec3};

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

    pub(super) fn seed(p: &[[f64; 3]], n: usize, x: DVec3, cell: DVec2) -> (f64, DVec2) {
        let col = (cell.x as usize).min(n - 2);
        let row = (cell.y as usize).min(p.len() / n - 2);
        let (err, uv) = solve(corners(p, n, row * n + col), x);
        (err, uv + DVec2::new(col as f64, row as f64))
    }

    pub(super) fn search(&self, p: &[[f64; 3]], n: usize, x: DVec3, best: &mut (f64, DVec2)) {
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
        let done = next.distance_squared(uv) < 1e-24;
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
