//! Stage D: Local penetration splitting, Tarjan SCC condensation, selective FAS
//! cycle clipping, verification, and atomic rollback to local full difference.
use super::face_pool::{build_face_graph, classify_pair, BvhIndex, FaceGraph, FacePool, PairRelation, PoolFace};
use super::{
    append_region, append_split_tri, avg_tri_depth, fragment_edges, profile, tarjan_scc, Face, ProjectedMesh2D,
    ProjectedTri2D, Region,
};
use crate::tolerance::WorldTolerance;
use glam::DVec3;
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use std::collections::HashMap;

const MAX_PENETRATION_ROUNDS: usize = 4;
const MAX_LOCAL_CYCLE_FRAGS: usize = 20_000;

fn collect_split_deltas(graph: &FaceGraph) -> Vec<(usize, Vec<DVec3>)> {
    let mut map: HashMap<usize, Vec<DVec3>> = HashMap::new();
    for p in &graph.penetrating {
        map.entry(p.a).or_default().push(p.delta_a);
        if p.delta_b != DVec3::ZERO {
            map.entry(p.b).or_default().push(p.delta_b);
        }
    }
    let mut list: Vec<_> = map.into_iter().collect();
    list.sort_unstable_by_key(|(id, _)| *id);
    list
}

fn split_penetrating_once(
    pool: &mut FacePool,
    splits: &[(usize, Vec<DVec3>)],
    prof: &mut Option<profile::VisibilityProfile>,
) -> Vec<usize> {
    let mut new_ids = Vec::new();
    let mut buf = Vec::new();
    for (id, deltas) in splits {
        let src = pool.faces[*id].clone();
        pool.faces[*id].alive = false;
        buf.clear();
        append_split_tri(&src.tri, &src.face, deltas, &mut buf);
        if let Some(pr) = prof.as_mut() {
            pr.split_orig_faces += 1;
            pr.fragments += buf.len();
        }
        for tri in buf.drain(..) {
            let nid = pool.faces.len();
            pool.faces.push(PoolFace::new(src.mesh_local, src.is_front, src.orig_id, tri));
            new_ids.push(nid);
        }
    }
    new_ids
}

fn prune_dead_edges(pool: &FacePool, graph: &mut FaceGraph) {
    for (u, nbrs) in graph.adj.iter_mut().enumerate() {
        if !pool.faces[u].alive {
            nbrs.clear();
        } else {
            nbrs.retain(|&v| pool.faces[v].alive);
        }
    }
    graph.adj.resize_with(pool.faces.len(), Vec::new);
    graph.penetrating.clear();
}

fn record_incremental_pair(
    pool: &FacePool,
    u: usize,
    v: usize,
    poly: &mut Vec<DVec3>,
    graph: &mut FaceGraph,
    prof: &mut Option<profile::VisibilityProfile>,
) {
    let (fa, fb) = (&pool.faces[u].face, &pool.faces[v].face);
    if fa.lo.cmpge(fb.hi).any() || fb.lo.cmpge(fa.hi).any() {
        return;
    }
    let (rel, da) = classify_pair(fa, fb, poly);
    match rel {
        PairRelation::Behind => graph.adj[u].push(v),
        PairRelation::Ahead => graph.adj[v].push(u),
        PairRelation::Penetrating(_) => {
            if let Some(pr) = prof.as_mut() {
                pr.penetrating_pairs += 1;
            }
            if let Some(delta_a) = da {
                let delta_b = fb.overlap(fa, poly).unwrap_or(DVec3::ZERO);
                graph.penetrating.push(super::face_pool::PenetratingPair { a: u, b: v, delta_a, delta_b });
            }
        }
        PairRelation::Coplanar | PairRelation::Disjoint => {}
    }
}

fn update_graph_for_new_faces(
    pool: &FacePool,
    new_ids: &[usize],
    first_new: usize,
    graph: &mut FaceGraph,
    prof: &mut Option<profile::VisibilityProfile>,
) {
    let active = pool.alive_indices();
    let bvh = BvhIndex::build(pool, &active);
    let mut ids = Vec::new();
    let mut poly = Vec::new();
    for &u in new_ids {
        bvh.query_face(&pool.faces[u].face, &mut ids);
        for &v in &ids {
            if v == u || (v >= first_new && v <= u) {
                continue;
            }
            record_incremental_pair(pool, u, v, &mut poly, graph, prof);
        }
    }
}

pub(super) fn resolve_penetrations(
    pool: &mut FacePool,
    graph: &mut FaceGraph,
    prof: &mut Option<profile::VisibilityProfile>,
) -> bool {
    let mut any_split = false;
    for _ in 0..MAX_PENETRATION_ROUNDS {
        if graph.penetrating.is_empty() {
            break;
        }
        let splits = collect_split_deltas(graph);
        let first_new = pool.faces.len();
        let new_ids = split_penetrating_once(pool, &splits, prof);
        any_split = true;
        prune_dead_edges(pool, graph);
        update_graph_for_new_faces(pool, &new_ids, first_new, graph, prof);
    }
    any_split
}

fn clip_overlap_mask(u: &Face, v: &Face, poly: &mut Vec<DVec3>, out: &mut Region) {
    let Some(d) = u.overlap(v, poly) else { return };
    let eps = WorldTolerance::depth_order_eps(u.z.abs().max_element().max(v.z.abs().max_element()));
    if poly.iter().all(|w| w.dot(d) <= eps) {
        return;
    }
    if poly.iter().all(|w| w.dot(d) > eps) {
        let mut tri = v.p.map(|p| p.to_array());
        if v.area < 0.0 {
            tri.swap(1, 2);
        }
        out.push(tri.to_vec());
        return;
    }
    crate::geometry::clip::clip_weights(poly, d);
    if poly.len() < 3 {
        return;
    }
    if u.area < 0.0 {
        poly.reverse();
    }
    out.push(poly.iter().map(|&w| u.at(w).to_array()).collect());
}

fn subtract_cover_from_face(
    src: &PoolFace,
    cover: &Region,
    out: &mut Vec<PoolFace>,
    prof: &mut Option<profile::VisibilityProfile>,
) {
    if cover.is_empty() {
        out.push(src.clone());
        return;
    }
    if let Some(pr) = prof.as_mut() {
        pr.split_orig_faces += 1;
        pr.occlusion_diff_calls += 1;
        pr.occlusion_diff_verts += cover.iter().map(Vec::len).sum::<usize>();
    }
    let mut tri_ring = src.face.p.map(|p| p.to_array()).to_vec();
    if src.face.area < 0.0 {
        tri_ring.swap(1, 2);
    }
    let remain = vec![tri_ring].overlay(cover, OverlayRule::Difference, FillRule::NonZero);
    let mut tris = Vec::new();
    for r in remain {
        append_region(&mut tris, &src.tri, &src.face, r);
    }
    if let Some(pr) = prof.as_mut() {
        pr.fragments += tris.len();
    }
    for tri in tris {
        out.push(PoolFace::new(src.mesh_local, src.is_front, src.orig_id, tri));
    }
}

fn overlap_is_sliver(f: &Face, poly: &[DVec3]) -> bool {
    if poly.len() < 3 {
        return true;
    }
    let p0 = f.at(poly[0]);
    let mut twice_area = 0.0_f64;
    let mut perim = 0.0_f64;
    for k in 0..poly.len() {
        let a = f.at(poly[k]);
        let b = f.at(poly[(k + 1) % poly.len()]);
        perim += a.distance(b);
        if k > 0 && k + 1 < poly.len() {
            twice_area += (a - p0).perp_dot(b - p0);
        }
    }
    twice_area.abs() <= crate::tolerance::ScreenTolerancePt::CONTOUR_SNAP_PT * perim
}

fn verify_local_sequence(seq: &[PoolFace]) -> bool {
    let mut poly = Vec::new();
    for i in 0..seq.len() {
        for j in (i + 1)..seq.len() {
            let (rel, _) = classify_pair(&seq[i].face, &seq[j].face, &mut poly);
            if matches!(rel, PairRelation::Ahead | PairRelation::Penetrating(_))
                && !overlap_is_sliver(&seq[i].face, &poly)
            {
                return false;
            }
        }
    }
    true
}

fn greedy_fas_order(pool: &FacePool, comp: &[usize], graph: &FaceGraph) -> Vec<usize> {
    let k = comp.len();
    let pos_of: HashMap<usize, usize> = comp.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    let mut in_deg = vec![0usize; k];
    let mut out_adj = vec![Vec::new(); k];
    for (i, &u) in comp.iter().enumerate() {
        for &v in &graph.adj[u] {
            if let Some(&j) = pos_of.get(&v) {
                out_adj[i].push(j);
                in_deg[j] += 1;
            }
        }
    }
    let mut used = vec![false; k];
    let mut ordered = Vec::with_capacity(k);
    for _ in 0..k {
        let best = (0..k).filter(|&i| !used[i]).min_by(|&a, &b| {
            in_deg[a]
                .cmp(&in_deg[b])
                .then_with(|| pool.faces[comp[b]].tri.depth.total_cmp(&pool.faces[comp[a]].tri.depth))
                .then_with(|| pool.faces[comp[a]].tie_key().cmp(&pool.faces[comp[b]].tie_key()))
        });
        let Some(pick) = best else { break };
        used[pick] = true;
        ordered.push(comp[pick]);
        for &j in &out_adj[pick] {
            in_deg[j] = in_deg[j].saturating_sub(1);
        }
    }
    ordered
}

fn local_full_difference(
    pool: &FacePool,
    ordered: &[usize],
    prof: &mut Option<profile::VisibilityProfile>,
) -> Option<Vec<PoolFace>> {
    let mut out = Vec::new();
    let mut poly = Vec::new();
    let mut cover = Vec::new();
    for &u in ordered {
        cover.clear();
        for &v in ordered {
            if v != u {
                clip_overlap_mask(&pool.faces[u].face, &pool.faces[v].face, &mut poly, &mut cover);
            }
        }
        subtract_cover_from_face(&pool.faces[u], &cover, &mut out, prof);
        if out.len() > MAX_LOCAL_CYCLE_FRAGS {
            return None;
        }
    }
    Some(out)
}

fn resolve_opaque_cycle(
    pool: &FacePool,
    comp: &[usize],
    graph: &FaceGraph,
    prof: &mut Option<profile::VisibilityProfile>,
) -> Option<Vec<PoolFace>> {
    let ordered = greedy_fas_order(pool, comp, graph);

    // Selective FAS: for each later face u, subtract only earlier nearer faces v.
    let mut candidate = Vec::new();
    let mut poly = Vec::new();
    let mut cover = Vec::new();
    for (pos_u, &u) in ordered.iter().enumerate() {
        cover.clear();
        for &v in &ordered[..pos_u] {
            clip_overlap_mask(&pool.faces[u].face, &pool.faces[v].face, &mut poly, &mut cover);
        }
        subtract_cover_from_face(&pool.faces[u], &cover, &mut candidate, prof);
        if candidate.len() > MAX_LOCAL_CYCLE_FRAGS {
            return local_full_difference(pool, &ordered, prof);
        }
    }
    if verify_local_sequence(&candidate) {
        return Some(candidate);
    }
    // Atomic rollback to local full difference on original unmodified faces.
    local_full_difference(pool, &ordered, prof)
}

fn dense_tarjan_sccs(pool: &FacePool, graph: &FaceGraph) -> (Vec<usize>, Vec<Vec<usize>>) {
    let active = pool.alive_indices();
    let mut dense_of = vec![usize::MAX; pool.faces.len()];
    for (d, &id) in active.iter().enumerate() {
        dense_of[id] = d;
    }
    let mut d_adj = vec![Vec::new(); active.len()];
    for (d, &u) in active.iter().enumerate() {
        for &v in &graph.adj[u] {
            let dv = dense_of[v];
            if dv != usize::MAX {
                d_adj[d].push(dv);
            }
        }
    }
    let sccs = tarjan_scc(active.len(), &d_adj);
    (active, sccs)
}

fn segment_tri_span(a: glam::DVec2, b: glam::DVec2, tri: &[glam::DVec2; 3]) -> Option<(f64, f64)> {
    let dir = b - a;
    let mut t0 = 0.0_f64;
    let mut t1 = 1.0_f64;
    let orient = (tri[1] - tri[0]).perp_dot(tri[2] - tri[0]);
    if orient.abs() < crate::tolerance::ScreenTolerancePt::TRI_DOUBLE_AREA_MIN_PT2 {
        return None;
    }
    let sign = if orient > 0.0 { 1.0 } else { -1.0 };
    for k in 0..3 {
        let e0 = tri[k];
        let e1 = tri[(k + 1) % 3];
        let edge = e1 - e0;
        let num = edge.perp_dot(a - e0) * sign;
        let den = edge.perp_dot(dir) * sign;
        if den.abs() < crate::tolerance::ScreenTolerancePt::TRI_DOUBLE_AREA_MIN_PT2 {
            if num < -crate::tolerance::ScreenTolerancePt::CONTOUR_SNAP_PT {
                return None;
            }
        } else {
            let t = -num / den;
            if den > 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 >= t1 - crate::tolerance::parametric::T_DEDUP_EPS {
                return None;
            }
        }
    }
    (t1 - t0 > crate::tolerance::parametric::T_DEDUP_EPS).then_some((t0, t1))
}

fn subtract_intervals(mut vis: Vec<(f64, f64)>, cut: (f64, f64)) -> Vec<(f64, f64)> {
    let mut next = Vec::with_capacity(vis.len() + 1);
    for (s, e) in vis.drain(..) {
        if cut.1 <= s + crate::tolerance::parametric::T_DEDUP_EPS
            || cut.0 >= e - crate::tolerance::parametric::T_DEDUP_EPS
        {
            next.push((s, e));
            continue;
        }
        if cut.0 > s + crate::tolerance::parametric::T_DEDUP_EPS {
            next.push((s, cut.0));
        }
        if cut.1 < e - crate::tolerance::parametric::T_DEDUP_EPS {
            next.push((cut.1, e));
        }
    }
    next
}

fn clip_edges_against_later(
    edges: &[super::ProjectedEdge2D],
    later_tris: &[&ProjectedTri2D],
) -> Vec<super::ProjectedEdge2D> {
    if edges.is_empty() || later_tris.is_empty() {
        return edges.to_vec();
    }
    let mut out = Vec::with_capacity(edges.len());
    for e in edges {
        let mut vis = vec![(0.0_f64, 1.0_f64)];
        for t in later_tris {
            let Some(span) = segment_tri_span(e.a, e.b, &t.p) else { continue };
            vis = subtract_intervals(vis, span);
            if vis.is_empty() {
                break;
            }
        }
        let d = e.b - e.a;
        for (s, t) in vis {
            out.push(super::ProjectedEdge2D { a: e.a + d * s, b: e.a + d * t, ..*e });
        }
    }
    out
}

fn clip_occluded_mesh_edges(out: &mut [ProjectedMesh2D]) {
    let any_edges = out.iter().any(|m| m.material.mesh_edge.is_some());
    if !any_edges || out.len() <= 1 {
        return;
    }
    for i in 0..out.len() {
        let (head, tail) = out.split_at_mut(i + 1);
        let cur = &mut head[i];
        if cur.material.mesh_edge.is_none() {
            continue;
        }
        let later: Vec<&ProjectedTri2D> = tail
            .iter()
            .filter(|m| m.material.base_color.a >= 1.0)
            .flat_map(|m| m.front_tris.iter().chain(&m.back_tris))
            .collect();
        cur.front_mesh_edges = clip_edges_against_later(&cur.front_mesh_edges, &later);
        cur.back_mesh_edges = clip_edges_against_later(&cur.back_mesh_edges, &later);
    }
}

fn coalesce_batches(
    group: &[usize],
    slots: &mut [Option<ProjectedMesh2D>],
    seq: Vec<PoolFace>,
) -> Vec<ProjectedMesh2D> {
    let mut batches: Vec<(usize, bool, Vec<ProjectedTri2D>)> = Vec::new();
    for pf in seq {
        if let Some(last) = batches.last_mut().filter(|b| b.0 == pf.mesh_local && b.1 == pf.is_front) {
            last.2.push(pf.tri);
        } else {
            batches.push((pf.mesh_local, pf.is_front, vec![pf.tri]));
        }
    }
    let mut last_pos = vec![0usize; group.len()];
    for (pos, (ml, _, _)) in batches.iter().enumerate() {
        last_pos[*ml] = pos;
    }
    let templates: Vec<ProjectedMesh2D> = group.iter().map(|&i| slots[i].take().unwrap()).collect();
    let mut out = Vec::with_capacity(batches.len());
    for (pos, (ml, is_front, tris)) in batches.into_iter().enumerate() {
        let tmpl = &templates[ml];
        let mut m = tmpl.clone();
        if pos != last_pos[ml] {
            m.smooth_silhouettes.clear();
            m.hidden_smooth_silhouettes.clear();
        }
        m.avg_depth = avg_tri_depth(&tris, tmpl.avg_depth);
        if is_front {
            m.back_tris.clear();
            m.back_clip_contours.clear();
            m.back_mesh_edges.clear();
            m.front_clip_contours.clear();
            m.front_tris = tris;
            m.front_mesh_edges = fragment_edges(&tmpl.front_mesh_edges, &m.front_tris);
        } else {
            m.front_tris.clear();
            m.front_clip_contours.clear();
            m.front_mesh_edges.clear();
            m.back_clip_contours.clear();
            m.back_tris = tris;
            m.back_mesh_edges = fragment_edges(&tmpl.back_mesh_edges, &m.back_tris);
        }
        out.push(m);
    }
    clip_occluded_mesh_edges(&mut out);
    out
}

fn drain_dag_bucket(
    b: usize,
    pool: &FacePool,
    active: &[usize],
    d_adj: &[Vec<usize>],
    in_deg: &mut [usize],
    queues: (&mut [Vec<usize>], &mut [Vec<usize>]),
    seq: &mut Vec<PoolFace>,
) {
    let (ready, next_ready) = queues;
    while let Some(du) = ready[b].pop() {
        seq.push(pool.faces[active[du]].clone());
        for &dv in &d_adj[du] {
            in_deg[dv] -= 1;
            if in_deg[dv] == 0 {
                let f = &pool.faces[active[dv]];
                next_ready[f.mesh_local * 2 + usize::from(f.is_front)].push(dv);
            }
        }
    }
}

fn greedy_dag_sequence(
    pool: &FacePool,
    active: &[usize],
    graph: &FaceGraph,
    num_meshes: usize,
) -> Option<Vec<PoolFace>> {
    let m = active.len();
    let mut dense_of = vec![usize::MAX; pool.faces.len()];
    for (d, &id) in active.iter().enumerate() {
        dense_of[id] = d;
    }
    let mut in_deg = vec![0usize; m];
    let mut d_adj = vec![Vec::new(); m];
    for (du, &u) in active.iter().enumerate() {
        for &v in &graph.adj[u] {
            let dv = dense_of[v];
            if dv != usize::MAX {
                d_adj[du].push(dv);
                in_deg[dv] += 1;
            }
        }
    }
    let mut ready = vec![Vec::new(); num_meshes * 2];
    let mut next_ready = vec![Vec::new(); num_meshes * 2];
    for (du, &deg) in in_deg.iter().enumerate() {
        if deg == 0 {
            let f = &pool.faces[active[du]];
            ready[f.mesh_local * 2 + usize::from(f.is_front)].push(du);
        }
    }
    let mut seq = Vec::with_capacity(m);
    loop {
        while let Some(b) = pick_largest_bucket(&ready) {
            drain_dag_bucket(b, pool, active, &d_adj, &mut in_deg, (&mut ready, &mut next_ready), &mut seq);
        }
        if next_ready.iter().all(Vec::is_empty) {
            break;
        }
        std::mem::swap(&mut ready, &mut next_ready);
    }
    (seq.len() == m).then_some(seq)
}

fn pick_largest_bucket(ready: &[Vec<usize>]) -> Option<usize> {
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

pub(super) fn resolve_scc_via_face_pool(
    group: &[usize],
    slots: &mut [Option<ProjectedMesh2D>],
    prof: &mut Option<profile::VisibilityProfile>,
) -> Option<Vec<ProjectedMesh2D>> {
    let all_opaque = group.iter().all(|&i| slots[i].as_ref().is_some_and(|m| m.material.base_color.a >= 1.0));
    if !all_opaque {
        return None;
    }
    let mut pool = FacePool::from_scc(group, slots)?;
    let active0 = pool.alive_indices();
    let mut graph = build_face_graph(&pool, &active0, prof);
    if graph.hit_limit {
        return None;
    }
    let _any_split = resolve_penetrations(&mut pool, &mut graph, prof);
    for p in &graph.penetrating {
        graph.adj[p.a].push(p.b);
        graph.adj[p.b].push(p.a);
    }
    let (active, sccs) = dense_tarjan_sccs(&pool, &graph);
    let has_cycle = sccs.iter().any(|c| c.len() > 1);
    if !has_cycle && graph.penetrating.is_empty() {
        let seq = greedy_dag_sequence(&pool, &active, &graph, group.len())?;
        return Some(coalesce_batches(group, slots, seq));
    }
    if !all_opaque {
        if let Some(pr) = prof.as_mut() {
            pr.set_fallback("translucent_cycle");
        }
        return None;
    }
    let mut seq = Vec::with_capacity(active.len());
    for comp in sccs.into_iter().rev() {
        if comp.len() == 1 {
            seq.push(pool.faces[active[comp[0]]].clone());
            continue;
        }
        if let Some(pr) = prof.as_mut() {
            pr.face_scc_count += 1;
            pr.max_face_scc_tris = pr.max_face_scc_tris.max(comp.len());
            pr.cycle_faces += comp.len();
        }
        let ids: Vec<usize> = comp.into_iter().map(|d| active[d]).collect();
        seq.extend(resolve_opaque_cycle(&pool, &ids, &graph, prof)?);
    }
    Some(coalesce_batches(group, slots, seq))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ColorRgba;
    use glam::DVec2;

    fn make_face(id: usize, p: [DVec2; 3], z: [f64; 3]) -> PoolFace {
        let depth = -(z[0] + z[1] + z[2]) / 3.0;
        let tri = ProjectedTri2D {
            p,
            color: ColorRgba::new(0.5, 0.5, 0.5, 1.0),
            vertex_colors: [ColorRgba::new(0.5, 0.5, 0.5, 1.0); 3],
            depth,
            depth_key: DVec3::from_array(z),
            source_face: id as u32,
            front_facing: true,
        };
        PoolFace::new(id, true, id, tri)
    }

    fn point_in_tri(pt: DVec2, tri: &[DVec2; 3]) -> Option<DVec3> {
        let area = (tri[1] - tri[0]).perp_dot(tri[2] - tri[0]);
        if area.abs() < crate::tolerance::ScreenTolerancePt::TRI_DOUBLE_AREA_MIN_PT2 {
            return None;
        }
        let v = pt - tri[0];
        let b = v.perp_dot(tri[2] - tri[0]) / area;
        let c = (tri[1] - tri[0]).perp_dot(v) / area;
        let a = 1.0 - b - c;
        let eps = crate::tolerance::parametric::T_DEDUP_EPS;
        (a >= -eps && b >= -eps && c >= -eps).then_some(DVec3::new(a, b, c))
    }

    fn painter_winner(seq: &[PoolFace], pt: DVec2) -> Option<usize> {
        let mut win = None;
        for f in seq {
            if point_in_tri(pt, &f.tri.p).is_some() {
                win = Some(f.orig_id);
            }
        }
        win
    }

    fn brute_winner(pool: &FacePool, pt: DVec2) -> Option<usize> {
        let mut best: Option<(usize, f64)> = None;
        for f in &pool.faces {
            let Some(w) = point_in_tri(pt, &f.tri.p) else { continue };
            let dk = w.dot(f.tri.depth_key);
            if best.is_none_or(|(_, bdk)| dk > bdk) {
                best = Some((f.orig_id, dk));
            }
        }
        best.map(|(id, _)| id)
    }

    fn three_cycle_pool() -> FacePool {
        // Three 120-deg symmetric sloped triangles around an empty center: 1 -> 0 -> 2 -> 1.
        let base = [DVec2::new(-1.4, 0.45), DVec2::new(1.4, 0.45), DVec2::new(0.0, 1.3)];
        let rot = |v: DVec2, k: usize| {
            let a = (k as f64) * std::f64::consts::TAU / 3.0;
            let (s, c) = a.sin_cos();
            DVec2::new(c * v.x - s * v.y, s * v.x + c * v.y)
        };
        let faces = (0..3)
            .map(|k| make_face(k, [rot(base[0], k), rot(base[1], k), rot(base[2], k)], [1.0, -1.0, 0.0]))
            .collect();
        FacePool { faces }
    }

    #[test]
    fn d_selective_fas_and_atomic_local_full_difference_on_three_cycle() {
        let pool = three_cycle_pool();
        let active = pool.alive_indices();
        let g = build_face_graph(&pool, &active, &mut None);
        let (_, sccs) = dense_tarjan_sccs(&pool, &g);
        assert!(sccs.iter().any(|c| c.len() == 3), "expected a 3-face cyclic SCC");

        let mut prof_fas = Some(profile::VisibilityProfile::default());
        let seq_fas = resolve_opaque_cycle(&pool, &[0, 1, 2], &g, &mut prof_fas).expect("selective FAS resolves");
        assert!(verify_local_sequence(&seq_fas), "selective FAS output must be order-valid");
        assert_eq!(prof_fas.unwrap().occlusion_diff_calls, 1, "selective FAS clips only the feedback arc");

        let mut prof_full = Some(profile::VisibilityProfile::default());
        let seq_full = local_full_difference(&pool, &[0, 1, 2], &mut prof_full).expect("local full diff resolves");
        assert!(verify_local_sequence(&seq_full), "local full diff output must be order-valid");
        assert_eq!(prof_full.unwrap().occlusion_diff_calls, 3, "local full diff clips all 3 faces");

        // At every sample point covered by the cycle, both resolvers must agree with brute-force depth.
        for ix in -18..=18 {
            for iy in -18..=18 {
                let pt = DVec2::new(ix as f64 * 0.1 + 0.013, iy as f64 * 0.1 + 0.017);
                if let Some(expected) = brute_winner(&pool, pt) {
                    assert_eq!(painter_winner(&seq_fas, pt), Some(expected));
                    assert_eq!(painter_winner(&seq_full, pt), Some(expected));
                }
            }
        }
    }

    #[test]
    fn d_penetration_split_invariant_under_unrelated_faces() {
        let build_and_split = |extra: usize| -> profile::VisibilityProfile {
            let mut faces = vec![
                make_face(0, [DVec2::new(-2.0, -1.0), DVec2::new(2.0, -1.0), DVec2::new(0.0, 2.0)], [-1.0, 1.0, 0.0]),
                make_face(1, [DVec2::new(-2.0, -1.0), DVec2::new(2.0, -1.0), DVec2::new(0.0, 2.0)], [1.0, -1.0, 0.0]),
            ];
            for k in 0..extra {
                let ox = 20.0 + (k % 10) as f64 * 4.0;
                let oy = 20.0 + (k / 10) as f64 * 4.0;
                faces.push(make_face(
                    2 + k,
                    [DVec2::new(ox, oy), DVec2::new(ox + 2.0, oy), DVec2::new(ox, oy + 2.0)],
                    [0.0, 0.0, 0.0],
                ));
            }
            let mut pool = FacePool { faces };
            let active = pool.alive_indices();
            let mut prof = Some(profile::VisibilityProfile::default());
            let mut graph = build_face_graph(&pool, &active, &mut prof);
            resolve_penetrations(&mut pool, &mut graph, &mut prof);
            prof.unwrap()
        };

        let p0 = build_and_split(0);
        let p100 = build_and_split(100);
        assert_eq!(p0.split_orig_faces, 2);
        assert_eq!(p0.split_orig_faces, p100.split_orig_faces);
        assert_eq!(p0.fragments, p100.fragments);
        assert_eq!(p0.occlusion_diff_calls, 0);
        assert_eq!(p100.occlusion_diff_calls, 0);
    }
}
