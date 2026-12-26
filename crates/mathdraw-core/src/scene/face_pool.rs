//! Shared projected face pool, BVH spatial candidate index,
//! and unified exact pair-relation graph.
use super::{profile, Face, ProjectedMesh2D, ProjectedTri2D};
use crate::tolerance::WorldTolerance;
use glam::{DVec2, DVec3};

pub(super) const MAX_LOCAL_POOL_PAIRS: usize = 16_000_000;

#[derive(Clone)]
pub(super) struct PoolFace {
    pub(super) mesh_local: usize,
    pub(super) is_front: bool,
    pub(super) orig_id: usize,
    pub(super) alive: bool,
    pub(super) tri: ProjectedTri2D,
    pub(super) face: Face,
}

impl PoolFace {
    pub(super) fn new(mesh_local: usize, is_front: bool, orig_id: usize, tri: ProjectedTri2D) -> Self {
        let face = Face::new(tri.p, tri.depth_key);
        Self { mesh_local, is_front, orig_id, alive: true, tri, face }
    }

    pub(super) fn tie_key(&self) -> (usize, bool, usize) {
        (self.mesh_local, !self.is_front, self.orig_id)
    }
}

pub(super) struct FacePool {
    pub(super) faces: Vec<PoolFace>,
}

impl FacePool {
    pub(super) fn from_scc(group: &[usize], slots: &[Option<ProjectedMesh2D>]) -> Option<Self> {
        let mut faces = Vec::new();
        for (local_i, &slot_i) in group.iter().enumerate() {
            let m = slots[slot_i].as_ref()?;
            for tri in &m.front_tris {
                let id = faces.len();
                faces.push(PoolFace::new(local_i, true, id, tri.clone()));
            }
            for tri in &m.back_tris {
                let id = faces.len();
                faces.push(PoolFace::new(local_i, false, id, tri.clone()));
            }
        }
        Some(Self { faces })
    }

    pub(super) fn alive_indices(&self) -> Vec<usize> {
        self.faces.iter().enumerate().filter_map(|(i, f)| f.alive.then_some(i)).collect()
    }
}

#[derive(Clone)]
struct BvhNode {
    lo: DVec2,
    hi: DVec2,
    left: usize,
    right: usize,
    start: usize,
    count: usize,
}

/// Screen-space BVH for ordered triangle queries and projected face subsets.
pub(super) struct BvhIndex {
    nodes: Vec<BvhNode>,
    order: Vec<usize>,
}

impl BvhIndex {
    const LEAF_CAP: usize = 8;

    pub(super) fn build<'a>(order: Vec<usize>, face: impl Fn(usize) -> &'a Face) -> Self {
        let mut bvh = Self { nodes: Vec::new(), order };
        if !bvh.order.is_empty() {
            bvh.nodes.reserve(2 * bvh.order.len().div_ceil(Self::LEAF_CAP).next_power_of_two());
            let n = bvh.order.len();
            bvh.build_node(&face, 0, n);
        }
        bvh
    }

    fn bounds<'a>(&self, face: &impl Fn(usize) -> &'a Face, start: usize, end: usize) -> (DVec2, DVec2) {
        let mut lo = DVec2::splat(f64::INFINITY);
        let mut hi = -DVec2::splat(f64::INFINITY);
        for &id in &self.order[start..end] {
            lo = lo.min(face(id).lo);
            hi = hi.max(face(id).hi);
        }
        (lo, hi)
    }

    fn build_node<'a>(&mut self, face: &impl Fn(usize) -> &'a Face, start: usize, end: usize) -> usize {
        let (lo, hi) = self.bounds(face, start, end);
        let idx = self.nodes.len();
        let count = end - start;
        if count <= Self::LEAF_CAP {
            self.nodes.push(BvhNode { lo, hi, left: 0, right: 0, start, count });
            return idx;
        }
        let axis_x = (hi.x - lo.x) >= (hi.y - lo.y);
        let mid = start + count / 2;
        self.order[start..end].select_nth_unstable_by(mid - start, |&a, &b| {
            let ca = face(a).lo + face(a).hi;
            let cb = face(b).lo + face(b).hi;
            let va = if axis_x { ca.x } else { ca.y };
            let vb = if axis_x { cb.x } else { cb.y };
            va.total_cmp(&vb).then_with(|| a.cmp(&b))
        });
        self.nodes.push(BvhNode { lo, hi, left: 0, right: 0, start: 0, count: 0 });
        let left = self.build_node(face, start, mid);
        let right = self.build_node(face, mid, end);
        self.nodes[idx].left = left;
        self.nodes[idx].right = right;
        idx
    }

    pub(super) fn query(&self, lo: DVec2, hi: DVec2, out: &mut Vec<usize>) {
        out.clear();
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = [0usize; 64];
        let mut sp = 1usize;
        stack[0] = 0;
        while sp > 0 {
            sp -= 1;
            let node = &self.nodes[stack[sp]];
            if lo.cmpgt(node.hi).any() || node.lo.cmpgt(hi).any() {
                continue;
            }
            if node.count > 0 {
                out.extend_from_slice(&self.order[node.start..node.start + node.count]);
            } else if sp + 2 <= stack.len() {
                stack[sp] = node.right;
                stack[sp + 1] = node.left;
                sp += 2;
            }
        }
        out.sort_unstable();
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PenetratingPair {
    pub(super) a: usize,
    pub(super) b: usize,
    /// `delta_a` on face `a`: `w.dot(delta_a) = z_b(w) - z_a(w)`.
    pub(super) delta_a: DVec3,
    /// `delta_b` on face `b`: `w.dot(delta_b) = z_a(w) - z_b(w)`.
    pub(super) delta_b: DVec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PairRelation {
    Disjoint,
    Behind,
    Ahead,
    Coplanar,
    Penetrating(bool),
}

pub(super) fn classify_pair(a: &Face, b: &Face, poly: &mut Vec<DVec3>) -> (PairRelation, Option<DVec3>) {
    let Some(delta) = a.overlap(b, poly) else {
        return (PairRelation::Disjoint, None);
    };
    let scale = a.z.abs().max_element().max(b.z.abs().max_element());
    let eps = WorldTolerance::depth_order_eps(scale);
    let behind = poly.iter().any(|w| w.dot(delta) > eps);
    let ahead = poly.iter().any(|w| w.dot(delta) < -eps);
    match (behind, ahead) {
        (true, true) => (PairRelation::Penetrating(true), Some(delta)),
        (true, false) => (PairRelation::Behind, Some(delta)),
        (false, true) => (PairRelation::Ahead, Some(delta)),
        (false, false) => (PairRelation::Coplanar, Some(delta)),
    }
}

pub(super) struct FaceGraph {
    pub(super) adj: Vec<Vec<usize>>,
    pub(super) penetrating: Vec<PenetratingPair>,
    pub(super) hit_limit: bool,
}

fn record_exact_pair(
    pool: &FacePool,
    i: usize,
    j: usize,
    poly: &mut Vec<DVec3>,
    graph: &mut FaceGraph,
    prof: &mut Option<profile::VisibilityProfile>,
) {
    let fa = &pool.faces[i].face;
    let fb = &pool.faces[j].face;
    if fa.lo.cmpge(fb.hi).any() || fb.lo.cmpge(fa.hi).any() {
        return;
    }
    let (rel, delta_a) = classify_pair(fa, fb, poly);
    if rel == PairRelation::Disjoint {
        return;
    }
    if let Some(pr) = prof.as_mut() {
        pr.true_overlap_pairs += 1;
    }
    match rel {
        PairRelation::Behind => graph.adj[i].push(j),
        PairRelation::Ahead => graph.adj[j].push(i),
        PairRelation::Coplanar => {
            if let Some(pr) = prof.as_mut() {
                pr.coplanar_pairs += 1;
            }
        }
        PairRelation::Penetrating(_) => {
            if let Some(pr) = prof.as_mut() {
                pr.penetrating_pairs += 1;
            }
            if let Some(da) = delta_a {
                let db = fb.overlap(fa, poly).unwrap_or(DVec3::ZERO);
                graph.penetrating.push(PenetratingPair { a: i, b: j, delta_a: da, delta_b: db });
            }
        }
        PairRelation::Disjoint => {}
    }
}

fn note_pool_limit(prof: &mut Option<profile::VisibilityProfile>, checked: usize) {
    if let Some(pr) = prof.as_mut() {
        pr.candidate_pairs += checked;
        pr.set_fallback("candidate_limit");
    }
}

pub(super) fn build_face_graph(
    pool: &FacePool,
    active: &[usize],
    prof: &mut Option<profile::VisibilityProfile>,
) -> FaceGraph {
    let n = pool.faces.len();
    let mut graph = FaceGraph { adj: vec![Vec::new(); n], penetrating: Vec::new(), hit_limit: false };
    let bvh = BvhIndex::build(active.to_vec(), |i| &pool.faces[i].face);
    let mut ids = Vec::new();
    let mut poly = Vec::new();
    let mut checked = 0usize;
    for &i in active {
        let fi = &pool.faces[i].face;
        bvh.query(fi.lo, fi.hi, &mut ids);
        for &j in ids.iter().filter(|&&j| j > i) {
            checked += 1;
            if checked > MAX_LOCAL_POOL_PAIRS {
                graph.hit_limit = true;
                note_pool_limit(prof, checked);
                return graph;
            }
            record_exact_pair(pool, i, j, &mut poly, &mut graph, prof);
        }
    }
    if let Some(pr) = prof.as_mut() {
        pr.candidate_pairs += checked;
        pr.unique_exact_pairs += checked;
    }
    graph
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ColorRgba;

    type PairSets = (Vec<(usize, usize)>, Vec<(usize, usize)>);

    fn make_pool(tris: &[([DVec2; 3], [f64; 3])]) -> FacePool {
        let c = ColorRgba::rgb(0.5, 0.5, 0.5);
        let faces = tris
            .iter()
            .enumerate()
            .map(|(i, &(p, z))| {
                let mut t = ProjectedTri2D::from_display(p, [c; 3]);
                t.depth_key = DVec3::from_array(z);
                PoolFace::new(i, true, i, t)
            })
            .collect();
        FacePool { faces }
    }

    fn brute_edges(pool: &FacePool) -> PairSets {
        let mut edges = Vec::new();
        let mut pens = Vec::new();
        let mut poly = Vec::new();
        for i in 0..pool.faces.len() {
            for j in (i + 1)..pool.faces.len() {
                let (rel, _) = classify_pair(&pool.faces[i].face, &pool.faces[j].face, &mut poly);
                match rel {
                    PairRelation::Behind => edges.push((i, j)),
                    PairRelation::Ahead => edges.push((j, i)),
                    PairRelation::Penetrating(_) => pens.push((i, j)),
                    _ => {}
                }
            }
        }
        edges.sort_unstable();
        pens.sort_unstable();
        (edges, pens)
    }

    fn graph_edges(g: &FaceGraph) -> PairSets {
        let mut edges = Vec::new();
        for (u, nbrs) in g.adj.iter().enumerate() {
            for &v in nbrs {
                edges.push((u, v));
            }
        }
        let mut pens: Vec<(usize, usize)> = g.penetrating.iter().map(|p| (p.a, p.b)).collect();
        edges.sort_unstable();
        pens.sort_unstable();
        (edges, pens)
    }

    #[test]
    fn bvh_matches_bruteforce_exactly() {
        let mut seed = 0x1234_5678_9abc_def0_u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            ((seed >> 33) as f64) / ((1u64 << 31) as f64)
        };
        let mut tris = Vec::new();
        for _ in 0..80 {
            let cx = next() * 100.0 - 50.0;
            let cy = next() * 100.0 - 50.0;
            let p = [
                DVec2::new(cx, cy),
                DVec2::new(cx + 1.0 + next() * 18.0, cy + next() * 6.0),
                DVec2::new(cx + next() * 8.0, cy + 1.0 + next() * 18.0),
            ];
            let z = [next() * 10.0 - 5.0, next() * 10.0 - 5.0, next() * 10.0 - 5.0];
            tris.push((p, z));
        }
        let pool = make_pool(&tris);
        let active = pool.alive_indices();
        let expected = brute_edges(&pool);
        let g_bvh = build_face_graph(&pool, &active, &mut None);
        assert_eq!(graph_edges(&g_bvh), expected, "BVH must match brute-force exactly");
    }
}
