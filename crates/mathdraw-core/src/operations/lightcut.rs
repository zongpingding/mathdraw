use crate::tolerance::WorldTolerance;
use glam::{DVec2, DVec3};

use crate::mesh::{fresh_source_id, FaceProvenance, MeshVertex, SurfaceKind, TriMesh3D};

type CutSegment = (DVec3, DVec3, Option<[f32; 3]>, Option<[f32; 3]>);
type CapVertex = (DVec3, Option<[f32; 3]>);

#[derive(Clone, Copy, Debug)]
pub struct CutSpec {
    pub cut_cap: bool,
    pub plane_eps: f64,
    pub cap_weld_eps: f64,
}

impl Default for CutSpec {
    fn default() -> Self {
        Self {
            cut_cap: true,
            plane_eps: WorldTolerance::LIGHTCUT_PLANE_EPS,
            cap_weld_eps: WorldTolerance::LIGHTCUT_WELD_EPS,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CutResult {
    /// Negative half-space: ax + by + cz + d <= 0.
    pub lower: TriMesh3D,
    /// Positive half-space: ax + by + cz + d >= 0.
    pub upper: TriMesh3D,
}

#[derive(Clone, Copy)]
struct ColoredVert {
    v: MeshVertex,
    c: Option<[f32; 3]>,
}

fn eval_plane(plane: [f64; 4], p: DVec3) -> f64 {
    plane[0] * p.x + plane[1] * p.y + plane[2] * p.z + plane[3]
}

fn lerp_rgb(a: [f32; 3], b: [f32; 3], t: f64) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * (t as f32), a[1] + (b[1] - a[1]) * (t as f32), a[2] + (b[2] - a[2]) * (t as f32)]
}

fn lerp_colored(a: ColoredVert, b: ColoredVert, t: f64) -> ColoredVert {
    let v = MeshVertex {
        pos: a.v.pos.lerp(b.v.pos, t),
        normal: a.v.normal.lerp(b.v.normal, t).normalize_or_zero(),
        uv: a.v.uv.lerp(b.v.uv, t),
    };
    let c = match (a.c, b.c) {
        (Some(ca), Some(cb)) => Some(lerp_rgb(ca, cb, t)),
        _ => None,
    };
    ColoredVert { v, c }
}

fn push_tri(
    mesh: &mut TriMesh3D,
    v0: ColoredVert,
    v1: ColoredVert,
    v2: ColoredVert,
    prov: Option<FaceProvenance>,
) {
    let base = mesh.vertices.len();
    mesh.vertices.push(v0.v);
    mesh.vertices.push(v1.v);
    mesh.vertices.push(v2.v);
    mesh.indices.push([base, base + 1, base + 2]);
    if let (Some(cols), Some(c0), Some(c1), Some(c2)) = (&mut mesh.vertex_colors, v0.c, v1.c, v2.c) {
        cols.push(c0);
        cols.push(c1);
        cols.push(c2);
    }
    if let (Some(provs), Some(fp)) = (&mut mesh.face_provenance, prov) {
        provs.push(fp);
    }
}

fn find_next_segment(remaining: &[CutSegment], curr: DVec3, eps: f64) -> Option<(usize, bool)> {
    let mut best: Option<(usize, bool, f64)> = None;
    for (idx, &(a, b, _, _)) in remaining.iter().enumerate() {
        let da = curr.distance(a);
        if da <= eps && best.is_none_or(|(_, _, d)| da < d) {
            best = Some((idx, false, da));
        }
        let db = curr.distance(b);
        if db <= eps && best.is_none_or(|(_, _, d)| db < d) {
            best = Some((idx, true, db));
        }
    }
    best.map(|(idx, reversed, _)| (idx, reversed))
}

fn chain_segments_into_loops(segments: &[CutSegment], eps: f64) -> Vec<Vec<CapVertex>> {
    let mut remaining: Vec<_> =
        segments.iter().copied().filter(|(a, b, _, _)| a.distance_squared(*b) > eps * eps).collect();
    let mut loops = Vec::new();

    while let Some((start, mut curr, c_start, c_curr)) = remaining.pop() {
        let mut ring = vec![(start, c_start), (curr, c_curr)];
        let mut closed = false;
        while let Some((idx, reversed)) = find_next_segment(&remaining, curr, eps) {
            let (a, b, ca, cb) = remaining.swap_remove(idx);
            let (next_p, next_c) = if reversed { (a, ca) } else { (b, cb) };
            curr = next_p;
            if curr.distance(start) <= eps && ring.len() >= 3 {
                closed = true;
                break;
            }
            ring.push((curr, next_c));
        }
        if closed && ring.len() >= 3 {
            loops.push(ring);
        }
    }
    loops
}

fn ring_area_2d(pts: &[DVec2]) -> f64 {
    let n = pts.len();
    let mut sum = 0.0;
    for i in 0..n {
        let j = (i + 1) % n;
        sum += pts[i].x * pts[j].y - pts[j].x * pts[i].y;
    }
    0.5 * sum
}

fn point_in_ring_2d(pt: DVec2, ring: &[DVec2]) -> bool {
    let mut inside = false;
    let n = ring.len();
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        let cond = (a.y > pt.y) != (b.y > pt.y);
        if cond && pt.x < (b.x - a.x) * (pt.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
    }
    inside
}

#[allow(clippy::too_many_arguments)]
fn append_cap_polygon(
    mesh: &mut TriMesh3D,
    outer: &[CapVertex],
    holes: &[&[CapVertex]],
    cap_normal: DVec3,
    t1: DVec3,
    t2: DVec3,
    origin: DVec3,
    cap_prov: FaceProvenance,
) {
    let mut flat_2d = Vec::new();
    let mut hole_indices = Vec::new();
    let mut all_verts: Vec<(DVec3, Option<[f32; 3]>)> = Vec::new();

    for &(p, c) in outer {
        let rel = p - origin;
        flat_2d.push(rel.dot(t1));
        flat_2d.push(rel.dot(t2));
        all_verts.push((p, c));
    }
    for hole in holes {
        hole_indices.push(all_verts.len());
        for &(p, c) in *hole {
            let rel = p - origin;
            flat_2d.push(rel.dot(t1));
            flat_2d.push(rel.dot(t2));
            all_verts.push((p, c));
        }
    }

    let Ok(tri_indices) = earcutr::earcut(&flat_2d, &hole_indices, 2) else {
        return;
    };

    let base = mesh.vertices.len();
    for &(p, c) in &all_verts {
        let rel = p - origin;
        mesh.vertices.push(MeshVertex { pos: p, normal: cap_normal, uv: DVec2::new(rel.dot(t1), rel.dot(t2)) });
        if let Some(cols) = &mut mesh.vertex_colors {
            cols.push(c.unwrap_or([0.5, 0.5, 0.5]));
        }
    }

    for chunk in tri_indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (base + chunk[0], base + chunk[1], base + chunk[2]);
        let e1 = mesh.vertices[i1].pos - mesh.vertices[i0].pos;
        let e2 = mesh.vertices[i2].pos - mesh.vertices[i0].pos;
        let n = e1.cross(e2);
        let ref_sq = e1.length_squared() * e2.length_squared();
        if ref_sq == 0.0 || n.length_squared() <= ref_sq * crate::tolerance::seam::CAP_AREA_SQ_MIN {
            continue;
        }
        if n.dot(cap_normal) >= 0.0 {
            mesh.indices.push([i0, i1, i2]);
        } else {
            mesh.indices.push([i0, i2, i1]);
        }
        if let Some(provs) = &mut mesh.face_provenance {
            provs.push(cap_prov);
        }
    }
}

fn split_triangle_by_plane(
    v: [ColoredVert; 3],
    plane: [f64; 4],
    eps: f64,
    prov: Option<FaceProvenance>,
    lower: &mut TriMesh3D,
    upper: &mut TriMesh3D,
) {
    let d = [eval_plane(plane, v[0].v.pos), eval_plane(plane, v[1].v.pos), eval_plane(plane, v[2].v.pos)];

    let pos_mask = [d[0] > eps, d[1] > eps, d[2] > eps];
    let neg_mask = [d[0] < -eps, d[1] < -eps, d[2] < -eps];
    let pos_cnt = pos_mask.iter().filter(|&&b| b).count();
    let neg_cnt = neg_mask.iter().filter(|&&b| b).count();

    if neg_cnt == 0 && pos_cnt == 0 {
        let n = (v[1].v.pos - v[0].v.pos).cross(v[2].v.pos - v[0].v.pos);
        let target = if n.dot(DVec3::new(plane[0], plane[1], plane[2])) < 0. { upper } else { lower };
        push_tri(target, v[0], v[1], v[2], prov);
        return;
    }
    if pos_cnt == 0 {
        push_tri(lower, v[0], v[1], v[2], prov);
        return;
    }
    if neg_cnt == 0 {
        push_tri(upper, v[0], v[1], v[2], prov);
        return;
    }

    if pos_cnt == 1 && neg_cnt == 1 {
        let p_idx = pos_mask.iter().position(|&b| b).unwrap();
        let n_idx = neg_mask.iter().position(|&b| b).unwrap();
        let z_idx = 3 - p_idx - n_idx;
        let t = (d[p_idx] / (d[p_idx] - d[n_idx])).clamp(0.0, 1.0);
        let p_mid = lerp_colored(v[p_idx], v[n_idx], t);

        if (p_idx + 1) % 3 == n_idx {
            push_tri(upper, v[p_idx], p_mid, v[z_idx], prov);
            push_tri(lower, p_mid, v[n_idx], v[z_idx], prov);
        } else {
            push_tri(upper, v[p_idx], v[z_idx], p_mid, prov);
            push_tri(lower, p_mid, v[z_idx], v[n_idx], prov);
        }
        return;
    }

    let (lone_is_upper, a) = if pos_cnt == 1 {
        (true, pos_mask.iter().position(|&b| b).unwrap())
    } else {
        (false, neg_mask.iter().position(|&b| b).unwrap())
    };
    let b = (a + 1) % 3;
    let c = (a + 2) % 3;

    let p_ab = lerp_colored(v[a], v[b], (d[a] / (d[a] - d[b])).clamp(0.0, 1.0));
    let p_ac = lerp_colored(v[a], v[c], (d[a] / (d[a] - d[c])).clamp(0.0, 1.0));

    if lone_is_upper {
        push_tri(upper, v[a], p_ab, p_ac, prov);
        push_tri(lower, p_ab, v[b], v[c], prov);
        push_tri(lower, p_ab, v[c], p_ac, prov);
    } else {
        push_tri(lower, v[a], p_ab, p_ac, prov);
        push_tri(upper, p_ab, v[b], v[c], prov);
        push_tri(upper, p_ab, v[c], p_ac, prov);
    }
}

fn cap_cut_meshes(
    lower: &mut TriMesh3D,
    upper: &mut TriMesh3D,
    plane: [f64; 4],
    cut_segments: &[CutSegment],
    cap_weld_eps: f64,
) {
    let n_plane = DVec3::new(plane[0], plane[1], plane[2]).normalize_or_zero();
    if cut_segments.is_empty() || n_plane.length_squared() <= 0.5 {
        return;
    }

    let helper = if n_plane.z.abs() < 0.9 { DVec3::Z } else { DVec3::X };
    let t1 = n_plane.cross(helper).normalize();
    let t2 = n_plane.cross(t1).normalize();
    let origin = cut_segments[0].0;
    let loops = chain_segments_into_loops(cut_segments, cap_weld_eps);
    if loops.is_empty() {
        return;
    }

    let rings_2d: Vec<Vec<DVec2>> = loops
        .iter()
        .map(|r| {
            r.iter()
                .map(|&(p, _)| {
                    let rel = p - origin;
                    DVec2::new(rel.dot(t1), rel.dot(t2))
                })
                .collect()
        })
        .collect();
    let areas: Vec<f64> = rings_2d.iter().map(|r| ring_area_2d(r).abs()).collect();

    // Assign each ring its smallest strictly enclosing parent ring (even depth = outer, odd = hole).
    let mut parent: Vec<Option<usize>> = vec![None; loops.len()];
    let mut depth: Vec<usize> = vec![0; loops.len()];
    for i in 0..loops.len() {
        let probe = rings_2d[i][0];
        let mut best_p: Option<(usize, f64)> = None;
        for j in 0..loops.len() {
            if i == j || areas[j] <= areas[i] {
                continue;
            }
            if !point_in_ring_2d(probe, &rings_2d[j]) {
                continue;
            }
            depth[i] += 1;
            if best_p.is_none_or(|(_, a)| areas[j] < a) {
                best_p = Some((j, areas[j]));
            }
        }
        parent[i] = best_p.map(|(j, _)| j);
    }

    for i in 0..loops.len() {
        if !depth[i].is_multiple_of(2) {
            continue;
        }
        let holes: Vec<&[CapVertex]> = (0..loops.len())
            .filter(|&j| parent[j] == Some(i) && depth[j] == depth[i] + 1)
            .map(|j| loops[j].as_slice())
            .collect();
        let lower_cap = FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::Planar };
        let upper_cap = FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::Planar };
        append_cap_polygon(lower, &loops[i], &holes, n_plane, t1, t2, origin, lower_cap);
        append_cap_polygon(upper, &loops[i], &holes, -n_plane, t1, t2, origin, upper_cap);
    }
}
type Key = [i64; 3];

/// A cap is required only on an open boundary shared by both halves.
fn open_edges(m: &TriMesh3D, p: [f64; 4], eps: f64, weld: f64) -> std::collections::BTreeMap<(Key, Key), CutSegment> {
    let mut edges = std::collections::BTreeMap::new();
    let key = |x: DVec3| (x / weld).round().as_i64vec3().to_array();
    let color = |i: usize| m.vertex_colors.as_ref().and_then(|cs| cs.get(i).copied());
    for &[a, b, c] in &m.indices {
        for (i, j) in [(a, b), (b, c), (c, a)] {
            let (u, v) = (m.vertices[i].pos, m.vertices[j].pos);
            if eval_plane(p, u).abs() > eps || eval_plane(p, v).abs() > eps {
                continue;
            }
            let (x, y) = (key(u), key(v));
            let k = (x.min(y), x.max(y));
            if edges.remove(&k).is_none() {
                edges.insert(k, (u, v, color(i), color(j)));
            }
        }
    }
    edges
}

pub(super) fn set_cut_hosts(m: &TriMesh3D, p: [f64; 4], lower: &mut TriMesh3D, upper: &mut TriMesh3D) {
    if let Some(h) = &m.host {
        for (out, plane) in [(lower, p.map(|x| -x)), (upper, p)] {
            let mut host = h.clone();
            host.clip_planes.push(plane);
            out.host = Some(host);
        }
    }
}

/// LightCut: lightweight plane splitter with earcutr capping, hole support, and attribute preservation.
pub fn cut_by_plane(mesh: &TriMesh3D, plane: [f64; 4], opts: CutSpec) -> CutResult {
    let Some(plane) = crate::geometry::clip::normalized_plane(plane) else {
        return CutResult { lower: mesh.clone(), upper: TriMesh3D::new() };
    };
    let tol = crate::WorldTolerance::for_mesh(mesh);
    let eps = opts
        .plane_eps
        .max(0.)
        .min(tol.position_eps * WorldTolerance::LIGHTCUT_MAX_RATIO)
        .max(tol.position_eps * WorldTolerance::LIGHTCUT_MIN_RATIO);
    let weld = opts.cap_weld_eps.max(eps).min(tol.weld_eps);
    let (lo, hi) = mesh
        .vertices
        .iter()
        .map(|v| eval_plane(plane, v.pos))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), d| (a.min(d), b.max(d)));
    if hi <= eps {
        return CutResult { lower: mesh.clone(), upper: TriMesh3D::new() };
    }
    if lo >= -eps {
        return CutResult { lower: TriMesh3D::new(), upper: mesh.clone() };
    }
    let mut lower = TriMesh3D::new();
    let mut upper = TriMesh3D::new();
    if mesh.vertex_colors.is_some() {
        lower.vertex_colors = Some(Vec::new());
        upper.vertex_colors = Some(Vec::new());
    }
    let src_provs = mesh.face_provenance.as_ref().filter(|p| p.len() == mesh.indices.len());
    if src_provs.is_some() {
        lower.face_provenance = Some(Vec::new());
        upper.face_provenance = Some(Vec::new());
    }

    for (tri_idx, &[i0, i1, i2]) in mesh.indices.iter().enumerate() {
        let c = |idx: usize| mesh.vertex_colors.as_ref().and_then(|v| v.get(idx).copied());
        let tri = [
            ColoredVert { v: mesh.vertices[i0], c: c(i0) },
            ColoredVert { v: mesh.vertices[i1], c: c(i1) },
            ColoredVert { v: mesh.vertices[i2], c: c(i2) },
        ];
        let prov = src_provs.map(|p| p[tri_idx]);
        split_triangle_by_plane(tri, plane, eps, prov, &mut lower, &mut upper);
    }

    if opts.cut_cap {
        let mut edges = open_edges(&lower, plane, eps, weld);
        let other = open_edges(&upper, plane, eps, weld);
        edges.retain(|k, _| other.contains_key(k));
        let cut_segments: Vec<_> = edges.into_values().collect();
        cap_cut_meshes(&mut lower, &mut upper, plane, &cut_segments, weld);
    }

    set_cut_hosts(mesh, plane, &mut lower, &mut upper);
    CutResult { lower, upper }
}
