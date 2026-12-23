use crate::hlr::{build_edge_tile_grid, build_occluder_bvh, EdgeTileGrid};
use crate::{CameraSpec, Scene3D, TriMesh3D, TuningSpec};
use parry3d_f64::shape::TriMesh as ParryTriMesh;

/// Visibility data for one camera, viewport and set of occluders.
pub struct VisibilityContext {
    pub(super) bvh: Option<(ParryTriMesh, f64)>,
    pub(super) grid: EdgeTileGrid,
    grids: Vec<super::grid_hit::GridRange>,
    pub(crate) camera: CameraSpec,
    pub(crate) viewport_pt: (f64, f64),
    pub(crate) tuning: TuningSpec,
}

impl VisibilityContext {
    /// Build once and reuse for all curves and markers in the same view.
    pub fn build(meshes: &[&TriMesh3D], camera: CameraSpec, viewport_pt: (f64, f64), tuning: TuningSpec) -> Self {
        Self {
            grids: super::grid_hit::ranges(meshes),
            bvh: build_occluder_bvh(meshes),
            grid: build_edge_tile_grid(meshes, &camera, viewport_pt),
            camera,
            viewport_pt,
            tuning,
        }
    }

    pub(crate) fn for_scene(scene: &Scene3D, meshes: &[&TriMesh3D], viewport_pt: (f64, f64)) -> Self {
        if !scene.curves.is_empty() {
            return Self::build(meshes, scene.camera, viewport_pt, scene.tuning);
        }
        // Markers need ray tests but never query projected edge intersections.
        let depth_test = scene.markers_3d.iter().any(|m| m.depth_test);
        Self {
            grids: if depth_test { super::grid_hit::ranges(meshes) } else { Vec::new() },
            bvh: depth_test.then(|| build_occluder_bvh(meshes)).flatten(),
            grid: EdgeTileGrid::new(1., 1., 1, 1),
            camera: scene.camera,
            viewport_pt,
            tuning: scene.tuning,
        }
    }

    // Match the HLR ray origin when selecting the first foreground paint layer.
    pub(crate) fn ray_origin(&self, p: glam::DVec3) -> glam::DVec3 {
        let Some((_, scale)) = &self.bvh else { return p };
        p + self.camera.view_dir_from(p) * crate::WorldTolerance::from_scale(*scale, &self.tuning).hlr_ray_bias
    }

    pub fn point_visible(&self, p: glam::DVec3) -> bool {
        crate::hlr::is_midpoint_visible(p, self.bvh.as_ref(), &self.camera, &self.tuning, &self.grids)
    }
}
