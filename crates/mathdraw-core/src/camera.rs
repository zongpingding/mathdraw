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
    if dir.dot(DVec3::Z).abs() > 0.995 {
        DVec3::Y
    } else {
        DVec3::Z
    }
}

impl CameraSpec {
    pub fn perspective(eye: DVec3, target: DVec3, fov_y_deg: f64) -> Self {
        Self::perspective_with_clip(eye, target, fov_y_deg, 0.1, 200.0)
    }

    pub fn perspective_with_clip(
        eye: DVec3,
        target: DVec3,
        fov_y_deg: f64,
        near: f64,
        far: f64,
    ) -> Self {
        let n = near.max(1e-6);
        let f = far.max(n + 1e-3);
        Self {
            eye,
            target,
            up: safe_up_vector(eye, target),
            projection: Projection::Perspective {
                fov_y_deg,
                near: n,
                far: f,
            },
        }
    }

    pub fn orthographic(eye: DVec3, target: DVec3, half_height: f64) -> Self {
        Self::orthographic_with_clip(eye, target, half_height, -200.0, 200.0)
    }

    pub fn orthographic_with_clip(
        eye: DVec3,
        target: DVec3,
        half_height: f64,
        near: f64,
        far: f64,
    ) -> Self {
        let f = if far > near + 1e-3 { far } else { near + 1.0 };
        Self {
            eye,
            target,
            up: safe_up_vector(eye, target),
            projection: Projection::Orthographic {
                half_height: half_height.max(1e-3),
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
            Projection::Perspective {
                fov_y_deg,
                near,
                far,
            } => DMat4::perspective_rh(fov_y_deg.to_radians(), aspect, near, far),
            Projection::Orthographic {
                half_height,
                near,
                far,
            } => {
                let half_w = half_height * aspect;
                DMat4::orthographic_rh(-half_w, half_w, -half_height, half_height, near, far)
            }
        }
    }

    fn near_plane(&self) -> f64 {
        match self.projection {
            Projection::Perspective { near, .. } | Projection::Orthographic { near, .. } => near,
        }
    }

    /// Projects a 3D world point into PDF physical pt coordinates (bottom-left origin)
    /// and returns camera-space depth z_cam (larger is farther).
    /// Returns None if the point lies behind the near clipping plane.
    pub fn project_point(&self, world_p: DVec3, viewport_pt: (f64, f64)) -> Option<(DVec2, f64)> {
        let (w, h) = viewport_pt;
        let cam_p = self.view_matrix().transform_point3(world_p);
        let z_cam = -cam_p.z;
        if z_cam <= self.near_plane() {
            return None;
        }

        let clip = self.proj_matrix(w / h) * DVec4::new(cam_p.x, cam_p.y, cam_p.z, 1.0);
        if clip.w.abs() < 1e-12 {
            return None;
        }

        let sx = (clip.x / clip.w * 0.5 + 0.5) * w;
        let sy = (clip.y / clip.w * 0.5 + 0.5) * h;
        Some((DVec2::new(sx, sy), z_cam))
    }

    /// Returns the unit view direction vector pointing from world_p toward the camera.
    pub fn view_dir_from(&self, world_p: DVec3) -> DVec3 {
        match self.projection {
            Projection::Perspective { .. } => (self.eye - world_p).normalize_or_zero(),
            Projection::Orthographic { .. } => (self.eye - self.target).normalize_or_zero(),
        }
    }
}
