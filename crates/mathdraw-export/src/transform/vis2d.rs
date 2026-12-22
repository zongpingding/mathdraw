//! Painter's-order 2D triangle visibility clipping for iso-band and contour extraction.
//! Removes hidden back-layer fragments occluded by front triangles (`j > i`) so
//! higher-brightness occluded surfaces cannot bleed through foreground sheets.

use glam::DVec2 as V;
use mathdraw_core::tolerance::transform as tol;
use mathdraw_core::ColorRgba;

const GRID_RES: usize = 64;
const MIN_TRIS_PER_WORKER: usize = 64;

#[derive(Clone, Copy)]
struct Vert {
    p: V,
    c: ColorRgba,
}

#[derive(Clone, Copy)]
struct BBox {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

impl BBox {
    fn from_tri(p: &[V; 3]) -> Self {
        Self {
            min_x: p[0].x.min(p[1].x).min(p[2].x),
            min_y: p[0].y.min(p[1].y).min(p[2].y),
            max_x: p[0].x.max(p[1].x).max(p[2].x),
            max_y: p[0].y.max(p[1].y).max(p[2].y),
        }
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.min_x <= other.max_x && self.max_x >= other.min_x && self.min_y <= other.max_y && self.max_y >= other.min_y
    }
}

fn lerp_vert(a: Vert, b: Vert, t: f64) -> Vert {
    let t = t.clamp(0.0, 1.0);
    let tf = t as f32;
    let u = 1.0 - tf;
    Vert {
        p: a.p + (b.p - a.p) * t,
        c: ColorRgba::new(
            a.c.r * u + b.c.r * tf,
            a.c.g * u + b.c.g * tf,
            a.c.b * u + b.c.b * tf,
            a.c.a * u + b.c.a * tf,
        ),
    }
}

fn poly_area2(poly: &[Vert]) -> f64 {
    if poly.len() < 3 {
        return 0.0;
    }
    let p0 = poly[0].p;
    let mut sum = 0.0;
    for i in 1..poly.len() - 1 {
        sum += (poly[i].p - p0).perp_dot(poly[i + 1].p - p0);
    }
    sum.abs()
}

fn is_disjoint(poly: &[Vert], occ: &[V; 3]) -> bool {
    for k in 0..3 {
        let e0 = occ[k];
        let dir = occ[(k + 1) % 3] - e0;
        if poly.iter().all(|v| dir.perp_dot(v.p - e0) <= tol::VIS2D_EDGE_EPS) {
            return true;
        }
    }
    false
}

fn clip_halfplane(poly: &[Vert], e0: V, dir: V, keep_inside: bool) -> Vec<Vert> {
    if poly.len() < 3 {
        return Vec::new();
    }
    let sign = if keep_inside { 1.0 } else { -1.0 };
    let mut out = Vec::with_capacity(poly.len() + 1);
    let mut prev = *poly.last().unwrap();
    let mut prev_d = sign * dir.perp_dot(prev.p - e0);
    for &cur in poly {
        let cur_d = sign * dir.perp_dot(cur.p - e0);
        let prev_in = prev_d >= 0.0;
        let cur_in = cur_d >= 0.0;
        if prev_in != cur_in {
            let denom = prev_d - cur_d;
            let t = if denom.abs() > tol::ISO_STEP_EPS { prev_d / denom } else { 0.5 };
            out.push(lerp_vert(prev, cur, t));
        }
        if cur_in {
            out.push(cur);
        }
        prev = cur;
        prev_d = cur_d;
    }
    out
}

fn subtract_tri(frags: Vec<Vec<Vert>>, occ: &[V; 3]) -> Vec<Vec<Vert>> {
    let mut next = Vec::with_capacity(frags.len());
    for poly in frags {
        if is_disjoint(&poly, occ) {
            next.push(poly);
            continue;
        }
        let mut rem = poly;
        for k in 0..3 {
            let e0 = occ[k];
            let dir = occ[(k + 1) % 3] - e0;
            let outside = clip_halfplane(&rem, e0, dir, false);
            if poly_area2(&outside) >= 2.0 * tol::VIS2D_MIN_AREA_PT2 {
                next.push(outside);
            }
            rem = clip_halfplane(&rem, e0, dir, true);
            if rem.len() < 3 {
                break;
            }
        }
    }
    next
}

struct SpatialGrid {
    min_x: f64,
    min_y: f64,
    inv_w: f64,
    inv_h: f64,
    cells: Vec<Vec<usize>>,
}

impl SpatialGrid {
    fn build(bboxes: &[BBox]) -> Self {
        let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
        let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for b in bboxes {
            min_x = min_x.min(b.min_x);
            min_y = min_y.min(b.min_y);
            max_x = max_x.max(b.max_x);
            max_y = max_y.max(b.max_y);
        }
        let inv_w = GRID_RES as f64 / (max_x - min_x).max(1.0);
        let inv_h = GRID_RES as f64 / (max_y - min_y).max(1.0);
        let mut grid = Self { min_x, min_y, inv_w, inv_h, cells: vec![Vec::new(); GRID_RES * GRID_RES] };
        for (idx, b) in bboxes.iter().enumerate() {
            let (x0, y0, x1, y1) = grid.cell_range(b);
            for cy in y0..=y1 {
                for cx in x0..=x1 {
                    grid.cells[cy * GRID_RES + cx].push(idx);
                }
            }
        }
        grid
    }

    fn cell_range(&self, b: &BBox) -> (usize, usize, usize, usize) {
        let clamp = |v: f64| (v.floor() as isize).clamp(0, (GRID_RES - 1) as isize) as usize;
        (
            clamp((b.min_x - self.min_x) * self.inv_w),
            clamp((b.min_y - self.min_y) * self.inv_h),
            clamp((b.max_x - self.min_x) * self.inv_w),
            clamp((b.max_y - self.min_y) * self.inv_h),
        )
    }

    fn collect_front_candidates(
        &self,
        i: usize,
        b: &BBox,
        bboxes: &[BBox],
        seen: &mut [u32],
        stamp: u32,
    ) -> Vec<usize> {
        let (x0, y0, x1, y1) = self.cell_range(b);
        let mut out = Vec::new();
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                self.push_cell_candidates(i, b, bboxes, &self.cells[cy * GRID_RES + cx], seen, stamp, &mut out);
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn push_cell_candidates(
        &self,
        i: usize,
        b: &BBox,
        bboxes: &[BBox],
        cell: &[usize],
        seen: &mut [u32],
        stamp: u32,
        out: &mut Vec<usize>,
    ) {
        for &j in cell {
            if j > i && seen[j] != stamp && b.overlaps(&bboxes[j]) {
                seen[j] = stamp;
                out.push(j);
            }
        }
    }
}

fn push_fan_tris(frag: &[Vert], out: &mut Vec<([V; 3], [ColorRgba; 3])>) {
    if frag.len() < 3 {
        return;
    }
    let v0 = frag[0];
    for k in 1..frag.len() - 1 {
        let (v1, v2) = (frag[k], frag[k + 1]);
        if (v1.p - v0.p).perp_dot(v2.p - v0.p).abs() >= tol::SCALAR_SPAN_MIN {
            out.push(([v0.p, v1.p, v2.p], [v0.c, v1.c, v2.c]));
        }
    }
}

fn clip_tri_range(
    oriented: &[([V; 3], [ColorRgba; 3])],
    bboxes: &[BBox],
    grid: &SpatialGrid,
    start: usize,
    end: usize,
) -> Vec<([V; 3], [ColorRgba; 3])> {
    let mut seen = vec![0u32; oriented.len()];
    let mut out = Vec::with_capacity(end.saturating_sub(start));
    for i in start..end {
        let stamp = (i + 1) as u32;
        let cands = grid.collect_front_candidates(i, &bboxes[i], bboxes, &mut seen, stamp);
        let (pts, cols) = oriented[i];
        let mut frags =
            vec![vec![Vert { p: pts[0], c: cols[0] }, Vert { p: pts[1], c: cols[1] }, Vert { p: pts[2], c: cols[2] }]];
        for j in cands {
            frags = subtract_tri(frags, &oriented[j].0);
            if frags.is_empty() {
                break;
            }
        }
        for frag in &frags {
            push_fan_tris(frag, &mut out);
        }
    }
    out
}

/// Clips back-to-front oriented triangles against all subsequent triangles (`j > i`) in 2D.
/// Uses up to `max_threads` worker threads while preserving exact deterministic output order.
pub(super) fn clip_visible_tris_par(
    tris: &[([V; 3], [ColorRgba; 3])],
    max_threads: usize,
) -> Vec<([V; 3], [ColorRgba; 3])> {
    let mut oriented: Vec<([V; 3], [ColorRgba; 3])> = Vec::with_capacity(tris.len());
    for &(pts, cols) in tris {
        let area2 = (pts[1] - pts[0]).perp_dot(pts[2] - pts[0]);
        if area2.abs() < tol::SCALAR_SPAN_MIN {
            continue;
        }
        if area2 > 0.0 {
            oriented.push((pts, cols));
        } else {
            oriented.push(([pts[0], pts[2], pts[1]], [cols[0], cols[2], cols[1]]));
        }
    }
    let total = oriented.len();
    if total <= 1 {
        return oriented;
    }
    let bboxes: Vec<BBox> = oriented.iter().map(|(p, _)| BBox::from_tri(p)).collect();
    let grid = SpatialGrid::build(&bboxes);
    let workers = max_threads.clamp(1, (total / MIN_TRIS_PER_WORKER).max(1));
    if workers <= 1 {
        return clip_tri_range(&oriented, &bboxes, &grid, 0, total);
    }
    let chunk = total.div_ceil(workers);
    let parts = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for w in 0..workers {
            let start = (w * chunk).min(total);
            let end = ((w + 1) * chunk).min(total);
            if start < end {
                let (ori, bbs, grd) = (&oriented, &bboxes, &grid);
                handles.push(scope.spawn(move || clip_tri_range(ori, bbs, grd, start, end)));
            }
        }
        handles.into_iter().map(|h| h.join().expect("vis2d worker panicked")).collect::<Vec<_>>()
    });
    let cap: usize = parts.iter().map(Vec::len).sum();
    let mut out = Vec::with_capacity(cap);
    for mut part in parts {
        out.append(&mut part);
    }
    out
}
