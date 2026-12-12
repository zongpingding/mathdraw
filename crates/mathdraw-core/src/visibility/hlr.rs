use glam::{DVec2, DVec3};
use parry3d_f64::na::{Point3, Vector3};
use parry3d_f64::query::{Ray, RayCast};
use parry3d_f64::shape::TriMesh as ParryTriMesh;

use crate::camera::CameraSpec;
use crate::tolerance::{angular, parametric, WorldTolerance};
use crate::mesh::TriMesh3D;
use crate::types::{ColorRgba, TuningSpec};

#[derive(Clone, Debug)]
pub struct CurveSegment2D {
    pub points: Vec<DVec2>,
    pub colors: Option<Vec<ColorRgba>>,
    pub visible: bool,
}

#[derive(Clone, Debug)]
pub struct HlrCurveResult {
    pub polylines: Vec<CurveSegment2D>,
}

/// Uniform 2D screen-space tile grid accelerating edge-curve intersection queries.
pub struct EdgeTileGrid {
    cols: usize,
    rows: usize,
    w: f64,
    h: f64,
    edges: Vec<(DVec2, DVec2)>,
    tiles: Vec<Vec<usize>>,
}

impl EdgeTileGrid {
    fn new(w: f64, h: f64, cols: usize, rows: usize) -> Self {
        Self {
            cols,
            rows,
            w: w.max(1.0),
            h: h.max(1.0),
            edges: Vec::new(),
            tiles: vec![Vec::new(); cols * rows],
        }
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

    fn collect_tile_intersections(
        &self,
        tile_idx: usize,
        a: DVec2,
        b: DVec2,
        out_ts: &mut Vec<f64>,
    ) {
        for &edge_idx in &self.tiles[tile_idx] {
            let (p, q) = self.edges[edge_idx];
            if let Some(t) = seg_intersect_2d(a, b, p, q) {
                if t > 1e-4 && t < 1.0 - 1e-4 {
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
    if denom.abs() < 1e-10 {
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

fn build_occluder_bvh(occluders: &[&TriMesh3D]) -> Option<(ParryTriMesh, f64)> {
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
    let scale = (max_p - min_p).length().max(1.0);
    Some((ParryTriMesh::new(pts, tris), scale))
}

fn insert_mesh_edges_into_grid(
    grid: &mut EdgeTileGrid,
    mesh: &TriMesh3D,
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) {
    for &[i0, i1, i2] in &mesh.indices {
        let p0 = camera.project_point(mesh.vertices[i0].pos, viewport_pt);
        let p1 = camera.project_point(mesh.vertices[i1].pos, viewport_pt);
        let p2 = camera.project_point(mesh.vertices[i2].pos, viewport_pt);
        if let (Some((a, _)), Some((b, _)), Some((c, _))) = (p0, p1, p2) {
            grid.insert(a, b);
            grid.insert(b, c);
            grid.insert(c, a);
        }
    }
}

fn build_edge_tile_grid(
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

/// Collects 3D curve-triangle penetration parameters via parry3d BVH ray marching.
/// Filters out coplanar surface jitter by requiring endpoints to straddle +/- plane_eps.
fn collect_3d_penetration_ts(
    p0: DVec3,
    p1: DVec3,
    bvh: &ParryTriMesh,
    plane_eps: f64,
    out_ts: &mut Vec<f64>,
) {
    let seg_vec = p1 - p0;
    let seg_len = seg_vec.length();
    if seg_len <= 1e-9 {
        return;
    }

    let dir = seg_vec / seg_len;
    let mut t_cursor = 0.0;
    for _ in 0..8 {
        let remaining = (1.0 - t_cursor) * seg_len;
        if remaining <= 1e-6 {
            break;
        }
        let origin = p0 + dir * (t_cursor * seg_len);
        let ray = Ray::new(
            Point3::new(origin.x, origin.y, origin.z),
            Vector3::new(dir.x, dir.y, dir.z),
        );
        let Some(hit) = bvh.cast_local_ray_and_get_normal(&ray, remaining, false) else {
            break;
        };

        let t_hit = t_cursor + hit.time_of_impact / seg_len;
        let hit_pt = p0 + seg_vec * t_hit;
        let n = DVec3::new(hit.normal.x, hit.normal.y, hit.normal.z);
        let d0 = (p0 - hit_pt).dot(n);
        let d1 = (p1 - hit_pt).dot(n);
        let crosses_plane = (d0 < -plane_eps && d1 > plane_eps)
            || (d0 > plane_eps && d1 < -plane_eps);
        if crosses_plane && t_hit > 1e-4 && t_hit < 1.0 - 1e-4 {
            out_ts.push(t_hit);
        }
        t_cursor = t_hit + 1e-4;
    }
}

/// Evaluates visibility of a 3D midpoint by offsetting toward the camera by ray_eps
/// to avoid surface Z-fighting and finite-tessellation chord sagitta artifacts.
fn is_midpoint_visible(
    mid_3d: DVec3,
    bvh_opt: Option<&(ParryTriMesh, f64)>,
    camera: &CameraSpec,
    tuning: &TuningSpec,
) -> bool {
    let Some((bvh, scale)) = bvh_opt else {
        return true;
    };
    let view_dir = camera.view_dir_from(mid_3d);
    if view_dir.length_squared() < angular::UNIT_VEC_LEN_EPS {
        return true;
    }
    let dist_to_cam = if camera.is_orthographic() {
        (camera.camera_depth(mid_3d) - camera.near_plane()).max(0.0)
    } else {
        (camera.eye - mid_3d).length()
    };
    if dist_to_cam < 1e-6 {
        return true;
    }

    let wtol = WorldTolerance::from_scale(*scale, tuning);
    let ray_eps = wtol.hlr_ray_bias;
    let start = mid_3d + view_dir * ray_eps;
    let max_toi = (dist_to_cam - ray_eps - 1e-4).max(0.0);
    let ray = Ray::new(
        Point3::new(start.x, start.y, start.z),
        Vector3::new(view_dir.x, view_dir.y, view_dir.z),
    );
    bvh.cast_local_ray(&ray, max_toi, false).is_none()
}

fn screen_s_to_world_t(s: f64, z0: f64, z1: f64, is_ortho: bool) -> f64 {
    if is_ortho {
        return s.clamp(0.0, 1.0);
    }
    let denom = (1.0 - s) * z1 + s * z0;
    if denom.abs() < 1e-12 {
        s.clamp(0.0, 1.0)
    } else {
        (s * z0 / denom).clamp(0.0, 1.0)
    }
}

fn world_t_to_screen_s(t: f64, z0: f64, z1: f64, is_ortho: bool) -> f64 {
    if is_ortho {
        return t.clamp(0.0, 1.0);
    }
    let denom = (1.0 - t) * z0 + t * z1;
    if denom.abs() < 1e-12 {
        t.clamp(0.0, 1.0)
    } else {
        (t * z1 / denom).clamp(0.0, 1.0)
    }
}

#[allow(clippy::too_many_arguments)]
fn split_curve_segment(
    p0: DVec3,
    p1: DVec3,
    grid: &EdgeTileGrid,
    bvh_opt: Option<&(ParryTriMesh, f64)>,
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    tuning: &TuningSpec,
    out_pieces: &mut Vec<(DVec2, DVec2, bool)>,
) {
    let Some((q0, q1, _, _)) = camera.clip_segment_near_far(p0, p1) else {
        return;
    };
    let (Some((s0, z0)), Some((s1, z1))) = (
        camera.project_point(q0, viewport_pt),
        camera.project_point(q1, viewport_pt),
    ) else {
        return;
    };

    let is_ortho = camera.is_orthographic();
    let mut screen_ss = Vec::new();
    grid.collect_intersections(s0, s1, &mut screen_ss);
    let mut split_ts = vec![0.0_f64, 1.0_f64];
    for s in screen_ss {
        split_ts.push(screen_s_to_world_t(s, z0, z1, is_ortho));
    }
    if let Some((bvh, _)) = bvh_opt {
        collect_3d_penetration_ts(q0, q1, bvh, tuning.hlr_pierce_eps, &mut split_ts);
    }

    split_ts.sort_by(|a, b| a.total_cmp(b));
    split_ts.dedup_by(|a, b| (*a - *b).abs() < parametric::T_DEDUP_EPS);

    for pair in split_ts.windows(2) {
        let (ta, tb) = (pair[0], pair[1]);
        if tb - ta < parametric::T_SEG_MIN {
            continue;
        }
        let mid_3d = q0.lerp(q1, 0.5 * (ta + tb));
        let visible = is_midpoint_visible(mid_3d, bvh_opt, camera, tuning);
        let sa = world_t_to_screen_s(ta, z0, z1, is_ortho);
        let sb = world_t_to_screen_s(tb, z0, z1, is_ortho);
        out_pieces.push((s0.lerp(s1, sa), s0.lerp(s1, sb), visible));
    }
}

fn lerp_rgba(a: ColorRgba, b: ColorRgba, t: f64) -> ColorRgba {
    let f = t.clamp(0.0, 1.0) as f32;
    ColorRgba::new(
        a.r + (b.r - a.r) * f,
        a.g + (b.g - a.g) * f,
        a.b + (b.b - a.b) * f,
        a.a + (b.a - a.a) * f,
    )
}

fn try_append_piece(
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
    if tail.distance(a) >= 0.25 {
        return false;
    }
    last.points.push(b);
    if let (Some(cols), Some((_, cb))) = (&mut last.colors, col_pair) {
        cols.push(cb);
    }
    true
}

/// Chains consecutive sub-segments with identical visibility to preserve PDF dash phase.
type HlrColorPiece = (DVec2, DVec2, bool, Option<(ColorRgba, ColorRgba)>);

fn chain_curve_pieces(
    pieces: Vec<HlrColorPiece>,
) -> Vec<CurveSegment2D> {
    let mut polylines: Vec<CurveSegment2D> = Vec::new();
    for (a, b, visible, col_pair) in pieces {
        if !try_append_piece(&mut polylines, a, b, visible, col_pair) {
            let colors = col_pair.map(|(ca, cb)| vec![ca, cb]);
            polylines.push(CurveSegment2D {
                points: vec![a, b],
                colors,
                visible,
            });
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
    clip_curve_hlr_colored_with_tuning(
        curve_pts,
        vertex_colors,
        occluders,
        camera,
        viewport_pt,
        &TuningSpec::default(),
    )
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
        return HlrCurveResult {
            polylines: Vec::new(),
        };
    }

    let use_cols = vertex_colors.filter(|c| c.len() == curve_pts.len());
    let bvh_opt = build_occluder_bvh(occluders);
    let grid = build_edge_tile_grid(occluders, camera, viewport_pt);
    let mut colored_pieces = Vec::new();
    let mut seg_pieces = Vec::new();

    for i in 0..(curve_pts.len() - 1) {
        let p0 = curve_pts[i];
        let p1 = curve_pts[i + 1];
        seg_pieces.clear();
        split_curve_segment(
            p0,
            p1,
            &grid,
            bvh_opt.as_ref(),
            camera,
            viewport_pt,
            tuning,
            &mut seg_pieces,
        );
        if let Some(cols) = use_cols {
            let (c0, c1) = (cols[i], cols[i + 1]);
            let s0 = camera.project_point(p0, viewport_pt).map(|v| v.0);
            let s1 = camera.project_point(p1, viewport_pt).map(|v| v.0);
            for (a, b, vis) in seg_pieces.drain(..) {
                let (ta, tb) = match (s0, s1) {
                    (Some(u0), Some(u1)) if u1.distance_squared(u0) > 1e-10 => {
                        let d = u1 - u0;
                        let l2 = d.length_squared();
                        (
                            ((a - u0).dot(d) / l2).clamp(0.0, 1.0),
                            ((b - u0).dot(d) / l2).clamp(0.0, 1.0),
                        )
                    }
                    _ => (0.0, 1.0),
                };
                colored_pieces.push((
                    a,
                    b,
                    vis,
                    Some((lerp_rgba(c0, c1, ta), lerp_rgba(c0, c1, tb))),
                ));
            }
        } else {
            for (a, b, vis) in seg_pieces.drain(..) {
                colored_pieces.push((a, b, vis, None));
            }
        }
    }

    HlrCurveResult {
        polylines: chain_curve_pieces(colored_pieces),
    }
}

/// Exact 1D space-curve HLR per ARCHITECTURE.md section 4.3.1.
pub fn clip_curve_hlr(
    curve_pts: &[DVec3],
    occluders: &[&TriMesh3D],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> HlrCurveResult {
    clip_curve_hlr_colored(curve_pts, None, occluders, camera, viewport_pt)
}

pub(crate) fn build_occluder_bvh_pub(occluders: &[&TriMesh3D]) -> Option<(ParryTriMesh, f64)> {
    build_occluder_bvh(occluders)
}

pub(crate) fn build_edge_tile_grid_pub(
    occluders: &[&TriMesh3D],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> EdgeTileGrid {
    build_edge_tile_grid(occluders, camera, viewport_pt)
}

/// Exact 1D space-curve HLR reusing a prebuilt BVH and EdgeTileGrid from VisibilityContext.
pub fn clip_curve_hlr_with_ctx(
    curve_pts: &[DVec3],
    vertex_colors: Option<&[ColorRgba]>,
    bvh_opt: Option<&(ParryTriMesh, f64)>,
    grid: &EdgeTileGrid,
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    tuning: &TuningSpec,
) -> HlrCurveResult {
    if curve_pts.len() < 2 {
        return HlrCurveResult {
            polylines: Vec::new(),
        };
    }
    let use_cols = vertex_colors.filter(|c| c.len() == curve_pts.len());
    let mut colored_pieces = Vec::new();
    let mut seg_pieces = Vec::new();

    for i in 0..(curve_pts.len() - 1) {
        let p0 = curve_pts[i];
        let p1 = curve_pts[i + 1];
        seg_pieces.clear();
        split_curve_segment(p0, p1, grid, bvh_opt, camera, viewport_pt, tuning, &mut seg_pieces);
        if let Some(cols) = use_cols {
            let (c0, c1) = (cols[i], cols[i + 1]);
            let s0 = camera.project_point(p0, viewport_pt).map(|v| v.0);
            let s1 = camera.project_point(p1, viewport_pt).map(|v| v.0);
            for (a, b, vis) in &seg_pieces {
                let (ta, tb) = match (s0, s1) {
                    (Some(u0), Some(u1)) => {
                        let d = u1 - u0;
                        let l2 = d.length_squared().max(angular::UNIT_VEC_LEN_EPS);
                        (
                            ((*a - u0).dot(d) / l2).clamp(0.0, 1.0),
                            ((*b - u0).dot(d) / l2).clamp(0.0, 1.0),
                        )
                    }
                    _ => (0.0, 1.0),
                };
                colored_pieces.push((*a, *b, *vis, Some((lerp_rgba(c0, c1, ta), lerp_rgba(c0, c1, tb)))));
            }
        } else {
            for (a, b, vis) in &seg_pieces {
                colored_pieces.push((*a, *b, *vis, None));
            }
        }
    }
    HlrCurveResult {
        polylines: chain_curve_pieces(colored_pieces),
    }
}
