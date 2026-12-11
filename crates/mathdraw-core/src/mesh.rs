use std::f64::consts::PI;

use glam::{DVec2, DVec3};

use crate::types::{ParametricHost, PeriodicRange};

#[derive(Clone, Copy, Debug)]
pub struct MeshVertex {
    pub pos: DVec3,
    pub normal: DVec3,
    pub uv: DVec2,
}

#[derive(Clone, Debug)]
pub struct TriMesh3D {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<[usize; 3]>,
    pub host: Option<ParametricHost>,
}

#[derive(Clone, Copy, Debug)]
pub struct CylinderSpec {
    pub center: DVec3,
    pub radius: f64,
    pub z_min: f64,
    pub z_max: f64,
    pub u_segs: usize,
    pub v_segs: usize,
    pub capped: bool,
}

impl TriMesh3D {
    pub fn new() -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
            host: None,
        }
    }

    /// 生成参数圆柱网格，携带解析法向、(u, v) 参数坐标与 ParametricHost 周期元数据
    pub fn cylinder(spec: CylinderSpec, host_id: u64) -> Self {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();

        let u_segs = spec.u_segs.max(8);
        let v_segs = spec.v_segs.max(1);

        // 侧面顶点：u in [-PI, PI], v in [z_min, z_max]
        for iv in 0..=v_segs {
            let tv = iv as f64 / v_segs as f64;
            let z = spec.z_min + tv * (spec.z_max - spec.z_min);
            for iu in 0..=u_segs {
                let tu = iu as f64 / u_segs as f64;
                let u = -PI + tu * (2.0 * PI);
                let (su, cu) = u.sin_cos();
                let pos = DVec3::new(
                    spec.center.x + spec.radius * cu,
                    spec.center.y + spec.radius * su,
                    spec.center.z + z,
                );
                let normal = DVec3::new(cu, su, 0.0);
                vertices.push(MeshVertex {
                    pos,
                    normal,
                    uv: DVec2::new(u, z),
                });
            }
        }

        let stride = u_segs + 1;
        for iv in 0..v_segs {
            for iu in 0..u_segs {
                let a = iv * stride + iu;
                let b = a + 1;
                let c = a + stride;
                let d = c + 1;
                // 外向 CCW 绕序
                indices.push([a, b, d]);
                indices.push([a, d, c]);
            }
        }

        if spec.capped {
            // 底部封盖（法向 -Z）
            let bot_center_idx = vertices.len();
            vertices.push(MeshVertex {
                pos: DVec3::new(spec.center.x, spec.center.y, spec.center.z + spec.z_min),
                normal: -DVec3::Z,
                uv: DVec2::new(0.0, spec.z_min),
            });
            let bot_ring_start = vertices.len();
            for iu in 0..u_segs {
                let u = -PI + (iu as f64 / u_segs as f64) * (2.0 * PI);
                let (su, cu) = u.sin_cos();
                vertices.push(MeshVertex {
                    pos: DVec3::new(
                        spec.center.x + spec.radius * cu,
                        spec.center.y + spec.radius * su,
                        spec.center.z + spec.z_min,
                    ),
                    normal: -DVec3::Z,
                    uv: DVec2::new(u, spec.z_min),
                });
            }
            for iu in 0..u_segs {
                let next = (iu + 1) % u_segs;
                indices.push([bot_center_idx, bot_ring_start + next, bot_ring_start + iu]);
            }

            // 顶部封盖（法向 +Z）
            let top_center_idx = vertices.len();
            vertices.push(MeshVertex {
                pos: DVec3::new(spec.center.x, spec.center.y, spec.center.z + spec.z_max),
                normal: DVec3::Z,
                uv: DVec2::new(0.0, spec.z_max),
            });
            let top_ring_start = vertices.len();
            for iu in 0..u_segs {
                let u = -PI + (iu as f64 / u_segs as f64) * (2.0 * PI);
                let (su, cu) = u.sin_cos();
                vertices.push(MeshVertex {
                    pos: DVec3::new(
                        spec.center.x + spec.radius * cu,
                        spec.center.y + spec.radius * su,
                        spec.center.z + spec.z_max,
                    ),
                    normal: DVec3::Z,
                    uv: DVec2::new(u, spec.z_max),
                });
            }
            for iu in 0..u_segs {
                let next = (iu + 1) % u_segs;
                indices.push([top_center_idx, top_ring_start + iu, top_ring_start + next]);
            }
        }

        let host = ParametricHost {
            host_id,
            center: [spec.center.x, spec.center.y, spec.center.z],
            radius: spec.radius,
            z_range: (spec.z_min, spec.z_max),
            u_periodic: Some(PeriodicRange { min: -PI, max: PI }),
            v_periodic: None,
            clip_planes: Vec::new(),
        };

        Self {
            vertices,
            indices,
            host: Some(host),
        }
    }

    pub fn translate(&self, delta: DVec3) -> Self {
        let vertices = self
            .vertices
            .iter()
            .map(|v| MeshVertex {
                pos: v.pos + delta,
                normal: v.normal,
                uv: v.uv,
            })
            .collect();

        let host = self.host.as_ref().map(|h| {
            let mut nh = h.clone();
            nh.center = [
                h.center[0] + delta.x,
                h.center[1] + delta.y,
                h.center[2] + delta.z,
            ];
            for p in &mut nh.clip_planes {
                // a(x - dx) + b(y - dy) + c(z - dz) + d = ax + by + cz + (d - a*dx - b*dy - c*dz)
                p[3] -= p[0] * delta.x + p[1] * delta.y + p[2] * delta.z;
            }
            nh
        });

        Self {
            vertices,
            indices: self.indices.clone(),
            host,
        }
    }
}

impl Default for TriMesh3D {
    fn default() -> Self {
        Self::new()
    }
}
