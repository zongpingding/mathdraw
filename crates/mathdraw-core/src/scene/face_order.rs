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
    prof: &mut Option<profile::VisibilityProfile>,
) -> Option<Vec<ProjectedMesh2D>> {
    if group.iter().all(|&i| slots[i].as_ref().is_some_and(can_split_sheets)) {
        if let Some(ordered) = super::face_resolve::resolve_scc_via_face_pool(group, slots, prof) {
            return Some(ordered);
        }
    }
    let dag = build_face_dag(group, slots, indexes, prof);
    if let Some((plans, order)) = dag.as_ref().and_then(|dag| try_strict_scopes(group, slots, dag)) {
        return Some(emit_ordered_groups(group, slots, plans, order, true));
    }
    if dag.is_some() {
        if let Some(pr) = prof.as_mut() {
            pr.set_fallback("strict_scope_fail");
        }
    }
    // An opaque cycle can be resolved by subtracting its hidden parts.
    // Keep continuous sheets intact instead of cutting at DAG batch boundaries.
    if group.iter().all(|&i| slots[i].as_ref().is_some_and(|m| m.material.base_color.a >= 1.)) {
        if let Some(pr) = prof.as_mut() {
            pr.set_fallback("opaque_split");
        }
        return Some(split_component(group, slots, indexes, prof));
    }
    let dag = dag?;
    if group.iter().all(|&i| slots[i].as_ref().is_some_and(can_split_sheets)) {
        let (plans, order) = greedy_sheet_batches(group, slots, &dag)?;
        return Some(emit_ordered_groups(group, slots, plans, order, false));
    }
    None
}

fn note_candidate_limit(prof: &mut Option<profile::VisibilityProfile>, checked: usize) {
    if let Some(pr) = prof.as_mut() {
        pr.candidate_pairs += checked;
        pr.set_fallback("candidate_limit");
    }
}

fn record_face_pair(
    faces: &[Face],
    pair: (usize, usize),
    poly: &mut Vec<DVec3>,
    adj: &mut [Vec<usize>],
    prof: &mut Option<profile::VisibilityProfile>,
    checked: usize,
) -> bool {
    let (i, j) = pair;
    let (a, b) = (&faces[i], &faces[j]);
    let Some(delta) = a.overlap(b, poly) else { return true };
    let eps = WorldTolerance::depth_order_eps(a.z.abs().max_element().max(b.z.abs().max_element()));
    let behind = poly.iter().any(|w| w.dot(delta) > eps);
    let ahead = poly.iter().any(|w| w.dot(delta) < -eps);
    if let Some(pr) = prof.as_mut() {
        pr.true_overlap_pairs += 1;
    }
    if behind && ahead {
        if let Some(pr) = prof.as_mut() {
            pr.candidate_pairs += checked;
            pr.unique_exact_pairs += checked;
            pr.penetrating_pairs += 1;
            pr.set_fallback("penetrating");
        }
        return false;
    }
    if behind {
        adj[i].push(j);
    } else if ahead {
        adj[j].push(i);
    } else if let Some(pr) = prof.as_mut() {
        pr.coplanar_pairs += 1;
    }
    true
}

fn build_face_dag(
    group: &[usize],
    slots: &[Option<ProjectedMesh2D>],
    indexes: &[Index],
    prof: &mut Option<profile::VisibilityProfile>,
) -> Option<FaceDag> {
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
                note_candidate_limit(prof, checked);
                return None;
            }
            if !record_face_pair(&index.faces, (i, j), &mut poly, &mut adj, prof, checked) {
                return None;
            }
        }
    }
    if let Some(pr) = prof.as_mut() {
        pr.candidate_pairs += checked;
        pr.unique_exact_pairs += checked;
    }
    let sccs = tarjan_scc(n, &adj);
    let cyc: Vec<_> = sccs.iter().filter(|c| c.len() > 1).collect();
    if !cyc.is_empty() {
        if let Some(pr) = prof.as_mut() {
            pr.face_scc_count += cyc.len();
            pr.max_face_scc_tris = pr.max_face_scc_tris.max(cyc.iter().map(|c| c.len()).max().unwrap_or(0));
            pr.cycle_faces += cyc.iter().map(|c| c.len()).sum::<usize>();
            pr.set_fallback("face_cycle");
        }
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

/// Computes whether each face has a directed path in `adj` to any face in a
/// different `(mesh, sheet)` bucket. Faces with `false` form a DAG-closed suffix
/// that can be deferred so non-blocking front flanks stay united with their sheet.
fn compute_blocks_other(adj: &[Vec<usize>], bucket_of: &[usize]) -> Option<Vec<bool>> {
    let n = adj.len();
    let mut in_deg = vec![0usize; n];
    for nbrs in adj {
        for &v in nbrs {
            in_deg[v] += 1;
        }
    }
    let mut order: Vec<usize> = (0..n).filter(|&u| in_deg[u] == 0).collect();
    let mut head = 0;
    while head < order.len() {
        let u = order[head];
        head += 1;
        for &v in &adj[u] {
            in_deg[v] -= 1;
            if in_deg[v] == 0 {
                order.push(v);
            }
        }
    }
    if order.len() != n {
        return None;
    }
    let mut blocks = vec![false; n];
    for &u in order.iter().rev() {
        let bu = bucket_of[u];
        blocks[u] = adj[u].iter().any(|&v| bucket_of[v] != bu || blocks[v]);
    }
    Some(blocks)
}

/// Drains one ready bucket while routing newly unlocked faces to either the
/// blocking queues or the deferred non-blocking suffix queues.
fn drain_bucket(
    (b, q_idx): (usize, usize),
    dag: &FaceDag,
    bucket_of: &[usize],
    tri_of: &[usize],
    blocks_other: &[bool],
    in_deg: &mut [usize],
    queues: &mut [Vec<Vec<usize>>; 2],
) -> Vec<usize> {
    let mut tris = Vec::new();
    while let Some(u) = queues[q_idx][b].pop() {
        tris.push(tri_of[u]);
        for &v in &dag.adj[u] {
            in_deg[v] -= 1;
            if in_deg[v] == 0 {
                let dst = usize::from(!blocks_other[v]);
                queues[dst][bucket_of[v]].push(v);
            }
        }
    }
    tris.sort_unstable();
    tris
}

fn push_or_merge_plan(plans: &mut Vec<GroupPlan>, b: usize, tris: Vec<usize>) {
    let mesh_local = b / 2;
    let is_front = (b & 1) == 1;
    if let Some(last) = plans.last_mut().filter(|p| p.mesh_local == mesh_local && p.is_front == is_front) {
        last.tri_indices.extend(tris);
        last.tri_indices.sort_unstable();
        return;
    }
    plans.push(GroupPlan { mesh_local, is_whole: false, is_front, tri_indices: tris });
}

fn greedy_sheet_batches(
    group: &[usize],
    slots: &[Option<ProjectedMesh2D>],
    dag: &FaceDag,
) -> Option<(Vec<GroupPlan>, Vec<usize>)> {
    let n = dag.adj.len();
    let num_buckets = group.len() * 2;
    let (bucket_of, tri_of) = build_face_buckets(group, slots, dag);
    let blocks_other = compute_blocks_other(&dag.adj, &bucket_of)?;
    let mut in_deg = vec![0usize; n];
    for nbrs in &dag.adj {
        for &v in nbrs {
            in_deg[v] += 1;
        }
    }
    let mut queues = [vec![Vec::new(); num_buckets], vec![Vec::new(); num_buckets]];
    for (f, &d) in in_deg.iter().enumerate() {
        if d == 0 {
            queues[usize::from(!blocks_other[f])][bucket_of[f]].push(f);
        }
    }
    let mut plans = Vec::new();
    let mut emitted = 0usize;
    for use_suffix in [false, true] {
        let q_idx = usize::from(use_suffix);
        while let Some(b) = pick_ready_bucket(&queues[q_idx]) {
            let tris = drain_bucket((b, q_idx), dag, &bucket_of, &tri_of, &blocks_other, &mut in_deg, &mut queues);
            emitted += tris.len();
            push_or_merge_plan(&mut plans, b, tris);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_tri() -> ProjectedTri2D {
        let c = ColorRgba::new(0.2, 0.4, 0.8, 0.96);
        ProjectedTri2D {
            p: [DVec2::ZERO, DVec2::X, DVec2::Y],
            color: c,
            vertex_colors: [c; 3],
            depth: 1.0,
            depth_key: DVec3::splat(-1.0),
            source_face: 0,
            front_facing: true,
        }
    }

    fn dummy_mesh(nf: usize, nb: usize, alpha: f32) -> ProjectedMesh2D {
        let mat = MaterialSpec {
            base_color: ColorRgba::new(0.2, 0.4, 0.8, alpha),
            back_color: None,
            specular: 0.2,
            shininess: 32.0,
            crease_angle_deg: 32.0,
            mesh_edge: None,
            transparency: crate::TransparencyMode::PerSheetGroup,
            shading: crate::ShadingMode::Gouraud,
            cel_bands: None,
        };
        ProjectedMesh2D {
            material: mat,
            front_tris: vec![dummy_tri(); nf],
            back_tris: vec![dummy_tri(); nb],
            front_clip_contours: Vec::new(),
            back_clip_contours: Vec::new(),
            front_mesh_edges: Vec::new(),
            back_mesh_edges: Vec::new(),
            smooth_silhouettes: crate::silhouette::SilhouettePaths::default(),
            hidden_smooth_silhouettes: crate::silhouette::SilhouettePaths::default(),
            silhouette_stroke: None,
            hidden_silhouette_stroke: None,
            avg_depth: 1.0,
            surface_ids: Vec::new(),
            source_mesh: 0,
        }
    }

    #[test]
    fn greedy_sheet_batches_keeps_non_blocking_front_flanks_united_with_front_center() {
        // Mesh 0 (torus, alpha=0.96): front tris 0 (far rim), 1 (near flank), 2 (near center).
        // Mesh 1 (cone, alpha=0.65): front tri 0 (center cone, global face 3).
        // Dependencies: torus far rim (0) -> cone (3) -> torus near center (2).
        // Torus near flank (1) has no outgoing cross-bucket dependency and must NOT be
        // drained prematurely into the far-rim batch before the cone.
        let slots = vec![Some(dummy_mesh(3, 0, 0.96)), Some(dummy_mesh(1, 0, 0.65))];
        let dag =
            FaceDag { adj: vec![vec![3], vec![], vec![], vec![2]], offsets: vec![0, 3], front_counts: vec![3, 1] };
        let (plans, order) = greedy_sheet_batches(&[0, 1], &slots, &dag).expect("acyclic DAG");
        let front_batches: Vec<&Vec<usize>> = order
            .iter()
            .map(|&gid| &plans[gid])
            .filter(|p| p.mesh_local == 0 && p.is_front)
            .map(|p| &p.tri_indices)
            .collect();
        assert_eq!(front_batches.len(), 2, "expected 2 torus front batches (far, unified near)");
        assert_eq!(front_batches[0], &vec![0], "far batch must contain only blocking far rim");
        assert_eq!(
            front_batches[1],
            &vec![1, 2],
            "near flank (1) and near center (2) must stay united in one unbroken front batch"
        );
    }
}
