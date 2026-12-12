use glam::{DVec2, DVec3};

use crate::types::{ColorRgba, ParametricHost, UVRect};

/// Normalized 2D polygon path in [0, 1] x [0, 1].
#[derive(Clone, Debug)]
pub struct Polygon2D {
    pub exterior: Vec<DVec2>,
}

#[derive(Clone, Copy, Debug)]
pub struct WrapOptions {
    /// Small offset along the surface normal to prevent surface Z-fighting.
    pub wrap_lift: f64,
    /// Maximum normalized 2D edge subdivision step to conform to curvature.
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

/// 2D vector polygon wrapped onto a 3D parametric surface with interior triangulation.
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
    let mut ring: Vec<DVec2> = Vec::with_capacity(poly.exterior.len());
    for &p in &poly.exterior {
        if ring.last().map_or(true, |&q| p.distance_squared(q) > 1e-14) {
            ring.push(p);
        }
    }
    while ring.len() > 2 && ring[0].distance_squared(*ring.last().unwrap()) <= 1e-14 {
        ring.pop();
    }
    let n = ring.len();
    if n < 3 {
        return ring;
    }

    let mut out = Vec::new();
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        let dist = a.distance(b);
        if dist < 1e-9 {
            continue;
        }
        let steps = (dist / max_step).ceil().max(1.0) as usize;
        for s in 0..steps {
            out.push(a.lerp(b, s as f64 / steps as f64));
        }
    }
    out
}

/// Maps a 2D polygon path onto a cylindrical ParametricHost within `rect`.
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
    let triangles = tri_raw
        .chunks_exact(3)
        .map(|c| [c[0], c[1], c[2]])
        .collect();

    let r_lifted = host.radius + opts.wrap_lift;
    let mut vertices_3d = Vec::with_capacity(ring_2d.len());
    let mut normals_3d = Vec::with_capacity(ring_2d.len());

    for p in &ring_2d {
        let u = rect.u_min + p.x * (rect.u_max - rect.u_min);
        let v = rect.v_min + p.y * (rect.v_max - rect.v_min);
        let (su, cu) = u.sin_cos();
        vertices_3d.push(DVec3::new(
            host.center[0] + r_lifted * cu,
            host.center[1] + r_lifted * su,
            host.center[2] + v,
        ));
        normals_3d.push(DVec3::new(cu, su, 0.0));
    }

    WrappedPolygon3D {
        vertices_3d,
        normals_3d,
        triangles,
        boundary_loop: (0..ring_2d.len()).collect(),
        fill_visible,
        fill_hidden,
    }
}
