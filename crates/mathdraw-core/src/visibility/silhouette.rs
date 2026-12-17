use crate::tolerance::{angular, ScreenTolerancePt, WorldTolerance};
use crate::VisibilityContext;
use glam::{DVec2, DVec3};
use parry3d_f64::na::{Point3, Vector3};
use parry3d_f64::query::{Ray, RayCast};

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

// Only a curve's own support may use the relatively large silhouette biases.
pub(crate) type Blocker<'a> = (&'a VisibilityContext, bool);

fn cached_blockers<'a>(mesh: &TriMesh3D, meshes: &[&TriMesh3D], owned: &'a [VisibilityContext]) -> Vec<Blocker<'a>> {
    owned.iter().zip(meshes).map(|(ctx, &m)| (ctx, std::ptr::eq(mesh, m))).collect()
}

fn is_sample_visible_against(
    sample: IsoSample3D,
    bvhs: &[Blocker<'_>],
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
    for &(ctx, own) in bvhs {
        let Some((bvh, scale)) = &ctx.bvh else { continue };
        let tol = crate::WorldTolerance::from_scale(*scale, tuning);
        let (origin, eps_d) = match sample.kind {
            _ if !own => (sample.pos + dir * tol.position_eps, tol.position_eps),
            SampleKind::Crease => {
                // Sharp creases lie on exact mesh edges with no chord sagitta; keep the view
                // bias tight so hidden vertical creases behind a cap do not leak visible stubs.
                let en = tol.sil_smooth_view;
                let ed = tol.sil_smooth_view;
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

fn flush_run(runs: &mut Vec<Vec<DVec2>>, current: &mut Vec<DVec2>) {
    if current.len() >= 2 {
        runs.push(std::mem::take(current));
    } else {
        current.clear();
    }
}

fn split_vis_hid_subchains(
    chain: &[IsoSample3D],
    bvhs: &[Blocker<'_>],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    tuning: &TuningSpec,
) -> (Vec<Vec<DVec2>>, Vec<Vec<DVec2>>) {
    let mut runs = [Vec::new(), Vec::new()];
    let mut current = Vec::<DVec2>::new();
    let mut last = 0;
    let mut ts = Vec::new();
    for pair in chain.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let Some((q0, q1, lo, hi)) = camera.clip_segment_near_far(a.pos, b.pos) else { continue };
        let (Some(s0), Some(s1)) = (camera.project_point(q0, viewport_pt), camera.project_point(q1, viewport_pt))
        else {
            continue;
        };
        ts.clear();
        ts.extend([0., 1.]);
        for (ctx, _) in bvhs {
            crate::hlr::collect_events(ctx, [q0, q1], [s0, s1], &mut ts);
        }
        crate::hlr::sort_events(&mut ts);
        let screen = |t| s0.0.lerp(s1.0, crate::hlr::world_t_to_screen_s(t, s0.1, s1.1, camera.is_orthographic()));
        for interval in ts.windows(2) {
            let (u, v) = (interval[0], interval[1]);
            let mid = a.lerp(b, lo + (hi - lo) * (u + v) * 0.5);
            let kind = usize::from(!is_sample_visible_against(mid, bvhs, camera, tuning));
            let start = screen(u);
            if kind != last || current.last().is_some_and(|p| p.distance(start) > ScreenTolerancePt::CONTOUR_SNAP_PT) {
                flush_run(&mut runs[last], &mut current);
            }
            if current.is_empty() {
                current.push(start);
            }
            // Omit cuts with no visibility change, preserving original corners.
            if u > 0. && kind == last && current.len() > 1 {
                current.pop();
            }
            current.push(screen(v));
            last = kind;
        }
    }
    flush_run(&mut runs[last], &mut current);
    let [vis, hid] = runs;
    (vis, hid)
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
    let owned: Vec<_> =
        occluders.iter().map(|m| VisibilityContext::build(&[m], *camera, viewport_pt, *tuning)).collect();
    let refs = cached_blockers(mesh, occluders, &owned);
    extract_smooth_silhouettes_hlr_with_tuning_cached(mesh, &refs, camera, viewport_pt, tuning)
}

pub(crate) fn extract_smooth_silhouettes_hlr_with_tuning_cached(
    mesh: &TriMesh3D,
    bvhs: &[Blocker<'_>],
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
    let fallback = [mesh];
    let meshes = if occluders.is_empty() { &fallback } else { occluders };
    let owned: Vec<_> = meshes.iter().map(|m| VisibilityContext::build(&[m], *camera, viewport_pt, *tuning)).collect();
    let refs = cached_blockers(mesh, meshes, &owned);
    extract_crease_edges_hlr_with_tuning_cached(mesh, &refs, camera, viewport_pt, crease_angle_deg, tuning, false)
}

pub(crate) fn extract_crease_edges_hlr_with_tuning_cached(
    mesh: &TriMesh3D,
    bvhs: &[Blocker<'_>],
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
    bvhs: &[Blocker<'_>],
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
    let corner_cos = tuning.sil_corner_split_deg.clamp(0.0, 180.0).to_radians().cos();
    let step_pt = tuning.sil_simplify_pt.clamp(0.0, 0.6);
    for chain in &chains {
        let (vis_runs, hid_runs) = split_vis_hid_subchains(chain, bvhs, camera, viewport_pt, tuning);
        for run in &vis_runs {
            let cleaned = smooth_crease_run(&simplify_crease_run(run, step_pt, corner_cos), corner_cos);
            fit_catmull_rom_beziers(&cleaned, corner_cos, &mut vis_out);
        }
        for run in &hid_runs {
            let cleaned = smooth_crease_run(&simplify_crease_run(run, step_pt, corner_cos), corner_cos);
            fit_catmull_rom_beziers(&cleaned, corner_cos, &mut hid_out);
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

    #[test]
    fn crease_cleanup_smooths_curved_cuts_and_preserves_sharp_corners() {
        let corner_cos = 30.0_f64.to_radians().cos();
        // Smooth circular arc with a sub-pixel boolean sliver and a 180-deg hairpin
        let mut arc: Vec<DVec2> = (0..=16)
            .map(|i| {
                let a = std::f64::consts::PI * 0.5 * (i as f64 / 16.0);
                DVec2::new(100.0 * a.cos(), 100.0 * a.sin())
            })
            .collect();
        arc.insert(5, arc[4] + DVec2::new(0.05, 0.02));
        let cleaned = simplify_crease_run(&arc, 0.6, corner_cos);
        assert_eq!(cleaned.len(), 17, "sub-pixel sliver must be dropped");
        let mut beziers = Vec::new();
        fit_catmull_rom_beziers(&cleaned, corner_cos, &mut beziers);
        let mid_b = beziers[beziers.len() / 2];
        let chord = mid_b.p3 - mid_b.p0;
        let off = ((mid_b.p1 - mid_b.p0).perp_dot(chord)).abs();
        assert!(off > 1.0e-3, "smooth curved crease must emit curved cubic Bezier handles");

        // Sharp 90-degree square corner must remain strictly linear
        let square = vec![DVec2::new(0.0, 0.0), DVec2::new(50.0, 0.0), DVec2::new(50.0, 50.0)];
        let mut sq_bez = Vec::new();
        fit_catmull_rom_beziers(&simplify_crease_run(&square, 0.6, corner_cos), corner_cos, &mut sq_bez);
        assert_eq!(sq_bez.len(), 2);
        for b in &sq_bez {
            let chord = b.p3 - b.p0;
            assert!((b.p1 - b.p0).perp_dot(chord).abs() < 1.0e-9);
            assert!((b.p2 - b.p0).perp_dot(chord).abs() < 1.0e-9);
        }
    }

}
