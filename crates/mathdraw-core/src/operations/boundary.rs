//! Semantic boundary extraction, 1-ring validation, and paired split-seam transactions.

use std::collections::HashMap;
use std::sync::Arc;

use glam::DVec3;

use crate::operations::intersection::project_to_surface_pair;
use crate::surface::{SurfaceInstance, SurfaceKind};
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

/// Identifies vertices incident to exactly two distinct evaluable surfaces (at least one smooth curved),
/// excluding `>= 3`-surface corner junctions, and records each seam vertex's 1-ring triangles.
fn extract_seam_vertices(raw: &RawManifoldMesh) -> HashMap<usize, SeamVertexInfo> {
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

    let mut map: HashMap<usize, SeamVertexInfo> = HashMap::new();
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

fn seam_max_disp(sa: &SurfaceInstance, sb: &SurfaceInstance) -> f64 {
    let scale = match (sa.characteristic_scale(), sb.characteristic_scale()) {
        (Some(a), Some(b)) => a.min(b),
        (Some(a), None) | (None, Some(a)) => a,
        (None, None) => 1.0,
    };
    0.08 * scale
}

/// Validates staged 1-ring triangles around a moved seam vertex against orientation inversion.
/// Tiny boundary slivers (`area < 1e-4 * max_ring_area`) are exempt from angle rejection so
/// seam reprojection can cleanly un-tilt sliver facets without causing false rollbacks.
fn validate_staged_one_ring(old_pos: &[DVec3], new_pos: &[DVec3], tri_verts: &[u64], incident_tris: &[usize]) -> bool {
    let mut max_area_sq = 0.0_f64;
    for &t in incident_tris {
        let [a, b, c] = [tri_verts[t * 3] as usize, tri_verts[t * 3 + 1] as usize, tri_verts[t * 3 + 2] as usize];
        let n0 = (old_pos[b] - old_pos[a]).cross(old_pos[c] - old_pos[a]);
        max_area_sq = max_area_sq.max(n0.length_squared());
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

/// Refines 2-surface seam vertices on a single Manifold output with staged 1-ring rollback protection.
pub(crate) fn reproject_single_mesh(raw: &mut RawManifoldMesh) -> usize {
    let seams = extract_seam_vertices(raw);
    if seams.is_empty() {
        return 0;
    }
    let mut staged = raw.positions.clone();
    let mut proposed = Vec::new();
    for (&v, info) in &seams {
        let max_disp = seam_max_disp(&info.surf_a, &info.surf_b);
        if let Some(np) = project_to_surface_pair(raw.positions[v], &info.surf_a, &info.surf_b, max_disp) {
            staged[v] = np;
            proposed.push(v);
        }
    }
    let mut moved = 0usize;
    for v in proposed {
        if validate_staged_one_ring(&raw.positions, &staged, &raw.tri_verts, &seams[&v].incident_tris) {
            moved += 1;
        } else {
            staged[v] = raw.positions[v];
        }
    }
    raw.positions = staged;
    moved
}

fn quantize_world(p: DVec3, inv_eps: f64) -> (i64, i64, i64) {
    ((p.x * inv_eps).round() as i64, (p.y * inv_eps).round() as i64, (p.z * inv_eps).round() as i64)
}

fn mesh_diag(positions: &[DVec3]) -> f64 {
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    for &p in positions {
        lo = lo.min(p);
        hi = hi.max(p);
    }
    if lo.is_finite() && hi.is_finite() {
        (hi - lo).length().max(1.0)
    } else {
        1.0
    }
}

/// Refines shared boundary vertices across a paired `(negative, positive)` split result
/// as a single staged atomic transaction per quantized seam position so both halves receive
/// bit-identical boundary coordinates (zero crack), rolling back both halves on any 1-ring failure.
pub(crate) fn reproject_split_pair(neg: &mut RawManifoldMesh, pos: &mut RawManifoldMesh) -> usize {
    let seams_neg = extract_seam_vertices(neg);
    let seams_pos = extract_seam_vertices(pos);
    if seams_neg.is_empty() && seams_pos.is_empty() {
        return 0;
    }
    let diag = mesh_diag(&neg.positions).max(mesh_diag(&pos.positions));
    let inv_eps = WorldTolerance::from_scale(diag, &crate::TuningSpec::default()).weld_eps.recip();

    let mut pos_by_key: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for &v in seams_pos.keys() {
        pos_by_key.entry(quantize_world(pos.positions[v], inv_eps)).or_default().push(v);
    }

    let mut staged_neg = neg.positions.clone();
    let mut staged_pos = pos.positions.clone();
    let mut paired_moves: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut handled_pos: HashMap<usize, bool> = HashMap::new();

    for (&vn, info_n) in &seams_neg {
        let old_n = neg.positions[vn];
        let max_disp = seam_max_disp(&info_n.surf_a, &info_n.surf_b);
        let Some(np) = project_to_surface_pair(old_n, &info_n.surf_a, &info_n.surf_b, max_disp) else {
            continue;
        };
        staged_neg[vn] = np;
        let partners = pos_by_key.get(&quantize_world(old_n, inv_eps)).cloned().unwrap_or_default();
        for &vp in &partners {
            staged_pos[vp] = np;
            handled_pos.insert(vp, true);
        }
        paired_moves.push((vn, partners));
    }

    let mut moved = 0usize;
    for (vn, partners) in paired_moves {
        let neg_ok =
            validate_staged_one_ring(&neg.positions, &staged_neg, &neg.tri_verts, &seams_neg[&vn].incident_tris);
        let pos_ok = partners.iter().all(|&vp| {
            validate_staged_one_ring(&pos.positions, &staged_pos, &pos.tri_verts, &seams_pos[&vp].incident_tris)
        });
        if neg_ok && pos_ok {
            moved += 1;
        } else {
            staged_neg[vn] = neg.positions[vn];
            for &vp in &partners {
                staged_pos[vp] = pos.positions[vp];
            }
        }
    }

    for (&vp, info_p) in &seams_pos {
        if handled_pos.contains_key(&vp) {
            continue;
        }
        let max_disp = seam_max_disp(&info_p.surf_a, &info_p.surf_b);
        if let Some(np) = project_to_surface_pair(pos.positions[vp], &info_p.surf_a, &info_p.surf_b, max_disp) {
            staged_pos[vp] = np;
            if validate_staged_one_ring(&pos.positions, &staged_pos, &pos.tri_verts, &info_p.incident_tris) {
                moved += 1;
            } else {
                staged_pos[vp] = pos.positions[vp];
            }
        }
    }

    neg.positions = staged_neg;
    pos.positions = staged_pos;
    moved
}
