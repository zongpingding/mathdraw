use glam::{DVec2, DVec3};

use crate::mesh::{MeshVertex, TriMesh3D};

#[derive(Clone, Copy, Debug)]
pub struct CutOptions {
    pub cut_cap: bool,
    pub plane_eps: f64,
    pub cap_weld_eps: f64,
}

impl Default for CutOptions {
    fn default() -> Self {
        Self {
            cut_cap: true,
            plane_eps: 1e-8,
            cap_weld_eps: 1e-5,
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

fn eval_plane(plane: [f64; 4], p: DVec3) -> f64 {
    plane[0] * p.x + plane[1] * p.y + plane[2] * p.z + plane[3]
}

fn lerp_vertex(a: MeshVertex, b: MeshVertex, t: f64) -> MeshVertex {
    MeshVertex {
        pos: a.pos.lerp(b.pos, t),
        normal: a.normal.lerp(b.normal, t).normalize_or_zero(),
        uv: a.uv.lerp(b.uv, t),
    }
}

fn push_tri(mesh: &mut TriMesh3D, v0: MeshVertex, v1: MeshVertex, v2: MeshVertex) {
    let base = mesh.vertices.len();
    mesh.vertices.push(v0);
    mesh.vertices.push(v1);
    mesh.vertices.push(v2);
    mesh.indices.push([base, base + 1, base + 2]);
}

/// Finds the remaining segment whose endpoint is closest to `curr` within `eps`.
fn find_next_segment(
    remaining: &[(DVec3, DVec3)],
    curr: DVec3,
    eps: f64,
) -> Option<(usize, bool)> {
    let mut best: Option<(usize, bool, f64)> = None;
    for (idx, &(a, b)) in remaining.iter().enumerate() {
        let da = curr.distance(a);
        if da <= eps && best.map_or(true, |(_, _, d)| da < d) {
            best = Some((idx, false, da));
        }
        let db = curr.distance(b);
        if db <= eps && best.map_or(true, |(_, _, d)| db < d) {
            best = Some((idx, true, db));
        }
    }
    best.map(|(idx, reversed, _)| (idx, reversed))
}

/// Chains plane-intersection segments into closed polygon rings for earcutr capping.
fn chain_segments_into_loops(segments: &[(DVec3, DVec3)], eps: f64) -> Vec<Vec<DVec3>> {
    let mut remaining: Vec<(DVec3, DVec3)> = segments
        .iter()
        .copied()
        .filter(|(a, b)| a.distance_squared(*b) > eps * eps)
        .collect();
    let mut loops = Vec::new();

    while let Some((start, mut curr)) = remaining.pop() {
        let mut ring = vec![start, curr];
        while let Some((idx, reversed)) = find_next_segment(&remaining, curr, eps) {
            let (a, b) = remaining.swap_remove(idx);
            curr = if reversed { a } else { b };
            if curr.distance(start) <= eps && ring.len() >= 3 {
                break;
            }
            ring.push(curr);
        }
        if ring.len() >= 3 {
            loops.push(ring);
        }
    }

    loops
}

fn append_single_cap_ring(
    mesh: &mut TriMesh3D,
    ring: &[DVec3],
    cap_normal: DVec3,
    t1: DVec3,
    t2: DVec3,
    origin: DVec3,
) {
    if ring.len() < 3 {
        return;
    }

    let mut flat_2d = Vec::with_capacity(ring.len() * 2);
    for &p in ring {
        let rel = p - origin;
        flat_2d.push(rel.dot(t1));
        flat_2d.push(rel.dot(t2));
    }

    let Ok(tri_indices) = earcutr::earcut(&flat_2d, &[], 2) else {
        return;
    };

    let base = mesh.vertices.len();
    for &p in ring {
        let rel = p - origin;
        mesh.vertices.push(MeshVertex {
            pos: p,
            normal: cap_normal,
            uv: DVec2::new(rel.dot(t1), rel.dot(t2)),
        });
    }

    for chunk in tri_indices.chunks_exact(3) {
        let (i0, i1, i2) = (base + chunk[0], base + chunk[1], base + chunk[2]);
        let n = (mesh.vertices[i1].pos - mesh.vertices[i0].pos)
            .cross(mesh.vertices[i2].pos - mesh.vertices[i0].pos);
        if n.dot(cap_normal) >= 0.0 {
            mesh.indices.push([i0, i1, i2]);
        } else {
            mesh.indices.push([i0, i2, i1]);
        }
    }
}

fn split_triangle_by_plane(
    v: [MeshVertex; 3],
    plane: [f64; 4],
    eps: f64,
    lower: &mut TriMesh3D,
    upper: &mut TriMesh3D,
    cut_segments: &mut Vec<(DVec3, DVec3)>,
) {
    let d = [
        eval_plane(plane, v[0].pos),
        eval_plane(plane, v[1].pos),
        eval_plane(plane, v[2].pos),
    ];

    let pos_mask = [d[0] > eps, d[1] > eps, d[2] > eps];
    let neg_mask = [d[0] < -eps, d[1] < -eps, d[2] < -eps];
    let pos_cnt = pos_mask.iter().filter(|&&b| b).count();
    let neg_cnt = neg_mask.iter().filter(|&&b| b).count();

    if pos_cnt == 0 {
        push_tri(lower, v[0], v[1], v[2]);
        return;
    }
    if neg_cnt == 0 {
        push_tri(upper, v[0], v[1], v[2]);
        return;
    }

    let (lone_is_upper, a) = if pos_cnt == 1 {
        (true, pos_mask.iter().position(|&b| b).unwrap())
    } else {
        (false, neg_mask.iter().position(|&b| b).unwrap())
    };
    let b = (a + 1) % 3;
    let c = (a + 2) % 3;

    let p_ab = lerp_vertex(v[a], v[b], (d[a] / (d[a] - d[b])).clamp(0.0, 1.0));
    let p_ac = lerp_vertex(v[a], v[c], (d[a] / (d[a] - d[c])).clamp(0.0, 1.0));
    cut_segments.push((p_ab.pos, p_ac.pos));

    if lone_is_upper {
        push_tri(upper, v[a], p_ab, p_ac);
        push_tri(lower, p_ab, v[b], v[c]);
        push_tri(lower, p_ab, v[c], p_ac);
    } else {
        push_tri(lower, v[a], p_ab, p_ac);
        push_tri(upper, p_ab, v[b], v[c]);
        push_tri(upper, p_ab, v[c], p_ac);
    }
}

fn cap_cut_meshes(
    lower: &mut TriMesh3D,
    upper: &mut TriMesh3D,
    plane: [f64; 4],
    cut_segments: &[(DVec3, DVec3)],
    cap_weld_eps: f64,
) {
    let n_plane = DVec3::new(plane[0], plane[1], plane[2]).normalize_or_zero();
    if cut_segments.is_empty() || n_plane.length_squared() <= 0.5 {
        return;
    }

    let helper = if n_plane.z.abs() < 0.9 {
        DVec3::Z
    } else {
        DVec3::X
    };
    let t1 = n_plane.cross(helper).normalize();
    let t2 = n_plane.cross(t1).normalize();
    let origin = cut_segments[0].0;
    let loops = chain_segments_into_loops(cut_segments, cap_weld_eps.max(1e-9));

    for ring in &loops {
        // Lower half-space outward normal points along +n_plane; upper along -n_plane.
        append_single_cap_ring(lower, ring, n_plane, t1, t2, origin);
        append_single_cap_ring(upper, ring, -n_plane, t1, t2, origin);
    }
}

/// LightCut: lightweight plane splitter with earcutr capping and ParametricHost propagation.
pub fn cut_by_plane(mesh: &TriMesh3D, plane: [f64; 4], opts: CutOptions) -> CutResult {
    let eps = opts.plane_eps.max(1e-12);
    let mut lower = TriMesh3D::new();
    let mut upper = TriMesh3D::new();
    let mut cut_segments = Vec::new();

    for &[i0, i1, i2] in &mesh.indices {
        let tri = [mesh.vertices[i0], mesh.vertices[i1], mesh.vertices[i2]];
        split_triangle_by_plane(tri, plane, eps, &mut lower, &mut upper, &mut cut_segments);
    }

    if opts.cut_cap {
        cap_cut_meshes(&mut lower, &mut upper, plane, &cut_segments, opts.cap_weld_eps);
    }

    if let Some(host) = &mesh.host {
        let mut h_lower = host.clone();
        h_lower
            .clip_planes
            .push([-plane[0], -plane[1], -plane[2], -plane[3]]);
        lower.host = Some(h_lower);

        let mut h_upper = host.clone();
        h_upper.clip_planes.push(plane);
        upper.host = Some(h_upper);
    }

    CutResult { lower, upper }
}
