use super::crease_fit::Knot;
use crate::tolerance::{angular, ScreenTolerancePt, WorldTolerance};
use crate::VisibilityContext;
use glam::{DVec2, DVec3};
use parry3d_f64::na::{Point3, Vector3};
use parry3d_f64::query::{Ray, RayCast};

use crate::camera::CameraSpec;
use crate::mesh::TriMesh3D;
use crate::surface::{SurfaceId, SurfaceKind};
use crate::types::TuningSpec;

/// Cubic Bezier curve segment in physical PDF pt coordinates.
#[derive(Clone, Copy, Debug)]
pub struct CubicBezier2D {
    pub p0: DVec2,
    pub p1: DVec2,
    pub p2: DVec2,
    pub p3: DVec2,
}

/// Ordered projected runs. Even coincident endpoints can belong to different chains.
#[derive(Clone, Debug, Default)]
pub struct SilhouettePaths {
    segments: Vec<CubicBezier2D>,
    ends: Vec<usize>,
}

impl SilhouettePaths {
    fn push_run(&mut self, fit: impl FnOnce(&mut Vec<CubicBezier2D>)) {
        let start = self.segments.len();
        fit(&mut self.segments);
        if self.segments.len() != start {
            self.ends.push(self.segments.len());
        }
    }

    pub(crate) fn append(&mut self, other: Self) {
        let base = self.segments.len();
        self.ends.extend(other.ends.into_iter().map(|end| base + end));
        self.segments.extend(other.segments);
    }

    pub(crate) fn clear(&mut self) {
        self.segments.clear();
        self.ends.clear();
    }

    pub fn runs(&self) -> impl Iterator<Item = &[CubicBezier2D]> {
        let mut start = 0;
        self.ends.iter().map(move |&end| {
            let run = &self.segments[start..end];
            start = end;
            run
        })
    }

    pub fn heap_bytes(&self) -> usize {
        self.segments.capacity() * std::mem::size_of::<CubicBezier2D>()
            + self.ends.capacity() * std::mem::size_of::<usize>()
    }
}

impl std::ops::Deref for SilhouettePaths {
    type Target = [CubicBezier2D];
    fn deref(&self) -> &Self::Target {
        &self.segments
    }
}

impl<'a> IntoIterator for &'a SilhouettePaths {
    type Item = &'a CubicBezier2D;
    type IntoIter = std::slice::Iter<'a, CubicBezier2D>;
    fn into_iter(self) -> Self::IntoIter {
        self.segments.iter()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SampleKind {
    Smooth,
    ConcaveSmooth,
    Crease,
    OpenBoundary,
}

#[derive(Clone, Copy, Debug)]
struct IsoSample3D {
    pos: DVec3,
    normal: DVec3,
    kind: SampleKind,
    smooth_normals: [Option<DVec3>; 2],
    tangent: Option<DVec3>,
}

fn lerp_opt_normal(a: Option<DVec3>, b: Option<DVec3>, t: f64) -> Option<DVec3> {
    match (a, b) {
        (Some(na), Some(nb)) => Some(na.lerp(nb, t).normalize_or_zero()),
        (na, nb) => na.or(nb),
    }
}

impl IsoSample3D {
    fn lerp(self, other: Self, t: f64) -> Self {
        let kind = if self.kind == SampleKind::OpenBoundary || other.kind == SampleKind::OpenBoundary {
            SampleKind::OpenBoundary
        } else if self.kind == SampleKind::Crease || other.kind == SampleKind::Crease {
            SampleKind::Crease
        } else if self.kind == SampleKind::ConcaveSmooth || other.kind == SampleKind::ConcaveSmooth {
            SampleKind::ConcaveSmooth
        } else {
            SampleKind::Smooth
        };
        Self {
            pos: self.pos.lerp(other.pos, t),
            normal: self.normal.lerp(other.normal, t).normalize_or_zero(),
            kind,
            tangent: lerp_opt_normal(self.tangent, other.tangent, t),
            smooth_normals: [
                lerp_opt_normal(self.smooth_normals[0], other.smooth_normals[0], t),
                lerp_opt_normal(self.smooth_normals[1], other.smooth_normals[1], t),
            ],
        }
    }
}

fn crease_offset_normal(sample: IsoSample3D, dir: DVec3) -> DVec3 {
    let mut best: Option<(f64, DVec3)> = None;
    for sn in sample.smooth_normals.into_iter().flatten() {
        if sn.length_squared() >= 0.25 {
            let d = sn.dot(dir);
            if d >= 0.0 && best.is_none_or(|(bd, _)| d > bd) {
                best = Some((d, sn));
            }
        }
    }
    best.map_or(sample.normal, |(_, n)| n)
}

fn zero_crossing_param(g: [f64; 2]) -> Option<f64> {
    if (g[0] > 0.0 && g[1] > 0.0) || (g[0] < 0.0 && g[1] < 0.0) {
        return None;
    }
    let denom = g[0] - g[1];
    if denom.abs() < angular::SIL_DOT_DELTA_MIN {
        return None;
    }
    Some((g[0] / denom).clamp(0.0, 1.0))
}

fn find_zero_crossing(p: [DVec3; 2], n: [DVec3; 2], g: [f64; 2], kind: SampleKind) -> Option<IsoSample3D> {
    let t = zero_crossing_param(g)?;
    Some(IsoSample3D {
        pos: p[0].lerp(p[1], t),
        normal: n[0].lerp(n[1], t).normalize_or_zero(),
        kind,
        smooth_normals: [None, None],
        tangent: None,
    })
}

fn extract_tri_isocontour(
    p: [DVec3; 3],
    n: [DVec3; 3],
    g: [f64; 3],
    view_dir: DVec3,
) -> Option<(IsoSample3D, IsoSample3D)> {
    let e1 = p[1] - p[0];
    let e2 = p[2] - p[0];
    let f = e1.cross(e2);
    let f_sq = f.length_squared();
    let kind = if f_sq > WorldTolerance::SIL_HIT_DISTANCE_SQ_MIN * WorldTolerance::SIL_HIT_DISTANCE_SQ_MIN {
        let grad_g = (e2.cross(f) * (g[1] - g[0]) + f.cross(e1) * (g[2] - g[0])) / f_sq;
        if grad_g.dot(view_dir) < 0.0 {
            SampleKind::ConcaveSmooth
        } else {
            SampleKind::Smooth
        }
    } else {
        SampleKind::Smooth
    };
    let mut hits: Vec<IsoSample3D> = Vec::with_capacity(3);
    for (a, b) in [(0, 1), (1, 2), (2, 0)] {
        if let Some(sample) = find_zero_crossing([p[a], p[b]], [n[a], n[b]], [g[a], g[b]], kind) {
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

fn sample_ray_origin(
    sample: IsoSample3D,
    own: bool,
    boundary_front: bool,
    dir: DVec3,
    tol: crate::WorldTolerance,
) -> (DVec3, f64) {
    if !own {
        return (sample.pos + dir * tol.position_eps, tol.position_eps);
    }
    match sample.kind {
        SampleKind::Crease => {
            let en = tol.sil_smooth_view;
            let ed = tol.sil_smooth_view;
            let pick = crease_offset_normal(sample, dir);
            if pick.length_squared() < 0.25 {
                return (sample.pos + dir * ed, ed);
            }
            (sample.pos + pick * en + dir * ed, ed)
        }
        SampleKind::OpenBoundary => {
            let ed = tol.sil_open_bias;
            // On the back side a positive normal offset crosses the sheet at grazing angles.
            let n = if boundary_front { sample.normal } else { DVec3::ZERO };
            (sample.pos + n * tol.sil_smooth_norm + dir * ed, ed)
        }
        SampleKind::ConcaveSmooth => (sample.pos + dir * tol.sil_smooth_view, tol.sil_smooth_view),
        SampleKind::Smooth => {
            (sample.pos + sample.normal * tol.sil_smooth_norm + dir * tol.sil_smooth_view, tol.sil_smooth_view)
        }
    }
}

/// Fallback visibility check for back-facing interior creases of single-walled
/// shells (e.g. hollow boxes viewed through an aperture): if the outward normal
/// offset lands behind the wall, probe from the inward cavity side as well.
fn is_back_crease_visible(
    sample: IsoSample3D,
    bvh: &parry3d_f64::shape::TriMesh,
    camera: &CameraSpec,
    dir: DVec3,
    tol: crate::WorldTolerance,
    eps_d: f64,
) -> bool {
    let pick = crease_offset_normal(sample, dir);
    if pick.length_squared() < 0.25 || pick.dot(dir) >= 0.0 {
        return false;
    }
    let alt = sample.pos - pick * tol.sil_smooth_view + dir * eps_d;
    let alt_toi = (camera.ray_limit(alt) - eps_d).max(0.);
    let alt_ray = Ray::new(Point3::new(alt.x, alt.y, alt.z), Vector3::new(dir.x, dir.y, dir.z));
    bvh.cast_local_ray(&alt_ray, alt_toi, false).is_none()
}

/// Fallback visibility check for negative-radial-curvature smooth silhouettes
/// viewed from the back side of an open thin shell (e.g. open bowl bottom):
/// only runs when the primary +normal ray is blocked, and guards against
/// punching through a thin solid wall along -normal.
fn is_concave_back_visible(
    sample: IsoSample3D,
    bvh: &parry3d_f64::shape::TriMesh,
    camera: &CameraSpec,
    dir: DVec3,
    tol: crate::WorldTolerance,
    eps_d: f64,
) -> bool {
    let en = tol.sil_smooth_norm;
    let step_orig = sample.pos - sample.normal * tol.position_eps;
    let step_ray = Ray::new(
        Point3::new(step_orig.x, step_orig.y, step_orig.z),
        Vector3::new(-sample.normal.x, -sample.normal.y, -sample.normal.z),
    );
    if bvh.cast_local_ray(&step_ray, en, false).is_some() {
        return false;
    }
    let alt = sample.pos - sample.normal * en + dir * eps_d;
    let alt_toi = (camera.ray_limit(alt) - eps_d).max(0.);
    let alt_ray = Ray::new(Point3::new(alt.x, alt.y, alt.z), Vector3::new(dir.x, dir.y, dir.z));
    bvh.cast_local_ray(&alt_ray, alt_toi, false).is_none()
}

fn is_own_fallback_visible(
    sample: IsoSample3D,
    bvh: &parry3d_f64::shape::TriMesh,
    camera: &CameraSpec,
    dir: DVec3,
    tol: crate::WorldTolerance,
    eps_d: f64,
) -> bool {
    match sample.kind {
        SampleKind::Crease => is_back_crease_visible(sample, bvh, camera, dir, tol, eps_d),
        SampleKind::ConcaveSmooth => is_concave_back_visible(sample, bvh, camera, dir, tol, eps_d),
        SampleKind::Smooth | SampleKind::OpenBoundary => false,
    }
}

fn is_sample_visible_against(
    sample: IsoSample3D,
    boundary_front: bool,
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
        let (origin, eps_d) = sample_ray_origin(sample, own, boundary_front, dir, tol);
        let max_toi = (camera.ray_limit(origin) - eps_d).max(0.);
        let ray = Ray::new(Point3::new(origin.x, origin.y, origin.z), Vector3::new(dir.x, dir.y, dir.z));
        if bvh.cast_local_ray(&ray, max_toi, false).is_some()
            && !(own && is_own_fallback_visible(sample, bvh, camera, dir, tol, eps_d))
        {
            return false;
        }
    }
    true
}

fn silhouette_value(n: DVec3, p: DVec3, camera: &CameraSpec) -> f64 {
    let val = n.dot(camera.view_dir_from(p)) - angular::SIL_VIEW_BIAS;
    if val.abs() < angular::SIL_ZERO_CLAMP {
        angular::SIL_ZERO_CLAMP
    } else {
        val
    }
}

// Differentiate the perspective divide at the actual HLR event.
fn screen_knot(sample: IsoSample3D, point: DVec2, camera: &CameraSpec) -> Knot {
    let Some(t) = sample.tangent else { return Knot { point, tangent: DVec2::ZERO } };
    let view = camera.view_matrix();
    let p = view.transform_point3(sample.pos);
    let d = view.transform_vector3(t);
    let tangent = if camera.is_orthographic() { d.truncate() } else { (p * d.z - d * p.z).truncate() };
    Knot { point, tangent: tangent.normalize_or_zero() }
}

fn flush_run(runs: &mut Vec<Vec<Knot>>, current: &mut Vec<Knot>) {
    if current.len() >= 2 {
        runs.push(std::mem::take(current));
    } else {
        current.clear();
    }
}

fn push_smooth_sil_crossing(
    a: IsoSample3D,
    b: IsoSample3D,
    q0: DVec3,
    q1: DVec3,
    camera: &CameraSpec,
    ts: &mut Vec<f64>,
) {
    let pad = crate::tolerance::seam::SIL_CROSS_PARAM_PAD;
    for (opt_a, opt_b) in a.smooth_normals.into_iter().zip(b.smooth_normals) {
        let (Some(sna), Some(snb)) = (opt_a, opt_b) else { continue };
        let ga = silhouette_value(sna, q0, camera);
        let gb = silhouette_value(snb, q1, camera);
        if (ga > 0.0) != (gb > 0.0) && (ga - gb).abs() > angular::SIL_DOT_DELTA_MIN {
            let t_sil = (ga / (ga - gb)).clamp(0.0, 1.0);
            if t_sil > pad && t_sil < 1.0 - pad {
                ts.push(t_sil);
            }
        }
    }
}

fn split_vis_hid_subchains(
    chain: &[IsoSample3D],
    bvhs: &[Blocker<'_>],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    tuning: &TuningSpec,
) -> (Vec<Vec<Knot>>, Vec<Vec<Knot>>) {
    let mut runs = [Vec::new(), Vec::new()];
    let mut current = Vec::<Knot>::new();
    let mut last = 0;
    let mut ts = Vec::new();
    let mut crossings = Vec::new();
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
        // Use the same linear field as the incident triangle, even after depth clipping.
        // This is a visibility event only: it must not restart a continuous dash pattern.
        let boundary = (a.kind == SampleKind::OpenBoundary && b.kind == SampleKind::OpenBoundary)
            .then(|| [a, b].map(|p| silhouette_value(p.normal, p.pos, camera)));
        if let Some(t) = boundary.and_then(zero_crossing_param).filter(|t| lo < *t && *t < hi) {
            ts.push((t - lo) / (hi - lo));
        }
        crossings.clear();
        push_smooth_sil_crossing(a.lerp(b, lo), b.lerp(a, 1. - hi), q0, q1, camera, &mut crossings);
        ts.extend_from_slice(&crossings);
        crate::hlr::sort_events(&mut ts);
        let screen = |t| {
            let point = s0.0.lerp(s1.0, crate::hlr::world_t_to_screen_s(t, s0.1, s1.1, camera.is_orthographic()));
            screen_knot(a.lerp(b, lo + (hi - lo) * t), point, camera)
        };
        for interval in ts.windows(2) {
            let (u, v) = (interval[0], interval[1]);
            let t = lo + (hi - lo) * (u + v) * 0.5;
            let mid = a.lerp(b, t);
            let boundary_front = boundary.is_some_and(|[ga, gb]| ga + (gb - ga) * t > 0.);
            let kind = usize::from(!is_sample_visible_against(mid, boundary_front, bvhs, camera, tuning));
            let start = screen(u);
            if crossings.contains(&u)
                || kind != last
                || current.last().is_some_and(|p| p.point.distance(start.point) > ScreenTolerancePt::CONTOUR_SNAP_PT)
            {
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
    let (visible, hidden) = extract_smooth_silhouettes_hlr_with_tuning_cached(mesh, &refs, camera, viewport_pt, tuning);
    (visible.segments, hidden.segments)
}

pub(crate) fn extract_smooth_silhouettes_hlr_with_tuning_cached(
    mesh: &TriMesh3D,
    bvhs: &[Blocker<'_>],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    tuning: &TuningSpec,
) -> (SilhouettePaths, SilhouettePaths) {
    if crate::geometry::rotation::straight_generators(mesh) {
        let horizon = collect_crease_segments_3d(mesh, 180., Some(camera), true);
        return project_edges(mesh, &horizon, bvhs, camera, viewport_pt, tuning);
    }
    let mut segs_3d = Vec::new();
    for &[i0, i1, i2] in &mesh.indices {
        let v = [mesh.vertices[i0], mesh.vertices[i1], mesh.vertices[i2]];
        let p = [v[0].pos, v[1].pos, v[2].pos];
        let n = [v[0].normal, v[1].normal, v[2].normal];
        let g = std::array::from_fn(|i| silhouette_value(n[i], p[i], camera));
        let view_dir = camera.view_dir_from((p[0] + p[1] + p[2]) * (1.0 / 3.0));
        if let Some(seg) = extract_tri_isocontour(p, n, g, view_dir) {
            segs_3d.push(seg);
        }
    }

    let chains_3d = chain_3d_segments(&segs_3d, crate::WorldTolerance::for_mesh(mesh).weld_eps);
    let mut vis_beziers = SilhouettePaths::default();
    let mut hid_beziers = SilhouettePaths::default();
    let corner_cos = tuning.sil_corner_split_deg.clamp(0.0, 180.0).to_radians().cos();
    let step_pt = tuning.sil_simplify_pt.max(0.0);
    for chain in &chains_3d {
        let (vis_runs, hid_runs) = split_vis_hid_subchains(chain, bvhs, camera, viewport_pt, tuning);
        for run in vis_runs {
            let run_2d: Vec<_> = run.iter().map(|k| k.point).collect();
            let cleaned = trim_cusp_hairpins(&run_2d, step_pt);
            vis_beziers.push_run(|out| fit_catmull_rom_beziers(&cleaned, corner_cos, out));
        }
        for run in hid_runs {
            let run_2d: Vec<_> = run.iter().map(|k| k.point).collect();
            let cleaned = simplify_micro_steps(&run_2d, step_pt);
            hid_beziers.push_run(|out| fit_catmull_rom_beziers(&cleaned, corner_cos, out));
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

fn polyline_to_linear_beziers(pts: &[Knot]) -> Vec<CubicBezier2D> {
    let mut out = Vec::with_capacity(pts.len().saturating_sub(1));
    for w in pts.windows(2) {
        let (a, b) = (w[0].point, w[1].point);
        out.push(CubicBezier2D { p0: a, p1: a.lerp(b, 1.0 / 3.0), p2: a.lerp(b, 2.0 / 3.0), p3: b });
    }
    out
}

#[derive(Clone, Copy, Debug)]
struct CreaseSeg3D {
    key: crate::EdgeKey,
    a: IsoSample3D,
    b: IsoSample3D,
    smooth_pair: Option<(u64, u64)>,
}

type CreaseEdgeFace =
    (DVec3, DVec3, DVec3, crate::geometry::rotation::EdgeKind, Option<(SurfaceId, SurfaceKind, bool)>);

fn verified_fit_pair(
    mesh: &TriMesh3D,
    key: crate::geometry::edge::EdgeKey,
    faces: &[CreaseEdgeFace],
    eligible: bool,
) -> Option<(u64, u64)> {
    use crate::geometry::edge::EdgeConstraint;
    if !eligible || faces.len() != 2 {
        return None;
    }
    let (Some((id0, k0, _)), Some((id1, k1, _))) = (faces[0].4, faces[1].4) else {
        return None;
    };
    if id0 == id1 || k0 == SurfaceKind::Discrete || k1 == SurfaceKind::Discrete {
        return None;
    }
    if k0 != SurfaceKind::SmoothCurved && k1 != SurfaceKind::SmoothCurved {
        return None;
    }
    if let Some(rec) = mesh.edges.as_ref().and_then(|t| t.get(key)) {
        if !rec.is_verified_smooth_intersection() {
            return None;
        }
        if let EdgeConstraint::SurfacePair { supports: [s0, s1], .. } = rec.constraint {
            return ((id0 == s0 && id1 == s1) || (id0 == s1 && id1 == s0)).then_some((s0.0.min(s1.0), s0.0.max(s1.0)));
        }
        return None;
    }
    None
}

fn build_crease_edge_map(
    mesh: &TriMesh3D,
) -> std::collections::BTreeMap<crate::geometry::edge::EdgeKey, (DVec3, DVec3, Vec<CreaseEdgeFace>)> {
    use crate::geometry::edge::EdgeKey;
    use crate::geometry::rotation::edge_kind_for_surface;
    let mut edge_faces: std::collections::BTreeMap<EdgeKey, (DVec3, DVec3, Vec<CreaseEdgeFace>)> =
        std::collections::BTreeMap::new();
    let has_sources = mesh.face_sources.as_ref().is_some_and(|p| p.len() == mesh.indices.len());

    for (tri_idx, &[i0, i1, i2]) in mesh.indices.iter().enumerate() {
        let idxs = [i0, i1, i2];
        let v = [mesh.vertices[i0], mesh.vertices[i1], mesh.vertices[i2]];
        let p = [v[0].pos, v[1].pos, v[2].pos];
        let fnrm = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
        if fnrm.length_squared() < 0.25 {
            continue;
        }
        let surf = has_sources.then(|| mesh.face_surface(tri_idx)).flatten();
        let prov = surf.map(|s| (s.support_id, s.kind(), s.has_implicit_eval()));
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let (ta, tb) = (mesh.topology_id(idxs[a]), mesh.topology_id(idxs[b]));
            let (key, pa, pb, na, nb) = if ta <= tb {
                (EdgeKey(ta, tb), p[a], p[b], v[a].normal, v[b].normal)
            } else {
                (EdgeKey(tb, ta), p[b], p[a], v[b].normal, v[a].normal)
            };
            edge_faces.entry(key).or_insert_with(|| (pa, pb, Vec::new())).2.push((
                fnrm,
                na,
                nb,
                edge_kind_for_surface(surf.map(|s| s.as_ref()), v[a], v[b]),
                prov,
            ));
        }
    }
    edge_faces
}

fn collect_crease_segments_3d(
    mesh: &TriMesh3D,
    crease_angle_deg: f64,
    faceted: Option<&CameraSpec>,
    horizon_only: bool,
) -> Vec<CreaseSeg3D> {
    use crate::geometry::rotation::*;
    let edge_faces = build_crease_edge_map(mesh);
    let mut segs = Vec::new();
    let crease_cos = crease_angle_deg.clamp(0.0, 180.0).to_radians().cos();
    for (edge_key, (pa, pb, faces)) in edge_faces {
        if mesh.edges.as_ref().is_some_and(|t| t.is_view_artifact(edge_key)) {
            continue;
        }
        let is_boundary = faces.len() == 1;
        let face_dot = if faces.len() >= 2 { faces[0].0.dot(faces[1].0) } else { 1.0 };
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
        let same_smooth = faces.len() == 2
            && !jump
            && matches!(
                (faces[0].4, faces[1].4),
                (Some((id0, SurfaceKind::SmoothCurved, true)), Some((id1, SurfaceKind::SmoothCurved, true))) if id0 == id1
            );
        let explicit = mesh
            .edges
            .as_ref()
            .and_then(|table| table.get(edge_key))
            .is_some_and(|rec| matches!(rec.role, crate::EdgeRole::Intersection | crate::EdgeRole::HardCrease));
        let is_crease =
            explicit || (!same_smooth && classify(kind, faces.len(), face_dot, crease_cos, jump) == EdgeKind::Crease);
        let horizon = faceted.is_some_and(|cam| {
            let v = cam.view_dir_from(pa);
            faces.iter().any(|f| f.0.dot(v) >= 0.) && faces.iter().any(|f| f.0.dot(v) < 0.)
        });
        if (horizon_only && !(horizon && kind == EdgeKind::Smooth)) || (!is_boundary && !is_crease && !horizon) {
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
        let skind = if is_boundary { SampleKind::OpenBoundary } else { SampleKind::Crease };
        let smooth_pair = verified_fit_pair(mesh, edge_key, &faces, !horizon_only && !is_boundary && is_crease);
        let sample = |pos, normal, first| {
            let mut result = IsoSample3D { pos, normal, kind: skind, smooth_normals: [None; 2], tangent: None };
            let [a, b] = faces.as_slice() else { return result };
            let (Some(sa), Some(sb)) = (a.4, b.4) else { return result };
            if !explicit || sa.0 == sb.0 {
                return result;
            }
            // Face iteration order can change on every edge of the chain.
            let ordered = if sa.0 < sb.0 { [(a, sa.1), (b, sb.1)] } else { [(b, sb.1), (a, sa.1)] };
            let normals = ordered.map(|(f, _)| if first { f.1 } else { f.2 }.normalize_or_zero());
            result.smooth_normals =
                std::array::from_fn(|i| (ordered[i].1 == SurfaceKind::SmoothCurved).then_some(normals[i]));
            result.tangent = smooth_pair.and_then(|_| normals[0].cross(normals[1]).try_normalize());
            result
        };
        segs.push(CreaseSeg3D {
            key: edge_key,
            a: sample(pa, na_out, true),
            b: sample(pb, nb_out, false),
            smooth_pair,
        });
    }
    segs
}

/// Extracts sharp crease and open-boundary edges with full BVH visibility splitting
/// into visible and hidden runs. Only verified intersections may be fitted.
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
    let (visible, hidden) =
        extract_crease_edges_hlr_with_tuning_cached(mesh, &refs, camera, viewport_pt, crease_angle_deg, tuning, false);
    (visible.segments, hidden.segments)
}

pub(crate) fn extract_crease_edges_hlr_with_tuning_cached(
    mesh: &TriMesh3D,
    bvhs: &[Blocker<'_>],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    crease_angle_deg: f64,
    tuning: &TuningSpec,
    faceted: bool,
) -> (SilhouettePaths, SilhouettePaths) {
    let segs = collect_crease_segments_3d(mesh, crease_angle_deg, faceted.then_some(camera), false);
    project_edges(mesh, &segs, bvhs, camera, viewport_pt, tuning)
}

/// Traverse physical edges, stopping at junctions and constraint transitions.
fn extend_crease_chain(
    seed: &CreaseSeg3D,
    segs: &[CreaseSeg3D],
    adjacency: &std::collections::HashMap<u32, Vec<usize>>,
    used: &mut [bool],
    chain: &mut Vec<IsoSample3D>,
) {
    for mut end in [seed.key.1, seed.key.0] {
        while let [a, b] = adjacency[&end].as_slice() {
            let j = if used[*a] { *b } else { *a };
            let next = &segs[j];
            if used[j] || next.a.kind != seed.a.kind || next.smooth_pair != seed.smooth_pair {
                break;
            }
            let (v, join, sample) =
                if next.key.0 == end { (next.key.1, next.a, next.b) } else { (next.key.0, next.b, next.a) };
            // Break across sharp apex/cusp reversals where the two joined segments carry opposing
            // face normals (e.g., opposite horizon generators meeting at a cone apex), otherwise
            // dropping `join.normal` flips the interpolated self-occlusion bias inward.
            if chain.last().is_some_and(|prev| prev.normal.dot(join.normal) <= 0.0) {
                break;
            }
            used[j] = true;
            end = v;
            chain.push(sample);
        }
        chain.reverse();
    }
}

fn chain_crease_segments_3d(segs: &[CreaseSeg3D], mesh: &TriMesh3D) -> Vec<(Vec<IsoSample3D>, bool)> {
    let mut adjacency = std::collections::HashMap::<u32, Vec<usize>>::new();
    let mut used = vec![false; segs.len()];
    let min_len_sq = crate::WorldTolerance::for_mesh(mesh).weld_eps.powi(2) * WorldTolerance::SIL_SEG_RATIO_SQ;
    for (i, s) in segs.iter().enumerate() {
        if s.a.pos.distance_squared(s.b.pos) <= min_len_sq {
            used[i] = true;
            continue;
        }
        adjacency.entry(s.key.0).or_default().push(i);
        adjacency.entry(s.key.1).or_default().push(i);
    }
    let mut chains = Vec::new();
    for (i, seed) in segs.iter().enumerate() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut chain = vec![seed.a, seed.b];
        extend_crease_chain(seed, segs, &adjacency, &mut used, &mut chain);
        chains.push((chain, seed.smooth_pair.is_some()));
    }
    chains
}

fn fit_edge_run(run: &[Knot], smooth: bool, corner_cos: f64, out: &mut Vec<CubicBezier2D>) {
    if smooth {
        crate::visibility::crease_fit::fit_error_bounded_beziers(
            run,
            corner_cos,
            ScreenTolerancePt::CREASE_FIT_ERR_PT,
            out,
        );
    } else {
        out.extend(polyline_to_linear_beziers(run));
    }
}

fn project_edges(
    mesh: &TriMesh3D,
    segs: &[CreaseSeg3D],
    bvhs: &[Blocker<'_>],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    tuning: &TuningSpec,
) -> (SilhouettePaths, SilhouettePaths) {
    if segs.is_empty() {
        return Default::default();
    }
    let chains = chain_crease_segments_3d(segs, mesh);
    let corner_cos = tuning.sil_corner_split_deg.max(75.0).clamp(0.0, 180.0).to_radians().cos();
    let mut vis_out = SilhouettePaths::default();
    let mut hid_out = SilhouettePaths::default();
    for (chain, is_smooth) in &chains {
        let (vis_runs, hid_runs) = split_vis_hid_subchains(chain, bvhs, camera, viewport_pt, tuning);
        for (runs, paths) in [(vis_runs, &mut vis_out), (hid_runs, &mut hid_out)] {
            for run in runs {
                paths.push_run(|out| fit_edge_run(&run, *is_smooth, corner_cos, out));
            }
        }
    }
    (vis_out, hid_out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{CylinderSpec, TriMesh3D};
    #[test]
    fn wavy_saddle() {
        let (mut points, mut normals) = (Vec::new(), Vec::new());
        for j in 0..=48 {
            let y: f64 = -1.45 + 2.9 * j as f64 / 48.;
            for i in 0..=48 {
                let x: f64 = -1.45 + 2.9 * i as f64 / 48.;
                let (sx, cx) = (2. * x).sin_cos();
                let (sy, cy) = (2. * y).sin_cos();
                points.push([x, y, 0.28 * (x * x - y * y) + 0.16 * sx * cy]);
                normals
                    .push(DVec3::new(-0.56 * x - 0.32 * cx * cy, 0.56 * y + 0.32 * sx * sy, 1.).normalize().to_array());
            }
        }
        let mesh = TriMesh3D::from_param_grid(crate::ParamSurfaceGrid {
            u_count: 49,
            v_count: 49,
            points,
            normals,
            u_range: (-1.45, 1.45),
            v_range: (-1.45, 1.45),
            u_periodic: false,
            v_periodic: false,
        });
        let cam = CameraSpec::perspective(DVec3::new(4.6, 4.1, 3.0), DVec3::new(0.25, 0., 0.18), 34.);
        let vp = (215., 185.);
        let (sv, sh) = extract_smooth_silhouettes_hlr(&mesh, &[&mesh], &cam, vp);
        let (cv, ch) = extract_crease_edges_hlr(&mesh, &[&mesh], &cam, vp);
        for (i, group) in [sv, sh, cv, ch].iter().enumerate() {
            for b in group {
                if (62.0..74.).contains(&b.p0.x) && (77.0..87.).contains(&b.p0.y) {
                    eprintln!("{i} {:?} -> {:?}", b.p0, b.p3);
                }
            }
        }
    }
    #[test]
    fn separate_chains_survive_coincident_and_near_endpoints() {
        let mut paths = SilhouettePaths::default();
        for gap in [0., 0., 0.01] {
            let mut run = SilhouettePaths::default();
            let p = DVec2::new(gap, 0.);
            run.push_run(|v| v.push(CubicBezier2D { p0: p, p1: DVec2::X, p2: DVec2::Y, p3: DVec2::ZERO }));
            paths.append(run);
        }
        assert_eq!(paths.runs().map(|r| r.len()).collect::<Vec<_>>(), [1, 1, 1]);
    }

    fn periodic_torus() -> TriMesh3D {
        use std::f64::consts::TAU;
        let (mut points, mut normals) = (Vec::new(), Vec::new());
        for j in 0..=40 {
            let (sv, cv) = (TAU * j as f64 / 40.).sin_cos();
            for i in 0..=72 {
                let (su, cu) = (TAU * i as f64 / 72.).sin_cos();
                let r = 1.32 + 0.54 * cv;
                points.push([r * cu, r * su, 0.54 * sv]);
                normals.push([cv * cu, cv * su, sv]);
            }
        }
        TriMesh3D::from_param_grid(crate::ParamSurfaceGrid {
            u_count: 73,
            v_count: 41,
            u_periodic: true,
            v_periodic: true,
            u_range: (0., TAU),
            v_range: (0., TAU),
            points,
            normals,
        })
    }

    fn check_rim_deviation(edges: &[CreaseSeg3D], rim: &[CubicBezier2D], cam: &CameraSpec, vp: (f64, f64)) {
        let chords: Vec<_> =
            edges.iter().map(|e| [e.a.pos, e.b.pos].map(|p| cam.project_point(p, vp).unwrap().0)).collect();
        let mut max_error = 0.0_f64;
        for b in rim {
            for i in 0..=128 {
                let t = i as f64 / 128.;
                let u = 1. - t;
                let p = b.p0 * u.powi(3) + 3. * b.p1 * t * u * u + 3. * b.p2 * t * t * u + b.p3 * t.powi(3);
                let nearest = chords
                    .iter()
                    .map(|&[a, b]| {
                        let ab = b - a;
                        let s = ((p - a).dot(ab) / ab.length_squared()).clamp(0., 1.);
                        p.distance(a + ab * s)
                    })
                    .fold(f64::INFINITY, f64::min);
                max_error = max_error.max(nearest);
            }
        }
        assert!(max_error <= ScreenTolerancePt::CREASE_FIT_ERR_PT, "rim deviation {max_error} pt");
    }

    fn check_rim_turn(rim: &[CubicBezier2D]) {
        // The foreshortened upper turn must keep a common tangent across
        // adjacent cubics, with no change of curvature sign at the nose.
        let mut joins = 0;
        for pair in rim.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            if a.p3.x >= 94. || a.p3.y <= 147. || a.p3 != b.p0 {
                continue;
            }
            let incoming = (a.p3 - a.p2).normalize();
            let outgoing = (b.p1 - b.p0).normalize();
            assert!(incoming.distance(outgoing) < 1e-8);
            let before = (a.p2 - a.p1).perp_dot(incoming);
            let after = outgoing.perp_dot(b.p2 - b.p1);
            assert!(before * after >= 0., "inflection at {:?} {before} {after}", a.p3);
            joins += 1;
        }
        assert!(joins >= 2);
    }

    #[test]
    fn oblique_torus_section_joins_the_grazing_silhouette() {
        let n = DVec3::new(0.36, 0.20, 0.91).normalize();
        let cut =
            crate::boolean::split_by_plane_manifold(&periodic_torus(), [n.x, n.y, n.z, -0.12 * n.z], 32.).unwrap();
        let top = cut.positive.translate(DVec3::new(0.20, 0.12, 0.58)).unwrap();
        let cam = CameraSpec::perspective(DVec3::new(6.4, -5.6, 4.4), DVec3::new(0., 0., 0.18), 34.);
        let vp = (210., 210.);
        let meshes = [&cut.negative, &top];
        for mesh in meshes {
            let edges = collect_crease_segments_3d(mesh, 32., None, false);
            let (visible, hidden) = extract_crease_edges_hlr(mesh, &meshes, &cam, vp);
            check_rim_deviation(&edges, &[visible, hidden].concat(), &cam, vp);
            assert!(!edges.is_empty());
            assert!(edges.iter().all(|e| e.smooth_pair.is_some()));
            let chains = chain_crease_segments_3d(&edges, mesh);
            assert!(chains.iter().all(|(c, _)| c[0].pos == c.last().unwrap().pos));
        }
        let (rim, _) = extract_crease_edges_hlr(&top, &meshes, &cam, vp);
        let (outline, _) = extract_smooth_silhouettes_hlr(&top, &meshes, &cam, vp);
        let end = outline
            .iter()
            .flat_map(|b| [b.p0, b.p3])
            .filter(|p| p.x < 100.)
            .max_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap();
        let gap = rim.iter().flat_map(|b| [b.p0, b.p3]).map(|p| p.distance(end)).fold(f64::INFINITY, f64::min);
        check_rim_turn(&rim);
        assert!(gap < 1e-8, "grazing contour gap {gap} pt");
        let mut locked = top.clone();
        for rec in locked.edges.as_mut().unwrap().records.values_mut() {
            rec.reconstruction = crate::EdgeReconstruction::Locked("test");
        }
        let (linear, _) = extract_crease_edges_hlr(&locked, &[&cut.negative, &locked], &cam, vp);
        assert!(linear.iter().all(|b| bezier_max_chord_dev(*b) < 1e-8));
        assert!(linear.iter().any(|b| b.p0.distance(end) < 1e-8 || b.p3.distance(end) < 1e-8));
    }

    #[test]
    fn cylinder_bottom_rim_closes_with_smooth_silhouette() {
        let cam = CameraSpec::perspective(DVec3::new(5.4, -4.4, 2.2), DVec3::new(0.1, 0.0, 0.0), 34.0);
        let vp = (245.0, 215.0);
        for capped in [false, true] {
            let cyl = TriMesh3D::cylinder(CylinderSpec {
                center: DVec3::ZERO,
                radius: 1.25,
                z_min: -1.85,
                z_max: 1.85,
                u_segs: 48,
                v_segs: 12,
                capped,
            });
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
    fn polyhedral_shallow_turn_edges_stay_strictly_linear() {
        let cam = CameraSpec::orthographic(DVec3::new(0.0, 0.0, 10.0), DVec3::ZERO, 6.0);
        let vp = (300.0, 300.0);
        for deg in [15.0_f64, 30.0, 40.0] {
            let th = deg.to_radians();
            // Build a 3-vertex polygonal open ridge whose front edge bends by `deg` in XY.
            let p0 = DVec3::new(-2.0, 0.0, 0.0);
            let p1 = DVec3::new(0.0, 0.0, 0.0);
            let p2 = DVec3::new(2.0 * th.cos(), 2.0 * th.sin(), 0.0);
            let b0 = DVec3::new(-2.0, -1.5, -0.5);
            let b1 = DVec3::new(0.0, -1.5, -0.5);
            let b2 = DVec3::new(2.0 * th.cos(), 2.0 * th.sin() - 1.5, -0.5);
            let mut mesh = TriMesh3D::new();
            mesh.vertices = [p0, p1, p2, b0, b1, b2]
                .into_iter()
                .map(|pos| crate::mesh::MeshVertex { pos, normal: DVec3::Z, uv: DVec2::ZERO })
                .collect();
            mesh.indices = vec![[0, 3, 1], [1, 3, 4], [1, 4, 2], [2, 4, 5]];
            let (vis, _) = extract_crease_edges_hlr(&mesh, &[&mesh], &cam, vp);
            assert!(!vis.is_empty(), "deg={deg}: expected visible crease/open edges");
            let proj_corner = cam.project_point(p1, vp).unwrap().0;
            let mut hit_corner = false;
            for b in &vis {
                let chord = b.p3 - b.p0;
                let len = chord.length();
                if len > 1.0e-6 {
                    let dev1 = (b.p1 - b.p0).perp_dot(chord).abs() / len;
                    let dev2 = (b.p2 - b.p0).perp_dot(chord).abs() / len;
                    assert!(dev1 < 1.0e-9 && dev2 < 1.0e-9, "deg={deg}: straight edge bent ({dev1}, {dev2})");
                }
                if b.p0.distance(proj_corner) < 1.0e-5 || b.p3.distance(proj_corner) < 1.0e-5 {
                    hit_corner = true;
                }
            }
            assert!(hit_corner, "deg={deg}: hard corner must stay pinned at exact projected point");
        }
    }

    fn unit_box(center: DVec3, half: DVec3) -> TriMesh3D {
        let (cx, cy, cz) = (center.x, center.y, center.z);
        let (hx, hy, hz) = (half.x, half.y, half.z);
        let verts = vec![
            DVec3::new(cx - hx, cy - hy, cz - hz),
            DVec3::new(cx + hx, cy - hy, cz - hz),
            DVec3::new(cx + hx, cy + hy, cz - hz),
            DVec3::new(cx - hx, cy + hy, cz - hz),
            DVec3::new(cx - hx, cy - hy, cz + hz),
            DVec3::new(cx + hx, cy - hy, cz + hz),
            DVec3::new(cx + hx, cy + hy, cz + hz),
            DVec3::new(cx - hx, cy + hy, cz + hz),
        ];
        let faces = vec![
            vec![0, 3, 2, 1],
            vec![4, 5, 6, 7],
            vec![0, 1, 5, 4],
            vec![2, 3, 7, 6],
            vec![1, 2, 6, 5],
            vec![3, 0, 4, 7],
        ];
        crate::solids::build_polyhedron(&verts, &faces).unwrap()
    }

    fn bezier_max_chord_dev(b: CubicBezier2D) -> f64 {
        let chord = b.p3 - b.p0;
        let len = chord.length();
        if len <= 1.0e-6 {
            return 0.0;
        }
        let d1 = (b.p1 - b.p0).perp_dot(chord).abs() / len;
        let d2 = (b.p2 - b.p0).perp_dot(chord).abs() / len;
        d1.max(d2)
    }

    #[test]
    fn box_boolean_creases_stay_strictly_linear() {
        let a = unit_box(DVec3::ZERO, DVec3::splat(1.0));
        let b = unit_box(DVec3::new(0.6, 0.5, 0.4), DVec3::splat(0.9));
        let diff = crate::boolean::boolean_meshes(crate::boolean::BoolOp::Difference, &a, &b).unwrap();
        let cam = CameraSpec::perspective(DVec3::new(4.5, -3.8, 3.0), DVec3::ZERO, 35.0);
        let (vis, hid) = extract_crease_edges_hlr(&diff, &[&diff], &cam, (300.0, 300.0));
        assert!(!vis.is_empty());
        for seg in vis.iter().chain(hid.iter()) {
            let dev = bezier_max_chord_dev(*seg);
            assert!(dev < 1.0e-9, "planar box-boolean edge must stay strictly linear, got dev={dev}");
        }
    }

    #[test]
    fn sphere_lightcut_emits_bounded_smooth_beziers() {
        let sph =
            TriMesh3D::sphere(crate::mesh::SphereSpec { center: DVec3::ZERO, radius: 1.5, u_segs: 72, v_segs: 36 });
        let cut = crate::split::split_mesh(
            &sph,
            crate::split::Cutter::Plane { plane: [0.0, 0.0, 1.0, -0.4], spec: Default::default() },
            Default::default(),
        )
        .unwrap();
        let cam = CameraSpec::orthographic(DVec3::new(0.0, 0.0, 8.0), DVec3::ZERO, 4.0);
        let vp = (300.0, 300.0);
        let (vis, _) = extract_crease_edges_hlr(&cut.negative, &[&cut.negative], &cam, vp);
        assert!(!vis.is_empty());
        let curved_count = vis.iter().filter(|b| bezier_max_chord_dev(**b) > 1.0e-3).count();
        assert!(curved_count > 0, "sphere LightCut rim must emit smooth curved Beziers");
        assert!(vis.len() < 72, "adaptive fitting should compress smooth rim (got {})", vis.len());
        let r_exact = (1.5_f64 * 1.5 - 0.4 * 0.4).sqrt();
        let center_pt = cam.project_point(DVec3::new(0.0, 0.0, 0.4), vp).unwrap().0;
        let edge_pt = cam.project_point(DVec3::new(r_exact, 0.0, 0.4), vp).unwrap().0;
        let r_pt = center_pt.distance(edge_pt);
        for b in &vis {
            for k in 0..=8 {
                let t = k as f64 / 8.0;
                let u = 1.0 - t;
                let pt = b.p0 * (u * u * u) + b.p1 * (3.0 * u * u * t) + b.p2 * (3.0 * u * t * t) + b.p3 * (t * t * t);
                let radial_err = (pt.distance(center_pt) - r_pt).abs();
                assert!(radial_err <= 0.25, "fitted curve drifted from exact circle by {radial_err:.4} pt");
            }
        }
    }

    #[test]
    fn oblique_cylinder_cut_and_sphere_cylinder_boolean_emit_smooth_seams() {
        let cyl = TriMesh3D::cylinder(CylinderSpec {
            center: DVec3::ZERO,
            radius: 1.0,
            z_min: -1.5,
            z_max: 1.5,
            u_segs: 48,
            v_segs: 8,
            capped: true,
        });
        let oblique = crate::split::split_mesh(
            &cyl,
            crate::split::Cutter::Plane { plane: [0.45, 0.25, 0.85, -0.1], spec: Default::default() },
            Default::default(),
        )
        .unwrap();
        let cam = CameraSpec::perspective(DVec3::new(4.2, -3.6, 2.8), DVec3::ZERO, 35.0);
        let (vis_obl, _) = extract_crease_edges_hlr(&oblique.negative, &[&oblique.negative], &cam, (300.0, 300.0));
        assert!(
            vis_obl.iter().any(|b| bezier_max_chord_dev(*b) > 1.0e-3),
            "oblique cylinder cut must emit smooth curved Beziers"
        );

        let sph =
            TriMesh3D::sphere(crate::mesh::SphereSpec { center: DVec3::ZERO, radius: 1.4, u_segs: 36, v_segs: 20 });
        let cutter = TriMesh3D::cylinder(CylinderSpec {
            center: DVec3::new(0.55, 0.0, 0.0),
            radius: 0.65,
            z_min: -2.0,
            z_max: 2.0,
            u_segs: 36,
            v_segs: 8,
            capped: true,
        });
        let carved = crate::boolean::boolean_meshes(crate::boolean::BoolOp::Difference, &sph, &cutter).unwrap();
        let (vis_carved, _) = extract_crease_edges_hlr(&carved, &[&carved], &cam, (300.0, 300.0));
        assert!(
            vis_carved.iter().any(|b| bezier_max_chord_dev(*b) > 1.0e-3),
            "sphere-cylinder boolean seam must emit smooth curved Beziers"
        );
    }

    #[test]
    fn oblique_cylinder_lightcut_right_rim_closes_with_smooth_silhouette() {
        let cyl = TriMesh3D::cylinder(CylinderSpec {
            center: DVec3::ZERO,
            radius: 1.05,
            z_min: -1.4,
            z_max: 1.4,
            u_segs: 48,
            v_segs: 8,
            capped: true,
        });
        let n = DVec3::new(0.45, 0.25, 0.85).normalize();
        let cut = crate::split::split_mesh(
            &cyl,
            crate::split::Cutter::Plane { plane: [n.x, n.y, n.z, 0.0], spec: Default::default() },
            Default::default(),
        )
        .unwrap();
        let upper = cut.positive.translate(DVec3::new(0.0, 0.0, 0.45)).unwrap();
        let cam = CameraSpec::perspective(DVec3::new(5.8, -5.2, 3.8), DVec3::new(0.0, 0.0, 0.15), 34.0);
        let vp = (210.0, 210.0);

        let (l_sv, _) = extract_smooth_silhouettes_hlr(&cut.negative, &[&cut.negative, &upper], &cam, vp);
        let (l_cv, _) = extract_crease_edges_hlr(&cut.negative, &[&cut.negative, &upper], &cam, vp);
        let l_right = l_sv.last().expect("lower smooth silhouette").p3;
        let l_gap =
            l_cv.iter().map(|b| b.p0.distance(l_right).min(b.p3.distance(l_right))).fold(f64::INFINITY, f64::min);
        assert!(l_gap < 0.05, "lower right smooth silhouette end should close to rim crease, gap={l_gap:.4}");

        let (u_sv, _) = extract_smooth_silhouettes_hlr(&upper, &[&cut.negative, &upper], &cam, vp);
        let (u_cv, _) = extract_crease_edges_hlr(&upper, &[&cut.negative, &upper], &cam, vp);
        let u_right = u_sv
            .iter()
            .flat_map(|b| [b.p0, b.p3])
            .filter(|p| p.x > 130.0 && p.y < 100.0)
            .min_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap();
        let u_gap =
            u_cv.iter().map(|b| b.p0.distance(u_right).min(b.p3.distance(u_right))).fold(f64::INFINITY, f64::min);
        assert!(u_gap < 0.05, "upper right smooth silhouette end should close to cut rim crease, gap={u_gap:.4}");
    }

    #[test]
    fn sphere_cylinder_borehole_has_no_concave_leak_and_closes_smooth_seam() {
        let sph =
            TriMesh3D::sphere(crate::mesh::SphereSpec { center: DVec3::ZERO, radius: 1.45, u_segs: 56, v_segs: 36 });
        let cyl = TriMesh3D::cylinder(CylinderSpec {
            center: DVec3::new(0.45, 0.0, 0.0),
            radius: 0.78,
            z_min: -2.0,
            z_max: 2.0,
            u_segs: 48,
            v_segs: 6,
            capped: true,
        });
        let res = crate::split::split_mesh(&sph, crate::split::Cutter::Mesh(&cyl), Default::default()).unwrap();
        let cam = CameraSpec::perspective(DVec3::new(5.8, -5.2, 3.8), DVec3::new(0.15, 0.0, 0.20), 34.0);
        let vp = (210.0, 210.0);

        let (sv, _) = extract_smooth_silhouettes_hlr(&res.negative, &[&res.negative], &cam, vp);
        let (cv, ch) = extract_crease_edges_hlr(&res.negative, &[&res.negative], &cam, vp);

        let top_leaks = sv
            .iter()
            .filter(|b| {
                let m = (b.p0 + b.p3) * 0.5;
                (145.0..149.0).contains(&m.x) && (115.0..126.0).contains(&m.y)
            })
            .count();
        assert_eq!(top_leaks, 0, "concave borehole silhouette must not leak visible stub behind front lip");

        let bot_sv_pt = sv
            .iter()
            .flat_map(|b| [b.p0, b.p3])
            .filter(|p| (p.x - 142.44).abs() < 1.0 && (p.y - 58.72).abs() < 1.0)
            .min_by(|a, b| a.y.total_cmp(&b.y))
            .expect("outer sphere smooth silhouette endpoint");
        let min_cv =
            cv.iter().map(|b| b.p0.distance(bot_sv_pt).min(b.p3.distance(bot_sv_pt))).fold(f64::INFINITY, f64::min);
        let min_ch =
            ch.iter().map(|b| b.p0.distance(bot_sv_pt).min(b.p3.distance(bot_sv_pt))).fold(f64::INFINITY, f64::min);
        assert!(
            min_cv < 0.02 && min_ch < 0.02,
            "smooth-smooth seam must close at silhouette crossing: cv={min_cv:.4} ch={min_ch:.4}"
        );

        let upper = res.positive.translate(DVec3::new(0.58, 0.0, 0.34)).unwrap();
        let (u_sv, u_sh) = extract_smooth_silhouettes_hlr(&upper, &[&upper], &cam, vp);
        let (u_cv, _) = extract_crease_edges_hlr(&upper, &[&upper], &cam, vp);
        let u_right_hid = u_sh.iter().filter(|b| b.p0.x > 165.0 && b.p0.y > 120.0).count();
        assert_eq!(u_right_hid, 0, "convex upper cylinder right silhouette must not be misclassified as hidden");
        let u_top_pt = u_sv
            .iter()
            .flat_map(|b| [b.p0, b.p3])
            .filter(|p| p.x > 165.0 && p.y > 125.0)
            .max_by(|a, b| a.y.total_cmp(&b.y))
            .expect("upper cylinder right top silhouette endpoint");
        let u_gap = u_cv
            .iter()
            .flat_map(|b| {
                (0..=16).map(move |k| {
                    let t = k as f64 / 16.0;
                    let u = 1.0 - t;
                    let pt =
                        b.p0 * (u * u * u) + b.p1 * (3.0 * u * u * t) + b.p2 * (3.0 * u * t * t) + b.p3 * (t * t * t);
                    pt.distance(u_top_pt)
                })
            })
            .fold(f64::INFINITY, f64::min);
        assert!(u_gap < 0.35, "upper cylinder right silhouette should meet top rim, gap={u_gap:.4}");
    }

    #[test]
    fn open_bowl_backside_and_saddle_neck_silhouettes_stay_visible() {
        // Bug 5: Mexican hat open surface z = 0.38*(r^2 - 1.25)^2 + 0.1*x (upward normals, viewed from outside)
        let (nu, nv) = (64usize, 32usize);
        let mut pts = Vec::with_capacity((nu + 1) * (nv + 1));
        let mut nrms = Vec::with_capacity((nu + 1) * (nv + 1));
        for iv in 0..=nv {
            let r = 0.08 + (1.55 - 0.08) * (iv as f64 / nv as f64);
            for iu in 0..=nu {
                let u = std::f64::consts::TAU * (iu as f64 / nu as f64);
                let (x, y) = (r * u.cos(), r * u.sin());
                let z = 0.38 * (r * r - 1.25).powi(2) + 0.1 * x;
                let dz_dx = 1.52 * (r * r - 1.25) * x + 0.1;
                let dz_dy = 1.52 * (r * r - 1.25) * y;
                let n = DVec3::new(-dz_dx, -dz_dy, 1.0).normalize();
                pts.push([x, y, z]);
                nrms.push([n.x, n.y, n.z]);
            }
        }
        let bowl = TriMesh3D::from_param_grid(crate::mesh::ParamSurfaceGrid {
            u_count: nu + 1,
            v_count: nv + 1,
            u_range: (0.0, std::f64::consts::TAU),
            v_range: (0.08, 1.55),
            points: pts,
            normals: nrms,
            u_periodic: true,
            v_periodic: false,
        });
        let cam_bowl = CameraSpec::perspective(DVec3::new(4.2, -3.6, 2.4), DVec3::new(0.0, 0.0, 0.2), 34.0);
        let (b_sv, b_sh) = extract_smooth_silhouettes_hlr(&bowl, &[&bowl], &cam_bowl, (240.0, 240.0));
        let vis_bottom = b_sv.iter().filter(|b| b.p0.y < 105.0 && b.p3.y < 105.0).count();
        let hid_bottom = b_sh.iter().filter(|b| b.p0.y < 105.0 && b.p3.y < 105.0).count();
        assert!(
            vis_bottom > 10 && hid_bottom == 0,
            "open bowl bottom silhouette must be solid: vis={vis_bottom} hid={hid_bottom}"
        );

        // Bug 7: Revolved vase with concave neck and base inflection (saddle points)
        let profile: Vec<(f64, f64)> = (0..=40)
            .map(|i| {
                let t = i as f64 / 40.0;
                let z = -1.2 + 2.4 * t;
                let r = 0.72 + 0.38 * (t * std::f64::consts::PI).sin() - 0.18 * (2.0 * t * std::f64::consts::PI).cos();
                (r, z)
            })
            .collect();
        let vase = crate::solids::build_revolve(&profile, (0.0, std::f64::consts::TAU), 64).unwrap();
        let cam_vase = CameraSpec::perspective(DVec3::new(4.8, -4.8, 1.4), DVec3::ZERO, 34.0);
        let (v_sv, v_sh) = extract_smooth_silhouettes_hlr(&vase, &[&vase], &cam_vase, (240.0, 240.0));
        assert!(
            v_sv.len() > 20 && v_sh.is_empty(),
            "revolved vase outer saddle silhouettes must not break into hidden: vis={} hid={}",
            v_sv.len(),
            v_sh.len()
        );
    }

    #[test]
    fn sphere_cylinder_union_and_intersect_avoid_sliver_crease_and_hidden_stub() {
        // Bug 4: BoolUnion(sphere, cylinder) must not emit spurious vertical sliver crease on cylinder wall
        let sph =
            TriMesh3D::sphere(crate::mesh::SphereSpec { center: DVec3::ZERO, radius: 1.55, u_segs: 64, v_segs: 40 });
        let cyl = TriMesh3D::cylinder(CylinderSpec {
            center: DVec3::new(0.55, 0.0, 0.0),
            radius: 0.82,
            z_min: -1.85,
            z_max: 1.85,
            u_segs: 64,
            v_segs: 8,
            capped: true,
        });
        let u_mesh = crate::boolean::boolean_meshes_with(
            crate::boolean::BoolSpec { crease_angle_deg: 35.0, ..Default::default() },
            crate::boolean::BoolOp::Union,
            &sph,
            &cyl,
        )
        .unwrap();
        let cam4 = CameraSpec::perspective(DVec3::new(5.8, -5.2, 4.2), DVec3::new(0.2, 0.0, 0.0), 34.0);
        let (_, ch4) = extract_crease_edges_hlr_with_tuning(
            &u_mesh,
            &[&u_mesh],
            &cam4,
            (210.0, 210.0),
            35.0,
            &TuningSpec::default(),
        );
        let bogus_vert = ch4
            .iter()
            .filter(|b| {
                b.p0.distance(b.p3) > 5.0
                    && (b.p0.x - b.p3.x).abs() < 4.0
                    && b.p0.y.max(b.p3.y) > 155.0
                    && b.p0.x > 135.0
                    && b.p0.x < 146.0
            })
            .count();
        assert_eq!(bogus_vert, 0, "BoolUnion(sphere, cylinder) must not emit sliver crease on smooth cylinder wall");

        // Bug 1 (second review): BoolIntersect(sphere, cylinder) must not leak yellow hidden stub on left cylinder silhouette
        let i_mesh = crate::boolean::boolean_meshes_with(
            crate::boolean::BoolSpec { crease_angle_deg: 35.0, ..Default::default() },
            crate::boolean::BoolOp::Intersect,
            &sph,
            &cyl,
        )
        .unwrap();
        let (i_sv, i_sh) = extract_smooth_silhouettes_hlr(&i_mesh, &[&i_mesh], &cam4, (210.0, 210.0));
        let min_x = i_sv.iter().map(|b| b.p0.x.min(b.p3.x)).fold(f64::INFINITY, f64::min);
        let left_hid = i_sh.iter().filter(|b| b.p0.x.min(b.p3.x) < min_x + 3.0 && b.p0.y.max(b.p3.y) > 145.0).count();
        assert_eq!(left_hid, 0, "BoolIntersect left cylinder silhouette must not have hidden yellow stub");
    }
}

#[test]
fn rim_fitting_requires_explicit_evidence_per_edge() {
    let mut m = TriMesh3D::cylinder(crate::CylinderSpec {
        center: DVec3::ZERO,
        radius: 1.,
        z_min: -1.,
        z_max: 1.,
        u_segs: 20,
        v_segs: 2,
        capped: true,
    });
    let edges = build_crease_edge_map(&m);
    let (key, (_, _, faces)) = edges.iter().find(|(_, (_, _, f))| f.len() == 2 && f[0].4 != f[1].4).unwrap();
    assert!(verified_fit_pair(&m, *key, faces, true).is_some());
    if let Some(table) = &mut m.edges {
        table.records.remove(key);
    }
    assert!(verified_fit_pair(&m, *key, faces, true).is_none());
    m.edges = None;
    assert!(verified_fit_pair(&m, *key, faces, true).is_none());
}

#[test]
fn cone_marker_horizon_has_no_near_apex_gap() {
    use crate::markers::build_curve_cone_mesh_from_base;
    use crate::ColorRgba;

    let tgt = DVec3::new(1.65, 0.35, 2.75);
    let eye = tgt + DVec3::new(24.0 * 0.3338, -24.0 * 0.8817, 24.0 * 0.3335);
    let cam = CameraSpec::orthographic(eye, tgt, 4.15);
    let cone = build_curve_cone_mesh_from_base(
        DVec3::new(0.0, -0.30, 3.05),
        DVec3::NEG_Z,
        0.095,
        0.30,
        ColorRgba::new(0.04, 0.04, 0.05, 1.0),
    )
    .unwrap();
    let post = TriMesh3D::cylinder(crate::CylinderSpec {
        center: DVec3::ZERO,
        radius: 0.20,
        z_min: 0.0,
        z_max: 4.0,
        u_segs: 40,
        v_segs: 4,
        capped: true,
    });
    let (_vis, hid) = extract_smooth_silhouettes_hlr(&cone.mesh, &[&cone.mesh, &post], &cam, (400.0, 340.0));
    assert!(
        hid.is_empty(),
        "unoccluded cone marker must not self-occlude its horizon near the apex, got {} hidden segments",
        hid.len()
    );
}
