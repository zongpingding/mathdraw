//! Semantic boundary extraction, dependency-closure validation, and paired split-seam transactions.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use glam::DVec3;

use crate::geometry::edge::{EdgeConstraint, EdgeKey, EdgeReconstruction, EdgeRecord, EdgeRole, EdgeTable};
use crate::geometry::topology::undirected_edge;
use crate::operations::intersection::project_to_surface_pair;
use crate::surface::{SurfaceId, SurfaceInstance, SurfaceKind};
use crate::tolerance::{seam, WorldTolerance};

/// Pre-split welded mesh data prior to normal clustering and vertex duplication.
pub(crate) struct RawManifoldMesh {
    pub positions: Vec<DVec3>,
    pub tri_verts: Vec<u64>,
    pub tri_surfaces: Vec<Arc<SurfaceInstance>>,
    pub tri_corner_colors: Option<Vec<[[f32; 3]; 3]>>,
    pub edges: Option<EdgeTable>,
}

/// Inspectable diagnostics from a single-mesh or paired boundary transaction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BoundaryTxStats {
    pub candidates: usize,
    pub matched_pairs: usize,
    pub committed: usize,
    pub locked_degree: usize,
    pub locked_ambiguous: usize,
    pub rolled_back: usize,
}

struct SeamVertexInfo {
    surf_a: Arc<SurfaceInstance>,
    surf_b: Arc<SurfaceInstance>,
    incident_tris: Vec<usize>,
}

impl SeamVertexInfo {
    fn support_pair(&self) -> (SurfaceId, SurfaceId) {
        let (a, b) = (self.surf_a.support_id, self.surf_b.support_id);
        if a <= b {
            (a, b)
        } else {
            (b, a)
        }
    }

    fn touches_interface(&self, interface_supports: &HashSet<SurfaceId>) -> bool {
        interface_supports.contains(&self.surf_a.support_id) || interface_supports.contains(&self.surf_b.support_id)
    }
}

/// Identifies vertices incident to exactly two distinct evaluable surfaces (at least one smooth curved),
/// excluding `>= 3`-surface corner junctions, and records each seam vertex's 1-ring triangles.
/// Also checks seam-edge degree: vertices with degree != 2 (T-junctions, isolated contacts, corners)
/// are locked and excluded from movement.
fn extract_seam_vertices(raw: &RawManifoldMesh) -> (BTreeMap<usize, SeamVertexInfo>, usize) {
    let n_verts = raw.positions.len();
    let mut pair_tris: Vec<(Option<usize>, Option<usize>, bool)> = vec![(None, None, false); n_verts];
    for (t, surf) in raw.tri_surfaces.iter().enumerate() {
        let sid = surf.id;
        for &vi in &raw.tri_verts[t * 3..t * 3 + 3] {
            let v = vi as usize;
            if v >= n_verts || pair_tris[v].2 {
                continue;
            }
            match pair_tris[v] {
                (None, _, _) => pair_tris[v].0 = Some(t),
                (Some(t0), None, _) if raw.tri_surfaces[t0].id != sid => pair_tris[v].1 = Some(t),
                (Some(t0), Some(t1), _) if raw.tri_surfaces[t0].id != sid && raw.tri_surfaces[t1].id != sid => {
                    pair_tris[v].2 = true;
                }
                _ => {}
            }
        }
    }

    let mut raw_map: BTreeMap<usize, SeamVertexInfo> = BTreeMap::new();
    for (v, &(s0, s1, multi)) in pair_tris.iter().enumerate() {
        if multi {
            continue;
        }
        let (Some(t0), Some(t1)) = (s0, s1) else { continue };
        let (sa, sb) = (&raw.tri_surfaces[t0], &raw.tri_surfaces[t1]);
        if !sa.has_implicit_eval() || !sb.has_implicit_eval() {
            continue;
        }
        if sa.kind() != SurfaceKind::SmoothCurved && sb.kind() != SurfaceKind::SmoothCurved {
            continue;
        }
        raw_map.insert(v, SeamVertexInfo { surf_a: Arc::clone(sa), surf_b: Arc::clone(sb), incident_tris: Vec::new() });
    }
    if raw_map.is_empty() {
        return (raw_map, 0);
    }

    // Build seam-edge incidence across triangles to enforce chain degree == 2.
    let mut edge_surfs: HashMap<(u32, u32), HashSet<SurfaceId>> = HashMap::new();
    for (t, surf) in raw.tri_surfaces.iter().enumerate() {
        let tri = [raw.tri_verts[t * 3] as usize, raw.tri_verts[t * 3 + 1] as usize, raw.tri_verts[t * 3 + 2] as usize];
        for &v in &tri {
            if let Some(info) = raw_map.get_mut(&v) {
                info.incident_tris.push(t);
            }
        }
        for k in 0..3 {
            let (u, w) = (tri[k], tri[(k + 1) % 3]);
            if raw_map.contains_key(&u) || raw_map.contains_key(&w) {
                edge_surfs.entry(undirected_edge(u as u32, w as u32)).or_default().insert(surf.support_id);
            }
        }
    }

    let mut seam_deg: HashMap<usize, usize> = HashMap::new();
    for (&(u, w), surfs) in &edge_surfs {
        if surfs.len() == 2 {
            *seam_deg.entry(u as usize).or_insert(0) += 1;
            *seam_deg.entry(w as usize).or_insert(0) += 1;
        }
    }

    let before = raw_map.len();
    raw_map.retain(|v, _| seam_deg.get(v).copied().unwrap_or(0) == 2);
    let locked_degree = before - raw_map.len();
    (raw_map, locked_degree)
}

fn local_max_edge_len(positions: &[DVec3], tri_verts: &[u64], incident_tris: &[usize]) -> f64 {
    let mut max_len_sq = 0.0_f64;
    for &t in incident_tris {
        let [a, b, c] = [tri_verts[t * 3] as usize, tri_verts[t * 3 + 1] as usize, tri_verts[t * 3 + 2] as usize];
        max_len_sq = max_len_sq
            .max(positions[a].distance_squared(positions[b]))
            .max(positions[b].distance_squared(positions[c]))
            .max(positions[c].distance_squared(positions[a]));
    }
    max_len_sq.sqrt()
}

fn seam_max_disp(
    sa: &SurfaceInstance,
    sb: &SurfaceInstance,
    positions: &[DVec3],
    tri_verts: &[u64],
    incident_tris: &[usize],
) -> f64 {
    let scale = match (sa.characteristic_scale(), sb.characteristic_scale()) {
        (Some(a), Some(b)) => a.min(b),
        (Some(a), None) | (None, Some(a)) => a,
        (None, None) => 1.0,
    };
    let local_cap = local_max_edge_len(positions, tri_verts, incident_tris) * 0.5;
    if local_cap > WorldTolerance::SCALE_FLOOR {
        (0.08 * scale).min(local_cap)
    } else {
        0.08 * scale
    }
}

/// Computes a reliable reference normal per surface ID from non-sliver triangles in the 1-ring.
fn surface_ref_normals(
    old_pos: &[DVec3],
    tri_verts: &[u64],
    tri_surfaces: &[Arc<SurfaceInstance>],
    incident_tris: &[usize],
    sliver_sq: f64,
) -> HashMap<SurfaceId, DVec3> {
    let mut accum: HashMap<SurfaceId, DVec3> = HashMap::new();
    for &t in incident_tris {
        let [a, b, c] = [tri_verts[t * 3] as usize, tri_verts[t * 3 + 1] as usize, tri_verts[t * 3 + 2] as usize];
        let n0 = (old_pos[b] - old_pos[a]).cross(old_pos[c] - old_pos[a]);
        if n0.length_squared() > sliver_sq {
            *accum.entry(tri_surfaces[t].id).or_insert(DVec3::ZERO) += n0;
        }
    }
    accum.retain(|_, n| n.length_squared() > seam::ONE_RING_SLIVER_AREA_SQ_FLOOR);
    accum
}

/// Validates EVERY staged 1-ring triangle (no sliver exemptions).
/// Regular triangles are checked against their own pre-move normal and relative area floor;
/// narrow slivers are checked for finite non-zero area and positive orientation against the
/// same-surface non-sliver reference normal (conservatively rejecting if unavailable).
fn validate_staged_one_ring(
    old_pos: &[DVec3],
    new_pos: &[DVec3],
    tri_verts: &[u64],
    tri_surfaces: &[Arc<SurfaceInstance>],
    incident_tris: &[usize],
) -> bool {
    let mut max_area_sq = 0.0_f64;
    for &t in incident_tris {
        let [a, b, c] = [tri_verts[t * 3] as usize, tri_verts[t * 3 + 1] as usize, tri_verts[t * 3 + 2] as usize];
        max_area_sq = max_area_sq.max((old_pos[b] - old_pos[a]).cross(old_pos[c] - old_pos[a]).length_squared());
    }
    let sliver_sq = (max_area_sq * seam::ONE_RING_SLIVER_AREA_SQ_RATIO).max(seam::ONE_RING_SLIVER_AREA_SQ_FLOOR);
    let ref_normals = surface_ref_normals(old_pos, tri_verts, tri_surfaces, incident_tris, sliver_sq);

    for &t in incident_tris {
        let [a, b, c] = [tri_verts[t * 3] as usize, tri_verts[t * 3 + 1] as usize, tri_verts[t * 3 + 2] as usize];
        let n0 = (old_pos[b] - old_pos[a]).cross(old_pos[c] - old_pos[a]);
        let area0_sq = n0.length_squared();
        let n1 = (new_pos[b] - new_pos[a]).cross(new_pos[c] - new_pos[a]);
        let area1_sq = n1.length_squared();
        if !n1.is_finite() || !area1_sq.is_finite() || area1_sq <= seam::ONE_RING_SLIVER_AREA_SQ_FLOOR {
            return false;
        }
        if area0_sq <= sliver_sq {
            let ref_n = ref_normals
                .get(&tri_surfaces[t].id)
                .copied()
                .or_else(|| (area0_sq > seam::ONE_RING_SLIVER_AREA_SQ_FLOOR).then_some(n0));
            let Some(ref_n) = ref_n else {
                return false;
            };
            if n1.dot(ref_n) <= 0.0 {
                return false;
            }
            continue;
        }
        if area1_sq < area0_sq * seam::ONE_RING_MIN_AREA_SQ_RATIO {
            return false;
        }
        let cos_ang = n0.dot(n1) / (area0_sq * area1_sq).sqrt();
        if !cos_ang.is_finite() || cos_ang <= 0.0 {
            return false;
        }
    }
    true
}

/// Refines 2-surface seam vertices on a single mesh with deterministic fixed-point rollback.
pub(crate) fn reproject_single_mesh(raw: &mut RawManifoldMesh) -> BoundaryTxStats {
    let (seams, locked_degree) = extract_seam_vertices(raw);
    let mut stats = BoundaryTxStats { candidates: seams.len(), locked_degree, ..BoundaryTxStats::default() };
    if seams.is_empty() {
        return stats;
    }
    let mut staged = raw.positions.clone();
    let mut active = Vec::new();
    for (&v, info) in &seams {
        let max_disp = seam_max_disp(&info.surf_a, &info.surf_b, &raw.positions, &raw.tri_verts, &info.incident_tris);
        if let Some(np) = project_to_surface_pair(raw.positions[v], &info.surf_a, &info.surf_b, max_disp) {
            staged[v] = np;
            active.push(v);
        }
    }
    let proposed = active.len();
    loop {
        let mut changed = false;
        active.retain(|&v| {
            let ok = validate_staged_one_ring(
                &raw.positions,
                &staged,
                &raw.tri_verts,
                &raw.tri_surfaces,
                &seams[&v].incident_tris,
            );
            if !ok {
                staged[v] = raw.positions[v];
                changed = true;
            }
            ok
        });
        if !changed {
            break;
        }
    }
    raw.positions = staged;
    let committed: HashSet<usize> = active.iter().copied().collect();
    raw.edges = Some(build_manifold_edge_table(raw, &committed));
    stats.committed = active.len();
    stats.rolled_back = proposed - active.len();
    stats
}
fn build_manifold_edge_table(raw: &RawManifoldMesh, committed: &HashSet<usize>) -> EdgeTable {
    let mut edge_surfs: HashMap<EdgeKey, Vec<(SurfaceId, SurfaceKind)>> = HashMap::new();
    for (t, surf) in raw.tri_surfaces.iter().enumerate() {
        let tri = [raw.tri_verts[t * 3] as u32, raw.tri_verts[t * 3 + 1] as u32, raw.tri_verts[t * 3 + 2] as u32];
        for k in 0..3 {
            let key = EdgeKey::new(tri[k], tri[(k + 1) % 3]);
            let entry = edge_surfs.entry(key).or_default();
            if !entry.iter().any(|&(id, _)| id == surf.support_id) {
                entry.push((surf.support_id, surf.kind()));
            }
        }
    }
    let mut table = EdgeTable::new();
    for (key, surfs) in edge_surfs {
        if surfs.len() != 2 {
            continue;
        }
        let [(s0, k0), (s1, k1)] = [surfs[0], surfs[1]];
        let supports = if s0 <= s1 { [s0, s1] } else { [s1, s0] };
        let both_non_curved = k0 != SurfaceKind::SmoothCurved && k1 != SurfaceKind::SmoothCurved;
        let both_committed = committed.contains(&(key.0 as usize)) && committed.contains(&(key.1 as usize));
        let reconstruction = if k0 == SurfaceKind::Discrete || k1 == SurfaceKind::Discrete {
            EdgeReconstruction::Discrete("discrete_surface")
        } else if both_non_curved || both_committed {
            EdgeReconstruction::Verified
        } else {
            EdgeReconstruction::Locked("rolled_back_or_locked")
        };
        table.insert(
            key,
            EdgeRecord {
                role: EdgeRole::Intersection,
                constraint: EdgeConstraint::SurfacePair { supports, interface_id: None },
                reconstruction,
            },
        );
    }
    table
}

fn cell_coords(p: DVec3, inv_eps: f64) -> (i64, i64, i64) {
    ((p.x * inv_eps).floor() as i64, (p.y * inv_eps).floor() as i64, (p.z * inv_eps).floor() as i64)
}

fn combined_bounds(a: &[DVec3], b: &[DVec3]) -> (DVec3, f64) {
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    for &p in a.iter().chain(b.iter()) {
        lo = lo.min(p);
        hi = hi.max(p);
    }
    if lo.is_finite() && hi.is_finite() {
        (lo, (hi - lo).length().max(WorldTolerance::SCALE_FLOOR))
    } else {
        (DVec3::ZERO, 1.0)
    }
}

type CellKey = ((i64, i64, i64), (SurfaceId, SurfaceId));

fn build_spatial_index(
    positions: &[DVec3],
    seams: &BTreeMap<usize, SeamVertexInfo>,
    origin: DVec3,
    inv_eps: f64,
) -> HashMap<CellKey, Vec<usize>> {
    let mut grid: HashMap<CellKey, Vec<usize>> = HashMap::new();
    for (&v, info) in seams {
        let key = (cell_coords(positions[v] - origin, inv_eps), info.support_pair());
        grid.entry(key).or_default().push(v);
    }
    grid
}

fn find_unique_partner(
    p: DVec3,
    pair: (SurfaceId, SurfaceId),
    other_positions: &[DVec3],
    grid: &HashMap<CellKey, Vec<usize>>,
    origin: DVec3,
    eps: f64,
) -> Option<usize> {
    let (cx, cy, cz) = cell_coords(p - origin, eps.recip());
    let eps_sq = eps * eps;
    let mut found: Option<usize> = None;
    for offset in 0..27_i64 {
        let (dx, dy, dz) = (offset / 9 - 1, (offset / 3) % 3 - 1, offset % 3 - 1);
        let Some(bucket) = grid.get(&((cx + dx, cy + dy, cz + dz), pair)) else { continue };
        for &cand in bucket {
            if other_positions[cand].distance_squared(p) > eps_sq {
                continue;
            }
            if found.is_some() {
                return None;
            }
            found = Some(cand);
        }
    }
    found
}

struct SplitMove {
    neg_v: Option<usize>,
    pos_v: Option<usize>,
}

fn validate_split_move(
    mv: &SplitMove,
    neg: &RawManifoldMesh,
    pos: &RawManifoldMesh,
    staged_neg: &[DVec3],
    staged_pos: &[DVec3],
    seams_neg: &BTreeMap<usize, SeamVertexInfo>,
    seams_pos: &BTreeMap<usize, SeamVertexInfo>,
) -> bool {
    let neg_ok = mv.neg_v.is_none_or(|vn| {
        validate_staged_one_ring(
            &neg.positions,
            staged_neg,
            &neg.tri_verts,
            &neg.tri_surfaces,
            &seams_neg[&vn].incident_tris,
        )
    });
    let pos_ok = mv.pos_v.is_none_or(|vp| {
        validate_staged_one_ring(
            &pos.positions,
            staged_pos,
            &pos.tri_verts,
            &pos.tri_surfaces,
            &seams_pos[&vp].incident_tris,
        )
    });
    neg_ok && pos_ok
}

fn rollback_split_moves(
    active: &mut Vec<SplitMove>,
    neg: &RawManifoldMesh,
    pos: &RawManifoldMesh,
    staged_neg: &mut [DVec3],
    staged_pos: &mut [DVec3],
    seams_neg: &BTreeMap<usize, SeamVertexInfo>,
    seams_pos: &BTreeMap<usize, SeamVertexInfo>,
) {
    loop {
        let mut changed = false;
        active.retain(|mv| {
            let ok = validate_split_move(mv, neg, pos, staged_neg, staged_pos, seams_neg, seams_pos);
            if !ok {
                if let Some(vn) = mv.neg_v {
                    staged_neg[vn] = neg.positions[vn];
                }
                if let Some(vp) = mv.pos_v {
                    staged_pos[vp] = pos.positions[vp];
                }
                changed = true;
            }
            ok
        });
        if !changed {
            break;
        }
    }
}

/// Refines shared boundary vertices across a paired `(negative, positive)` split result
/// using bidirectional 1-to-1 correspondence across neighboring spatial cells and atomic
/// dual-side rollback so both halves receive bit-identical coordinates (zero crack).
/// Vertices on `interface_supports` with ambiguous or missing partners are conservatively locked.
pub(crate) fn reproject_split_pair(
    neg: &mut RawManifoldMesh,
    pos: &mut RawManifoldMesh,
    interface_supports: &HashSet<SurfaceId>,
) -> BoundaryTxStats {
    let (seams_neg, lock_deg_n) = extract_seam_vertices(neg);
    let (seams_pos, lock_deg_p) = extract_seam_vertices(pos);
    let mut stats = BoundaryTxStats {
        candidates: seams_neg.len() + seams_pos.len(),
        locked_degree: lock_deg_n + lock_deg_p,
        ..BoundaryTxStats::default()
    };
    if seams_neg.is_empty() && seams_pos.is_empty() {
        return stats;
    }

    let (origin, diag) = combined_bounds(&neg.positions, &pos.positions);
    let match_eps = WorldTolerance::from_scale(diag, &crate::TuningSpec::default()).weld_eps * 2.0;
    let inv_eps = match_eps.recip();
    let grid_neg = build_spatial_index(&neg.positions, &seams_neg, origin, inv_eps);
    let grid_pos = build_spatial_index(&pos.positions, &seams_pos, origin, inv_eps);

    let mut staged_neg = neg.positions.clone();
    let mut staged_pos = pos.positions.clone();
    let mut active: Vec<SplitMove> = Vec::new();
    let mut matched_pos: HashSet<usize> = HashSet::new();

    for (&vn, info_n) in &seams_neg {
        let on_interface = info_n.touches_interface(interface_supports);
        let disp_n =
            seam_max_disp(&info_n.surf_a, &info_n.surf_b, &neg.positions, &neg.tri_verts, &info_n.incident_tris);
        if !on_interface {
            if let Some(np) = project_to_surface_pair(neg.positions[vn], &info_n.surf_a, &info_n.surf_b, disp_n) {
                staged_neg[vn] = np;
                active.push(SplitMove { neg_v: Some(vn), pos_v: None });
            }
            continue;
        }
        let pair = info_n.support_pair();
        let Some(vp) = find_unique_partner(neg.positions[vn], pair, &pos.positions, &grid_pos, origin, match_eps)
        else {
            stats.locked_ambiguous += 1;
            continue;
        };
        let back = find_unique_partner(pos.positions[vp], pair, &neg.positions, &grid_neg, origin, match_eps);
        if back != Some(vn) || !matched_pos.insert(vp) {
            stats.locked_ambiguous += 1;
            continue;
        }
        stats.matched_pairs += 1;
        let info_p = &seams_pos[&vp];
        let disp_p =
            seam_max_disp(&info_p.surf_a, &info_p.surf_b, &pos.positions, &pos.tri_verts, &info_p.incident_tris);
        let shared_disp = disp_n.min(disp_p);
        let mid = (neg.positions[vn] + pos.positions[vp]) * 0.5;
        if let Some(np) = project_to_surface_pair(mid, &info_n.surf_a, &info_n.surf_b, shared_disp) {
            if np.distance(neg.positions[vn]) <= disp_n && np.distance(pos.positions[vp]) <= disp_p {
                staged_neg[vn] = np;
                staged_pos[vp] = np;
                active.push(SplitMove { neg_v: Some(vn), pos_v: Some(vp) });
            }
        }
    }

    // Only historical (non-interface) seams on the positive half may move independently.
    for (&vp, info_p) in &seams_pos {
        if matched_pos.contains(&vp) {
            continue;
        }
        if info_p.touches_interface(interface_supports) {
            stats.locked_ambiguous += 1;
            continue;
        }
        let disp_p =
            seam_max_disp(&info_p.surf_a, &info_p.surf_b, &pos.positions, &pos.tri_verts, &info_p.incident_tris);
        if let Some(np) = project_to_surface_pair(pos.positions[vp], &info_p.surf_a, &info_p.surf_b, disp_p) {
            staged_pos[vp] = np;
            active.push(SplitMove { neg_v: None, pos_v: Some(vp) });
        }
    }

    let proposed = active.len();
    rollback_split_moves(&mut active, neg, pos, &mut staged_neg, &mut staged_pos, &seams_neg, &seams_pos);
    neg.positions = staged_neg;
    pos.positions = staged_pos;
    let committed_neg: HashSet<usize> = active.iter().filter_map(|m| m.neg_v).collect();
    let committed_pos: HashSet<usize> = active.iter().filter_map(|m| m.pos_v).collect();
    neg.edges = Some(build_manifold_edge_table(neg, &committed_neg));
    pos.edges = Some(build_manifold_edge_table(pos, &committed_pos));
    stats.committed = active.len();
    stats.rolled_back = proposed - active.len();
    stats
}

type TopoSurfaceMap = HashMap<u32, Option<Arc<SurfaceInstance>>>;
type MeshTopoRing = (HashMap<u32, Vec<usize>>, HashMap<u32, Vec<usize>>, TopoSurfaceMap);
pub(crate) type PairedTopoEdge = ((u32, u32), (u32, u32));

fn collect_mesh_topo_ring(mesh: &crate::mesh::TriMesh3D, plane_support: SurfaceId) -> MeshTopoRing {
    let mut topo_verts: HashMap<u32, Vec<usize>> = HashMap::new();
    for i in 0..mesh.vertices.len() {
        topo_verts.entry(mesh.topo_of(i)).or_default().push(i);
    }
    let mut topo_tris: HashMap<u32, Vec<usize>> = HashMap::new();
    let mut topo_src: HashMap<u32, Option<Arc<SurfaceInstance>>> = HashMap::new();
    let face_srcs = mesh.face_sources.as_ref().filter(|fs| fs.len() == mesh.indices.len());
    for (t, &[a, b, c]) in mesh.indices.iter().enumerate() {
        let surf = face_srcs.and_then(|fs| mesh.surfaces.get(fs[t].surface as usize));
        for v in [a, b, c] {
            let tid = mesh.topo_of(v);
            topo_tris.entry(tid).or_default().push(t);
            let Some(s) = surf else { continue };
            if s.support_id == plane_support {
                continue;
            }
            topo_src
                .entry(tid)
                .and_modify(|slot| {
                    if slot.as_ref().is_some_and(|prev| prev.support_id != s.support_id) {
                        *slot = None;
                    }
                })
                .or_insert_with(|| Some(Arc::clone(s)));
        }
    }
    (topo_verts, topo_tris, topo_src)
}

fn validate_mesh_one_ring(
    mesh: &crate::mesh::TriMesh3D,
    staged: &HashMap<u32, DVec3>,
    incident_tris: &[usize],
) -> bool {
    let pos = |v: usize| staged.get(&mesh.topo_of(v)).copied().unwrap_or(mesh.vertices[v].pos);
    let mut max_area_sq = 0.0_f64;
    for &t in incident_tris {
        let [a, b, c] = mesh.indices[t];
        let n0 = (mesh.vertices[b].pos - mesh.vertices[a].pos).cross(mesh.vertices[c].pos - mesh.vertices[a].pos);
        max_area_sq = max_area_sq.max(n0.length_squared());
    }
    let sliver_sq = (max_area_sq * seam::ONE_RING_SLIVER_AREA_SQ_RATIO).max(seam::ONE_RING_SLIVER_AREA_SQ_FLOOR);
    for &t in incident_tris {
        let [a, b, c] = mesh.indices[t];
        let n0 = (mesh.vertices[b].pos - mesh.vertices[a].pos).cross(mesh.vertices[c].pos - mesh.vertices[a].pos);
        let area0_sq = n0.length_squared();
        let n1 = (pos(b) - pos(a)).cross(pos(c) - pos(a));
        let area1_sq = n1.length_squared();
        if !n1.is_finite() || !area1_sq.is_finite() || area1_sq <= seam::ONE_RING_SLIVER_AREA_SQ_FLOOR {
            return false;
        }
        if area0_sq > sliver_sq && area1_sq < area0_sq * seam::ONE_RING_MIN_AREA_SQ_RATIO {
            return false;
        }
        if area0_sq > sliver_sq && n0.dot(n1) <= 0.0 {
            return false;
        }
    }
    true
}

/// Refines LightCut paired cut-ring vertices (`cap=true` or `cap=false`) using exact mapped
/// `(neg_edge, pos_edge)` topological correspondence and atomic dual-side rollback.
pub(crate) fn reproject_lightcut_pair(
    neg: &mut crate::mesh::TriMesh3D,
    pos: &mut crate::mesh::TriMesh3D,
    seam_pairs: &[PairedTopoEdge],
    plane_surf: &Arc<SurfaceInstance>,
) -> BoundaryTxStats {
    let mut deg: HashMap<(u32, u32), usize> = HashMap::new();
    for &((nu, nv), (pu, pv)) in seam_pairs {
        *deg.entry((nu, pu)).or_insert(0) += 1;
        *deg.entry((nv, pv)).or_insert(0) += 1;
    }
    let (neg_verts, neg_tris, neg_src) = collect_mesh_topo_ring(neg, plane_surf.support_id);
    let (pos_verts, pos_tris, pos_src) = collect_mesh_topo_ring(pos, plane_surf.support_id);
    let mut staged_neg: HashMap<u32, DVec3> = HashMap::new();
    let mut staged_pos: HashMap<u32, DVec3> = HashMap::new();
    let mut active: Vec<(u32, u32)> = Vec::new();
    let mut stats = BoundaryTxStats::default();

    for (&(nt, pt), &d) in &deg {
        stats.candidates += 1;
        if d != 2 {
            stats.locked_degree += 1;
            continue;
        }
        let (Some(nv), Some(pv)) = (neg_verts.get(&nt), pos_verts.get(&pt)) else {
            stats.locked_ambiguous += 1;
            continue;
        };
        let (Some(Some(sn)), Some(Some(sp))) = (neg_src.get(&nt), pos_src.get(&pt)) else {
            stats.locked_ambiguous += 1;
            continue;
        };
        if sn.support_id != sp.support_id || sn.kind() != SurfaceKind::SmoothCurved || !sn.has_implicit_eval() {
            continue;
        }
        stats.matched_pairs += 1;
        let orig_p = neg.vertices[nv[0]].pos;
        let max_disp = 0.08 * sn.characteristic_scale().unwrap_or(1.0);
        if let Some(np) = project_to_surface_pair(orig_p, sn, plane_surf, max_disp) {
            if np.distance(pos.vertices[pv[0]].pos) <= max_disp {
                staged_neg.insert(nt, np);
                staged_pos.insert(pt, np);
                active.push((nt, pt));
            }
        }
    }

    let proposed = active.len();
    loop {
        let mut changed = false;
        active.retain(|&(nt, pt)| {
            let ok = validate_mesh_one_ring(neg, &staged_neg, &neg_tris[&nt])
                && validate_mesh_one_ring(pos, &staged_pos, &pos_tris[&pt]);
            if !ok {
                staged_neg.remove(&nt);
                staged_pos.remove(&pt);
                changed = true;
            }
            ok
        });
        if !changed {
            break;
        }
    }

    for (&nt, &np) in &staged_neg {
        for &vi in &neg_verts[&nt] {
            neg.vertices[vi].pos = np;
        }
    }
    for (&pt, &np) in &staged_pos {
        for &vi in &pos_verts[&pt] {
            pos.vertices[vi].pos = np;
        }
    }
    let neg_edges: Vec<(u32, u32)> = seam_pairs.iter().map(|&(ne, _)| ne).collect();
    let pos_edges: Vec<(u32, u32)> = seam_pairs.iter().map(|&(_, pe)| pe).collect();
    update_lightcut_edge_table(neg.edges.as_mut(), &neg_edges, &staged_neg, &neg_src, plane_surf.support_id);
    update_lightcut_edge_table(pos.edges.as_mut(), &pos_edges, &staged_pos, &pos_src, plane_surf.support_id);
    stats.committed = active.len();
    stats.rolled_back = proposed - active.len();
    stats
}

fn update_lightcut_edge_table(
    edges: Option<&mut EdgeTable>,
    seam_edges: &[(u32, u32)],
    staged: &HashMap<u32, DVec3>,
    src_map: &HashMap<u32, Option<Arc<SurfaceInstance>>>,
    plane_support: SurfaceId,
) {
    let Some(table) = edges else { return };
    for &(u, v) in seam_edges {
        let key = EdgeKey::new(u, v);
        let Some(rec) = table.records.get_mut(&key) else { continue };
        let src_sup = src_map.get(&u).and_then(|s| s.as_ref()).map(|s| s.support_id);
        if let Some(ss) = src_sup {
            let supports = if ss <= plane_support { [ss, plane_support] } else { [plane_support, ss] };
            rec.constraint = EdgeConstraint::SurfacePair { supports, interface_id: Some(plane_support.0) };
        }
        if staged.contains_key(&u) && staged.contains_key(&v) {
            rec.reconstruction = EdgeReconstruction::Verified;
        } else if matches!(rec.constraint, EdgeConstraint::SurfacePair { .. }) {
            rec.reconstruction = EdgeReconstruction::Locked("rolled_back_or_locked");
        }
    }
}
