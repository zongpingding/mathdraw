use super::mesh::{MeshVertex, TriMesh3D};
use super::topology::TopologyMap;
use crate::tolerance::WorldTolerance;
use glam::{DVec2, DVec3};
use std::collections::HashMap;

/// Rebuild corner normals from the area-weighted triangles incident on each source ID.
/// Distinct IDs at coincident positions stay separate, including across UV seams.
pub(crate) fn compute_crease_normals(
    positions: &[DVec3],
    source_ids: &[u32],
    uvs: &[DVec2],
    tris: &[[usize; 3]],
    crease_angle_deg: f64,
) -> TriMesh3D {
    let cos_thresh = crease_angle_deg.clamp(0.0, 180.0).to_radians().cos();
    let mut face_normals = Vec::with_capacity(tris.len());
    let mut face_areas = Vec::with_capacity(tris.len());
    let mut buckets: HashMap<u32, Vec<usize>> = HashMap::new();

    for (fi, &[i0, i1, i2]) in tris.iter().enumerate() {
        let p0 = positions[i0];
        let p1 = positions[i1];
        let p2 = positions[i2];
        let cross = (p1 - p0).cross(p2 - p0);
        let area = cross.length();
        let fnrm = if area > WorldTolerance::FACE_DOUBLE_AREA_MIN { cross / area } else { DVec3::Z };
        face_normals.push(fnrm);
        face_areas.push(area.max(WorldTolerance::FACE_DOUBLE_AREA_MIN));
        for &idx in &[i0, i1, i2] {
            buckets.entry(source_ids[idx]).or_default().push(fi);
        }
    }

    let mut key_to_topo: HashMap<u32, u32> = HashMap::new();
    let mut topo_pos: Vec<DVec3> = Vec::new();
    let mut vertices = Vec::with_capacity(tris.len() * 3);
    let mut topo_ids = Vec::with_capacity(tris.len() * 3);
    let mut indices = Vec::with_capacity(tris.len());
    for (fi, &[i0, i1, i2]) in tris.iter().enumerate() {
        let fnrm = face_normals[fi];
        let base = vertices.len();
        for &idx in &[i0, i1, i2] {
            let pos = positions[idx];
            let key = source_ids[idx];
            let tid = *key_to_topo.entry(key).or_insert_with(|| {
                let id = topo_pos.len() as u32;
                topo_pos.push(pos);
                id
            });
            let canonical_pos = topo_pos[tid as usize];
            let acc: DVec3 = buckets
                .get(&key)
                .into_iter()
                .flatten()
                .copied()
                .filter(|&i| fnrm.dot(face_normals[i]) >= cos_thresh)
                .map(|i| face_normals[i] * face_areas[i])
                .sum();
            let n =
                if acc.length_squared() > WorldTolerance::WEIGHTED_NORMAL_LEN_SQ_MIN { acc.normalize() } else { fnrm };
            let uv = uvs.get(idx).copied().unwrap_or(DVec2::ZERO);
            vertices.push(MeshVertex { pos: canonical_pos, normal: n, uv });
            topo_ids.push(tid);
        }
        indices.push([base, base + 1, base + 2]);
    }

    TriMesh3D {
        grid_edges: None,
        vertices,
        indices,
        vertex_colors: None,
        surfaces: Vec::new(),
        face_sources: None,
        topology: TopologyMap::Indexed(topo_ids),
        edges: None,
    }
}
