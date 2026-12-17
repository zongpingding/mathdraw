//! Semantic boundary extraction, 1-ring validation, and paired split-seam transactions.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use glam::DVec3;

use crate::operations::intersection::project_to_surface_pair;
use crate::surface::{SurfaceId, SurfaceInstance, SurfaceKind};
use crate::tolerance::{seam, WorldTolerance};

/// Pre-split welded Manifold mesh data prior to normal clustering and vertex duplication.
pub(crate) struct RawManifoldMesh {
    pub positions: Vec<DVec3>,
    pub tri_verts: Vec<u64>,
    pub tri_surfaces: Vec<Arc<SurfaceInstance>>,
    pub vert_properties: Vec<f64>,
    pub stride: usize,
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
}

/// Identifies vertices incident to exactly two distinct evaluable surfaces (at least one smooth curved),
/// excluding `>= 3`-surface corner junctions, and records each seam vertex's 1-ring triangles.
fn extract_seam_vertices(raw: &RawManifoldMesh) -> BTreeMap<usize, SeamVertexInfo> {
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

    let mut map: BTreeMap<usize, SeamVertexInfo> = BTreeMap::new();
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
        map.insert(v, SeamVertexInfo { surf_a: Arc::clone(sa), surf_b: Arc::clone(sb), incident_tris: Vec::new() });
    }

    if map.is_empty() {
        return map;
    }
    for t in 0..raw.tri_surfaces.len() {
        for &vi in &raw.tri_verts[t * 3..t * 3 + 3] {
            if let Some(info) = map.get_mut(&(vi as usize)) {
                info.incident_tris.push(t);
            }
        }
    }
    map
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

/// Validates staged 1-ring triangles around a moved seam vertex against orientation inversion.
/// Regular triangles are validated against their own pre-projection normal and area floor;
/// tiny chord slivers (`area0_sq <= sliver_sq`) are validated against the non-sliver sheet
/// reference normal on the same surface so un-tilting a chord sliver never triggers false rollback.
fn validate_staged_one_ring(old_pos: &[DVec3], new_pos: &[DVec3], tri_verts: &[u64], incident_tris: &[usize]) -> bool {
    let mut max_area_sq = 0.0_f64;
    for &t in incident_tris {
        let [a, b, c] = [tri_verts[t * 3] as usize, tri_verts[t * 3 + 1] as usize, tri_verts[t * 3 + 2] as usize];
        max_area_sq = max_area_sq.max((old_pos[b] - old_pos[a]).cross(old_pos[c] - old_pos[a]).length_squared());
    }
    let sliver_sq = (max_area_sq * seam::ONE_RING_SLIVER_AREA_SQ_RATIO).max(seam::ONE_RING_SLIVER_AREA_SQ_FLOOR);
    for &t in incident_tris {
        let [a, b, c] = [tri_verts[t * 3] as usize, tri_verts[t * 3 + 1] as usize, tri_verts[t * 3 + 2] as usize];
        let n0 = (old_pos[b] - old_pos[a]).cross(old_pos[c] - old_pos[a]);
        let area0_sq = n0.length_squared();
        if area0_sq <= sliver_sq {
            continue;
        }
        let n1 = (new_pos[b] - new_pos[a]).cross(new_pos[c] - new_pos[a]);
        let area1_sq = n1.length_squared();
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

/// Refines 2-surface seam vertices on a single Manifold output with deterministic fixed-point rollback.
pub(crate) fn reproject_single_mesh(raw: &mut RawManifoldMesh) -> usize {
    let seams = extract_seam_vertices(raw);
    if seams.is_empty() {
        return 0;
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
    loop {
        let mut changed = false;
        active.retain(|&v| {
            let ok = validate_staged_one_ring(&raw.positions, &staged, &raw.tri_verts, &seams[&v].incident_tris);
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
    active.len()
}

fn quantize_world(p: DVec3, inv_eps: f64) -> (i64, i64, i64) {
    ((p.x * inv_eps).round() as i64, (p.y * inv_eps).round() as i64, (p.z * inv_eps).round() as i64)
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

struct SplitMove {
    neg_v: Option<usize>,
    pos_vs: Vec<usize>,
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
        validate_staged_one_ring(&neg.positions, staged_neg, &neg.tri_verts, &seams_neg[&vn].incident_tris)
    });
    let pos_ok = mv
        .pos_vs
        .iter()
        .all(|&vp| validate_staged_one_ring(&pos.positions, staged_pos, &pos.tri_verts, &seams_pos[&vp].incident_tris));
    neg_ok && pos_ok
}

/// Refines shared boundary vertices across a paired `(negative, positive)` split result
/// using deterministic fixed-point atomic transactions matched by `(quantized_pos, support_id_pair)`
/// so both halves receive bit-identical boundary coordinates (zero crack).
pub(crate) fn reproject_split_pair(neg: &mut RawManifoldMesh, pos: &mut RawManifoldMesh) -> usize {
    let seams_neg = extract_seam_vertices(neg);
    let seams_pos = extract_seam_vertices(pos);
    if seams_neg.is_empty() && seams_pos.is_empty() {
        return 0;
    }
    let (origin, diag) = combined_bounds(&neg.positions, &pos.positions);
    let inv_eps = WorldTolerance::from_scale(diag, &crate::TuningSpec::default()).weld_eps.recip();

    type SeamKey = ((i64, i64, i64), (SurfaceId, SurfaceId));
    let mut pos_by_key: HashMap<SeamKey, Vec<usize>> = HashMap::new();
    for (&v, info) in &seams_pos {
        let key = (quantize_world(pos.positions[v] - origin, inv_eps), info.support_pair());
        pos_by_key.entry(key).or_default().push(v);
    }

    let mut staged_neg = neg.positions.clone();
    let mut staged_pos = pos.positions.clone();
    let mut active_moves: Vec<SplitMove> = Vec::new();
    let mut handled_pos: HashMap<usize, bool> = HashMap::new();

    for (&vn, info_n) in &seams_neg {
        let old_n = neg.positions[vn];
        let max_disp =
            seam_max_disp(&info_n.surf_a, &info_n.surf_b, &neg.positions, &neg.tri_verts, &info_n.incident_tris);
        let Some(np) = project_to_surface_pair(old_n, &info_n.surf_a, &info_n.surf_b, max_disp) else {
            continue;
        };
        let key = (quantize_world(old_n - origin, inv_eps), info_n.support_pair());
        let partners = pos_by_key.get(&key).cloned().unwrap_or_default();
        staged_neg[vn] = np;
        for &vp in &partners {
            staged_pos[vp] = np;
            handled_pos.insert(vp, true);
        }
        active_moves.push(SplitMove { neg_v: Some(vn), pos_vs: partners });
    }

    for (&vp, info_p) in &seams_pos {
        if handled_pos.contains_key(&vp) {
            continue;
        }
        let max_disp =
            seam_max_disp(&info_p.surf_a, &info_p.surf_b, &pos.positions, &pos.tri_verts, &info_p.incident_tris);
        if let Some(np) = project_to_surface_pair(pos.positions[vp], &info_p.surf_a, &info_p.surf_b, max_disp) {
            staged_pos[vp] = np;
            active_moves.push(SplitMove { neg_v: None, pos_vs: vec![vp] });
        }
    }

    loop {
        let mut changed = false;
        active_moves.retain(|mv| {
            let ok = validate_split_move(mv, neg, pos, &staged_neg, &staged_pos, &seams_neg, &seams_pos);
            if !ok {
                if let Some(vn) = mv.neg_v {
                    staged_neg[vn] = neg.positions[vn];
                }
                for &vp in &mv.pos_vs {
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

    neg.positions = staged_neg;
    pos.positions = staged_pos;
    active_moves.len()
}
