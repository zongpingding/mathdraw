use crate::tolerance::{angular, ScreenTolerancePt, WorldTolerance};
use glam::{DVec2, DVec3};
use parry3d_f64::na::{Point3, Vector3};
use parry3d_f64::query::{Ray, RayCast};
use parry3d_f64::shape::TriMesh as ParryTriMesh;

use crate::camera::CameraSpec;
use crate::mesh::TriMesh3D;
use crate::types::TuningSpec;

/// Cubic Bezier curve segment in physical PDF pt coordinates.
#[derive(Clone, Copy, Debug)]
pub struct CubicBezier2D {
    pub p0: DVec2,
    pub p1: DVec2,
    pub p2: DVec2,
    pub p3: DVec2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SampleKind {
    Smooth,
    Crease,
    OpenBoundary,
}

#[derive(Clone, Copy, Debug)]
struct IsoSample3D {
    pos: DVec3,
    normal: DVec3,
    kind: SampleKind,
}

impl IsoSample3D {
    fn lerp(self, other: Self, t: f64) -> Self {
        let kind = if self.kind == SampleKind::OpenBoundary || other.kind == SampleKind::OpenBoundary {
            SampleKind::OpenBoundary
        } else if self.kind == SampleKind::Crease || other.kind == SampleKind::Crease {
            SampleKind::Crease
        } else {
            SampleKind::Smooth
        };
        Self { pos: self.pos.lerp(other.pos, t), normal: self.normal.lerp(other.normal, t).normalize_or_zero(), kind }
    }
}

fn find_zero_crossing(p0: DVec3, p1: DVec3, n0: DVec3, n1: DVec3, g0: f64, g1: f64) -> Option<IsoSample3D> {
    if (g0 > 0.0 && g1 > 0.0) || (g0 < 0.0 && g1 < 0.0) {
        return None;
    }
    let denom = g0 - g1;
    if denom.abs() < angular::SIL_DOT_DELTA_MIN {
        return None;
    }
    let t = (g0 / denom).clamp(0.0, 1.0);
    Some(IsoSample3D { pos: p0.lerp(p1, t), normal: n0.lerp(n1, t).normalize_or_zero(), kind: SampleKind::Smooth })
}

fn extract_tri_isocontour(p: [DVec3; 3], n: [DVec3; 3], g: [f64; 3]) -> Option<(IsoSample3D, IsoSample3D)> {
    let mut hits: Vec<IsoSample3D> = Vec::with_capacity(3);
    for (a, b) in [(0, 1), (1, 2), (2, 0)] {
        if let Some(sample) = find_zero_crossing(p[a], p[b], n[a], n[b], g[a], g[b]) {
            if hits.iter().all(|h| h.pos.distance_squared(sample.pos) > WorldTolerance::SIL_HIT_DISTANCE_SQ_MIN) {
                hits.push(sample);
            }
        }
    }
    if hits.len() == 2 {
        Some((hits[0], hits[1]))
    } else {
        None
    }
}

fn find_connected_seg_3d(remaining: &[(IsoSample3D, IsoSample3D)], end_pos: DVec3, eps: f64) -> Option<(usize, bool)> {
    let mut best: Option<(usize, bool, f64)> = None;
    for (idx, &(a, b)) in remaining.iter().enumerate() {
        let da = end_pos.distance(a.pos);
        if da <= eps && best.is_none_or(|(_, _, d)| da < d) {
            best = Some((idx, false, da));
        }
        let db = end_pos.distance(b.pos);
        if db <= eps && best.is_none_or(|(_, _, d)| db < d) {
            best = Some((idx, true, db));
        }
    }
    best.map(|(i, rev, _)| (i, rev))
}

/// Chains silhouette segments in 3D space so crossing branches at different depths never merge.
fn chain_3d_segments(segments: &[(IsoSample3D, IsoSample3D)], eps: f64) -> Vec<Vec<IsoSample3D>> {
    let mut remaining: Vec<(IsoSample3D, IsoSample3D)> = segments
        .iter()
        .copied()
        .filter(|(a, b)| a.pos.distance_squared(b.pos) > eps * eps * WorldTolerance::SIL_SEG_RATIO_SQ)
        .collect();
    let mut chains = Vec::new();

    while let Some((s, e)) = remaining.pop() {
        let mut chain = vec![s, e];
        while let Some((idx, rev)) = find_connected_seg_3d(&remaining, chain.last().unwrap().pos, eps) {
            let (a, b) = remaining.swap_remove(idx);
            chain.push(if rev { a } else { b });
        }
        chain.reverse();
        while let Some((idx, rev)) = find_connected_seg_3d(&remaining, chain.last().unwrap().pos, eps) {
            let (a, b) = remaining.swap_remove(idx);
            chain.push(if rev { a } else { b });
        }
        chains.push(chain);
    }
    chains
}

pub(crate) fn build_mesh_bvh(mesh: &TriMesh3D) -> Option<(ParryTriMesh, f64)> {
    if mesh.indices.is_empty() {
        return None;
    }
    let mut min_p = DVec3::splat(f64::INFINITY);
    let mut max_p = DVec3::splat(f64::NEG_INFINITY);
    let pts: Vec<Point3<f64>> = mesh
        .vertices
        .iter()
        .map(|v| {
            min_p = min_p.min(v.pos);
            max_p = max_p.max(v.pos);
            Point3::new(v.pos.x, v.pos.y, v.pos.z)
        })
        .collect();
    let tris: Vec<[u32; 3]> = mesh.indices.iter().map(|&[a, b, c]| [a as u32, b as u32, c as u32]).collect();
    let scale = (max_p - min_p).length().max(WorldTolerance::SCALE_FLOOR);
    Some((ParryTriMesh::new(pts, tris), scale))
}

fn is_sample_visible_against(
    sample: IsoSample3D,
    bvhs: &[&(ParryTriMesh, f64)],
    camera: &CameraSpec,
    tuning: &TuningSpec,
) -> bool {
    if bvhs.is_empty() {
        return true;
    }
    let dir = camera.view_dir_from(sample.pos);
    if dir.length_squared() < angular::DIRECTION_LEN_SQ_MIN {
        return true;
    }
    for &(bvh, scale) in bvhs {
        let tol = crate::WorldTolerance::from_scale(*scale, tuning);
        let (origin, eps_d) = match sample.kind {
            SampleKind::Crease => {
                // Sharp creases (e.g. capped cylinder/cone rims) carry the outward bisector
                // normal of both adjacent faces; always push outward along it so grazing rims
                // meet smooth silhouettes seamlessly even when one adjacent cap faces away.
                let en = tol.sil_smooth_norm;
                let ed = tol.sil_open_bias;
                if sample.normal.length_squared() >= 0.25 {
                    (sample.pos + sample.normal * en + dir * ed, ed)
                } else {
                    (sample.pos + dir * ed, ed)
                }
            }
            SampleKind::OpenBoundary => {
                // Open boundaries: push outward on front/grazing faces, but offset strictly
                // toward the camera on back-facing open rims (e.g. hollow loft tops).
                let ed = tol.sil_open_bias;
                if sample.normal.length_squared() >= 0.25
                    && sample.normal.dot(dir) >= angular::OPEN_BOUNDARY_GRAZING_COS
                {
                    let en = tol.sil_smooth_norm;
                    (sample.pos + sample.normal * en + dir * ed, ed)
                } else {
                    (sample.pos + dir * ed, ed)
                }
            }
            SampleKind::Smooth => {
                let en = tol.sil_smooth_norm;
                let ed = tol.sil_smooth_view;
                (sample.pos + sample.normal * en + dir * ed, ed)
            }
        };
        let max_toi = (camera.ray_limit(origin) - eps_d).max(0.);
        let ray = Ray::new(Point3::new(origin.x, origin.y, origin.z), Vector3::new(dir.x, dir.y, dir.z));
        if bvh.cast_local_ray(&ray, max_toi, false).is_some() {
            return false;
        }
    }
    true
}

fn find_visibility_split_t(
    a: IsoSample3D,
    b: IsoSample3D,
    a_vis: bool,
    bvhs: &[&(ParryTriMesh, f64)],
    camera: &CameraSpec,
    tuning: &TuningSpec,
) -> f64 {
    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    for _ in 0..7 {
        let mid = 0.5 * (lo + hi);
        if is_sample_visible_against(a.lerp(b, mid), bvhs, camera, tuning) == a_vis {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

fn push_projected_segment(current: &mut Vec<DVec2>, a: DVec3, b: DVec3, camera: &CameraSpec, viewport_pt: (f64, f64)) {
    let Some((a, b, _, _)) = camera.clip_segment_near_far(a, b) else { return };
    if let (Some((a2, _)), Some((b2, _))) = (camera.project_point(a, viewport_pt), camera.project_point(b, viewport_pt))
    {
        if current.is_empty() {
            current.push(a2);
        }
        current.push(b2);
    }
}

fn flush_run(runs: &mut Vec<Vec<DVec2>>, current: &mut Vec<DVec2>) {
    if current.len() >= 2 {
        runs.push(std::mem::take(current));
    } else {
        current.clear();
    }
}

fn split_vis_hid_subchains(
    chain: &[IsoSample3D],
    bvhs: &[&(ParryTriMesh, f64)],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    tuning: &TuningSpec,
) -> (Vec<Vec<DVec2>>, Vec<Vec<DVec2>>) {
    let vis: Vec<bool> = chain.iter().map(|&s| is_sample_visible_against(s, bvhs, camera, tuning)).collect();
    let mut vis_runs = Vec::new();
    let mut hid_runs = Vec::new();
    let mut cur_vis = Vec::new();
    let mut cur_hid = Vec::new();

    for i in 0..(chain.len().saturating_sub(1)) {
        let (a, b) = (chain[i], chain[i + 1]);
        match (vis[i], vis[i + 1]) {
            (true, true) => {
                flush_run(&mut hid_runs, &mut cur_hid);
                push_projected_segment(&mut cur_vis, a.pos, b.pos, camera, viewport_pt);
            }
            (false, false) => {
                flush_run(&mut vis_runs, &mut cur_vis);
                push_projected_segment(&mut cur_hid, a.pos, b.pos, camera, viewport_pt);
            }
            (true, false) => {
                let t = find_visibility_split_t(a, b, true, bvhs, camera, tuning);
                let cut = a.lerp(b, t).pos;
                push_projected_segment(&mut cur_vis, a.pos, cut, camera, viewport_pt);
                flush_run(&mut vis_runs, &mut cur_vis);
                push_projected_segment(&mut cur_hid, cut, b.pos, camera, viewport_pt);
            }
            (false, true) => {
                let t = find_visibility_split_t(a, b, false, bvhs, camera, tuning);
                let cut = a.lerp(b, t).pos;
                push_projected_segment(&mut cur_hid, a.pos, cut, camera, viewport_pt);
                flush_run(&mut hid_runs, &mut cur_hid);
                push_projected_segment(&mut cur_vis, cut, b.pos, camera, viewport_pt);
            }
        }
    }
    flush_run(&mut vis_runs, &mut cur_vis);
    flush_run(&mut hid_runs, &mut cur_hid);
    (vis_runs, hid_runs)
}

fn simplify_micro_steps(pts: &[DVec2], min_step_pt: f64) -> Vec<DVec2> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    for &p in &pts[1..(pts.len() - 1)] {
        if out.last().unwrap().distance(p) >= min_step_pt {
            out.push(p);
        }
    }
    let last = *pts.last().unwrap();
    if out.last().unwrap().distance(last) >= ScreenTolerancePt::SIMPLIFY_KEEP_END_PT {
        out.push(last);
    }
    out
}

fn trim_cusp_hairpins(pts: &[DVec2], min_step_pt: f64) -> Vec<DVec2> {
    let mut out = simplify_micro_steps(pts, min_step_pt);
    let closed = out.len() >= 4 && out[0].distance(*out.last().unwrap()) < 0.8;
    if closed {
        return out;
    }
    while out.len() >= 3 {
        let n = out.len();
        let d_prev = (out[n - 2] - out[n - 3]).normalize_or_zero();
        let d_last = (out[n - 1] - out[n - 2]).normalize_or_zero();
        if d_prev.dot(d_last) < 0.15 {
            out.pop();
        } else {
            break;
        }
    }
    while out.len() >= 3 {
        let d_first = (out[1] - out[0]).normalize_or_zero();
        let d_next = (out[2] - out[1]).normalize_or_zero();
        if d_first.dot(d_next) < 0.15 {
            out.remove(0);
        } else {
            break;
        }
    }
    out
}

/// Converts a 2D polyline chain into smooth Catmull-Rom cubic Bezier segments.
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
        let max_h = seg_len * 0.35;
        let d_seg = (p2 - p1).normalize_or_zero();
        let sharp_p1 = (i > 0 || closed)
            && (p1 - p0).length_squared() > ScreenTolerancePt::SEG_LEN_SQ_MIN_PT2
            && (p1 - p0).normalize_or_zero().dot(d_seg) < corner_cos;
        let sharp_p2 = (i + 2 < n || closed)
            && (p3 - p2).length_squared() > ScreenTolerancePt::SEG_LEN_SQ_MIN_PT2
            && d_seg.dot((p3 - p2).normalize_or_zero()) < corner_cos;
        let raw_h1 = if sharp_p1 { (p2 - p1) / 6.0 } else { (p2 - p0) / 6.0 };
        let raw_h2 = if sharp_p2 { (p2 - p1) / 6.0 } else { (p3 - p1) / 6.0 };
        let h1 = raw_h1.clamp_length_max(max_h);
        let h2 = raw_h2.clamp_length_max(max_h);
        let c1 = p1 + h1;
        let c2 = p2 - h2;
        out.push(CubicBezier2D { p0: p1, p1: c1, p2: c2, p3: p2 });
    }
}

/// Extracts smooth zero-isocontour (n . v = 0) silhouette curves as cubic Beziers,
/// chained in 3D space and self-occlusion clipped against the host mesh.
/// Extracts smooth zero-isocontour (n . v = 0) silhouette curves split into
/// visible and occluded cubic Beziers against all scene occluder meshes.
pub fn extract_smooth_silhouettes_hlr(
    mesh: &TriMesh3D,
    occluders: &[&TriMesh3D],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> (Vec<CubicBezier2D>, Vec<CubicBezier2D>) {
    extract_smooth_silhouettes_hlr_with_tuning(mesh, occluders, camera, viewport_pt, &TuningSpec::default())
}

/// Extracts smooth silhouettes with explicit TuningSpec ray biases and Bezier corner threshold.
pub fn extract_smooth_silhouettes_hlr_with_tuning(
    mesh: &TriMesh3D,
    occluders: &[&TriMesh3D],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    tuning: &TuningSpec,
) -> (Vec<CubicBezier2D>, Vec<CubicBezier2D>) {
    let owned: Vec<_> = occluders.iter().filter_map(|m| build_mesh_bvh(m)).collect();
    let refs: Vec<_> = owned.iter().collect();
    extract_smooth_silhouettes_hlr_with_tuning_cached(mesh, &refs, camera, viewport_pt, tuning)
}

pub(crate) fn extract_smooth_silhouettes_hlr_with_tuning_cached(
    mesh: &TriMesh3D,
    bvhs: &[&(ParryTriMesh, f64)],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    tuning: &TuningSpec,
) -> (Vec<CubicBezier2D>, Vec<CubicBezier2D>) {
    if crate::geometry::rotation::straight_generators(mesh) {
        let horizon = collect_crease_segments_3d(mesh, 180., Some(camera), true);
        return project_edges(mesh, &horizon, bvhs, camera, viewport_pt, tuning);
    }
    let mut segs_3d = Vec::new();
    for &[i0, i1, i2] in &mesh.indices {
        let v = [mesh.vertices[i0], mesh.vertices[i1], mesh.vertices[i2]];
        let p = [v[0].pos, v[1].pos, v[2].pos];
        let n = [v[0].normal, v[1].normal, v[2].normal];
        let eval_g = |ni: DVec3, pi: DVec3| {
            // Simulation of Simplicity: tiny positive bias avoids exact g == 0 degeneracies
            // when a mesh ring (e.g. sphere equator) is orthogonal to an orthographic view ray.
            let val = ni.dot(camera.view_dir_from(pi)) - angular::SIL_VIEW_BIAS;
            if val.abs() < angular::SIL_ZERO_CLAMP {
                angular::SIL_ZERO_CLAMP
            } else {
                val
            }
        };
        let g = [eval_g(n[0], p[0]), eval_g(n[1], p[1]), eval_g(n[2], p[2])];
        if let Some(seg) = extract_tri_isocontour(p, n, g) {
            segs_3d.push(seg);
        }
    }

    let chains_3d = chain_3d_segments(&segs_3d, crate::WorldTolerance::for_mesh(mesh).weld_eps);
    let mut vis_beziers = Vec::new();
    let mut hid_beziers = Vec::new();
    let corner_cos = tuning.sil_corner_split_deg.clamp(0.0, 180.0).to_radians().cos();
    let step_pt = tuning.sil_simplify_pt.max(0.0);
    for chain in &chains_3d {
        let (vis_runs, hid_runs) = split_vis_hid_subchains(chain, bvhs, camera, viewport_pt, tuning);
        for run_2d in vis_runs {
            let cleaned = trim_cusp_hairpins(&run_2d, step_pt);
            fit_catmull_rom_beziers(&cleaned, corner_cos, &mut vis_beziers);
        }
        for run_2d in hid_runs {
            let cleaned = simplify_micro_steps(&run_2d, step_pt);
            fit_catmull_rom_beziers(&cleaned, corner_cos, &mut hid_beziers);
        }
    }
    (vis_beziers, hid_beziers)
}

/// Extracts smooth zero-isocontour (n . v = 0) silhouette curves as cubic Beziers,
/// chained in 3D space and self-occlusion clipped against the host mesh.
pub fn extract_smooth_silhouettes(
    mesh: &TriMesh3D,
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> Vec<CubicBezier2D> {
    extract_smooth_silhouettes_hlr(mesh, &[mesh], camera, viewport_pt).0
}

fn polyline_to_linear_beziers(pts: &[DVec2]) -> Vec<CubicBezier2D> {
    let mut out = Vec::with_capacity(pts.len().saturating_sub(1));
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        out.push(CubicBezier2D { p0: a, p1: a.lerp(b, 1.0 / 3.0), p2: a.lerp(b, 2.0 / 3.0), p3: b });
    }
    out
}

fn collect_crease_segments_3d(
    mesh: &TriMesh3D,
    crease_angle_deg: f64,
    faceted: Option<&CameraSpec>,
    horizon_only: bool,
) -> Vec<(IsoSample3D, IsoSample3D)> {
    use std::collections::BTreeMap;
    type Key = ((i64, i64, i64), (i64, i64, i64));
    let grid = crate::tolerance::PositionGrid::new(mesh.vertices.iter().map(|v| v.pos));
    use crate::geometry::rotation::*;
    type EdgeFace = (DVec3, DVec3, DVec3, EdgeKind);
    let mut edge_faces: BTreeMap<Key, (DVec3, DVec3, Vec<EdgeFace>)> = BTreeMap::new();

    for &[i0, i1, i2] in &mesh.indices {
        let v = [mesh.vertices[i0], mesh.vertices[i1], mesh.vertices[i2]];
        let p = [v[0].pos, v[1].pos, v[2].pos];
        let fnrm = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
        if fnrm.length_squared() < 0.25 {
            continue;
        }
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let (qa, qb) = (grid.key(p[a]), grid.key(p[b]));
            let (key, pa, pb, na, nb) = if qa <= qb {
                ((qa, qb), p[a], p[b], v[a].normal, v[b].normal)
            } else {
                ((qb, qa), p[b], p[a], v[b].normal, v[a].normal)
            };
            edge_faces.entry(key).or_insert_with(|| (pa, pb, Vec::new())).2.push((
                fnrm,
                na,
                nb,
                edge_kind(mesh, v[a], v[b]),
            ));
        }
    }

    let mut segs = Vec::new();
    for (pa, pb, faces) in edge_faces.into_values() {
        let is_boundary = faces.len() == 1;
        let face_dot = if faces.len() >= 2 { faces[0].0.dot(faces[1].0) } else { 1.0 };
        let crease_cos = crease_angle_deg.clamp(0.0, 180.0).to_radians().cos();
        // A single corner can change normal at a pole. A real hard seam
        // separates the limiting normals at both ends of a smooth ring edge.
        let kind = faces[0].3;
        let jump = faces.get(1).is_some_and(|other| {
            let a = faces[0].1.dot(other.1) < angular::CREASE_NORMAL_COS;
            let b = faces[0].2.dot(other.2) < angular::CREASE_NORMAL_COS;
            if kind == EdgeKind::Smooth {
                a && b
            } else {
                a || b
            }
        });
        let is_crease = classify(kind, faces.len(), face_dot, crease_cos, jump) == EdgeKind::Crease;
        let horizon = faceted.is_some_and(|cam| {
            let v = cam.view_dir_from(pa);
            faces.iter().any(|f| f.0.dot(v) >= 0.) && faces.iter().any(|f| f.0.dot(v) < 0.)
        });
        if horizon_only && !(horizon && kind == EdgeKind::Smooth) {
            continue;
        }
        if !is_boundary && !is_crease && !horizon {
            continue;
        }
        let (na_out, nb_out) = if is_boundary {
            let na = if faces[0].1.length_squared() >= 0.25 { faces[0].1 } else { faces[0].0 };
            let nb = if faces[0].2.length_squared() >= 0.25 { faces[0].2 } else { faces[0].0 };
            (na.normalize_or_zero(), nb.normalize_or_zero())
        } else {
            let avg = (faces[0].0 + faces[1].0).normalize_or_zero();
            (avg, avg)
        };
        let kind = if is_boundary { SampleKind::OpenBoundary } else { SampleKind::Crease };
        segs.push((IsoSample3D { pos: pa, normal: na_out, kind }, IsoSample3D { pos: pb, normal: nb_out, kind }));
    }
    segs
}

/// Extracts sharp crease and open-boundary edges with full BVH visibility splitting
/// into (visible, hidden) 2D linear Bezier segments, eliminating corner gaps.
pub fn extract_crease_edges_hlr(
    mesh: &TriMesh3D,
    occluders: &[&TriMesh3D],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> (Vec<CubicBezier2D>, Vec<CubicBezier2D>) {
    extract_crease_edges_hlr_with_tuning(mesh, occluders, camera, viewport_pt, 32.0, &TuningSpec::default())
}

/// Extracts sharp crease and open-boundary edges with explicit dihedral threshold and TuningSpec.
pub fn extract_crease_edges_hlr_with_tuning(
    mesh: &TriMesh3D,
    occluders: &[&TriMesh3D],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    crease_angle_deg: f64,
    tuning: &TuningSpec,
) -> (Vec<CubicBezier2D>, Vec<CubicBezier2D>) {
    let mut owned: Vec<_> = occluders.iter().filter_map(|m| build_mesh_bvh(m)).collect();
    if owned.is_empty() {
        owned.extend(build_mesh_bvh(mesh));
    }
    let refs: Vec<_> = owned.iter().collect();
    extract_crease_edges_hlr_with_tuning_cached(mesh, &refs, camera, viewport_pt, crease_angle_deg, tuning, false)
}

pub(crate) fn extract_crease_edges_hlr_with_tuning_cached(
    mesh: &TriMesh3D,
    bvhs: &[&(ParryTriMesh, f64)],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    crease_angle_deg: f64,
    tuning: &TuningSpec,
    faceted: bool,
) -> (Vec<CubicBezier2D>, Vec<CubicBezier2D>) {
    let segs = collect_crease_segments_3d(mesh, crease_angle_deg, faceted.then_some(camera), false);
    project_edges(mesh, &segs, bvhs, camera, viewport_pt, tuning)
}

fn project_edges(
    mesh: &TriMesh3D,
    segs: &[(IsoSample3D, IsoSample3D)],
    bvhs: &[&(ParryTriMesh, f64)],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    tuning: &TuningSpec,
) -> (Vec<CubicBezier2D>, Vec<CubicBezier2D>) {
    if segs.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let chains = chain_3d_segments(segs, crate::WorldTolerance::for_mesh(mesh).weld_eps);
    let mut vis_out = Vec::new();
    let mut hid_out = Vec::new();
    for chain in &chains {
        let (vis_runs, hid_runs) = split_vis_hid_subchains(chain, bvhs, camera, viewport_pt, tuning);
        for run in &vis_runs {
            vis_out.extend(polyline_to_linear_beziers(run));
        }
        for run in &hid_runs {
            hid_out.extend(polyline_to_linear_beziers(run));
        }
    }
    (vis_out, hid_out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{CylinderSpec, TriMesh3D};

    #[test]
    fn cylinder_bottom_rim_closes_with_smooth_silhouette() {
        let cam = CameraSpec::perspective(DVec3::new(5.4, -4.4, 2.2), DVec3::new(0.1, 0.0, 0.0), 34.0);
        let vp = (245.0, 215.0);
        for capped in [false, true] {
            let cyl = TriMesh3D::cylinder(
                CylinderSpec {
                    center: DVec3::ZERO,
                    radius: 1.25,
                    z_min: -1.85,
                    z_max: 1.85,
                    u_segs: 48,
                    v_segs: 12,
                    capped,
                },
                1,
            );
            let (sv, _) = extract_smooth_silhouettes_hlr(&cyl, &[&cyl], &cam, vp);
            let (cv, _) = extract_crease_edges_hlr(&cyl, &[&cyl], &cam, vp);

            let smooth_bottom_y = sv
                .iter()
                .flat_map(|b| [b.p0, b.p3])
                .filter(|p| p.x > 130.0 && p.y < 100.0)
                .map(|p| p.y)
                .fold(f64::INFINITY, f64::min);
            let rim_right_y = cv
                .iter()
                .flat_map(|b| [b.p0, b.p3])
                .filter(|p| p.x > 170.0 && p.y < 100.0)
                .map(|p| p.y)
                .fold(f64::NEG_INFINITY, f64::max);

            assert!(
                rim_right_y >= smooth_bottom_y,
                "capped={}: visible rim ({:.3}) must reach smooth silhouette bottom ({:.3}) without a gap",
                capped,
                rim_right_y,
                smooth_bottom_y
            );
        }
    }
}
