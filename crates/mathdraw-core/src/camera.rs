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

impl CameraSpec {
    pub fn perspective(eye: DVec3, target: DVec3, fov_y_deg: f64) -> Self {
        Self {
            eye,
            target,
            up: DVec3::Z,
            projection: Projection::Perspective {
                fov_y_deg,
                near: 0.1,
                far: 200.0,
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

    /// 将 3D 世界点投影到 PDF 物理 pt 坐标（左下角为 (0, 0)），并返回正深度 z_cam（越大越远）。
    /// 若点落在近裁剪面之后，返回 None（Near-Plane Clipping 保护）。
    pub fn project_point(&self, world_p: DVec3, viewport_pt: (f64, f64)) -> Option<(DVec2, f64)> {
        let (w, h) = viewport_pt;
        let view = self.view_matrix();
        let cam_p = view.transform_point3(world_p);
        let z_cam = -cam_p.z; // 右手坐标系相机朝 -Z 看

        let near = match self.projection {
            Projection::Perspective { near, .. } | Projection::Orthographic { near, .. } => near,
        };
        if z_cam <= near {
            return None;
        }

        let proj = self.proj_matrix(w / h);
        let clip = proj * DVec4::new(cam_p.x, cam_p.y, cam_p.z, 1.0);
        if clip.w.abs() < 1e-12 {
            return None;
        }
        let ndc_x = clip.x / clip.w;
        let ndc_y = clip.y / clip.w;

        let sx = (ndc_x * 0.5 + 0.5) * w;
        let sy = (ndc_y * 0.5 + 0.5) * h;
        Some((DVec2::new(sx, sy), z_cam))
    }

    /// 返回从世界点指向相机的单位视线方向
    pub fn view_dir_from(&self, world_p: DVec3) -> DVec3 {
        match self.projection {
            Projection::Perspective { .. } => (self.eye - world_p).normalize_or_zero(),
            Projection::Orthographic { .. } => (self.eye - self.target).normalize_or_zero(),
        }
    }
}
