use crate::tolerance::{angular, parametric, ScreenTolerancePt};
use glam::DVec2;
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;

use crate::scene::ProjectedTri2D;
use crate::types::ColorRgba;

/// One exact closed 2D polygon contour loop for antialiased PDF `W* n` / SVG `<clipPath>`.
/// Uses exact dissolved mesh boundary edges (no blind 2D spline distortion) paired with a
/// subtle outward Type 4 bleed skirt so boundary AA pixels never sample empty background.
#[derive(Clone, Debug)]
pub struct ClipContour2D {
    pub points: Vec<DVec2>,
}

fn ccw_tri_2d(p0: DVec2, p1: DVec2, p2: DVec2) -> Option<[[f64; 2]; 3]> {
    let area2 = (p1.x - p0.x) * (p2.y - p0.y) - (p1.y - p0.y) * (p2.x - p0.x);
    if area2.abs() < ScreenTolerancePt::TRI_AREA_MIN_PT2 {
        return None;
    }
    if area2 > 0.0 {
        Some([[p0.x, p0.y], [p1.x, p1.y], [p2.x, p2.y]])
    } else {
        Some([[p0.x, p0.y], [p2.x, p2.y], [p1.x, p1.y]])
    }
}

fn clean_closed_ring(raw: &[[f64; 2]]) -> Vec<DVec2> {
    let mut pts: Vec<DVec2> = Vec::with_capacity(raw.len());
    for &[x, y] in raw {
        let p = DVec2::new(x, y);
        if pts.last().is_none_or(|prev| prev.distance(p) > ScreenTolerancePt::CONTOUR_DEDUP_PT) {
            pts.push(p);
        }
    }
    while pts.len() >= 2 && pts.first().unwrap().distance(*pts.last().unwrap()) <= ScreenTolerancePt::CONTOUR_DEDUP_PT {
        pts.pop();
    }
    if pts.len() < 3 {
        return Vec::new();
    }

    // Collapse strictly collinear vertices so straight edges stay single exact lines.
    let mut simplified: Vec<DVec2> = Vec::with_capacity(pts.len());
    let n = pts.len();
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let curr = pts[i];
        let next = pts[(i + 1) % n];
        let d0 = curr - prev;
        let d1 = next - curr;
        let l0 = d0.length();
        let l1 = d1.length();
        if l0 < ScreenTolerancePt::EDGE_LEN_MIN_PT || l1 < ScreenTolerancePt::EDGE_LEN_MIN_PT {
            continue;
        }
        let u0 = d0 / l0;
        let u1 = d1 / l1;
        // Keep vertex if turning angle > ~0.2 deg.
        if u0.dot(u1) < angular::CONTOUR_STRAIGHT_COS {
            simplified.push(curr);
        }
    }
    if simplified.len() >= 3 {
        simplified
    } else {
        pts
    }
}

fn signed_area2(ring: &[DVec2]) -> f64 {
    let n = ring.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        sum += a.x * b.y - b.x * a.y;
    }
    sum
}

fn point_in_tri(p: DVec2, tri: &[DVec2; 3]) -> bool {
    let v0 = tri[1] - tri[0];
    let v1 = tri[2] - tri[0];
    let v2 = p - tri[0];
    let det = v0.x * v1.y - v1.x * v0.y;
    if det.abs() < ScreenTolerancePt::CONTAINMENT_DET_MIN_PT2 {
        return false;
    }
    let u = (v2.x * v1.y - v1.x * v2.y) / det;
    let v = (v0.x * v2.y - v2.x * v0.y) / det;
    let w = 1.0 - u - v;
    u >= -parametric::BARY_LOOSE_EPS && v >= -parametric::BARY_LOOSE_EPS && w >= -parametric::BARY_LOOSE_EPS
}

/// Determines whether the right-hand normal `(dy, -dx)` of `ring` points outward from `tris`.
fn ring_outward_sign(ring: &[DVec2], tris: &[ProjectedTri2D]) -> f64 {
    let n = ring.len();
    let mut best_i = 0usize;
    let mut best_len = 0.0f64;
    for i in 0..n {
        let l = ring[i].distance(ring[(i + 1) % n]);
        if l > best_len {
            best_len = l;
            best_i = i;
        }
    }
    let a = ring[best_i];
    let b = ring[(best_i + 1) % n];
    let d = b - a;
    let len = d.length().max(ScreenTolerancePt::NORMALIZE_LEN_MIN_PT);
    let mid = 0.5 * (a + b);
    let n_right = DVec2::new(d.y / len, -d.x / len);
    let eps = (len * ScreenTolerancePt::CONTOUR_PROBE_RATIO)
        .clamp(ScreenTolerancePt::CONTOUR_PROBE_MIN_PT, ScreenTolerancePt::CONTOUR_PROBE_MAX_PT);
    let probe_r = mid + n_right * eps;
    let probe_l = mid - n_right * eps;
    let in_r = tris.iter().any(|t| point_in_tri(probe_r, &t.p));
    let in_l = tris.iter().any(|t| point_in_tri(probe_l, &t.p));
    if in_l && !in_r {
        1.0
    } else if in_r && !in_l {
        -1.0
    } else if signed_area2(ring) >= 0.0 {
        1.0
    } else {
        -1.0
    }
}

struct TriColorGrid {
    side: usize,
    lo: DVec2,
    scale: DVec2,
    bins: Vec<Vec<usize>>,
}

impl TriColorGrid {
    fn new(tris: &[ProjectedTri2D]) -> Self {
        let mut lo = DVec2::splat(f64::INFINITY);
        let mut hi = DVec2::splat(f64::NEG_INFINITY);
        for t in tris {
            for &p in &t.p {
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        let side = ((tris.len() as f64).sqrt().ceil() as usize).clamp(1, 64);
        let span = (hi - lo).max(DVec2::splat(ScreenTolerancePt::GRID_SPAN_MIN_PT));
        let scale = DVec2::splat(side as f64) / span;
        let mut bins = vec![Vec::new(); side * side];
        for (idx, t) in tris.iter().enumerate() {
            let tlo = t.p[0].min(t.p[1]).min(t.p[2]);
            let thi = t.p[0].max(t.p[1]).max(t.p[2]);
            let (a, b) = (Self::cell(tlo, lo, scale, side), Self::cell(thi, lo, scale, side));
            for y in a.1..=b.1 {
                for x in a.0..=b.0 {
                    bins[y * side + x].push(idx);
                }
            }
        }
        Self { side, lo, scale, bins }
    }

    fn cell(p: DVec2, lo: DVec2, scale: DVec2, side: usize) -> (usize, usize) {
        let c = ((p - lo) * scale).clamp(DVec2::ZERO, DVec2::splat((side - 1) as f64));
        (c.x as usize, c.y as usize)
    }

    fn scan_row(
        &self,
        y: usize,
        xs: std::ops::RangeInclusive<usize>,
        q: DVec2,
        tris: &[ProjectedTri2D],
        best: &mut (f64, usize, ColorRgba),
    ) {
        for x in xs {
            for &idx in self.bins[y * self.side + x].iter().rev() {
                update_nearest_tri_color(q, idx, &tris[idx], best);
            }
        }
    }

    fn sample(&self, q: DVec2, tris: &[ProjectedTri2D]) -> ColorRgba {
        let (cx, cy) = Self::cell(q, self.lo, self.scale, self.side);
        let x0 = cx.saturating_sub(1);
        let x1 = (cx + 1).min(self.side - 1);
        let y0 = cy.saturating_sub(1);
        let y1 = (cy + 1).min(self.side - 1);
        let mut best = (f64::INFINITY, 0usize, ColorRgba::new(0.5, 0.5, 0.5, 1.0));
        for y in y0..=y1 {
            self.scan_row(y, x0..=x1, q, tris, &mut best);
        }
        if best.0.is_finite() {
            return best.2;
        }
        for (idx, tri) in tris.iter().enumerate().rev() {
            update_nearest_tri_color(q, idx, tri, &mut best);
        }
        best.2
    }
}

fn update_nearest_tri_color(q: DVec2, idx: usize, tri: &ProjectedTri2D, best: &mut (f64, usize, ColorRgba)) {
    let snap = ScreenTolerancePt::SAMPLE_SNAP_SQ_PT2;
    for k in 0..3 {
        let d2 = tri.p[k].distance_squared(q);
        let better_snap = d2 < snap && (best.0 >= snap || idx > best.1);
        if better_snap || (best.0 >= snap && d2 < best.0) {
            *best = (d2, idx, tri.vertex_colors[k]);
        }
    }
    if best.0 < snap {
        return;
    }
    for k in 0..3 {
        let a = tri.p[k];
        let b = tri.p[(k + 1) % 3];
        let ab = b - a;
        let ab2 = ab.length_squared();
        if ab2 < ScreenTolerancePt::SEG_LEN_SQ_MIN_PT2 {
            continue;
        }
        let t = ((q - a).dot(ab) / ab2).clamp(0.0, 1.0);
        let d2 = (a + ab * t).distance_squared(q);
        if d2 < best.0 {
            let (ca, cb, tf) = (tri.vertex_colors[k], tri.vertex_colors[(k + 1) % 3], t as f32);
            *best = (
                d2,
                idx,
                ColorRgba::new(
                    ca.r + (cb.r - ca.r) * tf,
                    ca.g + (cb.g - ca.g) * tf,
                    ca.b + (cb.b - ca.b) * tf,
                    ca.a + (cb.a - ca.a) * tf,
                ),
            );
        }
    }
}

fn build_ring_bleed_skirt(
    ring: &[DVec2],
    orig_tris: &[ProjectedTri2D],
    grid: &TriColorGrid,
    out: &mut Vec<ProjectedTri2D>,
) {
    let n = ring.len();
    if n < 3 {
        return;
    }
    let sign = ring_outward_sign(ring, orig_tris);
    let mut edge_normals = Vec::with_capacity(n);
    for i in 0..n {
        let d = ring[(i + 1) % n] - ring[i];
        let l = d.length().max(ScreenTolerancePt::NORMALIZE_LEN_MIN_PT);
        edge_normals.push(DVec2::new(d.y / l, -d.x / l) * sign);
    }

    // Small 0.5pt outward bleed ensures AA edge pixels inside W* n always sample valid shading.
    let bleed = ScreenTolerancePt::GOURAUD_BLEED_PT;
    let mut colors = Vec::with_capacity(n);
    let mut outer_pts = Vec::with_capacity(n);
    for i in 0..n {
        colors.push(grid.sample(ring[i], orig_tris));
        let n_prev = edge_normals[(i + n - 1) % n];
        let n_next = edge_normals[i];
        let sum = n_prev + n_next;
        let sl = sum.length();
        let offset = if sl > angular::MITER_BISECTOR_LEN_MIN {
            let m = sum / sl;
            let denom = m.dot(n_prev).max(angular::CONTOUR_MITER_COS_MIN);
            m * (bleed / denom).min(2.0 * bleed)
        } else {
            n_next * bleed
        };
        outer_pts.push(ring[i] + offset);
    }

    let base_depth = orig_tris.first().map_or(0.0, |t| t.depth + 1.0);
    let front_facing = orig_tris.first().is_none_or(|t| t.front_facing);
    for i in 0..n {
        let j = (i + 1) % n;
        let a = ring[i];
        let b = ring[j];
        let ao = outer_pts[i];
        let bo = outer_pts[j];
        let ca = colors[i];
        let cb = colors[j];
        out.push(ProjectedTri2D {
            source_face: u32::MAX,
            p: [a, b, bo],
            depth: base_depth,
            depth_key: glam::DVec3::ZERO,
            color: ca,
            vertex_colors: [ca, cb, cb],
            front_facing,
        });
        out.push(ProjectedTri2D {
            source_face: u32::MAX,
            p: [a, bo, ao],
            depth: base_depth,
            depth_key: glam::DVec3::ZERO,
            color: ca,
            vertex_colors: [ca, cb, ca],
            front_facing,
        });
    }
}

/// Builds exact dissolved 2D clip contours AND prepends a subtle 0.5pt outward bleed skirt
/// underneath `tris` so PDF `W* n /Sh sh` (and SVG `<clipPath>`) gets full analytical
/// antialiasing with zero geometric distortion on both curved surfaces and sharp polyhedra.
pub fn build_smooth_clip_and_skirt(tris: &mut Vec<ProjectedTri2D>) -> Vec<ClipContour2D> {
    if tris.is_empty() {
        return Vec::new();
    }
    let subj_tris: Vec<[[f64; 2]; 3]> = tris.iter().filter_map(|t| ccw_tri_2d(t.p[0], t.p[1], t.p[2])).collect();
    if subj_tris.is_empty() {
        return Vec::new();
    }
    let subj_refs: Vec<&[[f64; 2]]> = subj_tris.iter().map(|t| t.as_slice()).collect();
    let shapes =
        i_overlay::float::overlay::FloatOverlay::with_subj(&subj_refs).overlay(OverlayRule::Union, FillRule::NonZero);

    let mut clean_rings: Vec<Vec<DVec2>> = Vec::new();
    for shape in shapes {
        for raw_ring in shape {
            let ring = clean_closed_ring(&raw_ring);
            if ring.len() >= 3 && signed_area2(&ring).abs() > ScreenTolerancePt::CONTOUR_DOUBLE_AREA_MIN_PT2 {
                clean_rings.push(ring);
            }
        }
    }
    if clean_rings.is_empty() {
        return Vec::new();
    }

    let mut clip_contours = Vec::with_capacity(clean_rings.len());
    let color_grid = TriColorGrid::new(tris);
    let mut skirt_tris = Vec::new();
    for ring in clean_rings {
        build_ring_bleed_skirt(&ring, tris, &color_grid, &mut skirt_tris);
        clip_contours.push(ClipContour2D { points: ring });
    }

    if !skirt_tris.is_empty() {
        // Place skirt triangles BEFORE original triangles so interior shading is untouched.
        skirt_tris.append(tris);
        *tris = skirt_tris;
    }
    clip_contours
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polygon_clip_preserves_exact_vertices_and_adds_bleed_skirt() {
        let n = 12;
        let r = 20.0_f64;
        let c = ColorRgba::new(0.8, 0.3, 0.2, 1.0);
        let mut tris = Vec::new();
        for i in 0..n {
            let a0 = 2.0 * std::f64::consts::PI * (i as f64) / (n as f64);
            let a1 = 2.0 * std::f64::consts::PI * ((i + 1) as f64) / (n as f64);
            tris.push(ProjectedTri2D {
                source_face: u32::MAX,
                p: [DVec2::ZERO, DVec2::new(r * a0.cos(), r * a0.sin()), DVec2::new(r * a1.cos(), r * a1.sin())],
                depth: 1.0,
                depth_key: glam::DVec3::splat(-1.),
                color: c,
                vertex_colors: [c, c, c],
                front_facing: true,
            });
        }
        let orig_len = tris.len();
        let contours = build_smooth_clip_and_skirt(&mut tris);
        assert_eq!(contours.len(), 1);
        assert_eq!(contours[0].points.len(), n);
        assert_eq!(tris.len(), orig_len + 2 * n);
        for p in &contours[0].points {
            assert!((p.length() - r).abs() < 1e-6);
        }
    }

    #[test]
    fn hexagon_cube_silhouette_stays_strictly_polygonal() {
        let c = ColorRgba::new(0.2, 0.4, 0.8, 1.0);
        let mut tris = vec![
            ProjectedTri2D {
                source_face: u32::MAX,
                p: [DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0), DVec2::new(10.0, 10.0)],
                depth: 1.0,
                depth_key: glam::DVec3::splat(-1.),
                color: c,
                vertex_colors: [c, c, c],
                front_facing: true,
            },
            ProjectedTri2D {
                source_face: u32::MAX,
                p: [DVec2::new(0.0, 0.0), DVec2::new(10.0, 10.0), DVec2::new(0.0, 10.0)],
                depth: 1.0,
                depth_key: glam::DVec3::splat(-1.),
                color: c,
                vertex_colors: [c, c, c],
                front_facing: true,
            },
        ];
        let contours = build_smooth_clip_and_skirt(&mut tris);
        assert_eq!(contours.len(), 1);
        assert_eq!(contours[0].points.len(), 4);
    }

    #[test]
    fn bleed_skirt_samples_frontmost_triangle_at_shared_rim_vertex() {
        let dark = ColorRgba::new(0.05, 0.05, 0.05, 1.0);
        let bright = ColorRgba::new(0.95, 0.80, 0.15, 1.0);
        // Painter's order: dark back cap (index 0) behind bright lit cone wall (index 1),
        // sharing the rim edge (0,0)-(10,0).
        let tris = vec![
            ProjectedTri2D {
                source_face: 0,
                p: [DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0), DVec2::new(5.0, 5.0)],
                depth: 2.0,
                depth_key: glam::DVec3::splat(-2.0),
                color: dark,
                vertex_colors: [dark, dark, dark],
                front_facing: false,
            },
            ProjectedTri2D {
                source_face: 1,
                p: [DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0), DVec2::new(5.0, 8.0)],
                depth: 1.0,
                depth_key: glam::DVec3::splat(-1.0),
                color: bright,
                vertex_colors: [bright, bright, bright],
                front_facing: true,
            },
        ];
        let grid = TriColorGrid::new(&tris);
        let sampled = grid.sample(DVec2::new(0.0, 0.0), &tris);
        assert!(
            sampled.r > 0.8 && sampled.g > 0.7,
            "bleed skirt must sample frontmost lit triangle color, got {sampled:?}"
        );
    }
}
