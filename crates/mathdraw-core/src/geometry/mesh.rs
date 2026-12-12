use std::f64::consts::PI;

use glam::{DMat3, DMat4, DQuat, DVec2, DVec3};
use parry3d_f64::bounding_volume::Aabb;
use parry3d_f64::math::Point;
use parry3d_f64::query::visitors::BoundingVolumeIntersectionsVisitor;
use parry3d_f64::shape::TriMesh as ParryTriMesh;

use crate::types::{HostKind, ParametricHost, PeriodicRange};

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
    pub vertex_colors: Option<Vec<[f32; 3]>>,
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

/// Grid specification for a general parametric surface S(u, v) -> (x, y, z).
#[derive(Clone, Debug)]
pub struct ParamSurfaceGrid {
    pub u_count: usize,
    pub v_count: usize,
    pub u_range: (f64, f64),
    pub v_range: (f64, f64),
    pub points: Vec<[f64; 3]>,
    pub normals: Vec<[f64; 3]>,
    pub u_periodic: bool,
    pub v_periodic: bool,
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

/// Detects whether all grid points lie on a single plane and share a constant normal.
pub fn detect_planar_grid(points: &[[f64; 3]], normals: &[[f64; 3]]) -> bool {
    if points.len() < 3 || normals.len() != points.len() {
        return false;
    }
    let p0 = DVec3::from_array(points[0]);
    let n0 = DVec3::from_array(normals[0]).normalize_or_zero();
    if n0.length_squared() < 0.5 {
        return false;
    }
    for (p, n) in points.iter().zip(normals.iter()) {
        let pv = DVec3::from_array(*p);
        let nv = DVec3::from_array(*n).normalize_or_zero();
        if (pv - p0).dot(n0).abs() > 1e-6 {
            return false;
        }
        if nv.dot(n0) < 0.9999 {
            return false;
        }
    }
    true
}

fn compute_grid_normals(u_count: usize, v_count: usize, points: &[[f64; 3]]) -> Vec<[f64; 3]> {
    let mut normals = Vec::with_capacity(points.len());
    for iv in 0..v_count {
        let iv0 = iv.saturating_sub(1);
        let iv1 = (iv + 1).min(v_count - 1);
        for iu in 0..u_count {
            let iu0 = iu.saturating_sub(1);
            let iu1 = (iu + 1).min(u_count - 1);
            let du = DVec3::from_array(points[iv * u_count + iu1])
                - DVec3::from_array(points[iv * u_count + iu0]);
            let dv = DVec3::from_array(points[iv1 * u_count + iu])
                - DVec3::from_array(points[iv0 * u_count + iu]);
            let n = du.cross(dv).normalize_or_zero();
            let fallback = if n.length_squared() < 1e-12 { DVec3::Z } else { n };
            normals.push(fallback.to_array());
        }
    }
    normals
}

fn triangulate_param_grid(u_count: usize, v_count: usize, vertices: &[MeshVertex]) -> Vec<[usize; 3]> {
    let mut indices = Vec::with_capacity((u_count - 1) * (v_count - 1) * 2);
    for iv in 0..(v_count - 1) {
        for iu in 0..(u_count - 1) {
            let a = iv * u_count + iu;
            let b = a + 1;
            let c = a + u_count;
            let d = c + 1;
            let fn1 = (vertices[b].pos - vertices[a].pos).cross(vertices[d].pos - vertices[a].pos);
            if fn1.length_squared() > 1e-18 {
                indices.push([a, b, d]);
            }
            let fn2 = (vertices[d].pos - vertices[a].pos).cross(vertices[c].pos - vertices[a].pos);
            if fn2.length_squared() > 1e-18 {
                indices.push([a, d, c]);
            }
        }
    }
    indices
}

impl TriMesh3D {
    pub fn new() -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
            vertex_colors: None,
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

        let host = ParametricHost::cylinder(
            host_id,
            [spec.center.x, spec.center.y, spec.center.z],
            spec.radius,
            (spec.z_min, spec.z_max),
        );

        Self {
            vertices,
            indices,
            vertex_colors: None,
            host: Some(host),
        }
    }

    /// Generates a parametric sphere with exact outward unit normals and ParametricHost.
    pub fn sphere(spec: SphereSpec) -> Self {
        Self::sphere_with_host(spec, 0)
    }

    /// Generates a parametric sphere with an explicit host_id.
    pub fn sphere_with_host(spec: SphereSpec, host_id: u64) -> Self {
        let u_segs = spec.u_segs.max(12);
        let v_segs = spec.v_segs.max(8);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        append_sphere_grid(&mut vertices, &mut indices, spec, u_segs, v_segs);
        let host = ParametricHost::sphere(
            host_id,
            [spec.center.x, spec.center.y, spec.center.z],
            spec.radius,
        );
        Self {
            vertices,
            indices,
            vertex_colors: None,
            host: Some(host),
        }
    }

    /// Builds a parametric surface mesh from a (u_count x v_count) grid with ParametricHost.
    pub fn from_param_grid(grid: ParamSurfaceGrid, host_id: u64) -> Self {
        if grid.u_count < 2 || grid.v_count < 2 || grid.points.len() != grid.u_count * grid.v_count {
            return Self::new();
        }
        let normals = if grid.normals.len() == grid.points.len() {
            grid.normals
        } else {
            compute_grid_normals(grid.u_count, grid.v_count, &grid.points)
        };
        let is_planar = detect_planar_grid(&grid.points, &normals);

        let mut vertices = Vec::with_capacity(grid.points.len());
        for iv in 0..grid.v_count {
            let tv = iv as f64 / (grid.v_count - 1) as f64;
            let v = grid.v_range.0 + tv * (grid.v_range.1 - grid.v_range.0);
            for iu in 0..grid.u_count {
                let tu = iu as f64 / (grid.u_count - 1) as f64;
                let u = grid.u_range.0 + tu * (grid.u_range.1 - grid.u_range.0);
                let idx = iv * grid.u_count + iu;
                vertices.push(MeshVertex {
                    pos: DVec3::from_array(grid.points[idx]),
                    normal: DVec3::from_array(normals[idx]).normalize_or_zero(),
                    uv: DVec2::new(u, v),
                });
            }
        }

        let indices = triangulate_param_grid(grid.u_count, grid.v_count, &vertices);

        // Repair degenerate zero-length analytical normals (e.g. polar apex r == 0)
        // by averaging non-degenerate incident face normals.
        let mut pole_accum: Vec<DVec3> = vec![DVec3::ZERO; vertices.len()];
        let mut has_zero = false;
        for v in &vertices {
            if v.normal.length_squared() < 1e-12 {
                has_zero = true;
                break;
            }
        }
        if has_zero {
            for &[i0, i1, i2] in &indices {
                let fnrm = (vertices[i1].pos - vertices[i0].pos)
                    .cross(vertices[i2].pos - vertices[i0].pos)
                    .normalize_or_zero();
                if fnrm.length_squared() > 0.25 {
                    pole_accum[i0] += fnrm;
                    pole_accum[i1] += fnrm;
                    pole_accum[i2] += fnrm;
                }
            }
            for (v, acc) in vertices.iter_mut().zip(pole_accum) {
                if v.normal.length_squared() < 1e-12 && acc.length_squared() > 1e-12 {
                    v.normal = acc.normalize();
                }
            }
        }

        let host = ParametricHost {
            host_id,
            kind: HostKind::ParamGrid {
                u_count: grid.u_count,
                v_count: grid.v_count,
                u_range: grid.u_range,
                v_range: grid.v_range,
                points: grid.points,
                normals,
                is_planar,
            },
            u_periodic: grid.u_periodic.then_some(PeriodicRange {
                min: grid.u_range.0,
                max: grid.u_range.1,
            }),
            v_periodic: grid.v_periodic.then_some(PeriodicRange {
                min: grid.v_range.0,
                max: grid.v_range.1,
            }),
            clip_planes: Vec::new(),
            transform: DMat4::IDENTITY.to_cols_array(),
        };

        Self {
            vertices,
            indices,
            vertex_colors: None,
            host: Some(host),
        }
    }

    /// Applies an arbitrary 4x4 affine transform, transforming normals by inverse-transpose
    /// and flipping triangle winding when determinant is negative.
    pub fn transform_affine(&self, mat: DMat4) -> Self {
        let lin = DMat3::from_mat4(mat);
        let det = lin.determinant();
        let norm_mat = if det.abs() > 1e-12 {
            lin.inverse().transpose()
        } else {
            DMat3::IDENTITY
        };

        let vertices = self
            .vertices
            .iter()
            .map(|v| MeshVertex {
                pos: mat.transform_point3(v.pos),
                normal: (norm_mat * v.normal).normalize_or_zero(),
                uv: v.uv,
            })
            .collect();

        let indices = if det < 0.0 {
            self.indices.iter().map(|&[a, b, c]| [a, c, b]).collect()
        } else {
            self.indices.clone()
        };

        Self {
            vertices,
            indices,
            vertex_colors: self.vertex_colors.clone(),
            host: self.host.as_ref().map(|h| h.with_transform(mat)),
        }
    }

    pub fn translate(&self, delta: DVec3) -> Self {
        self.transform_affine(DMat4::from_translation(delta))
    }

    pub fn rotate_quat(&self, q: DQuat) -> Self {
        self.transform_affine(DMat4::from_quat(q.normalize()))
    }

    pub fn rotate_axis(&self, axis: DVec3, angle_rad: f64) -> Self {
        let unit = axis.normalize_or_zero();
        if unit.length_squared() < 0.5 {
            return self.clone();
        }
        self.rotate_quat(DQuat::from_axis_angle(unit, angle_rad))
    }

    pub fn rotate_from_to(&self, from: DVec3, to: DVec3) -> Self {
        let a = from.normalize_or_zero();
        let b = to.normalize_or_zero();
        if a.length_squared() < 0.5 || b.length_squared() < 0.5 {
            return self.clone();
        }
        self.rotate_quat(DQuat::from_rotation_arc(a, b))
    }

    pub fn scale(&self, factor: DVec3) -> Self {
        self.transform_affine(DMat4::from_scale(factor))
    }

    /// Computes the world-space axis-aligned bounding box (min, max) of this mesh.
    pub fn bounding_box(&self) -> ([f64; 3], [f64; 3]) {
        if self.vertices.is_empty() {
            return ([0.0; 3], [0.0; 3]);
        }
        let mut mn = DVec3::splat(f64::INFINITY);
        let mut mx = DVec3::splat(f64::NEG_INFINITY);
        for v in &self.vertices {
            mn = mn.min(v.pos);
            mx = mx.max(v.pos);
        }
        (mn.to_array(), mx.to_array())
    }

    /// Assigns per-vertex RGB colors by mapping scalar values through a perceptual colormap.
    pub fn with_scalar_colormap(&self, scalars: &[f64], palette: crate::solids::Colormap) -> Self {
        self.with_scalar_colormap_range(scalars, None, palette)
    }

    /// Assigns per-vertex RGB colors with an optional fixed scalar range `(v_min, v_max)`.
    pub fn with_scalar_colormap_range(
        &self,
        scalars: &[f64],
        range: Option<(f64, f64)>,
        palette: crate::solids::Colormap,
    ) -> Self {
        let mut out = self.clone();
        if scalars.len() != self.vertices.len() || scalars.is_empty() {
            return out;
        }
        let (s_min, s_max) = if let Some((lo, hi)) = range {
            (lo, hi)
        } else {
            let mut mn = f64::INFINITY;
            let mut mx = f64::NEG_INFINITY;
            for &s in scalars {
                if s.is_finite() {
                    mn = mn.min(s);
                    mx = mx.max(s);
                }
            }
            (mn, mx)
        };
        let span = (s_max - s_min).max(1e-12);
        let vcs: Vec<[f32; 3]> = scalars
            .iter()
            .map(|&s| crate::solids::eval_colormap(palette, (s - s_min) / span))
            .collect();
        out.vertex_colors = Some(vcs);
        out
    }

    /// Assigns explicit per-vertex RGB colors [0..1] for native PDF Type 4 Gouraud shading.
    pub fn with_vertex_colors(&self, colors: Vec<[f32; 3]>) -> Self {
        let mut out = self.clone();
        if colors.len() == self.vertices.len() {
            out.vertex_colors = Some(colors);
        }
        out
    }
}

impl Default for TriMesh3D {
    fn default() -> Self {
        Self::new()
    }
}

fn intersect_seg_tri(a: DVec3, d: DVec3, v0: DVec3, v1: DVec3, v2: DVec3) -> Option<f64> {
    let e1 = v1 - v0;
    let e2 = v2 - v0;
    let h = d.cross(e2);
    let det = e1.dot(h);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv_det = 1.0 / det;
    let s = a - v0;
    let u = inv_det * s.dot(h);
    if u < -1e-9 || u > 1.0 + 1e-9 {
        return None;
    }
    let q = s.cross(e1);
    let v = inv_det * d.dot(q);
    if v < -1e-9 || u + v > 1.0 + 1e-9 {
        return None;
    }
    let t = inv_det * e2.dot(q);
    (-1e-9..=1.0 + 1e-9).contains(&t).then(|| t.clamp(0.0, 1.0))
}

/// Computes exact 3D intersection points between a 3D polyline curve and a triangle mesh
/// using a parry3d-f64 BVH, returning hits deduplicated and ordered along the curve.
pub fn intersect_curve_surface(curve: &[DVec3], mesh: &TriMesh3D) -> Vec<DVec3> {
    if curve.len() < 2 || mesh.vertices.is_empty() || mesh.indices.is_empty() {
        return Vec::new();
    }
    let pts: Vec<Point<f64>> = mesh
        .vertices
        .iter()
        .map(|v| Point::new(v.pos.x, v.pos.y, v.pos.z))
        .collect();
    let tris: Vec<[u32; 3]> = mesh
        .indices
        .iter()
        .map(|&[a, b, c]| [a as u32, b as u32, c as u32])
        .collect();
    let bvh = ParryTriMesh::new(pts, tris);

    let mut hits: Vec<DVec3> = Vec::new();
    for seg in curve.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let d = b - a;
        if d.length_squared() < 1e-18 {
            continue;
        }
        let eps = DVec3::splat(1e-6);
        let mn = a.min(b) - eps;
        let mx = a.max(b) + eps;
        let query_aabb = Aabb::new(Point::new(mn.x, mn.y, mn.z), Point::new(mx.x, mx.y, mx.z));
        let mut cands = Vec::new();
        let mut visitor = BoundingVolumeIntersectionsVisitor::new(&query_aabb, |idx: &u32| {
            cands.push(*idx as usize);
            true
        });
        bvh.qbvh().traverse_depth_first(&mut visitor);

        let mut seg_hits: Vec<(f64, DVec3)> = Vec::new();
        for idx in cands {
            let [i0, i1, i2] = mesh.indices[idx];
            if let Some(t) = intersect_seg_tri(
                a,
                d,
                mesh.vertices[i0].pos,
                mesh.vertices[i1].pos,
                mesh.vertices[i2].pos,
            ) {
                seg_hits.push((t, a + d * t));
            }
        }
        seg_hits.sort_by(|x, y| x.0.total_cmp(&y.0));
        for (_, hit) in seg_hits {
            if hits.last().is_none_or(|&prev| prev.distance(hit) > 1e-4) {
                hits.push(hit);
            }
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intersect_curve_surface_hits_sphere_twice() {
        let sphere = TriMesh3D::sphere(SphereSpec {
            center: DVec3::ZERO,
            radius: 1.0,
            u_segs: 48,
            v_segs: 32,
        });
        let line = vec![DVec3::new(-2.0, 0.0, 0.0), DVec3::new(2.0, 0.0, 0.0)];
        let hits = intersect_curve_surface(&line, &sphere);
        assert_eq!(hits.len(), 2);
        assert!((hits[0].x + 1.0).abs() < 0.02);
        assert!((hits[1].x - 1.0).abs() < 0.02);
    }

    #[test]
    fn planar_grid_enables_planar_fast_path() {
        let grid = ParamSurfaceGrid {
            u_count: 2,
            v_count: 2,
            u_range: (0.0, 2.0),
            v_range: (0.0, 1.0),
            points: vec![
                [0.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [2.0, 1.0, 0.0],
            ],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            u_periodic: false,
            v_periodic: false,
        };
        let mesh = TriMesh3D::from_param_grid(grid, 7);
        assert!(mesh.host.as_ref().unwrap().is_planar());
    }
}
