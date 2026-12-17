use crate::geometry::types::{HostKind, ParametricHost};
use crate::tolerance::seam;
use glam::{DMat4, DVec3};

/// Analytic surface evaluation result: signed distance `f(p)` and unit world gradient.
struct SurfEval {
    f: f64,
    grad: DVec3,
}

/// Evaluates signed distance and world-space outward gradient for analytic hosts.
/// Returns `None` for non-analytic hosts or cylinder points on the flat end caps.
fn eval_analytic_host(host: &ParametricHost, mat: DMat4, inv: DMat4, inv_t: DMat4, world_p: DVec3) -> Option<SurfEval> {
    let q = inv.transform_point3(world_p);
    match host.kind {
        HostKind::Sphere { center, radius } => {
            if radius <= seam::ANALYTIC_RADIUS_MIN {
                return None;
            }
            let c = DVec3::from_array(center);
            let d = q - c;
            let len = d.length();
            if len <= seam::ANALYTIC_RADIUS_MIN {
                return None;
            }
            let g_local = d / len;
            let g_world = inv_t.transform_vector3(g_local).normalize_or_zero();
            if g_world.length_squared() < 0.25 {
                return None;
            }
            // Scale signed distance into approximate world units along the unit world normal.
            let p_surf_world = mat.transform_point3(c + g_local * radius);
            let f_world = (world_p - p_surf_world).dot(g_world);
            Some(SurfEval { f: f_world, grad: g_world })
        }
        HostKind::Cylinder { center, radius, z_range } => {
            if radius <= seam::ANALYTIC_RADIUS_MIN {
                return None;
            }
            let c = DVec3::from_array(center);
            let dx = q.x - c.x;
            let dy = q.y - c.y;
            let r = dx.hypot(dy);
            if r <= seam::ANALYTIC_RADIUS_MIN {
                return None;
            }
            let dz_min = (q.z - z_range.0).abs();
            let dz_max = (q.z - z_range.1).abs();
            let dr = (r - radius).abs();
            // Skip vertices lying on the cylinder end caps rather than the lateral wall.
            if dz_min.min(dz_max) < dr * 0.5 && dz_min.min(dz_max) < radius * 0.02 {
                return None;
            }
            let g_local = DVec3::new(dx / r, dy / r, 0.0);
            let g_world = inv_t.transform_vector3(g_local).normalize_or_zero();
            if g_world.length_squared() < 0.25 {
                return None;
            }
            let p_surf_local = DVec3::new(c.x + dx / r * radius, c.y + dy / r * radius, q.z);
            let p_surf_world = mat.transform_point3(p_surf_local);
            let f_world = (world_p - p_surf_world).dot(g_world);
            Some(SurfEval { f: f_world, grad: g_world })
        }
        HostKind::ParamGrid { .. } => None,
    }
}

fn host_scale_radius(host: &ParametricHost) -> Option<f64> {
    match host.kind {
        HostKind::Sphere { radius, .. } | HostKind::Cylinder { radius, .. } if radius > seam::ANALYTIC_RADIUS_MIN => Some(radius),
        _ => None,
    }
}

fn is_analytic_host(host: &ParametricHost) -> bool {
    host_scale_radius(host).is_some()
}

struct PreparedHost<'a> {
    host: &'a ParametricHost,
    mat: DMat4,
    inv: DMat4,
    inv_t: DMat4,
    radius: f64,
}

impl<'a> PreparedHost<'a> {
    fn new(host: &'a ParametricHost) -> Option<Self> {
        let radius = host_scale_radius(host)?;
        let mat = DMat4::from_cols_array(&host.transform);
        let inv = mat.inverse();
        if !inv.is_finite() {
            return None;
        }
        let inv_t = inv.transpose();
        Some(Self { host, mat, inv, inv_t, radius })
    }

    fn eval(&self, world_p: DVec3) -> Option<SurfEval> {
        eval_analytic_host(self.host, self.mat, self.inv, self.inv_t, world_p)
    }
}

/// Solves a 2-surface intersection point via up to 4 damped Gauss-Newton steps.
fn project_to_intersection(p0: DVec3, a: &PreparedHost<'_>, b: &PreparedHost<'_>, max_disp: f64) -> Option<DVec3> {
    let mut p = p0;
    for _ in 0..4 {
        let ea = a.eval(p)?;
        let eb = b.eval(p)?;
        if ea.f.abs().max(eb.f.abs()) < seam::ANALYTIC_CONVERGE_EPS {
            break;
        }
        let c = ea.grad.dot(eb.grad);
        let det = 1.0 - c * c;
        // Skip near-tangent / singular intersection points.
        if det < 0.0064 {
            return None;
        }
        let alpha = (-ea.f + c * eb.f) / det;
        let beta = (-eb.f + c * ea.f) / det;
        let step = ea.grad * alpha + eb.grad * beta;
        let step_len = step.length();
        if !step_len.is_finite() || step_len > max_disp {
            return None;
        }
        p += step;
    }
    if p.distance(p0) <= max_disp && p.is_finite() { Some(p) } else { None }
}

pub(crate) struct AnalyticSeamPair<'a> {
    pub(crate) orig_a: u32,
    pub(crate) orig_b: u32,
    pub(crate) host_a: Option<&'a ParametricHost>,
    pub(crate) host_b: Option<&'a ParametricHost>,
}

/// Re-projects shared Manifold seam vertices between two analytic solids (`Sphere` / `Cylinder`)
/// onto their exact analytic intersection curve before vertex splitting and normal computation.
pub(crate) fn reproject_analytic_seam(
    positions: &mut [DVec3],
    tri_verts: &[u64],
    orig_ids: &[u32],
    pair: AnalyticSeamPair<'_>,
) -> usize {
    let AnalyticSeamPair { orig_a, orig_b, host_a, host_b } = pair;
    let (Some(ha), Some(hb)) = (host_a.filter(|h| is_analytic_host(h)), host_b.filter(|h| is_analytic_host(h))) else {
        return 0;
    };
    let (Some(pa), Some(pb)) = (PreparedHost::new(ha), PreparedHost::new(hb)) else {
        return 0;
    };
    let n_verts = positions.len();
    let mut flags = vec![0u8; n_verts];
    for (t, &orig_id) in orig_ids.iter().enumerate() {
        let bit = if orig_id == orig_a {
            1u8
        } else if orig_id == orig_b {
            2u8
        } else {
            4u8
        };
        for &vi in &tri_verts[t * 3..t * 3 + 3] {
            let v = vi as usize;
            if v < n_verts {
                flags[v] |= bit;
            }
        }
    }
    let max_disp = 0.08 * pa.radius.min(pb.radius);
    let mut moved = 0usize;
    for (v, &flag) in flags.iter().enumerate() {
        // Strictly vertices shared by orig_a and orig_b (no 3rd surface).
        if flag != 3 {
            continue;
        }
        if let Some(np) = project_to_intersection(positions[v], &pa, &pb, max_disp) {
            positions[v] = np;
            moved += 1;
        }
    }
    moved
}

fn edge_overlaps_aabb(a: DVec3, b: DVec3, lo: DVec3, hi: DVec3) -> bool {
    let elo = a.min(b);
    let ehi = a.max(b);
    elo.x <= hi.x
        && ehi.x >= lo.x
        && elo.y <= hi.y
        && ehi.y >= lo.y
        && elo.z <= hi.z
        && ehi.z >= lo.z
}

fn median_edge_length(verts: &[DVec3], tris: &[[usize; 3]]) -> f64 {
    if tris.is_empty() {
        return 0.0;
    }
    let stride = (tris.len() / 256).max(1);
    let mut lens = Vec::with_capacity(768);
    for t in tris.iter().step_by(stride) {
        let [a, b, c] = *t;
        lens.push(verts[a].distance(verts[b]));
        lens.push(verts[b].distance(verts[c]));
        lens.push(verts[c].distance(verts[a]));
    }
    if lens.is_empty() {
        return 0.0;
    }
    let mid = lens.len() / 2;
    lens.select_nth_unstable_by(mid, f64::total_cmp);
    lens[mid]
}

struct RefineCfg {
    other_lo: DVec3,
    other_hi: DVec3,
    len_thresh: f64,
    vert_budget: usize,
}

struct RefinePass {
    tris: Vec<[usize; 3]>,
    face_ids: Vec<usize>,
    splits: usize,
}

fn refine_one_pass(verts: &mut Vec<DVec3>, tris: Vec<[usize; 3]>, face_ids: Vec<usize>, cfg: &RefineCfg) -> RefinePass {
    use std::collections::HashMap;
    let mut split_map: HashMap<(usize, usize), usize> = HashMap::new();
    let mut split_count = 0usize;
    let edge_key = |u: usize, v: usize| if u < v { (u, v) } else { (v, u) };

    for t in &tris {
        for (i, j) in [(0, 1), (1, 2), (2, 0)] {
            let (u, v) = (t[i], t[j]);
            let key = edge_key(u, v);
            if split_map.contains_key(&key) {
                continue;
            }
            if verts.len() >= cfg.vert_budget {
                break;
            }
            let (pu, pv) = (verts[u], verts[v]);
            if pu.distance(pv) > cfg.len_thresh && edge_overlaps_aabb(pu, pv, cfg.other_lo, cfg.other_hi) {
                let mid = (pu + pv) * 0.5;
                let idx = verts.len();
                verts.push(mid);
                split_map.insert(key, idx);
                split_count += 1;
            }
        }
    }
    if split_count == 0 {
        return RefinePass { tris, face_ids, splits: 0 };
    }

    let mut out_tris = Vec::with_capacity(tris.len() + split_count * 2);
    let mut out_faces = Vec::with_capacity(tris.len() + split_count * 2);
    for (t, fid) in tris.into_iter().zip(face_ids) {
        let [a, b, c] = t;
        let mab = split_map.get(&edge_key(a, b)).copied();
        let mbc = split_map.get(&edge_key(b, c)).copied();
        let mca = split_map.get(&edge_key(c, a)).copied();
        emit_refined_tri([a, b, c], [mab, mbc, mca], fid, &mut out_tris, &mut out_faces);
    }
    RefinePass { tris: out_tris, face_ids: out_faces, splits: split_count }
}

fn emit_refined_tri(
    [a, b, c]: [usize; 3],
    [mab, mbc, mca]: [Option<usize>; 3],
    fid: usize,
    out_tris: &mut Vec<[usize; 3]>,
    out_faces: &mut Vec<usize>,
) {
    let mut push = |tri: [usize; 3]| {
        out_tris.push(tri);
        out_faces.push(fid);
    };
    match (mab, mbc, mca) {
        (None, None, None) => push([a, b, c]),
        (Some(m), None, None) => {
            push([a, m, c]);
            push([m, b, c]);
        }
        (None, Some(m), None) => {
            push([a, b, m]);
            push([a, m, c]);
        }
        (None, None, Some(m)) => {
            push([a, b, m]);
            push([m, b, c]);
        }
        (Some(m0), Some(m1), None) => {
            push([a, m0, c]);
            push([m0, m1, c]);
            push([m0, b, m1]);
        }
        (None, Some(m1), Some(m2)) => {
            push([a, b, m2]);
            push([m2, b, m1]);
            push([m2, m1, c]);
        }
        (Some(m0), None, Some(m2)) => {
            push([a, m0, m2]);
            push([m0, b, c]);
            push([m0, c, m2]);
        }
        (Some(m0), Some(m1), Some(m2)) => {
            push([a, m0, m2]);
            push([m0, b, m1]);
            push([m2, m1, c]);
            push([m0, m1, m2]);
        }
    }
}

/// Watertight AABB-guided coplanar pre-subdivision on already-welded mesh buffers.
/// Splits oversized edges overlapping the opponent AABB so Manifold can prune triangles
/// locally without changing the geometry.
pub(crate) fn presubdivide_overlapping_edges(
    verts: &mut Vec<DVec3>,
    tris: &mut Vec<[usize; 3]>,
    face_ids: &mut Vec<usize>,
    other_verts: &[DVec3],
    other_tris: &[[usize; 3]],
) -> usize {
    if other_tris.len() < 64 || verts.is_empty() || tris.is_empty() {
        return 0;
    }
    let other_med = median_edge_length(other_verts, other_tris);
    if other_med <= seam::MEDIAN_EDGE_MIN {
        return 0;
    }
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    for &p in other_verts {
        lo = lo.min(p);
        hi = hi.max(p);
    }
    let pad = DVec3::splat(other_med * 0.5);
    let cfg = RefineCfg {
        other_lo: lo - pad,
        other_hi: hi + pad,
        len_thresh: other_med * 3.5,
        vert_budget: verts.len() + (other_verts.len() * 4).min(8000),
    };
    let mut total_splits = 0usize;
    for _ in 0..3 {
        let cur_tris = std::mem::take(tris);
        let cur_faces = std::mem::take(face_ids);
        let pass = refine_one_pass(verts, cur_tris, cur_faces, &cfg);
        *tris = pass.tris;
        *face_ids = pass.face_ids;
        total_splits += pass.splits;
        if pass.splits == 0 || verts.len() >= cfg.vert_budget {
            break;
        }
    }
    total_splits
}
