use glam::{DVec2, DVec3};

use crate::types::{Asset2D, ColorRgba, ParametricHost, RasterImage2D, UVRect};

/// Normalized 2D polygon path in [0, 1] x [0, 1] with optional interior holes.
#[derive(Clone, Debug)]
pub struct Polygon2D {
    pub exterior: Vec<DVec2>,
    pub holes: Vec<Vec<DVec2>>,
}

impl Polygon2D {
    pub fn simple(exterior: Vec<DVec2>) -> Self {
        Self {
            exterior,
            holes: Vec::new(),
        }
    }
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
            wrap_lift: 0.015,
            max_subdiv_step: 0.05,
        }
    }
}

/// 2D vector polygon wrapped onto a 3D parametric surface with interior triangulation.
#[derive(Clone, Debug)]
pub struct WrappedPolygon3D {
    pub vertices_3d: Vec<DVec3>,
    pub normals_3d: Vec<DVec3>,
    pub uv_vertices: Vec<DVec2>,
    pub triangles: Vec<[usize; 3]>,
    pub boundary_loop: Vec<usize>,
    pub fill_visible: ColorRgba,
    pub fill_hidden: Option<ColorRgba>,
    pub host_id: Option<u64>,
}

/// Raster image mapped onto a 3D parametric surface grid for inverse-UV rendering + vector clipping.
#[derive(Clone, Debug)]
pub struct WrappedRaster3D {
    pub vertices_3d: Vec<DVec3>,
    pub normals_3d: Vec<DVec3>,
    pub uv_norm: Vec<DVec2>,
    pub triangles: Vec<[usize; 3]>,
    pub image: RasterImage2D,
}

/// Result of wrapping a unified Asset2D onto a ParametricHost.
#[derive(Clone, Debug)]
pub enum WrappedAsset3D {
    Polys(Vec<WrappedPolygon3D>),
    Raster(WrappedRaster3D),
}

fn subdivide_ring_2d(pts: &[DVec2], max_step: f64) -> Vec<DVec2> {
    let mut ring: Vec<DVec2> = Vec::with_capacity(pts.len());
    for &p in pts {
        if ring.last().is_none_or(|&q| p.distance_squared(q) > 1e-14) {
            ring.push(p);
        }
    }
    while ring.len() > 2 && ring[0].distance_squared(*ring.last().unwrap()) <= 1e-14 {
        ring.pop();
    }
    let n = ring.len();
    if n < 3 || max_step > 1e6 {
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

/// Maps a 2D polygon (with optional holes) onto any ParametricHost within `rect`.
/// Automatically uses a zero-subdivision planar fast-path when `host.is_planar()`.
pub fn wrap_onto_host(
    host: &ParametricHost,
    rect: UVRect,
    opts: WrapOptions,
    poly: &Polygon2D,
    fill_visible: ColorRgba,
    fill_hidden: Option<ColorRgba>,
) -> WrappedPolygon3D {
    let eff_step = if host.is_planar() {
        1e9
    } else {
        opts.max_subdiv_step.max(1e-3)
    };

    let ext_2d = subdivide_ring_2d(&poly.exterior, eff_step);
    let boundary_len = ext_2d.len();
    let mut all_2d = ext_2d;
    let mut hole_indices: Vec<usize> = Vec::new();

    for hole in &poly.holes {
        let h_sub = subdivide_ring_2d(hole, eff_step);
        if h_sub.len() >= 3 {
            hole_indices.push(all_2d.len());
            all_2d.extend(h_sub);
        }
    }

    let mut flat_2d = Vec::with_capacity(all_2d.len() * 2);
    for p in &all_2d {
        flat_2d.push(p.x);
        flat_2d.push(p.y);
    }

    let tri_raw = earcutr::earcut(&flat_2d, &hole_indices, 2).unwrap_or_default();
    let triangles = tri_raw
        .as_chunks::<3>().0.iter()
        .map(|c| [c[0], c[1], c[2]])
        .collect();

    let mut vertices_3d = Vec::with_capacity(all_2d.len());
    let mut normals_3d = Vec::with_capacity(all_2d.len());
    let mut uv_vertices = Vec::with_capacity(all_2d.len());

    for p in &all_2d {
        let u = rect.u_min + p.x * (rect.u_max - rect.u_min);
        let v = rect.v_min + p.y * (rect.v_max - rect.v_min);
        let (pos, n) = host.eval_uv(u, v);
        vertices_3d.push(pos + n * opts.wrap_lift);
        normals_3d.push(n);
        uv_vertices.push(DVec2::new(u, v));
    }

    WrappedPolygon3D {
        vertices_3d,
        normals_3d,
        uv_vertices,
        triangles,
        boundary_loop: (0..boundary_len).collect(),
        fill_visible,
        fill_hidden,
        host_id: Some(host.host_id),
    }
}

/// Backward-compatible alias for wrapping onto a cylindrical (or any) ParametricHost.
pub fn wrap_onto_cylinder(
    host: &ParametricHost,
    rect: UVRect,
    opts: WrapOptions,
    poly: &Polygon2D,
    fill_visible: ColorRgba,
    fill_hidden: Option<ColorRgba>,
) -> WrappedPolygon3D {
    wrap_onto_host(host, rect, opts, poly, fill_visible, fill_hidden)
}

/// Maps a RasterImage2D onto a ParametricHost grid (planar fast-path uses 1x1 quad).
pub fn wrap_raster_onto_host(
    host: &ParametricHost,
    rect: UVRect,
    opts: WrapOptions,
    image: RasterImage2D,
) -> WrappedRaster3D {
    let (nu, nv) = if host.is_planar() {
        (1usize, 1usize)
    } else {
        let steps = (1.0 / opts.max_subdiv_step.max(0.02)).ceil() as usize;
        let n = steps.clamp(12, 36);
        (n, n)
    };

    let mut vertices_3d = Vec::with_capacity((nu + 1) * (nv + 1));
    let mut normals_3d = Vec::with_capacity((nu + 1) * (nv + 1));
    let mut uv_norm = Vec::with_capacity((nu + 1) * (nv + 1));

    for iv in 0..=nv {
        let ty = iv as f64 / nv as f64;
        let v = rect.v_min + ty * (rect.v_max - rect.v_min);
        for iu in 0..=nu {
            let tx = iu as f64 / nu as f64;
            let u = rect.u_min + tx * (rect.u_max - rect.u_min);
            let (pos, n) = host.eval_uv(u, v);
            vertices_3d.push(pos + n * opts.wrap_lift);
            normals_3d.push(n);
            uv_norm.push(DVec2::new(tx, ty));
        }
    }

    let stride = nu + 1;
    let mut triangles = Vec::with_capacity(nu * nv * 2);
    for iv in 0..nv {
        for iu in 0..nu {
            let a = iv * stride + iu;
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            triangles.push([a, b, d]);
            triangles.push([a, d, c]);
        }
    }

    WrappedRaster3D {
        vertices_3d,
        normals_3d,
        uv_norm,
        triangles,
        image,
    }
}

/// Wraps any Asset2D (multi-color SVG/PDF/text vector or PNG/JPG raster) onto a ParametricHost.
pub fn wrap_asset_onto_host(
    host: &ParametricHost,
    rect: UVRect,
    opts: WrapOptions,
    asset: &Asset2D,
    override_visible: Option<ColorRgba>,
    override_hidden: Option<ColorRgba>,
) -> WrappedAsset3D {
    match asset {
        Asset2D::Vector { shapes, .. } => {
            let mut out = Vec::with_capacity(shapes.len());
            for s in shapes {
                let poly = Polygon2D {
                    exterior: s.exterior.iter().map(|p| DVec2::from_array(*p)).collect(),
                    holes: s
                        .holes
                        .iter()
                        .map(|hr| hr.iter().map(|p| DVec2::from_array(*p)).collect())
                        .collect(),
                };
                let fill_vis = override_visible
                    .or(s.fill)
                    .unwrap_or_else(|| ColorRgba::rgb(0.12, 0.14, 0.18));
                let fill_hid = override_hidden.or_else(|| Some(fill_vis.with_alpha(0.20)));
                out.push(wrap_onto_host(host, rect, opts, &poly, fill_vis, fill_hid));
            }
            WrappedAsset3D::Polys(out)
        }
        Asset2D::Raster { image, .. } => {
            WrappedAsset3D::Raster(wrap_raster_onto_host(host, rect, opts, image.clone()))
        }
    }
}
