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
    // Match the HLR ray origin when selecting the first foreground paint layer.
    pub(crate) fn ray_origin(&self, p: glam::DVec3) -> glam::DVec3 {
        let Some((_, scale)) = &self.all_bvh else { return p };
        p + self.camera.view_dir_from(p) * crate::WorldTolerance::from_scale(*scale, &self.tuning).hlr_ray_bias
    }

    pub fn point_visible(&self, p: glam::DVec3) -> bool {
        crate::hlr::is_midpoint_visible(p, self.all_bvh.as_ref(), &self.camera, &self.tuning)
    }

    pub(crate) fn for_scene(scene: &crate::Scene3D, meshes: &[&TriMesh3D], viewport: (f64, f64)) -> Self {
        let curves = !scene.curves.is_empty();
        let need_bvh = curves || scene.markers_3d.iter().any(|m| m.depth_test);
        let grid = |enabled| {
            if enabled {
                build_edge_tile_grid_pub(meshes, &scene.camera, viewport)
            } else {
                EdgeTileGrid::new(1., 1., 1, 1)
            }
        };
        Self {
            all_bvh: need_bvh.then(|| build_occluder_bvh_pub(meshes)).flatten(),
            all_grid: grid(curves),
            opaque_bvh: None,
            opaque_grid: grid(false),
            camera: scene.camera,
            viewport_pt: viewport,
            tuning: scene.tuning,
        }
    }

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
        Self { all_bvh, all_grid, opaque_bvh, opaque_grid, camera, viewport_pt, tuning }
    }
}
