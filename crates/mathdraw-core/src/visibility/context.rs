use crate::camera::CameraSpec;
use crate::hlr::{build_edge_tile_grid_pub, build_occluder_bvh_pub, EdgeTileGrid};
use crate::mesh::TriMesh3D;
use crate::types::TuningSpec;
use parry3d_f64::shape::TriMesh as ParryTriMesh;

/// Shared visibility acceleration structure built once per render_2d pass.
pub struct VisibilityContext {
    pub all_bvh: Option<(ParryTriMesh, f64)>,
    pub all_grid: EdgeTileGrid,
    pub opaque_bvh: Option<(ParryTriMesh, f64)>,
    pub opaque_grid: EdgeTileGrid,
    pub camera: CameraSpec,
    pub viewport_pt: (f64, f64),
    pub tuning: TuningSpec,
}

impl VisibilityContext {
    pub fn build(
        all_meshes: &[&TriMesh3D],
        opaque_meshes: &[&TriMesh3D],
        camera: CameraSpec,
        viewport_pt: (f64, f64),
        tuning: TuningSpec,
    ) -> Self {
        let all_bvh = build_occluder_bvh_pub(all_meshes);
        let all_grid = build_edge_tile_grid_pub(all_meshes, &camera, viewport_pt);
        let opaque_bvh = build_occluder_bvh_pub(opaque_meshes);
        let opaque_grid = build_edge_tile_grid_pub(opaque_meshes, &camera, viewport_pt);
        Self {
            all_bvh,
            all_grid,
            opaque_bvh,
            opaque_grid,
            camera,
            viewport_pt,
            tuning,
        }
    }
}
