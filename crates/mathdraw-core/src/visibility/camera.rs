use crate::tolerance::{angular, WorldTolerance};
use glam::{DMat4, DVec2, DVec3, DVec4};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Projection {
    Perspective { fov_y_deg: f64, near: f64, far: f64 },
    Orthographic { half_height: f64, near: f64, far: f64 },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct CameraSpec {
    pub eye: DVec3,
    pub target: DVec3,
    pub up: DVec3,
    pub projection: Projection,
}

fn safe_up_vector(eye: DVec3, target: DVec3) -> DVec3 {
    let dir = (eye - target).normalize_or_zero();
    if dir.dot(DVec3::Z).abs() > angular::SAFE_UP_COS_MAX {
        DVec3::Y
    } else {
        DVec3::Z
    }
}

impl CameraSpec {
    pub fn perspective(eye: DVec3, target: DVec3, fov_y_deg: f64) -> Self {
        Self::perspective_with_clip(eye, target, fov_y_deg, 0.1, 200.0)
    }

    pub fn perspective_with_clip(eye: DVec3, target: DVec3, fov_y_deg: f64, near: f64, far: f64) -> Self {
        let n = near.max(WorldTolerance::NEAR_PLANE_MIN);
        let f = far.max(n + WorldTolerance::CLIP_SPAN_MIN);
        Self {
            eye,
            target,
            up: safe_up_vector(eye, target),
            projection: Projection::Perspective { fov_y_deg, near: n, far: f },
        }
    }

    pub fn orthographic(eye: DVec3, target: DVec3, half_height: f64) -> Self {
        Self::orthographic_with_clip(eye, target, half_height, -200.0, 200.0)
    }

    pub fn orthographic_with_clip(eye: DVec3, target: DVec3, half_height: f64, near: f64, far: f64) -> Self {
        let f = if far > near + WorldTolerance::CLIP_SPAN_MIN { far } else { near + 1.0 };
        Self {
            eye,
            target,
            up: safe_up_vector(eye, target),
            projection: Projection::Orthographic {
                half_height: half_height.max(WorldTolerance::ORTHO_HALF_HEIGHT_MIN),
                near,
                far: f,
            },
        }
    }

    pub fn view_matrix(&self) -> DMat4 {
        DMat4::look_at_rh(self.eye, self.target, self.up)
    }

    pub fn proj_matrix(&self, aspect: f64) -> DMat4 {
        match self.projection {
            Projection::Perspective { fov_y_deg, near, far } => {
                DMat4::perspective_rh(fov_y_deg.to_radians(), aspect, near, far)
            }
            Projection::Orthographic { half_height, near, far } => {
                let half_w = half_height * aspect;
                DMat4::orthographic_rh(-half_w, half_w, -half_height, half_height, near, far)
            }
        }
    }

    pub fn near_plane(&self) -> f64 {
        match self.projection {
            Projection::Perspective { near, .. } | Projection::Orthographic { near, .. } => near,
        }
    }

    pub fn far_plane(&self) -> f64 {
        match self.projection {
            Projection::Perspective { far, .. } | Projection::Orthographic { far, .. } => far,
        }
    }

    pub fn is_orthographic(&self) -> bool {
        matches!(self.projection, Projection::Orthographic { .. })
    }

    pub fn camera_depth(&self, world_p: DVec3) -> f64 {
        -self.view_matrix().transform_point3(world_p).z
    }

    /// Clips a 3D world segment against the camera near and far planes.
    /// Returns clipped endpoints and their original [0, 1] interpolation parameters.
    pub fn clip_segment_near_far(&self, p0: DVec3, p1: DVec3) -> Option<(DVec3, DVec3, f64, f64)> {
        let vm = self.view_matrix();
        let z0 = -vm.transform_point3(p0).z;
        let z1 = -vm.transform_point3(p1).z;
        let dz = z1 - z0;
        let near = self.near_plane();
        let far = self.far_plane();

        let mut t_min = 0.0_f64;
        let mut t_max = 1.0_f64;

        if dz.abs() < WorldTolerance::CLIP_DEPTH_DELTA_MIN {
            if z0 < near || z0 > far {
                return None;
            }
        } else {
            let t_near = (near - z0) / dz;
            let t_far = (far - z0) / dz;
            if dz > 0.0 {
                t_min = t_min.max(t_near);
                t_max = t_max.min(t_far);
            } else {
                t_min = t_min.max(t_far);
                t_max = t_max.min(t_near);
            }
        }

        if t_min > t_max {
            return None;
        }
        Some((p0.lerp(p1, t_min), p0.lerp(p1, t_max), t_min, t_max))
    }

    /// Projects a 3D world point into PDF physical pt coordinates (bottom-left origin)
    /// and returns camera-space depth z_cam (larger is farther).
    /// Returns None if the point lies outside [near, far].
    pub fn project_point(&self, world_p: DVec3, viewport_pt: (f64, f64)) -> Option<(DVec2, f64)> {
        let (w, h) = viewport_pt;
        let cam_p = self.view_matrix().transform_point3(world_p);
        let z_cam = -cam_p.z;
        let err = 64. * f64::EPSILON * (world_p.abs().max_element() + self.eye.abs().max_element());
        if !cam_p.is_finite() || z_cam < self.near_plane() - err || z_cam > self.far_plane() + err {
            return None;
        }

        let clip = self.proj_matrix(w / h) * DVec4::new(cam_p.x, cam_p.y, cam_p.z, 1.0);
        if clip.w.abs() < WorldTolerance::PROJECTION_W_MIN {
            return None;
        }

        let sx = (clip.x / clip.w * 0.5 + 0.5) * w;
        let sy = (clip.y / clip.w * 0.5 + 0.5) * h;
        Some((DVec2::new(sx, sy), z_cam))
    }

    pub(crate) fn ray_limit(&self, p: DVec3) -> f64 {
        let d = self.camera_depth(p);
        if self.is_orthographic() {
            return (d - self.near_plane()).max(0.);
        }
        if d <= self.near_plane() {
            return 0.;
        }
        p.distance(self.eye) * (1. - self.near_plane() / d)
    }

    /// Emit clipped fan triangles with weights relative to the source triangle.
    pub(crate) fn clip_triangle(&self, points: [DVec3; 3], mut emit: impl FnMut([DVec3; 3])) {
        let z = DVec3::from_array(points.map(|x| self.camera_depth(x)));
        if !z.is_finite() || z.max_element() < self.near_plane() || z.min_element() > self.far_plane() {
            return;
        }
        if z.min_element() >= self.near_plane() && z.max_element() <= self.far_plane() {
            emit([DVec3::X, DVec3::Y, DVec3::Z]);
            return;
        }
        let mut weights = vec![DVec3::X, DVec3::Y, DVec3::Z];
        crate::geometry::clip::clip_weights(&mut weights, z - DVec3::splat(self.near_plane()));
        crate::geometry::clip::clip_weights(&mut weights, DVec3::splat(self.far_plane()) - z);
        for j in 2..weights.len() {
            emit([weights[0], weights[j - 1], weights[j]]);
        }
    }

    /// Returns the unit view direction vector pointing from world_p toward the camera.
    pub fn view_dir_from(&self, world_p: DVec3) -> DVec3 {
        match self.projection {
            Projection::Perspective { .. } => (self.eye - world_p).normalize_or_zero(),
            Projection::Orthographic { .. } => (self.eye - self.target).normalize_or_zero(),
        }
    }
}
