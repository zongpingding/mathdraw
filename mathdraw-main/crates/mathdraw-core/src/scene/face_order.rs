//! Face-level DAG verification and transparency-preserving ordering inside mesh SCCs.
use super::*;
use crate::tolerance::WorldTolerance;

const MAX_FACE_CANDIDATE_PAIRS: usize = 4_000_000;

struct FaceDag {
    adj: Vec<Vec<usize>>,
    offsets: Vec<usize>,
    front_counts: Vec<usize>,
}

struct GroupPlan {
    mesh_local: usize,
    is_whole: bool,
    is_front: bool,
    tri_indices: Vec<usize>,
}

pub(super) fn try_face_order_scc(
    group: &[usize],
    slots: &mut [Option<ProjectedMesh2D>],
    indexes: &[Index],
) -> Option<Vec<ProjectedMesh2D>> {
    let dag = build_face_dag(group, slots, indexes);
    if let Some((plans, order)) = dag.as_ref().and_then(|dag| try_strict_scopes(group, slots, dag)) {
        return Some(emit_ordered_groups(group, slots, plans, order, true));
    }
    // An opaque cycle can be resolved by subtracting its hidden parts.
    // Keep continuous sheets intact instead of cutting at DAG batch boundaries.
    if group.iter().all(|&i| slots[i].as_ref().is_some_and(|m| m.material.base_color.a >= 1.)) {
        return Some(split_component(group, slots, indexes));
    }
    let dag = dag?;
    if group.iter().all(|&i| slots[i].as_ref().is_some_and(can_split_sheets)) {
        let (plans, order) = greedy_sheet_batches(group, slots, &dag)?;
        return Some(emit_ordered_groups(group, slots, plans, order, false));
    }
    None
}

fn build_face_dag(group: &[usize], slots: &[Option<ProjectedMesh2D>], indexes: &[Index]) -> Option<FaceDag> {
    let mut faces = Vec::new();
    let mut offsets = Vec::with_capacity(group.len());
    let mut front_counts = Vec::with_capacity(group.len());
    for &slot_i in group {
        offsets.push(faces.len());
        let m = slots[slot_i].as_ref()?;
        front_counts.push(m.front_tris.len());
        faces.extend_from_slice(&indexes[slot_i].faces);
    }
    let n = faces.len();
    let index = Index::new(faces);
    let mut adj = vec![Vec::new(); n];
    let mut ids = Vec::new();
    let mut poly = Vec::new();
    let mut checked = 0usize;
    for (i, a) in index.faces.iter().enumerate() {
        index.candidates(a, &mut ids);
        for &j in ids.iter().filter(|&&j| j > i) {
            checked += 1;
            if checked > MAX_FACE_CANDIDATE_PAIRS {
                return None;
            }
            let b = &index.faces[j];
            let Some(delta) = a.overlap(b, &mut poly) else { continue };
            let eps = WorldTolerance::depth_order_eps(a.z.abs().max_element().max(b.z.abs().max_element()));
            let behind = poly.iter().any(|w| w.dot(delta) > eps);
            let ahead = poly.iter().any(|w| w.dot(delta) < -eps);
            if behind && ahead {
                return None;
            }
            if behind {
                adj[i].push(j);
            } else if ahead {
                adj[j].push(i);
            }
        }
    }
    if tarjan_scc(n, &adj).iter().any(|c| c.len() > 1) {
        return None;
    }
    Some(FaceDag { adj, offsets, front_counts })
}

fn contract_and_sort(
    dag: &FaceDag,
    face_group: &[usize],
    num_groups: usize,
    extra_edges: &[(usize, usize)],
) -> Option<Vec<usize>> {
    let mut g_adj = vec![Vec::new(); num_groups];
    for (u, nbrs) in dag.adj.iter().enumerate() {
        let gu = face_group[u];
        for &v in nbrs {
            let gv = face_group[v];
            if gu != gv {
                g_adj[gu].push(gv);
            }
        }
    }
    for &(gu, gv) in extra_edges {
        if gu != gv {
            g_adj[gu].push(gv);
        }
    }
    for nbrs in &mut g_adj {
        nbrs.sort_unstable();
        nbrs.dedup();
    }
    let sccs = tarjan_scc(num_groups, &g_adj);
    if sccs.iter().any(|c| c.len() > 1) {
        return None;
    }
    Some(sccs.into_iter().rev().map(|c| c[0]).collect())
}

fn try_strict_scopes(
    group: &[usize],
    slots: &[Option<ProjectedMesh2D>],
    dag: &FaceDag,
) -> Option<(Vec<GroupPlan>, Vec<usize>)> {
    let mut face_group = vec![0usize; dag.adj.len()];
    let mut plans = Vec::new();
    let mut extra = Vec::new();
    for (local_i, &slot_i) in group.iter().enumerate() {
        let m = slots[slot_i].as_ref()?;
        let off = dag.offsets[local_i];
        let nf = dag.front_counts[local_i];
        let nb = m.back_tris.len();
        if !can_split_sheets(m) {
            let gid = plans.len();
            for k in 0..(nf + nb) {
                face_group[off + k] = gid;
            }
            plans.push(GroupPlan { mesh_local: local_i, is_whole: true, is_front: true, tri_indices: Vec::new() });
            continue;
        }
        let back_gid = if nb > 0 {
            let gid = plans.len();
            for k in 0..nb {
                face_group[off + nf + k] = gid;
            }
            plans.push(GroupPlan {
                mesh_local: local_i,
                is_whole: false,
                is_front: false,
                tri_indices: (0..nb).collect(),
            });
            Some(gid)
        } else {
            None
        };
        if nf > 0 {
            let gid = plans.len();
            for k in 0..nf {
                face_group[off + k] = gid;
            }
            plans.push(GroupPlan {
                mesh_local: local_i,
                is_whole: false,
                is_front: true,
                tri_indices: (0..nf).collect(),
            });
            if let Some(bg) = back_gid {
                extra.push((bg, gid));
            }
        }
    }
    let order = contract_and_sort(dag, &face_group, plans.len(), &extra)?;
    Some((plans, order))
}

fn build_face_buckets(group: &[usize], slots: &[Option<ProjectedMesh2D>], dag: &FaceDag) -> (Vec<usize>, Vec<usize>) {
    let n = dag.adj.len();
    let mut bucket_of = vec![0usize; n];
    let mut tri_of = vec![0usize; n];
    for (local_i, &slot_i) in group.iter().enumerate() {
        let m = slots[slot_i].as_ref().unwrap();
        let off = dag.offsets[local_i];
        let nf = dag.front_counts[local_i];
        let nb = m.back_tris.len();
        for k in 0..nf {
            bucket_of[off + k] = local_i * 2 + 1;
            tri_of[off + k] = k;
        }
        for k in 0..nb {
            bucket_of[off + nf + k] = local_i * 2;
            tri_of[off + nf + k] = k;
        }
    }
    (bucket_of, tri_of)
}

fn pick_ready_bucket(ready: &[Vec<usize>]) -> Option<usize> {
    // Prefer back sheets (even buckets) before front sheets (odd buckets),
    // breaking ties by largest ready batch to keep continuous sheets intact.
    let mut best: Option<(bool, usize, usize)> = None;
    for (b, q) in ready.iter().enumerate() {
        if q.is_empty() {
            continue;
        }
        let is_front = (b & 1) == 1;
        let cand = (!is_front, q.len(), usize::MAX - b);
        if best.is_none_or(|cur| cand > cur) {
            best = Some(cand);
        }
    }
    best.map(|(_, _, inv_b)| usize::MAX - inv_b)
}

/// Drains a verified face-level DAG into maximal contiguous `(mesh, sheet)`
/// batches so continuous sheets stay intact without 2D polygon splitting.
fn drain_bucket(
    b: usize,
    adj: &[Vec<usize>],
    bucket_of: &[usize],
    tri_of: &[usize],
    in_deg: &mut [usize],
    ready: &mut [Vec<usize>],
) -> Vec<usize> {
    let mut tris = Vec::new();
    while let Some(u) = ready[b].pop() {
        tris.push(tri_of[u]);
        for &v in &adj[u] {
            in_deg[v] -= 1;
            if in_deg[v] == 0 {
                ready[bucket_of[v]].push(v);
            }
        }
    }
    tris.sort_unstable();
    tris
}

fn greedy_sheet_batches(
    group: &[usize],
    slots: &[Option<ProjectedMesh2D>],
    dag: &FaceDag,
) -> Option<(Vec<GroupPlan>, Vec<usize>)> {
    let n = dag.adj.len();
    let num_buckets = group.len() * 2;
    let (bucket_of, tri_of) = build_face_buckets(group, slots, dag);
    let mut in_deg = vec![0usize; n];
    for nbrs in &dag.adj {
        for &v in nbrs {
            in_deg[v] += 1;
        }
    }
    let mut ready = vec![Vec::new(); num_buckets];
    for (f, &d) in in_deg.iter().enumerate() {
        if d == 0 {
            ready[bucket_of[f]].push(f);
        }
    }
    let mut plans = Vec::new();
    let mut emitted = 0usize;
    while let Some(b) = pick_ready_bucket(&ready) {
        let tris = drain_bucket(b, &dag.adj, &bucket_of, &tri_of, &mut in_deg, &mut ready);
        emitted += tris.len();
        plans.push(GroupPlan { mesh_local: b / 2, is_whole: false, is_front: (b & 1) == 1, tri_indices: tris });
    }
    if emitted != n {
        return None;
    }
    let order = (0..plans.len()).collect();
    Some((plans, order))
}

fn emit_ordered_groups(
    group: &[usize],
    slots: &mut [Option<ProjectedMesh2D>],
    plans: Vec<GroupPlan>,
    order: Vec<usize>,
    keep_clips: bool,
) -> Vec<ProjectedMesh2D> {
    let mut last_pos = vec![0usize; group.len()];
    for (pos, &gid) in order.iter().enumerate() {
        last_pos[plans[gid].mesh_local] = pos;
    }
    let templates: Vec<ProjectedMesh2D> = group.iter().map(|&i| slots[i].take().unwrap()).collect();
    let mut out = Vec::with_capacity(order.len());
    for (pos, gid) in order.into_iter().enumerate() {
        let plan = &plans[gid];
        let tmpl = &templates[plan.mesh_local];
        let is_frontmost = pos == last_pos[plan.mesh_local];
        if plan.is_whole {
            out.push(tmpl.clone());
            continue;
        }
        let mut m = tmpl.clone();
        if !is_frontmost {
            m.smooth_silhouettes.clear();
            m.hidden_smooth_silhouettes.clear();
        }
        if plan.is_front {
            m.back_tris.clear();
            m.back_clip_contours.clear();
            m.back_mesh_edges.clear();
            m.front_tris = plan.tri_indices.iter().map(|&ti| tmpl.front_tris[ti].clone()).collect();
            if !keep_clips {
                m.front_clip_contours.clear();
            }
            m.front_mesh_edges = fragment_edges(&tmpl.front_mesh_edges, &m.front_tris);
            m.avg_depth = avg_tri_depth(&m.front_tris, tmpl.avg_depth);
        } else {
            m.front_tris.clear();
            m.front_clip_contours.clear();
            m.front_mesh_edges.clear();
            m.back_tris = plan.tri_indices.iter().map(|&ti| tmpl.back_tris[ti].clone()).collect();
            if !keep_clips {
                m.back_clip_contours.clear();
            }
            m.back_mesh_edges = fragment_edges(&tmpl.back_mesh_edges, &m.back_tris);
            m.avg_depth = avg_tri_depth(&m.back_tris, tmpl.avg_depth);
        }
        out.push(m);
    }
    out
}
