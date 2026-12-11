use glam::{DVec2, DVec3};

use crate::mesh::{MeshVertex, TriMesh3D};

#[derive(Clone, Copy, Debug)]
pub struct CutOptions {
    pub cut_cap: bool,
}

impl Default for CutOptions {
    fn default() -> Self {
        Self { cut_cap: true }
    }
}

#[derive(Clone, Debug)]
pub struct CutResult {
    /// 平面负半空间：ax + by + cz + d <= 0
    pub lower: TriMesh3D,
    /// 平面正半空间：ax + by + cz + d >= 0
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

/// 将切平面交线段首尾串接为闭合多边形环（用于 earcutr 封盖）
fn chain_segments_into_loops(segments: &[(DVec3, DVec3)], eps: f64) -> Vec<Vec<DVec3>> {
    let mut remaining: Vec<(DVec3, DVec3)> = segments
        .iter()
        .copied()
        .filter(|(a, b)| a.distance_squared(*b) > eps * eps)
        .collect();
    let mut loops = Vec::new();

    while let Some((start, mut curr)) = remaining.pop() {
        let mut ring = vec![start, curr];
        loop {
            if curr.distance(start) <= eps && ring.len() >= 4 {
                ring.pop(); // 去掉与起点重合的尾点
                break;
            }
            // 在剩余线段中寻找最接近 curr 的端点
            let mut best: Option<(usize, bool, f64)> = None;
            for (idx, &(a, b)) in remaining.iter().enumerate() {
                let da = curr.distance(a);
                let db = curr.distance(b);
                if da <= eps && best.map_or(true, |(_, _, d)| da < d) {
                    best = Some((idx, false, da));
                }
                if db <= eps && best.map_or(true, |(_, _, d)| db < d) {
                    best = Some((idx, true, db));
                }
            }
            if let Some((idx, reversed, _)) = best {
                let (a, b) = remaining.swap_remove(idx);
                let next = if reversed { a } else { b };
                curr = next;
                ring.push(curr);
            } else {
                break;
            }
        }
        if ring.len() >= 3 {
            loops.push(ring);
        }
    }

    loops
}

fn append_cap_loops(
    mesh: &mut TriMesh3D,
    loops: &[Vec<DVec3>],
    cap_normal: DVec3,
    t1: DVec3,
    t2: DVec3,
    origin: DVec3,
) {
    for ring in loops {
        if ring.len() < 3 {
            continue;
        }
        let mut flat_2d = Vec::with_capacity(ring.len() * 2);
        for &p in ring {
            let rel = p - origin;
            flat_2d.push(rel.dot(t1));
            flat_2d.push(rel.dot(t2));
        }

        let Ok(tri_indices) = earcutr::earcut(&flat_2d, &[], 2) else {
            continue;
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
            let i0 = base + chunk[0];
            let i1 = base + chunk[1];
            let i2 = base + chunk[2];
            // 校验绕序使其法向与 cap_normal 同向
            let p0 = mesh.vertices[i0].pos;
            let p1 = mesh.vertices[i1].pos;
            let p2 = mesh.vertices[i2].pos;
            let n = (p1 - p0).cross(p2 - p0);
            if n.dot(cap_normal) >= 0.0 {
                mesh.indices.push([i0, i1, i2]);
            } else {
                mesh.indices.push([i0, i2, i1]);
            }
        }
    }
}

/// LightCut：轻量边求交平面切分 + earcutr 封盖 + ParametricHost 裁剪半空间透传
pub fn cut_by_plane(mesh: &TriMesh3D, plane: [f64; 4], opts: CutOptions) -> CutResult {
    let eps = 1e-8;
    let mut lower = TriMesh3D::new();
    let mut upper = TriMesh3D::new();
    let mut cut_segments: Vec<(DVec3, DVec3)> = Vec::new();

    for &[i0, i1, i2] in &mesh.indices {
        let v = [mesh.vertices[i0], mesh.vertices[i1], mesh.vertices[i2]];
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
            push_tri(&mut lower, v[0], v[1], v[2]);
            continue;
        }
        if neg_cnt == 0 {
            push_tri(&mut upper, v[0], v[1], v[2]);
            continue;
        }

        // 三角形真正跨过切平面：找出落单的顶点（pos_cnt == 1 或 neg_cnt == 1）
        let (lone_is_upper, lone_idx) = if pos_cnt == 1 {
            (true, pos_mask.iter().position(|&b| b).unwrap())
        } else {
            (false, neg_mask.iter().position(|&b| b).unwrap())
        };

        let a = lone_idx;
        let b = (lone_idx + 1) % 3;
        let c = (lone_idx + 2) % 3;

        let t_ab = (d[a] / (d[a] - d[b])).clamp(0.0, 1.0);
        let t_ac = (d[a] / (d[a] - d[c])).clamp(0.0, 1.0);
        let p_ab = lerp_vertex(v[a], v[b], t_ab);
        let p_ac = lerp_vertex(v[a], v[c], t_ac);

        cut_segments.push((p_ab.pos, p_ac.pos));

        if lone_is_upper {
            push_tri(&mut upper, v[a], p_ab, p_ac);
            push_tri(&mut lower, p_ab, v[b], v[c]);
            push_tri(&mut lower, p_ab, v[c], p_ac);
        } else {
            push_tri(&mut lower, v[a], p_ab, p_ac);
            push_tri(&mut upper, p_ab, v[b], v[c]);
            push_tri(&mut upper, p_ab, v[c], p_ac);
        }
    }

    if opts.cut_cap && !cut_segments.is_empty() {
        let n_plane = DVec3::new(plane[0], plane[1], plane[2]).normalize_or_zero();
        if n_plane.length_squared() > 0.5 {
            let helper = if n_plane.z.abs() < 0.9 {
                DVec3::Z
            } else {
                DVec3::X
            };
            let t1 = n_plane.cross(helper).normalize();
            let t2 = n_plane.cross(t1).normalize();
            let origin = cut_segments[0].0;
            let loops = chain_segments_into_loops(&cut_segments, 1e-5);
            // lower 位于负半空间，截面外法向为 +n_plane
            append_cap_loops(&mut lower, &loops, n_plane, t1, t2, origin);
            // upper 位于正半空间，截面外法向为 -n_plane
            append_cap_loops(&mut upper, &loops, -n_plane, t1, t2, origin);
        }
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
