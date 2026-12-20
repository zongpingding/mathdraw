use crate::surface::{ChartError, RetainedDomain};
fn validate_host(s: &SurfaceInstance) -> Result<(), ChartError> {
    if !s.has_chart() {
        return Err(ChartError::NoSurfaceChart);
    }
    if s.retained_domain() == RetainedDomain::UnresolvedTrim {
        return Err(ChartError::UnresolvedTrimDomain);
    }
    Ok(())
}
use crate::tolerance::parametric;
use glam::{DVec2, DVec3};

use crate::surface::{SurfaceId, SurfaceInstance};
use crate::types::{Asset2D, ColorRgba, RasterImage2D, UVRect};

/// Normalized 2D polygon path in [0, 1] x [0, 1] with optional interior holes.
#[derive(Clone, Debug)]
pub struct Polygon2D {
    pub exterior: Vec<DVec2>,
    pub holes: Vec<Vec<DVec2>>,
}

impl Polygon2D {
    pub fn simple(exterior: Vec<DVec2>) -> Self {
        Self { exterior, holes: Vec::new() }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WrapSpec {
    /// Small offset along the surface normal to prevent surface Z-fighting.
    pub wrap_lift: f64,
    /// Maximum normalized 2D edge subdivision step to conform to curvature.
    pub max_subdiv_step: f64,
}

impl Default for WrapSpec {
    fn default() -> Self {
        Self { wrap_lift: 0.015, max_subdiv_step: 0.04 }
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
    pub surface_id: Option<SurfaceId>,
}

/// Raster image mapped onto a 3D parametric surface grid for inverse-UV rendering + vector clipping.
#[derive(Clone, Debug)]
pub struct WrappedRaster3D {
    pub surface_id: Option<SurfaceId>,
    pub vertices_3d: Vec<DVec3>,
    pub normals_3d: Vec<DVec3>,
    pub uv_norm: Vec<DVec2>,
    pub triangles: Vec<[usize; 3]>,
    pub image: RasterImage2D,
}

/// Result of wrapping a unified Asset2D onto a SurfaceInstance.
#[derive(Clone, Debug)]
pub enum WrappedAsset3D {
    Polys(Vec<WrappedPolygon3D>),
    Raster(WrappedRaster3D),
}

fn clean_ring(pts: &[DVec2]) -> Vec<DVec2> {
    let mut ring: Vec<DVec2> = Vec::with_capacity(pts.len());
    for &p in pts {
        if ring.last().is_none_or(|&q| p.distance_squared(q) > parametric::WRAP_DEDUP_SQ_EPS) {
            ring.push(p);
        }
    }
    while ring.len() > 2 && ring[0].distance_squared(*ring.last().unwrap()) <= parametric::WRAP_DEDUP_SQ_EPS {
        ring.pop();
    }
    ring
}

// Triangulate the original contour first to avoid a fan of long thin triangles.
// Shared edge midpoints then refine both the contour and the interior.
fn refine(points: &mut Vec<DVec2>, tris: &[[usize; 3]], step: f64) -> Vec<[usize; 3]> {
    let mut stack = tris.to_vec();
    let mut result = Vec::with_capacity(tris.len());
    let mut mids = std::collections::HashMap::new();
    while let Some([a, b, c]) = stack.pop() {
        let edges = [(a, b, c), (b, c, a), (c, a, b)];
        let len = |(i, j, _): (usize, usize, usize)| points[i].distance_squared(points[j]);
        let (i, j, k) = edges.into_iter().max_by(|x, y| len(*x).total_cmp(&len(*y))).unwrap();
        if len((i, j, k)) <= step * step * 2.01 || points.len() > 500_000 {
            result.push([a, b, c]);
            continue;
        }
        let mid = *mids.entry((i.min(j), i.max(j))).or_insert_with(|| {
            points.push(points[i].lerp(points[j], 0.5));
            points.len() - 1
        });
        stack.extend([[i, mid, k], [mid, j, k]]);
    }
    result
}
/// Maps a 2D polygon (with optional holes) onto any SurfaceInstance within `rect`.
/// Automatically uses a zero-subdivision planar fast-path when `surface.is_planar()`.
pub fn wrap_onto_host(
    surface: &SurfaceInstance,
    rect: UVRect,
    opts: WrapSpec,
    poly: &Polygon2D,
    fill_visible: ColorRgba,
) -> Result<WrappedPolygon3D, ChartError> {
    validate_host(surface)?;
    let eff_step = if surface.is_planar() { 1e9 } else { opts.max_subdiv_step.max(parametric::WRAP_MIN_SUBDIV) };

    let ext_2d = clean_ring(&poly.exterior);
    let boundary_len = ext_2d.len();
    let mut all_2d = ext_2d;
    let mut hole_indices: Vec<usize> = Vec::new();

    for hole in &poly.holes {
        let h_sub = clean_ring(hole);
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
    let triangles = refine(&mut all_2d, tri_raw.as_chunks::<3>().0, eff_step);

    let mut vertices_3d = Vec::with_capacity(all_2d.len());
    let mut normals_3d = Vec::with_capacity(all_2d.len());
    let mut uv_vertices = Vec::with_capacity(all_2d.len());

    for p in &all_2d {
        let u = rect.u_min + p.x * (rect.u_max - rect.u_min);
        let v = rect.v_min + p.y * (rect.v_max - rect.v_min);
        let (pos, n) = surface.eval_uv(u, v).ok_or(ChartError::InvalidMesh("invalid chart evaluation"))?;
        vertices_3d.push(pos);
        normals_3d.push(n);
        uv_vertices.push(DVec2::new(u, v));
    }

    Ok(WrappedPolygon3D {
        vertices_3d,
        normals_3d,
        uv_vertices,
        triangles,
        boundary_loop: (0..boundary_len).collect(),
        fill_visible,
        surface_id: Some(surface.id),
    })
}

/// Maps a RasterImage2D onto a SurfaceInstance grid (planar fast-path uses 1x1 quad).
pub fn wrap_raster_onto_host(
    surface: &SurfaceInstance,
    rect: UVRect,
    opts: WrapSpec,
    image: RasterImage2D,
) -> Result<WrappedRaster3D, ChartError> {
    validate_host(surface)?;
    let (nu, nv) = if surface.is_planar() {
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
            let (pos, n) = surface.eval_uv(u, v).ok_or(ChartError::InvalidMesh("invalid chart evaluation"))?;
            vertices_3d.push(pos);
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

    Ok(WrappedRaster3D { surface_id: Some(surface.id), vertices_3d, normals_3d, uv_norm, triangles, image })
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct WrapStyle {
    pub opacity: f32,
    pub tint: Option<ColorRgba>,
    /// None hides the back. Otherwise multiply group opacity by this factor.
    pub back: Option<f32>,
}
impl Default for WrapStyle {
    fn default() -> Self {
        Self { opacity: 1., tint: None, back: None }
    }
}

#[derive(Clone, Debug)]
pub struct Decal {
    pub asset: WrappedAsset3D,
    pub support_id: Option<SurfaceId>,
    pub opacity: f32,
    pub back: Option<f32>,
    pub rect: UVRect,
    pub lift: f64,
    pub planes: Vec<[f64; 4]>,
    pub transform: [f64; 16],
    pub domain: [(f64, f64); 2],
    pub periodic: [bool; 2],
}

impl Decal {
    fn new(surface: &SurfaceInstance, rect: UVRect, opts: WrapSpec, style: WrapStyle, asset: WrappedAsset3D) -> Self {
        let (u, v) = surface.uv_bounds().unwrap_or(((0.0, 1.0), (0.0, 1.0)));
        Self {
            domain: [u, v],
            periodic: surface.chart.as_ref().map_or([false; 2], |c| [c.u_periodic.is_some(), c.v_periodic.is_some()]),
            asset,
            support_id: Some(surface.support_id),
            opacity: style.opacity * style.tint.map_or(1., |c| c.a),
            back: style.back,
            rect,
            lift: opts.wrap_lift,
            planes: surface.chart.as_ref().map_or_else(Vec::new, |c| c.clip_planes.clone()),
            transform: surface.placement.mat.to_cols_array(),
        }
    }
    pub fn surface_id(&self) -> Option<SurfaceId> {
        match &self.asset {
            WrappedAsset3D::Polys(ps) => ps.first().and_then(|p| p.surface_id),
            WrappedAsset3D::Raster(r) => r.surface_id,
        }
    }
}

pub fn wrap_asset_onto_host(
    surface: &SurfaceInstance,
    rect: UVRect,
    opts: WrapSpec,
    asset: &Asset2D,
    style: WrapStyle,
) -> Result<Decal, ChartError> {
    validate_host(surface)?;
    let wrapped = match asset {
        Asset2D::Text(text) => {
            let vector = text
                .geometry(crate::AssetFlattenSpec::default())
                .map_err(|_| ChartError::InvalidMesh("invalid text geometry"))?;
            return wrap_asset_onto_host(surface, rect, opts, &vector, style);
        }
        Asset2D::Vector { shapes, .. } => {
            let polys = shapes
                .iter()
                .map(|s| {
                    let poly = Polygon2D {
                        exterior: s.exterior.iter().map(|p| DVec2::from_array(*p)).collect(),
                        holes: s.holes.iter().map(|h| h.iter().map(|p| DVec2::from_array(*p)).collect()).collect(),
                    };
                    let fill = s.fill.unwrap_or_else(|| ColorRgba::rgb(0.12, 0.14, 0.18));
                    let color = style.tint.unwrap_or(fill).with_alpha(fill.a);
                    wrap_onto_host(surface, rect, opts, &poly, color)
                })
                .collect::<Result<_, _>>()?;
            WrappedAsset3D::Polys(polys)
        }
        Asset2D::Raster { image, .. } => {
            let mut image = image.clone();
            if let Some(tint) = style.tint {
                let rgb = [tint.r, tint.g, tint.b].map(|x| (x * 255.).round() as u8);
                for px in image.rgba.as_chunks_mut::<4>().0 {
                    px[..3].copy_from_slice(&rgb);
                }
            }
            WrappedAsset3D::Raster(wrap_raster_onto_host(surface, rect, opts, image)?)
        }
    };
    Ok(Decal::new(surface, rect, opts, style, wrapped))
}

/// Wraps every canonical component (outer + holes) of a `Region2Data` onto a parametric host surface.
/// Coordinates in `region` are interpreted in the same `[0, 1]^2` UV-patch space as `WrapPolygon` and `Asset2D`.
pub fn wrap_region_onto_host(
    surface: &SurfaceInstance,
    rect: UVRect,
    opts: WrapSpec,
    region: &crate::Region2Data,
    color: ColorRgba,
    style: WrapStyle,
) -> Result<Decal, ChartError> {
    validate_host(surface)?;
    let shapes = region
        .components
        .iter()
        .map(|comp| crate::VectorShape2D {
            exterior: comp.outer.clone(),
            holes: comp.holes.clone(),
            fill: Some(color),
            stroke: None,
        })
        .collect();
    let asset = Asset2D::Vector { width_pt: 1.0, height_pt: 1.0, shapes };
    wrap_asset_onto_host(surface, rect, opts, &asset, style)
}

impl From<WrappedAsset3D> for Decal {
    fn from(asset: WrappedAsset3D) -> Self {
        Self {
            asset,
            support_id: None,
            opacity: 1.,
            back: None,
            lift: 0.,
            domain: [(f64::NEG_INFINITY, f64::INFINITY); 2],
            periodic: [false; 2],
            planes: vec![],
            transform: glam::DMat4::IDENTITY.to_cols_array(),
            rect: UVRect { u_min: 0., u_max: 1., v_min: 0., v_max: 1. },
        }
    }
}
impl From<WrappedPolygon3D> for Decal {
    fn from(poly: WrappedPolygon3D) -> Self {
        Self::from(WrappedAsset3D::Polys(vec![poly]))
    }
}
