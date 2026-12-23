use crate::tolerance::{angular, parametric, ScreenTolerancePt, WorldTolerance};
use glam::{DVec2, DVec3};
use parry3d_f64::na::{Point3, Vector3};
use parry3d_f64::query::{Ray, RayCast};
use parry3d_f64::shape::TriMesh as ParryTriMesh;

use crate::mesh::TriMesh3D;
use crate::types::{ColorRgba, TuningSpec};
use crate::{CameraSpec, VisibilityContext};

#[derive(Clone, Debug)]
pub struct CurveSegment2D {
    /// Projected arc length before this fragment in the same stroke run.
    pub dash_offset_pt: f64,
    pub points: Vec<DVec2>,
    pub colors: Option<Vec<ColorRgba>>,
    pub visible: bool,
}

impl CurveSegment2D {
    /// Only changing RGB values require per-edge paint operations.
    pub fn varying_color(&self) -> bool {
        self.colors
            .as_ref()
            .is_some_and(|colors| colors.windows(2).any(|p| (p[0].r, p[0].g, p[0].b) != (p[1].r, p[1].g, p[1].b)))
    }

    pub fn needs_dash_expansion(&self, pen: &crate::StrokeStyle) -> bool {
        !pen.dash_pt.is_empty()
            && (pen.line_join != crate::LineJoin::Round || pen.line_cap != crate::LineCap::Round)
            && self.varying_color()
    }

    pub fn dash_interval_bound(&self, pen: &crate::StrokeStyle) -> usize {
        let period = pen.dash_pt.iter().copied().map(f64::from).sum::<f64>();
        let length = self.points.windows(2).map(|pair| pair[0].distance(pair[1])).sum::<f64>();
        if period <= 0. || !period.is_finite() || !length.is_finite() || pen.dash_pt.iter().any(|d| *d < 0.) {
            return usize::MAX;
        }
        ((length / period).ceil() as usize).saturating_add(1).saturating_mul(pen.dash_pt.len())
    }
}

#[derive(Clone, Debug)]
pub struct HlrCurveResult {
    pub polylines: Vec<CurveSegment2D>,
}

/// Uniform 2D screen-space tile grid accelerating edge-curve intersection queries.
pub(super) struct EdgeTileGrid {
    cols: usize,
    rows: usize,
    w: f64,
    h: f64,
    edges: Vec<(DVec2, DVec2)>,
    tiles: Vec<Vec<usize>>,
}

impl EdgeTileGrid {
    pub(crate) fn new(w: f64, h: f64, cols: usize, rows: usize) -> Self {
        Self { cols, rows, w: w.max(1.0), h: h.max(1.0), edges: Vec::new(), tiles: vec![Vec::new(); cols * rows] }
    }

    fn cell_range(&self, a: DVec2, b: DVec2) -> (usize, usize, usize, usize) {
        let c0 = ((a.x.min(b.x) / self.w) * self.cols as f64).floor() as isize;
        let c1 = ((a.x.max(b.x) / self.w) * self.cols as f64).floor() as isize;
        let r0 = ((a.y.min(b.y) / self.h) * self.rows as f64).floor() as isize;
        let r1 = ((a.y.max(b.y) / self.h) * self.rows as f64).floor() as isize;

        let max_c = self.cols as isize - 1;
        let max_r = self.rows as isize - 1;
        (
            c0.clamp(0, max_c) as usize,
            c1.clamp(0, max_c) as usize,
            r0.clamp(0, max_r) as usize,
            r1.clamp(0, max_r) as usize,
        )
    }

    fn insert(&mut self, a: DVec2, b: DVec2) {
        let idx = self.edges.len();
        self.edges.push((a, b));
        let (c0, c1, r0, r1) = self.cell_range(a, b);
        for r in r0..=r1 {
            for c in c0..=c1 {
                self.tiles[r * self.cols + c].push(idx);
            }
        }
    }

    fn collect_tile_intersections(&self, tile_idx: usize, a: DVec2, b: DVec2, out_ts: &mut Vec<f64>) {
        for &edge_idx in &self.tiles[tile_idx] {
            let (p, q) = self.edges[edge_idx];
            if let Some(t) = seg_intersect_2d(a, b, p, q) {
                if t > parametric::T_SEG_MIN && t < 1.0 - parametric::T_SEG_MIN {
                    out_ts.push(t);
                }
            }
        }
    }

    fn collect_intersections(&self, a: DVec2, b: DVec2, out_ts: &mut Vec<f64>) {
        let (c0, c1, r0, r1) = self.cell_range(a, b);
        for r in r0..=r1 {
            for c in c0..=c1 {
                self.collect_tile_intersections(r * self.cols + c, a, b, out_ts);
            }
        }
    }
}

fn seg_intersect_2d(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> Option<f64> {
    let r = b - a;
    let s = d - c;
    let denom = r.x * s.y - r.y * s.x;
    if denom.abs() < ScreenTolerancePt::INTERSECTION_DET_MIN_PT2 {
        return None;
    }
    let qp = c - a;
    let t = (qp.x * s.y - qp.y * s.x) / denom;
    let u = (qp.x * r.y - qp.y * r.x) / denom;
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
        Some(t)
    } else {
        None
    }
}

pub(super) fn build_occluder_bvh(occluders: &[&TriMesh3D]) -> Option<(ParryTriMesh, f64)> {
    let mut pts = Vec::new();
    let mut tris = Vec::new();
    let mut min_p = DVec3::splat(f64::INFINITY);
    let mut max_p = DVec3::splat(f64::NEG_INFINITY);

    for mesh in occluders {
        let base = pts.len() as u32;
        for v in &mesh.vertices {
            pts.push(Point3::new(v.pos.x, v.pos.y, v.pos.z));
            min_p = min_p.min(v.pos);
            max_p = max_p.max(v.pos);
        }
        for &[i0, i1, i2] in &mesh.indices {
            tris.push([base + i0 as u32, base + i1 as u32, base + i2 as u32]);
        }
    }
    if tris.is_empty() {
        return None;
    }
    let scale = (max_p - min_p).length().max(WorldTolerance::SCALE_FLOOR);
    Some((ParryTriMesh::new(pts, tris), scale))
}

fn insert_mesh_edges_into_grid(
    grid: &mut EdgeTileGrid,
    mesh: &TriMesh3D,
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) {
    // Project shared vertices once. Only partially visible triangles need clipping.
    let screen: Vec<_> = mesh.vertices.iter().map(|v| camera.project_point(v.pos, viewport_pt).map(|p| p.0)).collect();
    for ids in &mesh.indices {
        if let [Some(a), Some(b), Some(c)] = ids.map(|i| screen[i]) {
            grid.insert(a, b);
            grid.insert(b, c);
            grid.insert(c, a);
            continue;
        }
        let pts = ids.map(|i| mesh.vertices[i].pos);
        camera.clip_triangle(pts, |weights| {
            let [Some((a, _)), Some((b, _)), Some((c, _))] =
                weights.map(|w| camera.project_point(crate::geometry::clip::mix(pts, w), viewport_pt))
            else {
                return;
            };
            grid.insert(a, b);
            grid.insert(b, c);
            grid.insert(c, a);
        });
    }
}

pub(super) fn build_edge_tile_grid(
    occluders: &[&TriMesh3D],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> EdgeTileGrid {
    let mut grid = EdgeTileGrid::new(viewport_pt.0, viewport_pt.1, 24, 24);
    for mesh in occluders {
        insert_mesh_edges_into_grid(&mut grid, mesh, camera, viewport_pt);
    }
    grid
}

/// Visit each candidate once. A coplanar hit at the origin cannot stall or
/// hide a second sheet an arbitrarily short distance along the segment.
fn collect_3d_penetration_ts(p0: DVec3, p1: DVec3, bvh: &ParryTriMesh, plane_eps: f64, out_ts: &mut Vec<f64>) {
    use parry3d_f64::query::visitors::RayIntersectionsVisitor;
    let d = p1 - p0;
    let length = d.length();
    if length <= WorldTolerance::HLR_SEGMENT_MIN {
        return;
    }
    let ray = Ray::new(Point3::from(p0.to_array()), Vector3::from((d / length).to_array()));
    let mut visit = |&id: &u32| {
        let tri = bvh.triangle(id);
        let [a, b, c] = [tri.a, tri.b, tri.c].map(|p| DVec3::new(p.x, p.y, p.z));
        let n = (b - a).cross(c - a).normalize_or_zero();
        let (d0, d1) = ((p0 - a).dot(n), (p1 - a).dot(n));
        if d0.min(d1) < -plane_eps && d0.max(d1) > plane_eps {
            if let Some(t) = crate::mesh::intersect_seg_tri(p0, d, a, b, c) {
                out_ts.push(t);
            }
        }
        true
    };
    bvh.qbvh().traverse_depth_first(&mut RayIntersectionsVisitor::new(&ray, length, &mut visit));
}

/// Evaluates visibility of a 3D midpoint by offsetting toward the camera by ray_eps
/// to avoid surface Z-fighting and finite-tessellation chord sagitta artifacts.
pub(super) fn is_midpoint_visible(
    mid_3d: DVec3,
    bvh_opt: Option<&(ParryTriMesh, f64)>,
    camera: &CameraSpec,
    tuning: &TuningSpec,
    grids: &[super::grid_hit::GridRange],
) -> bool {
    let Some((bvh, scale)) = bvh_opt else {
        return true;
    };
    let view_dir = camera.view_dir_from(mid_3d);
    if view_dir.length_squared() < angular::DIRECTION_LEN_SQ_MIN {
        return true;
    }
    let dist_to_cam = camera.ray_limit(mid_3d);
    if dist_to_cam < WorldTolerance::HLR_RAY_MIN {
        return true;
    }

    let ray_eps = WorldTolerance::from_scale(*scale, tuning).hlr_ray_bias;
    let start = mid_3d + view_dir * ray_eps;
    let max_toi = (dist_to_cam - ray_eps).max(0.0);
    let ray = Ray::new(Point3::new(start.x, start.y, start.z), Vector3::new(view_dir.x, view_dir.y, view_dir.z));
    if grids.is_empty() {
        return bvh.cast_local_ray(&ray, max_toi, false).is_none();
    }
    use parry3d_f64::query::visitors::RayIntersectionsVisitor;
    let mut visible = true;
    let mut visit = |&id: &u32| {
        if bvh.triangle(id).cast_local_ray(&ray, max_toi, false).is_some()
            && !super::grid_hit::self_hit(grids, bvh, id as usize, mid_3d, view_dir, ray_eps)
        {
            visible = false;
        }
        visible
    };
    bvh.qbvh().traverse_depth_first(&mut RayIntersectionsVisitor::new(&ray, max_toi, &mut visit));
    visible
}

pub(crate) fn screen_s_to_world_t(s: f64, z0: f64, z1: f64, is_ortho: bool) -> f64 {
    if is_ortho {
        return s.clamp(0.0, 1.0);
    }
    let denom = (1.0 - s) * z1 + s * z0;
    if denom.abs() < WorldTolerance::PERSPECTIVE_DEPTH_MIN {
        s.clamp(0.0, 1.0)
    } else {
        (s * z0 / denom).clamp(0.0, 1.0)
    }
}

pub(super) fn world_t_to_screen_s(t: f64, z0: f64, z1: f64, is_ortho: bool) -> f64 {
    if is_ortho {
        return t.clamp(0.0, 1.0);
    }
    let denom = (1.0 - t) * z0 + t * z1;
    if denom.abs() < WorldTolerance::PERSPECTIVE_DEPTH_MIN {
        t.clamp(0.0, 1.0)
    } else {
        (t * z1 / denom).clamp(0.0, 1.0)
    }
}

pub(super) fn collect_events(
    ctx: &VisibilityContext,
    [q0, q1]: [DVec3; 2],
    [(s0, z0), (s1, z1)]: [(DVec2, f64); 2],
    ts: &mut Vec<f64>,
) {
    let start = ts.len();
    ctx.grid.collect_intersections(s0, s1, ts);
    for t in &mut ts[start..] {
        *t = screen_s_to_world_t(*t, z0, z1, ctx.camera.is_orthographic());
    }
    if let Some((bvh, _)) = &ctx.bvh {
        collect_3d_penetration_ts(q0, q1, bvh, ctx.tuning.hlr_pierce_eps, ts);
    }
}

pub(super) fn sort_events(ts: &mut Vec<f64>) {
    ts.sort_by(f64::total_cmp);
    ts.dedup_by(|a, b| (*a - *b).abs() < parametric::T_DEDUP_EPS);
}

pub(crate) fn split_curve_segment(
    p0: DVec3,
    p1: DVec3,
    ctx: &VisibilityContext,
    out_pieces: &mut Vec<(DVec2, DVec2, bool, f64, f64)>,
) {
    let (camera, viewport_pt) = (&ctx.camera, ctx.viewport_pt);
    let Some((q0, q1, lo, hi)) = camera.clip_segment_near_far(p0, p1) else {
        return;
    };
    let (Some((s0, z0)), Some((s1, z1))) =
        (camera.project_point(q0, viewport_pt), camera.project_point(q1, viewport_pt))
    else {
        return;
    };

    let is_ortho = camera.is_orthographic();
    let mut split_ts = vec![0., 1.];
    collect_events(ctx, [q0, q1], [(s0, z0), (s1, z1)], &mut split_ts);
    sort_events(&mut split_ts);

    for pair in split_ts.windows(2) {
        let (ta, tb) = (pair[0], pair[1]);
        if tb - ta < parametric::T_SEG_MIN {
            continue;
        }
        let mid_3d = q0.lerp(q1, 0.5 * (ta + tb));
        let visible = ctx.point_visible(mid_3d);
        let sa = world_t_to_screen_s(ta, z0, z1, is_ortho);
        let sb = world_t_to_screen_s(tb, z0, z1, is_ortho);
        out_pieces.push((s0.lerp(s1, sa), s0.lerp(s1, sb), visible, lo + ta * (hi - lo), lo + tb * (hi - lo)));
    }
}

pub(crate) fn lerp_rgba(a: ColorRgba, b: ColorRgba, t: f64) -> ColorRgba {
    let f = t.clamp(0.0, 1.0) as f32;
    ColorRgba::new(a.r + (b.r - a.r) * f, a.g + (b.g - a.g) * f, a.b + (b.b - a.b) * f, a.a + (b.a - a.a) * f)
}

pub(crate) fn try_append_piece(
    polylines: &mut [CurveSegment2D],
    a: DVec2,
    b: DVec2,
    visible: bool,
    col_pair: Option<(ColorRgba, ColorRgba)>,
) -> bool {
    let Some(last) = polylines.last_mut() else {
        return false;
    };
    if last.visible != visible || last.colors.is_some() != col_pair.is_some() {
        return false;
    }
    let Some(&tail) = last.points.last() else {
        return false;
    };
    if tail.distance(a) >= crate::ScreenTolerancePt::CONTOUR_SNAP_PT {
        return false;
    }
    last.points.push(b);
    if let (Some(cols), Some((_, cb))) = (&mut last.colors, col_pair) {
        cols.push(cb);
    }
    true
}

/// Chains consecutive sub-segments with identical visibility to preserve PDF dash phase.
pub(crate) type HlrColorPiece = (DVec2, DVec2, bool, Option<(ColorRgba, ColorRgba)>);

pub(crate) fn chain_curve_pieces(pieces: Vec<HlrColorPiece>) -> Vec<CurveSegment2D> {
    let mut polylines: Vec<CurveSegment2D> = Vec::new();
    for (a, b, visible, col_pair) in pieces {
        if !try_append_piece(&mut polylines, a, b, visible, col_pair) {
            let colors = col_pair.map(|(ca, cb)| vec![ca, cb]);
            polylines.push(CurveSegment2D { points: vec![a, b], colors, visible, dash_offset_pt: 0. });
        }
    }
    polylines
}

/// Exact 1D space-curve HLR with optional per-vertex color interpolation along split segments.
pub fn clip_curve_hlr_colored(
    curve_pts: &[DVec3],
    vertex_colors: Option<&[ColorRgba]>,
    occluders: &[&TriMesh3D],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> HlrCurveResult {
    clip_curve_hlr_colored_with_tuning(curve_pts, vertex_colors, occluders, camera, viewport_pt, &TuningSpec::default())
}

/// Exact 1D space-curve HLR with explicit TuningSpec ray biases and pierce tolerance.
pub fn clip_curve_hlr_colored_with_tuning(
    curve_pts: &[DVec3],
    vertex_colors: Option<&[ColorRgba]>,
    occluders: &[&TriMesh3D],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    tuning: &TuningSpec,
) -> HlrCurveResult {
    if curve_pts.len() < 2 {
        return HlrCurveResult { polylines: Vec::new() };
    }

    let ctx = VisibilityContext::build(occluders, *camera, viewport_pt, *tuning);
    clip_curve_hlr_with_ctx(curve_pts, vertex_colors, &ctx)
}

/// Exact 1D space-curve HLR per docs/ARCHITECTURE.md (curve visibility).
pub fn clip_curve_hlr(
    curve_pts: &[DVec3],
    occluders: &[&TriMesh3D],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> HlrCurveResult {
    clip_curve_hlr_colored(curve_pts, None, occluders, camera, viewport_pt)
}

/// Exact 1D space-curve HLR reusing a prebuilt BVH and EdgeTileGrid from VisibilityContext.
pub fn clip_curve_hlr_with_ctx(
    curve_pts: &[DVec3],
    vertex_colors: Option<&[ColorRgba]>,
    ctx: &VisibilityContext,
) -> HlrCurveResult {
    if curve_pts.len() < 2 {
        return HlrCurveResult { polylines: Vec::new() };
    }
    let use_cols = vertex_colors.filter(|c| c.len() == curve_pts.len());
    let mut colored_pieces = Vec::new();
    let mut seg_pieces = Vec::new();

    for i in 0..(curve_pts.len() - 1) {
        let p0 = curve_pts[i];
        let p1 = curve_pts[i + 1];
        seg_pieces.clear();
        split_curve_segment(p0, p1, ctx, &mut seg_pieces);
        for &(a, b, vis, ta, tb) in &seg_pieces {
            let cols = use_cols.map(|c| (lerp_rgba(c[i], c[i + 1], ta), lerp_rgba(c[i], c[i + 1], tb)));
            colored_pieces.push((a, b, vis, cols));
        }
    }
    HlrCurveResult { polylines: chain_curve_pieces(colored_pieces) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_segment_pierces_more_than_eight_sheets() {
        let meshes: Vec<_> = (1..=12)
            .map(|i| {
                let z = i as f64;
                crate::build_polyhedron(
                    &[DVec3::new(-1., -1., z), DVec3::new(1., -1., z), DVec3::new(0., 1., z)],
                    &[vec![0, 1, 2]],
                )
                .unwrap()
            })
            .collect();
        let (bvh, _) = build_occluder_bvh(&meshes.iter().collect::<Vec<_>>()).unwrap();
        let mut ts = Vec::new();
        collect_3d_penetration_ts(DVec3::ZERO, DVec3::Z * 13., &bvh, 1e-9, &mut ts);
        sort_events(&mut ts);
        assert_eq!(ts.len(), 12);
        assert!(ts.windows(2).all(|w| w[1] > w[0]));
    }

    #[test]
    fn coplanar_run_does_not_skip_close_crossings() {
        for scale in [0.01, 1., 1000.] {
            let wall = |x| {
                crate::build_polyhedron(
                    &[DVec3::new(x, -1., -1.) * scale, DVec3::new(x, 1., -1.) * scale, DVec3::new(x, 0., 1.) * scale],
                    &[vec![0, 1, 2]],
                )
                .unwrap()
            };
            let floor =
                crate::build_polyhedron(&[DVec3::ZERO, DVec3::X * scale, DVec3::Y * scale], &[vec![0, 1, 2]]).unwrap();
            let (bvh, _) = build_occluder_bvh(&[&floor, &wall(0.5), &wall(0.5000001)]).unwrap();
            let mut ts = vec![];
            collect_3d_penetration_ts(DVec3::ZERO, DVec3::X * scale, &bvh, 1e-9 * scale, &mut ts);
            sort_events(&mut ts);
            assert_eq!(ts.len(), 2);
            assert!((ts[1] - 0.5000001).abs() < 1e-12);
        }
    }
}
