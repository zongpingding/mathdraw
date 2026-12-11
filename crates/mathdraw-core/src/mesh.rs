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

#[derive(Clone, Copy, Debug)]
pub struct SphereSpec {
    pub center: DVec3,
    pub radius: f64,
    pub u_segs: usize,
    pub v_segs: usize,
}

fn append_cylinder_wall(
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<[usize; 3]>,
    spec: CylinderSpec,
    u_segs: usize,
    v_segs: usize,
) {
    for iv in 0..=v_segs {
        let z = spec.z_min + (iv as f64 / v_segs as f64) * (spec.z_max - spec.z_min);
        for iu in 0..=u_segs {
            let u = -PI + (iu as f64 / u_segs as f64) * (2.0 * PI);
            let (su, cu) = u.sin_cos();
            let pos = DVec3::new(
                spec.center.x + spec.radius * cu,
                spec.center.y + spec.radius * su,
                spec.center.z + z,
            );
            vertices.push(MeshVertex {
                pos,
                normal: DVec3::new(cu, su, 0.0),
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
            indices.push([a, b, d]);
            indices.push([a, d, c]);
        }
    }
}

fn append_cylinder_cap(
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<[usize; 3]>,
    spec: CylinderSpec,
    u_segs: usize,
    z_local: f64,
    is_top: bool,
) {
    let normal = if is_top { DVec3::Z } else { -DVec3::Z };
    let center_idx = vertices.len();
    vertices.push(MeshVertex {
        pos: DVec3::new(spec.center.x, spec.center.y, spec.center.z + z_local),
        normal,
        uv: DVec2::new(0.0, z_local),
    });

    let ring_start = vertices.len();
    for iu in 0..u_segs {
        let u = -PI + (iu as f64 / u_segs as f64) * (2.0 * PI);
        let (su, cu) = u.sin_cos();
        vertices.push(MeshVertex {
            pos: DVec3::new(
                spec.center.x + spec.radius * cu,
                spec.center.y + spec.radius * su,
                spec.center.z + z_local,
            ),
            normal,
            uv: DVec2::new(u, z_local),
        });
    }

    for iu in 0..u_segs {
        let next = (iu + 1) % u_segs;
        let tri = if is_top {
            [center_idx, ring_start + iu, ring_start + next]
        } else {
            [center_idx, ring_start + next, ring_start + iu]
        };
        indices.push(tri);
    }
}

fn append_sphere_grid(
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<[usize; 3]>,
    spec: SphereSpec,
    u_segs: usize,
    v_segs: usize,
) {
    for iv in 0..=v_segs {
        let phi = (iv as f64 / v_segs as f64) * PI;
        let (sp, cp) = phi.sin_cos();
        for iu in 0..=u_segs {
            let theta = -PI + (iu as f64 / u_segs as f64) * (2.0 * PI);
            let (st, ct) = theta.sin_cos();
            let n = DVec3::new(sp * ct, sp * st, cp);
            vertices.push(MeshVertex {
                pos: spec.center + n * spec.radius,
                normal: n,
                uv: DVec2::new(theta, phi),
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
            if iv > 0 {
                indices.push([a, c, b]);
            }
            if iv + 1 < v_segs {
                indices.push([b, c, d]);
            }
        }
    }
}

fn translate_host(host: &ParametricHost, delta: DVec3) -> ParametricHost {
    let mut updated = host.clone();
    updated.center = [
        host.center[0] + delta.x,
        host.center[1] + delta.y,
        host.center[2] + delta.z,
    ];
    for p in &mut updated.clip_planes {
        // Shift ax + by + cz + d >= 0 by delta: d' = d - (a*dx + b*dy + c*dz).
        p[3] -= p[0] * delta.x + p[1] * delta.y + p[2] * delta.z;
    }
    updated
}

impl TriMesh3D {
    pub fn new() -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
            host: None,
        }
    }

    /// Generates a parametric cylinder with analytic normals, UV coordinates,
    /// and periodic ParametricHost metadata.
    pub fn cylinder(spec: CylinderSpec, host_id: u64) -> Self {
        let u_segs = spec.u_segs.max(8);
        let v_segs = spec.v_segs.max(1);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();

        append_cylinder_wall(&mut vertices, &mut indices, spec, u_segs, v_segs);
        if spec.capped {
            append_cylinder_cap(&mut vertices, &mut indices, spec, u_segs, spec.z_min, false);
            append_cylinder_cap(&mut vertices, &mut indices, spec, u_segs, spec.z_max, true);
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

    /// Generates a parametric sphere with exact outward unit normals.
    pub fn sphere(spec: SphereSpec) -> Self {
        let u_segs = spec.u_segs.max(12);
        let v_segs = spec.v_segs.max(8);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        append_sphere_grid(&mut vertices, &mut indices, spec, u_segs, v_segs);
        Self {
            vertices,
            indices,
            host: None,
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

        Self {
            vertices,
            indices: self.indices.clone(),
            host: self.host.as_ref().map(|h| translate_host(h, delta)),
        }
    }
}

impl Default for TriMesh3D {
    fn default() -> Self {
        Self::new()
    }
}
