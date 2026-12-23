//! Zero-motion watertight edge pre-subdivision for coplanar boolean operands.

use std::collections::HashMap;

use glam::DVec3;

use crate::tolerance::seam;

fn edge_overlaps_aabb(a: DVec3, b: DVec3, lo: DVec3, hi: DVec3) -> bool {
    let elo = a.min(b);
    let ehi = a.max(b);
    elo.x <= hi.x && ehi.x >= lo.x && elo.y <= hi.y && ehi.y >= lo.y && elo.z <= hi.z && ehi.z >= lo.z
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
    for (tri, fid) in tris.into_iter().zip(face_ids) {
        let [a, b, c] = tri;
        let ab = split_map.get(&edge_key(a, b)).copied();
        let bc = split_map.get(&edge_key(b, c)).copied();
        let ca = split_map.get(&edge_key(c, a)).copied();
        emit_refined_tri(verts, [a, b, c], [ab, bc, ca], fid, &mut out_tris, &mut out_faces);
    }
    RefinePass { tris: out_tris, face_ids: out_faces, splits: split_count }
}

fn emit_refined_tri(
    verts: &[DVec3],
    tri: [usize; 3],
    mids: [Option<usize>; 3],
    fid: usize,
    out_tris: &mut Vec<[usize; 3]>,
    out_faces: &mut Vec<usize>,
) {
    let [a, b, c] = tri;
    let [ab, bc, ca] = mids;
    let mut push = |t: [usize; 3]| {
        out_tris.push(t);
        out_faces.push(fid);
    };
    match (ab, bc, ca) {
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
        (Some(m0), Some(m1), None) => emit_two_split(verts, b, m1, c, a, m0, &mut push),
        (None, Some(m1), Some(m2)) => emit_two_split(verts, c, m2, a, b, m1, &mut push),
        (Some(m0), None, Some(m2)) => emit_two_split(verts, a, m0, b, c, m2, &mut push),
        (Some(m0), Some(m1), Some(m2)) => {
            push([a, m0, m2]);
            push([m0, b, m1]);
            push([m2, m1, c]);
            push([m0, m1, m2]);
        }
    }
}

fn emit_two_split(
    verts: &[DVec3],
    apex: usize,
    m_right: usize,
    v_right: usize,
    v_left: usize,
    m_left: usize,
    push: &mut impl FnMut([usize; 3]),
) {
    push([apex, m_right, m_left]);
    if verts[m_left].distance_squared(verts[v_right]) <= verts[m_right].distance_squared(verts[v_left]) {
        push([m_right, v_right, m_left]);
        push([m_left, v_right, v_left]);
    } else {
        push([m_right, v_right, v_left]);
        push([m_right, v_left, m_left]);
    }
}

/// Watertightly pre-subdivides long edges of a welded mesh whose AABB overlaps the partner
/// solid's AABB, eliminating deep O(N^2) coplanar triangulation cascades in Manifold.
pub(crate) fn presubdivide_overlapping_edges(
    verts: &mut Vec<DVec3>,
    tris: &mut Vec<[usize; 3]>,
    tri_sources: &mut Vec<usize>,
    other_verts: &[DVec3],
    other_tris: &[[usize; 3]],
) {
    if other_tris.len() < 64 || verts.is_empty() || tris.is_empty() {
        return;
    }
    let other_med = median_edge_length(other_verts, other_tris);
    if other_med <= seam::MEDIAN_EDGE_MIN {
        return;
    }
    let mut other_lo = DVec3::splat(f64::INFINITY);
    let mut other_hi = DVec3::splat(f64::NEG_INFINITY);
    for &p in other_verts {
        other_lo = other_lo.min(p);
        other_hi = other_hi.max(p);
    }
    let pad = DVec3::splat(other_med * 0.5);
    let cfg = RefineCfg {
        other_lo: other_lo - pad,
        other_hi: other_hi + pad,
        len_thresh: other_med * 3.5,
        vert_budget: verts.len() + (other_verts.len() * 4).min(8000),
    };
    let mut cur_tris = std::mem::take(tris);
    let mut cur_faces = std::mem::take(tri_sources);
    for _ in 0..3 {
        let pass = refine_one_pass(verts, cur_tris, cur_faces, &cfg);
        cur_tris = pass.tris;
        cur_faces = pass.face_ids;
        if pass.splits == 0 || verts.len() >= cfg.vert_budget {
            break;
        }
    }
    *tris = cur_tris;
    *tri_sources = cur_faces;
}
