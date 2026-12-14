use std::collections::HashMap;

use glam::{DVec2, DVec3};
use manifold_rust::linalg::Vec3 as MVec3;
use manifold_rust::manifold::Manifold;
use manifold_rust::types::{Error as MError, MeshGL64};
use serde::{Deserialize, Serialize};

use crate::lightcut::CutResult;
use crate::mesh::{MeshVertex, TriMesh3D};
use crate::types::{GeometrySolver, ParametricHost};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BoolOp {
    Union,
    Intersect,
    Difference,
}

fn quantize_pos(p: DVec3, s: f64) -> (i64, i64, i64) {
    ((p.x * s).round() as i64, (p.y * s).round() as i64, (p.z * s).round() as i64)
}

fn weld_vertices(mesh: &TriMesh3D) -> (Vec<DVec3>, Vec<[usize; 3]>, Vec<usize>) {
    let mut sources = Vec::new();
    let scale = crate::WorldTolerance::for_mesh(mesh).weld_eps.recip();
    let origin = mesh.vertices.first().map_or(DVec3::ZERO, |v| v.pos);
    let mut map: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut positions: Vec<DVec3> = Vec::new();
    let mut remap = Vec::with_capacity(mesh.vertices.len());

    for (i, v) in mesh.vertices.iter().enumerate() {
        let key = quantize_pos(v.pos - origin, scale);
        let idx = *map.entry(key).or_insert_with(|| {
            let id = positions.len();
            positions.push(v.pos);
            sources.push(i);
            id
        });
        remap.push(idx);
    }

    let mut tris = Vec::with_capacity(mesh.indices.len());
    for &[i0, i1, i2] in &mesh.indices {
        let (a, b, c) = (remap[i0], remap[i1], remap[i2]);
        if a != b && b != c && c != a {
            tris.push([a, b, c]);
        }
    }
    (positions, tris, sources)
}

// Every welded vertex needs one connected link, even when all edge counts are two.
fn connected_link(pairs: &[(usize, usize)]) -> bool {
    let Some(&(start, mut next)) = pairs.first() else { return true };
    // Index large fans such as the pole of a high-resolution cone.
    let mut links = HashMap::new();
    if pairs.len() > 16 {
        for &(a, b) in pairs {
            links.entry(a).or_insert_with(Vec::new).push(b);
            links.entry(b).or_insert_with(Vec::new).push(a);
        }
    }
    let mut prev = start;
    for length in 1..=pairs.len() {
        if next == start {
            return length == pairs.len();
        }
        let step = if let Some(neighbors) = links.get(&next) {
            neighbors.iter().copied().find(|&v| v != prev)
        } else {
            pairs.iter().find_map(|&(a, b)| {
                if a == next && b != prev {
                    Some(b)
                } else if b == next && a != prev {
                    Some(a)
                } else {
                    None
                }
            })
        };
        let Some(end) = step else {
            return false;
        };
        prev = next;
        next = end;
    }
    false
}

/// Require two faces per welded edge and one incident fan per vertex.
pub fn is_watertight_mesh(mesh: &TriMesh3D) -> bool {
    let (positions, tris, _) = weld_vertices(mesh);
    let mut links = vec![Vec::new(); positions.len()];
    if tris.len() < 4 {
        return false;
    }
    let mut edge_counts: HashMap<(usize, usize), u32> = HashMap::new();
    for &[a, b, c] in &tris {
        links[a].push((b, c));
        links[b].push((c, a));
        links[c].push((a, b));
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let key = if u < v { (u, v) } else { (v, u) };
            *edge_counts.entry(key).or_insert(0) += 1;
        }
    }
    !edge_counts.is_empty() && edge_counts.values().all(|&cnt| cnt == 2) && links.iter().all(|v| connected_link(v))
}

fn to_manifold(mesh: &TriMesh3D) -> Result<Manifold, String> {
    let (positions, tris, sources) = weld_vertices(mesh);
    let colors = mesh.vertex_colors.as_ref().filter(|c| c.len() == mesh.vertices.len());
    let stride = if colors.is_some() { 6 } else { 3 };
    let mut vert_properties = Vec::with_capacity(positions.len() * stride);
    for (p, i) in positions.into_iter().zip(sources) {
        vert_properties.extend(p.to_array());
        if let Some(c) = colors {
            vert_properties.extend(c[i].map(f64::from));
        }
    }
    let mut tri_verts = Vec::with_capacity(tris.len() * 3);
    for &[a, b, c] in &tris {
        tri_verts.push(a as u64);
        tri_verts.push(b as u64);
        tri_verts.push(c as u64);
    }

    let gl = MeshGL64 { num_prop: stride as _, vert_properties, tri_verts, ..MeshGL64::default() };
    let m = Manifold::from_mesh_gl64_robust(&gl);
    if m.status() != MError::NoError {
        return Err(format!("Manifold rejected input mesh: {:?}", m.status()));
    }
    Ok(m)
}

fn triangle_original_ids(gl: &MeshGL64) -> Vec<u32> {
    let n_tri = gl.num_tri();
    let mut out = vec![0u32; n_tri];
    for (run_idx, &orig_id) in gl.run_original_id.iter().enumerate() {
        let start = (gl.run_index.get(run_idx).copied().unwrap_or(0) / 3) as usize;
        let end_raw = gl.run_index.get(run_idx + 1).copied().unwrap_or((n_tri * 3) as u64);
        let end = (end_raw / 3) as usize;
        for slot in out.iter_mut().take(end.min(n_tri)).skip(start.min(n_tri)) {
            *slot = orig_id;
        }
    }
    out
}

fn assign_smooth_cluster(
    clusters: &mut Vec<(u32, DVec3, DVec3)>,
    orig_id: u32,
    fnrm: DVec3,
    area_n: DVec3,
    cos_thresh: f64,
) -> usize {
    for (idx, (c_orig, ref_n, sum_n)) in clusters.iter_mut().enumerate() {
        if *c_orig == orig_id && ref_n.dot(fnrm) >= cos_thresh {
            *sum_n += area_n;
            return idx;
        }
    }
    let idx = clusters.len();
    clusters.push((orig_id, fnrm, area_n));
    idx
}

fn from_manifold(m: &Manifold, host: Option<ParametricHost>, crease_angle_deg: f64) -> TriMesh3D {
    let gl = m.get_mesh_gl64(-1);
    let n_verts = gl.num_vert();
    let stride = gl.num_prop.max(3) as usize;
    let mut positions = Vec::with_capacity(n_verts);
    for i in 0..n_verts {
        let base = i * stride;
        positions.push(DVec3::new(
            gl.vert_properties[base],
            gl.vert_properties[base + 1],
            gl.vert_properties[base + 2],
        ));
    }

    // Split vertices across distinct source solids (orig_id) and sharp creases (> ~26 deg)
    // so Gouraud shading and silhouettes never bleed normals across boolean or plane-cut seams.
    let crease_cos = crease_angle_deg.clamp(0.0, 180.0).to_radians().cos();
    let orig_ids = triangle_original_ids(&gl);
    let mut raw_tris = Vec::with_capacity(gl.num_tri());
    let mut clusters: Vec<Vec<(u32, DVec3, DVec3)>> = vec![Vec::new(); n_verts];
    let mut tri_clusters = Vec::with_capacity(gl.num_tri());

    for (t, &orig_id) in orig_ids.iter().enumerate() {
        let a = gl.tri_verts[t * 3] as usize;
        let b = gl.tri_verts[t * 3 + 1] as usize;
        let c = gl.tri_verts[t * 3 + 2] as usize;
        if a >= n_verts || b >= n_verts || c >= n_verts {
            continue;
        }
        let area_n = (positions[b] - positions[a]).cross(positions[c] - positions[a]);
        let fnrm = area_n.normalize_or_zero();
        if fnrm.length_squared() < 0.25 {
            continue;
        }
        let ca = assign_smooth_cluster(&mut clusters[a], orig_id, fnrm, area_n, crease_cos);
        let cb = assign_smooth_cluster(&mut clusters[b], orig_id, fnrm, area_n, crease_cos);
        let cc = assign_smooth_cluster(&mut clusters[c], orig_id, fnrm, area_n, crease_cos);
        raw_tris.push([a, b, c]);
        tri_clusters.push([ca, cb, cc]);
    }

    let mut vertices = Vec::new();
    let mut colors = (stride >= 6).then(Vec::new);
    let mut base_offsets = vec![0usize; n_verts];
    for i in 0..n_verts {
        base_offsets[i] = vertices.len();
        for &(_, _, sum_n) in &clusters[i] {
            if let Some(c) = &mut colors {
                c.push([3, 4, 5].map(|j| gl.vert_properties[i * stride + j] as f32));
            }
            vertices.push(MeshVertex { pos: positions[i], normal: sum_n.normalize_or_zero(), uv: DVec2::ZERO });
        }
    }

    let indices = raw_tris
        .into_iter()
        .zip(tri_clusters)
        .map(|([a, b, c], [ca, cb, cc])| [base_offsets[a] + ca, base_offsets[b] + cb, base_offsets[c] + cc])
        .collect();

    TriMesh3D { vertices, indices, vertex_colors: colors, host }
}

/// Performs a watertight 3D boolean operation using Manifold with transparent solver routing.
pub fn boolean_meshes(op: BoolOp, a: &TriMesh3D, b: &TriMesh3D, solver: GeometrySolver) -> Result<TriMesh3D, String> {
    boolean_meshes_with_crease(op, a, b, solver, 32.0)
}

/// Runs a 3D boolean operation with a configurable crease angle threshold (degrees) for vertex normals.
pub fn boolean_meshes_with_crease(
    op: BoolOp,
    a: &TriMesh3D,
    b: &TriMesh3D,
    solver: GeometrySolver,
    crease_angle_deg: f64,
) -> Result<TriMesh3D, String> {
    if solver == GeometrySolver::Cgal {
        return Err("SOLVER_UNAVAILABLE: CGAL backend is reserved as an optional plugin in Phase 3".to_string());
    }
    if solver == GeometrySolver::LightCut {
        return Err("SOLVER_INCOMPATIBLE: LightCut only supports plane cuts; use Auto or Manifold".to_string());
    }
    if !is_watertight_mesh(a) || !is_watertight_mesh(b) {
        return Err("SOLVER_INCOMPATIBLE: Manifold boolean requires closed watertight meshes".to_string());
    }

    let ma = to_manifold(a)?;
    let mb = to_manifold(b)?;
    let result = match op {
        BoolOp::Union => ma.union(&mb),
        BoolOp::Intersect => ma.intersection(&mb),
        BoolOp::Difference => ma.difference(&mb),
    };
    if result.status() != MError::NoError {
        return Err(format!("Manifold boolean failed: {:?}", result.status()));
    }
    let host = match (&a.host, &b.host) {
        (Some(x), Some(y)) if x.host_id == y.host_id && x.clip_planes == y.clip_planes => Some(x.clone()),
        _ => None,
    };
    Ok(from_manifold(&result, host, crease_angle_deg))
}

/// Splits a watertight mesh by plane n.x + d = 0 using Manifold::split_by_plane.
pub fn split_by_plane_manifold(mesh: &TriMesh3D, plane: [f64; 4]) -> Result<CutResult, String> {
    if !is_watertight_mesh(mesh) {
        return Err("SOLVER_INCOMPATIBLE: Manifold split_by_plane requires a closed watertight mesh".to_string());
    }
    let p = crate::geometry::clip::normalized_plane(plane).ok_or("INVALID_PLANE")?;
    let m = to_manifold(mesh)?;
    let (upper_m, lower_m) = m.split_by_plane(MVec3::new(p[0], p[1], p[2]), -p[3]);
    if upper_m.status() != MError::NoError || lower_m.status() != MError::NoError {
        return Err("Manifold split failed".into());
    }
    let mut lower = from_manifold(&lower_m, None, 32.);
    let mut upper = from_manifold(&upper_m, None, 32.);
    crate::lightcut::set_cut_hosts(mesh, p, &mut lower, &mut upper);
    Ok(CutResult { lower, upper })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{CylinderSpec, SphereSpec};

    #[test]
    fn manifold_boolean_difference_produces_watertight_mesh() {
        let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.5, u_segs: 24, v_segs: 16 });
        let cyl = TriMesh3D::cylinder(
            CylinderSpec {
                center: DVec3::new(0.6, 0.0, 0.0),
                radius: 0.7,
                z_min: -2.0,
                z_max: 2.0,
                u_segs: 24,
                v_segs: 6,
                capped: true,
            },
            7,
        );
        let diff = boolean_meshes(BoolOp::Difference, &sph, &cyl, GeometrySolver::Manifold)
            .expect("manifold difference should succeed");
        assert!(diff.indices.len() > 20);
        assert!(is_watertight_mesh(&diff));
    }

    #[test]
    fn cgal_solver_returns_structured_unavailable_error() {
        let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.0, u_segs: 16, v_segs: 10 });
        let err = boolean_meshes(BoolOp::Union, &sph, &sph, GeometrySolver::Cgal)
            .expect_err("CGAL must return unavailable error");
        assert!(err.contains("SOLVER_UNAVAILABLE"));
    }
}
