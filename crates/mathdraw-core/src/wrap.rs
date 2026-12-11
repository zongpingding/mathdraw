use glam::{DVec2, DVec3};

use crate::types::{ColorRgba, ParametricHost, UVRect};

/// 归一化 2D 多边形路径（坐标范围 [0, 1] x [0, 1]）
#[derive(Clone, Debug)]
pub struct Polygon2D {
    pub exterior: Vec<DVec2>,
}

#[derive(Clone, Copy, Debug)]
pub struct WrapOptions {
    /// 沿曲面法向抬升微小距离，防止贴面 Z-fighting
    pub wrap_lift: f64,
    /// 2D 边细分的归一化最大步长，保证贴合曲面曲率
    pub max_subdiv_step: f64,
}

impl Default for WrapOptions {
    fn default() -> Self {
        Self {
            wrap_lift: 0.008,
            max_subdiv_step: 0.05,
        }
    }
}

/// 映射到 3D 参数曲面上的 2D 矢量多边形（带曲面外轮廓与三角化内部填充）
#[derive(Clone, Debug)]
pub struct WrappedPolygon3D {
    pub vertices_3d: Vec<DVec3>,
    pub normals_3d: Vec<DVec3>,
    pub triangles: Vec<[usize; 3]>,
    pub boundary_loop: Vec<usize>,
    pub fill_visible: ColorRgba,
    pub fill_hidden: Option<ColorRgba>,
}

fn subdivide_polygon_2d(poly: &Polygon2D, max_step: f64) -> Vec<DVec2> {
    let n = poly.exterior.len();
    if n < 3 {
        return poly.exterior.clone();
    }
    let mut out = Vec::new();
    for i in 0..n {
        let a = poly.exterior[i];
        let b = poly.exterior[(i + 1) % n];
        let dist = a.distance(b);
        let steps = (dist / max_step).ceil().max(1.0) as usize;
        for s in 0..steps {
            let t = s as f64 / steps as f64;
            out.push(a.lerp(b, t));
        }
    }
    out
}

/// 将 2D 矢量多边形路径按 UVRect 映射到圆柱 ParametricHost 表面，并保留解析法向
pub fn wrap_onto_cylinder(
    host: &ParametricHost,
    rect: UVRect,
    opts: WrapOptions,
    poly: &Polygon2D,
    fill_visible: ColorRgba,
    fill_hidden: Option<ColorRgba>,
) -> WrappedPolygon3D {
    let ring_2d = subdivide_polygon_2d(poly, opts.max_subdiv_step);
    let mut flat_2d = Vec::with_capacity(ring_2d.len() * 2);
    for p in &ring_2d {
        flat_2d.push(p.x);
        flat_2d.push(p.y);
    }

    let tri_raw = earcutr::earcut(&flat_2d, &[], 2).unwrap_or_default();
    let mut triangles = Vec::with_capacity(tri_raw.len() / 3);
    for c in tri_raw.chunks_exact(3) {
        triangles.push([c[0], c[1], c[2]]);
    }

    let r_lifted = host.radius + opts.wrap_lift;
    let mut vertices_3d = Vec::with_capacity(ring_2d.len());
    let mut normals_3d = Vec::with_capacity(ring_2d.len());

    for p in &ring_2d {
        let u = rect.u_min + p.x * (rect.u_max - rect.u_min);
        let v = rect.v_min + p.y * (rect.v_max - rect.v_min);
        let (su, cu) = u.sin_cos();
        let pos = DVec3::new(
            host.center[0] + r_lifted * cu,
            host.center[1] + r_lifted * su,
            host.center[2] + v,
        );
        let normal = DVec3::new(cu, su, 0.0);
        vertices_3d.push(pos);
        normals_3d.push(normal);
    }

    let boundary_loop = (0..ring_2d.len()).collect();
    WrappedPolygon3D {
        vertices_3d,
        normals_3d,
        triangles,
        boundary_loop,
        fill_visible,
        fill_hidden,
    }
}
