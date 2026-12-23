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
#[derive(Clone)]
pub(crate) struct RawManifoldMesh {
    pub positions: Vec<DVec3>,
    pub tri_verts: Vec<u64>,
    pub tri_surfaces: Vec<Arc<SurfaceInstance>>,
    pub tri_corner_colors: Option<Vec<[[f32; 3]; 3]>>,
    pub edges: Option<EdgeTable>,
    pub grid: Option<HashSet<EdgeKey>>,
}

/// Inspectable diagnostics from a single-mesh or paired boundary transaction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BoundaryTxStats {
    pub candidates: usize,
    pub matched_pairs: usize,
    pub moved_pairs: usize,
    pub rejected_coverage: bool,
    pub rejected_contact: bool,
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
        if !(sa.has_implicit_eval() && sb.has_implicit_eval()) && super::intersection::grid_plane_pair(sa, sb).is_none()
        {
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

    if let Some(edges) = &raw.edges {
        for key in edges.records.keys() {
            raw_map.remove(&(key.0 as usize));
            raw_map.remove(&(key.1 as usize));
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
        (seam::DISPLACEMENT_RATIO * scale).min(local_cap)
    } else {
        seam::DISPLACEMENT_RATIO * scale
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
        if n0.dot(n1) <= 0. {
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
        raw.edges = Some(build_manifold_edge_table(raw, &HashSet::new()));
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
    if !raw_clear(raw, &staged) {
        stats.rejected_contact = true;
        active.clear();
    } else {
        raw.positions = staged;
    }
    let committed: HashSet<usize> = active.iter().copied().collect();
    raw.edges = Some(build_manifold_edge_table(raw, &committed));
    stats.committed = active.len();
    stats.rolled_back = proposed - active.len();
    if std::env::var_os("MATHDRAW_PROFILE").is_some() {
        eprintln!("boundary {stats:?}");
    }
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
    let mut table = raw.edges.clone().unwrap_or_default();
    for (key, surfs) in edge_surfs {
        if table.get(key).is_some() || surfs.len() != 2 {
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

pub(super) fn combined_bounds(a: &[DVec3], b: &[DVec3]) -> (DVec3, f64) {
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

fn raw_clear(raw: &RawManifoldMesh, stage: &[DVec3]) -> bool {
    let faces: Vec<_> = (0..raw.tri_surfaces.len()).map(|i| tri(raw, i)).collect();
    super::contact::clear(&raw.positions, stage, &faces)
}

fn mesh_clear(mesh: &crate::TriMesh3D, stage: &HashMap<u32, DVec3>) -> bool {
    if stage.is_empty() {
        return true;
    }
    let mut old = vec![DVec3::ZERO; mesh.topology.topo_count(mesh.vertices.len())];
    for (i, v) in mesh.vertices.iter().enumerate() {
        old[mesh.topology_id(i) as usize] = v.pos;
    }
    let mut new = old.clone();
    for (&k, &v) in stage {
        new[k as usize] = v;
    }
    let faces: Vec<_> = mesh.indices.iter().map(|f| f.map(|i| mesh.topology_id(i) as usize)).collect();
    super::contact::clear(&old, &new, &faces)
}

// Match the complete directed boundary and all cutter vertices, then use one
// triangulation for both sides. No nearest-point pairing or vertex insertion.
type PointKey = [u64; 3];
fn pk(p: DVec3) -> PointKey {
    p.to_array().map(|x| if x == 0. { 0 } else { x.to_bits() })
}

#[derive(Default)]
struct Patch {
    faces: BTreeMap<SurfaceId, Vec<usize>>,
    vertices: HashMap<PointKey, usize>,
    border: HashSet<(SurfaceId, PointKey, PointKey)>,
}
fn patch(coords: &[DVec3], raw: &RawManifoldMesh, ids: &HashSet<SurfaceId>, reverse: bool) -> Option<Patch> {
    let mut p = Patch::default();
    for (t, s) in raw.tri_surfaces.iter().enumerate() {
        if !ids.contains(&s.support_id) {
            continue;
        }
        p.faces.entry(s.support_id).or_default().push(t);
        let mut v = tri(raw, t);
        if reverse {
            v.swap(1, 2);
        }
        for i in 0..3 {
            let a = pk(coords[v[i]]);
            let b = pk(coords[v[(i + 1) % 3]]);
            if p.vertices.insert(a, v[i]).is_some_and(|j| j != v[i]) {
                return None;
            }
            if !p.border.remove(&(s.support_id, b, a)) && !p.border.insert((s.support_id, a, b)) {
                return None;
            }
        }
    }
    Some(p)
}
fn common_patch(
    pa: &[DVec3],
    pb: &[DVec3],
    a: &RawManifoldMesh,
    b: &mut RawManifoldMesh,
    ids: &HashSet<SurfaceId>,
) -> Option<()> {
    let left = patch(pa, a, ids, false)?;
    let right = patch(pb, b, ids, true)?;
    if left.border != right.border
        || left.vertices.len() != right.vertices.len()
        || left.faces.len() != right.faces.len()
    {
        return None;
    }
    let mut updates = Vec::new();
    for (id, faces) in left.faces {
        let targets = right.faces.get(&id)?;
        if faces.len() != targets.len() {
            return None;
        }
        for (i, &j) in faces.into_iter().zip(targets) {
            let [u, v, w] = tri(a, i).map(|k| right.vertices.get(&pk(pa[k])).copied());
            updates.push((i, j, [u?, w?, v?]));
        }
    }
    for (i, j, v) in updates {
        b.tri_verts[3 * j..3 * j + 3].copy_from_slice(&v.map(|k| k as u64));
        if let (Some(ac), Some(bc)) = (&a.tri_corner_colors, &mut b.tri_corner_colors) {
            let [x, y, z] = ac[i];
            bc[j] = [x, z, y];
        }
    }
    Some(())
}

fn tri_normal(p: &[DVec3], [a, b, c]: [usize; 3]) -> DVec3 {
    (p[b] - p[a]).cross(p[c] - p[a])
}
fn tri(r: &RawManifoldMesh, t: usize) -> [usize; 3] {
    [0, 1, 2].map(|i| r.tri_verts[t * 3 + i] as usize)
}
fn good(r: &RawManifoldMesh, p: &[DVec3], v: [usize; 3], n: DVec3) -> bool {
    let old = tri_normal(&r.positions, v);
    let new = tri_normal(p, v);
    old.dot(n) > 0.
        && new.dot(n) > 0.
        && old.dot(new) > 0.
        && new.length_squared() > seam::ONE_RING_SLIVER_AREA_SQ_FLOOR
}
// Exchange only an internal diagonal on a single support. Both triangles must
// be positively oriented in both embeddings. Attribute discontinuities lock it.
fn swap(r: &mut RawManifoldMesh, stage: &[DVec3], t: usize) -> bool {
    if r.tri_corner_colors.is_some() {
        return false;
    }
    let vs = tri(r, t);
    for k in 0..3 {
        let [a, b, c] = [0, 1, 2].map(|i| vs[(i + k) % 3]);
        let Some((u, d)) = (0..r.tri_surfaces.len()).find_map(|u| {
            if r.tri_surfaces[t].id != r.tri_surfaces[u].id {
                return None;
            }
            let ix = tri(r, u);
            (0..3).find(|&i| ix[i] == b && ix[(i + 1) % 3] == a).map(|i| (u, ix[(i + 2) % 3]))
        }) else {
            continue;
        };
        if (0..r.tri_surfaces.len()).any(|j| {
            let v = tri(r, j);
            v.contains(&c) && v.contains(&d)
        }) {
            continue;
        }
        let n = tri_normal(&r.positions, vs) + tri_normal(&r.positions, tri(r, u));
        let x = [c, a, d];
        let y = [d, b, c];
        if good(r, stage, x, n) && good(r, stage, y, n) {
            r.tri_verts[t * 3..t * 3 + 3].copy_from_slice(&x.map(|i| i as u64));
            r.tri_verts[u * 3..u * 3 + 3].copy_from_slice(&y.map(|i| i as u64));
            return true;
        }
    }
    false
}
// Transport a single-support interior neighbor along its surface when the
// seam crosses the old sample. Its entire fan has to pass the same checks.
fn adjust(r: &RawManifoldMesh, stage: &mut [DVec3], t: usize, seams: &BTreeMap<usize, SeamVertexInfo>) -> bool {
    let ids = tri(r, t);
    let surface = &r.tri_surfaces[t];
    let Some(i) = ids.into_iter().find(|i| !seams.contains_key(i)) else { return false };
    let incident: Vec<_> = (0..r.tri_surfaces.len()).filter(|&t| tri(r, t).contains(&i)).collect();
    if incident.iter().any(|&t| r.tri_surfaces[t].id != surface.id) {
        return false;
    }
    let j = ids
        .into_iter()
        .filter(|i| seams.contains_key(i))
        .min_by(|a, b| r.positions[*a].distance(r.positions[i]).total_cmp(&r.positions[*b].distance(r.positions[i])))
        .unwrap();
    let mut p = r.positions[i] + (stage[j] - r.positions[j]);
    for _ in 0..5 {
        let Some(e) = surface.eval_implicit_world(p) else { return false };
        p -= e.f_world * e.grad_world;
    }
    if p.distance(r.positions[i]) > seam_max_disp(surface, surface, &r.positions, &r.tri_verts, &incident) {
        return false;
    }
    if !surface.eval_implicit_world(p).is_some_and(|e| e.f_world.abs() <= seam::ANALYTIC_CONVERGE_EPS)
        || !super::intersection::on_support(surface, p, seam::ANALYTIC_CONVERGE_EPS)
    {
        return false;
    }
    let prev = stage[i];
    stage[i] = p;
    if validate_staged_one_ring(&r.positions, stage, &r.tri_verts, &r.tri_surfaces, &incident) {
        return true;
    }
    stage[i] = prev;
    false
}
fn condition_patch(
    r: &mut RawManifoldMesh,
    stage: &mut [DVec3],
    seams: &BTreeMap<usize, SeamVertexInfo>,
    supports: &HashSet<SurfaceId>,
) -> bool {
    let mut changed = false;
    for t in 0..r.tri_surfaces.len() {
        let v = tri(r, t);
        if !v.iter().any(|i| seams.contains_key(i)) {
            continue;
        }
        let n = tri_normal(&r.positions, v);
        if good(r, stage, v, n) {
            continue;
        }
        let fixed =
            (!supports.contains(&r.tri_surfaces[t].support_id) && adjust(r, stage, t, seams)) || swap(r, stage, t);
        changed |= fixed;
    }
    changed
}
struct SplitMove {
    neg_v: usize,
    pos_v: usize,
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
    let neg_ok = seams_neg.get(&mv.neg_v).is_some_and(|s| {
        validate_staged_one_ring(&neg.positions, staged_neg, &neg.tri_verts, &neg.tri_surfaces, &s.incident_tris)
    });
    let pos_ok = seams_pos.get(&mv.pos_v).is_some_and(|s| {
        validate_staged_one_ring(&pos.positions, staged_pos, &pos.tri_verts, &pos.tri_surfaces, &s.incident_tris)
    });
    neg_ok && pos_ok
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
    let original = (neg.clone(), pos.clone());
    let (seams_neg, lock_deg_n) = extract_seam_vertices(neg);
    let (seams_pos, lock_deg_p) = extract_seam_vertices(pos);
    let mut stats = BoundaryTxStats {
        candidates: seams_neg.len() + seams_pos.len(),
        locked_degree: lock_deg_n + lock_deg_p,
        ..BoundaryTxStats::default()
    };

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
        // Pre-existing seams belong to a preceding transaction.
        if !on_interface {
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
                active.push(SplitMove { neg_v: vn, pos_v: vp });
            }
        }
    }

    stats.locked_ambiguous +=
        seams_pos.iter().filter(|(vp, s)| !matched_pos.contains(vp) && s.touches_interface(interface_supports)).count();

    let proposed = active.len();

    condition_patch(neg, &mut staged_neg, &seams_neg, interface_supports);
    condition_patch(pos, &mut staged_pos, &seams_pos, interface_supports);
    stats.rejected_coverage =
        stats.locked_ambiguous != 0 || common_patch(&staged_neg, &staged_pos, neg, pos, interface_supports).is_none();
    let (sn, _) = extract_seam_vertices(neg);
    let (sp, _) = extract_seam_vertices(pos);
    let invalid = active.iter().any(|mv| !validate_split_move(mv, neg, pos, &staged_neg, &staged_pos, &sn, &sp));
    stats.rejected_contact = !raw_clear(neg, &staged_neg) || !raw_clear(pos, &staged_pos);
    if stats.rejected_coverage || stats.rejected_contact || invalid {
        (*neg, *pos) = original;
        active.clear();
    } else {
        stats.moved_pairs = active
            .iter()
            .map(|m| (m.neg_v, m.pos_v))
            .filter(|&(n, p)| neg.positions[n] != staged_neg[n] || pos.positions[p] != staged_pos[p])
            .count();
        neg.positions = staged_neg;
        pos.positions = staged_pos;
    }
    let committed_neg: HashSet<usize> = active.iter().map(|m| m.neg_v).collect();
    let committed_pos: HashSet<usize> = active.iter().map(|m| m.pos_v).collect();
    neg.edges = Some(build_manifold_edge_table(neg, &committed_neg));
    pos.edges = Some(build_manifold_edge_table(pos, &committed_pos));
    stats.committed = active.len();
    stats.rolled_back = proposed - active.len();
    if std::env::var_os("MATHDRAW_PROFILE").is_some() {
        eprintln!("boundary {stats:?}");
    }
    stats
}

type TopoSurfaceMap = HashMap<u32, Option<Arc<SurfaceInstance>>>;
type MeshTopoRing = (HashMap<u32, Vec<usize>>, HashMap<u32, Vec<usize>>, TopoSurfaceMap);
pub(crate) type PairedTopoEdge = ((u32, u32), (u32, u32));

fn collect_mesh_topo_ring(mesh: &crate::mesh::TriMesh3D, plane_support: SurfaceId) -> MeshTopoRing {
    let mut topo_verts: HashMap<u32, Vec<usize>> = HashMap::new();
    for i in 0..mesh.vertices.len() {
        topo_verts.entry(mesh.topology_id(i)).or_default().push(i);
    }
    let mut topo_tris: HashMap<u32, Vec<usize>> = HashMap::new();
    let mut topo_src: HashMap<u32, Option<Arc<SurfaceInstance>>> = HashMap::new();
    let face_srcs = mesh.face_sources.as_ref().filter(|fs| fs.len() == mesh.indices.len());
    for (t, &[a, b, c]) in mesh.indices.iter().enumerate() {
        let surf = face_srcs.and_then(|fs| mesh.surfaces.get(fs[t].surface as usize));
        for v in [a, b, c] {
            let tid = mesh.topology_id(v);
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
    let pos = |v: usize| staged.get(&mesh.topology_id(v)).copied().unwrap_or(mesh.vertices[v].pos);
    for &t in incident_tris {
        let [a, b, c] = mesh.indices[t];
        let n0 = (mesh.vertices[b].pos - mesh.vertices[a].pos).cross(mesh.vertices[c].pos - mesh.vertices[a].pos);
        let area0_sq = n0.length_squared();
        let n1 = (pos(b) - pos(a)).cross(pos(c) - pos(a));
        let area1_sq = n1.length_squared();
        if !n1.is_finite() || !area1_sq.is_finite() || area1_sq <= seam::ONE_RING_SLIVER_AREA_SQ_FLOOR {
            return false;
        }
        if area1_sq < area0_sq * seam::ONE_RING_MIN_AREA_SQ_RATIO {
            return false;
        }
        if !n0.is_finite() || n0.dot(n1) <= 0.0 {
            return false;
        }
    }
    true
}

fn lightcut_budget(mesh: &crate::mesh::TriMesh3D, tris: &[usize], source: &SurfaceInstance) -> f64 {
    let mut longest = 0.0_f64;
    for &t in tris {
        let [a, b, c] = mesh.indices[t].map(|v| mesh.vertices[v].pos);
        longest = longest.max(a.distance(b)).max(b.distance(c)).max(c.distance(a));
    }
    (seam::DISPLACEMENT_RATIO * source.characteristic_scale().unwrap_or(1.0)).min(longest * 0.5)
}

/// Refines LightCut paired cut-ring vertices (`cap=true` or `cap=false`) using exact mapped
/// `(neg_edge, pos_edge)` topological correspondence and atomic dual-side rollback.
pub(crate) fn reproject_lightcut_pair(
    neg: &mut crate::mesh::TriMesh3D,
    pos: &mut crate::mesh::TriMesh3D,
    seam_pairs: &[PairedTopoEdge],
    plane_surf: &Arc<SurfaceInstance>,
) -> BoundaryTxStats {
    let mut deg: BTreeMap<(u32, u32), usize> = BTreeMap::new();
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
        if sn.support_id != sp.support_id || sn.kind() != SurfaceKind::SmoothCurved {
            continue;
        }
        stats.matched_pairs += 1;
        let orig_p = neg.vertices[nv[0]].pos;
        let max_disp = lightcut_budget(neg, &neg_tris[&nt], sn).min(lightcut_budget(pos, &pos_tris[&pt], sp));
        let candidate = if sn.has_implicit_eval() {
            project_to_surface_pair(orig_p, sn, plane_surf, max_disp)
        } else {
            let seed = neg.vertices[nv[0]].uv;
            if nv.iter().any(|&i| neg.vertices[i].uv != seed) || pv.iter().any(|&i| pos.vertices[i].uv != seed) {
                continue;
            }
            super::intersection::grid_plane_hit(sn, plane_surf, seed, orig_p, max_disp)
        };
        if let Some(np) = candidate.filter(|&p| super::intersection::on_support(sp, p, seam::ANALYTIC_CONVERGE_EPS)) {
            if np.distance(pos.vertices[pv[0]].pos) <= max_disp {
                staged_neg.insert(nt, np);
                staged_pos.insert(pt, np);
                active.push((nt, pt));
            }
        }
    }

    let proposed = active.len();
    let invalid = active.iter().any(|&(nt, pt)| {
        !validate_mesh_one_ring(neg, &staged_neg, &neg_tris[&nt])
            || !validate_mesh_one_ring(pos, &staged_pos, &pos_tris[&pt])
    });
    stats.rejected_contact = !mesh_clear(neg, &staged_neg) || !mesh_clear(pos, &staged_pos);
    if invalid || stats.rejected_contact {
        staged_neg.clear();
        staged_pos.clear();
        active.clear();
    }
    stats.moved_pairs = active
        .iter()
        .filter(|&&(n, p)| {
            neg.vertices[neg_verts[&n][0]].pos != staged_neg[&n] || pos.vertices[pos_verts[&p][0]].pos != staged_pos[&p]
        })
        .count();
    for (&nt, &np) in &staged_neg {
        for &vi in &neg_verts[&nt] {
            update_corner(&mut neg.vertices[vi], np, neg_src[&nt].as_deref());
        }
    }
    for (&pt, &np) in &staged_pos {
        for &vi in &pos_verts[&pt] {
            update_corner(&mut pos.vertices[vi], np, pos_src[&pt].as_deref());
        }
    }
    let neg_edges: Vec<(u32, u32)> = seam_pairs.iter().map(|&(ne, _)| ne).collect();
    let pos_edges: Vec<(u32, u32)> = seam_pairs.iter().map(|&(_, pe)| pe).collect();
    update_lightcut_edge_table(neg.edges.as_mut(), &neg_edges, &staged_neg, &neg_src, plane_surf.support_id);
    update_lightcut_edge_table(pos.edges.as_mut(), &pos_edges, &staged_pos, &pos_src, plane_surf.support_id);
    stats.committed = active.len();
    stats.rolled_back = proposed - active.len();
    if std::env::var_os("MATHDRAW_PROFILE").is_some() {
        eprintln!("boundary {stats:?}");
    }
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

#[test]
fn lightcut_rejects_inverted_sliver_next_to_stable_face() {
    let mesh = crate::parse_obj_bytes(
        b"v 0 0 0\nv 1 0 0\nv 0 .001 0\nv 0 1.001 0\nv 1 1.001 0\nf 1 2 3\nf 3 4 5\n",
        Default::default(),
    )
    .unwrap();
    let c = mesh.vertices.iter().position(|v| v.pos == DVec3::new(0., 0.001, 0.)).unwrap();
    let moved = HashMap::from([(mesh.topology_id(c), DVec3::new(0., -0.001, 0.))]);
    assert!(!validate_mesh_one_ring(&mesh, &moved, &[0, 1]));
}

fn update_corner(v: &mut crate::MeshVertex, p: DVec3, surface: Option<&SurfaceInstance>) {
    v.pos = p;
    let Some(s) = surface else { return };
    let Some(mut uv) = s.inverse_uv(p) else { return };
    if let Some(chart) = &s.chart {
        for (axis, period) in [chart.u_periodic, chart.v_periodic].into_iter().enumerate() {
            let Some(r) = period else { continue };
            let span = r.max - r.min;
            uv[axis] += ((v.uv[axis] - uv[axis]) / span).round() * span;
        }
    }
    v.uv = uv;
    if let Some((_, n)) = s.eval_uv(uv.x, uv.y) {
        v.normal = if n.dot(v.normal) < 0. { -n } else { n };
    }
}

#[cfg(test)]
mod transaction_tests {
    use super::*;

    fn halves() -> (RawManifoldMesh, RawManifoldMesh, HashSet<SurfaceId>) {
        let plane = SurfaceInstance::plane(DVec3::Z, 0.);
        let sphere = SurfaceInstance::sphere(DVec3::ZERO, 1.);
        let make = |sign: f64| {
            let mut positions = vec![DVec3::X, DVec3::Y, -DVec3::X, -DVec3::Y];
            positions.iter_mut().for_each(|v| *v *= 0.98);
            positions.push(sign * DVec3::Z);
            let mut faces = vec![[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4], [0, 2, 1], [0, 3, 2]];
            if sign < 0. {
                faces.iter_mut().for_each(|f| f.swap(0, 1));
            }
            RawManifoldMesh {
                positions,
                tri_verts: faces.into_iter().flatten().collect(),
                tri_surfaces: [vec![sphere.clone(); 4], vec![plane.clone(); 2]].concat(),
                tri_corner_colors: None,
                edges: None,
                grid: None,
            }
        };
        (make(-1.), make(1.), HashSet::from([plane.support_id]))
    }

    #[test]
    fn shared_ring_moves_and_unpaired_ring_restores_both_halves_bitwise() {
        let (mut a, mut b, ids) = halves();
        let moved = reproject_split_pair(&mut a, &mut b, &ids);
        assert_eq!(moved.moved_pairs, 4, "{moved:?}");
        assert_eq!(a.positions[..4], b.positions[..4]);
        let (mut a, mut b, ids) = halves();
        b.positions[0].x += 0.001;
        let bits = |r: &RawManifoldMesh| r.positions.iter().map(|p| p.to_array().map(f64::to_bits)).collect::<Vec<_>>();
        let before = [a.clone(), b.clone()];
        let stats = reproject_split_pair(&mut a, &mut b, &ids);
        assert!(stats.rejected_coverage && stats.locked_ambiguous > 0);
        assert_eq!((stats.rolled_back, stats.committed, stats.moved_pairs), (3, 0, 0));
        for (raw, base) in [a, b].iter().zip(before) {
            assert_eq!(bits(raw), bits(&base));
            assert_eq!(raw.tri_verts, base.tri_verts);
            let edges = &raw.edges.as_ref().unwrap().records;
            assert_eq!(edges.len(), 4);
            assert!(edges.values().all(|e| matches!(e.reconstruction, EdgeReconstruction::Locked(_))));
        }
    }

    #[test]
    fn rollback_patch_may_change_diagonal_but_not_orientation_or_coverage() {
        let (a, mut b, ids) = halves();
        let valid = |b: &RawManifoldMesh| super::super::coverage::reverse_patch(&a, b, &ids);
        assert!(valid(&b));
        b.tri_verts[12..].copy_from_slice(&[0, 3, 1, 1, 3, 2]);
        assert!(valid(&b));
        b.tri_verts.swap(12, 13);
        assert!(!valid(&b));
        b.tri_verts.swap(12, 13);
        b.tri_surfaces.pop();
        b.tri_verts.truncate(15);
        assert!(!valid(&b));
    }
}
