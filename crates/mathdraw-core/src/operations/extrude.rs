//! Vertical extrusion of regularized 2D regions into watertight or open 3D meshes.

use crate::geometry::tolerance::WorldTolerance;
use crate::geometry::topology::TopologyMap;
use crate::operations::region2::{check_mesh_budget, Region2Data};
use crate::{ExtrudeSpec, TriMesh3D};

/// Extrudes every component of a `Region2Data` vertically along `+Z` into a unified `TriMesh3D`.
/// Validates `spec` even when `region` is empty; an empty `Region2Data` with a valid spec returns
/// an empty `TriMesh3D`.
pub fn mesh_extrude(region: &Region2Data, spec: ExtrudeSpec) -> Result<TriMesh3D, String> {
    if !spec.height.is_finite() || spec.height < WorldTolerance::EXTRUDE_HEIGHT_MIN || spec.v_segs == 0 {
        return Err("expected positive extrusion height and subdivisions".into());
    }
    let mut mesh = TriMesh3D::new();
    let mut topo = Vec::new();
    let mut next_topo = 0u32;
    for comp in &region.components {
        let part = comp.mesh_extrude(spec)?;
        let base = mesh.vertices.len();
        let total = base.checked_add(part.vertices.len()).ok_or("extrusion vertex count overflow")?;
        check_mesh_budget(total)?;
        let part_tcount = part.topology.topo_count(part.vertices.len()) as u32;
        for vi in 0..part.vertices.len() {
            topo.push(part.topology_id(vi) + next_topo);
        }
        next_topo = next_topo.checked_add(part_tcount).ok_or("extrusion topology count overflow")?;
        mesh.vertices.extend(part.vertices);
        mesh.indices.extend(part.indices.into_iter().map(|f| f.map(|i| i + base)));
    }
    if !topo.is_empty() {
        mesh.topology = TopologyMap::Indexed(topo);
    }
    Ok(mesh)
}
