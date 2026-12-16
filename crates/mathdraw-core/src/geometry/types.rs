use crate::tolerance::{angular, parametric, WorldTolerance};
fn default_capped_true() -> bool {
    true
}

use std::f64::consts::PI;

use glam::{DMat3, DMat4, DVec2, DVec3};
use serde::{Deserialize, Serialize};

/// Lightweight geometry handle resident in the Rust daemon (reused in M0b RPC).
#[derive(Clone, Copy, Debug, Hash, Eq, PartialEq, Serialize, Deserialize)]
pub struct GeomHandle(pub u64);

/// Inline primitive specification bridging pure frontend values to backend RPC.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum PrimitiveSpec {
    Cylinder {
        center: [f64; 3],
        radius: f64,
        z_min: f64,
        z_max: f64,
        u_segs: usize,
        v_segs: usize,
        #[serde(default = "default_capped_true")]
        capped: bool,
    },
    Sphere {
        center: [f64; 3],
        radius: f64,
        u_segs: usize,
        v_segs: usize,
    },
    Cone {
        center: [f64; 3],
        r_bottom: f64,
        r_top: f64,
        height: f64,
        u_segs: usize,
        v_segs: usize,
        #[serde(default = "default_capped_true")]
        capped: bool,
        #[serde(default)]
        apex_eps_ratio: f64,
    },
}

/// Unified geometry input accepting either a cached handle or an inline primitive.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum GeomInput {
    Handle(GeomHandle),
    Inline(PrimitiveSpec),
}

/// Periodic parameter range used for seam splitting in unwrapUVItems and wrapWith.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct PeriodicRange {
    pub min: f64,
    pub max: f64,
}

/// Surface representation backing a ParametricHost for generalized wrapWith and unwrapUVItems.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum HostKind {
    Cylinder {
        center: [f64; 3],
        radius: f64,
        z_range: (f64, f64),
    },
    Sphere {
        center: [f64; 3],
        radius: f64,
    },
    /// Bilinearly interpolated parametric grid (paramSurface, sweep ribbons, and planar patches).
    ParamGrid {
        u_count: usize,
        v_count: usize,
        u_range: (f64, f64),
        v_range: (f64, f64),
        points: Vec<[f64; 3]>,
        normals: Vec<[f64; 3]>,
        is_planar: bool,
        #[serde(skip)]
        index: std::sync::OnceLock<std::sync::Arc<super::grid::GridIndex>>,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum RingAxis {
    U,
    V,
}

fn identity_mat4() -> [f64; 16] {
    DMat4::IDENTITY.to_cols_array()
}

/// Analytic or grid parametric host metadata preserved across transforms, plane cuts, and booleans.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ParametricHost {
    /// Parameter running around smooth rings, independent of seam closure.
    #[serde(default)]
    pub ring_axis: Option<RingAxis>,
    pub host_id: u64,
    pub kind: HostKind,
    pub u_periodic: Option<PeriodicRange>,
    pub v_periodic: Option<PeriodicRange>,
    /// Additional clipping half-spaces in world space: ax + by + cz + d >= 0.
    pub clip_planes: Vec<[f64; 4]>,
    /// Column-major 4x4 affine transform applied after local surface evaluation.
    #[serde(default = "identity_mat4")]
    pub transform: [f64; 16],
}

fn eval_grid_bilinear(
    (u_count, v_count): (usize, usize),
    u_range: (f64, f64),
    v_range: (f64, f64),
    points: &[[f64; 3]],
    normals: &[[f64; 3]],
    u: f64,
    v: f64,
) -> (DVec3, DVec3) {
    if u_count < 2 || v_count < 2 || u_count.checked_mul(v_count) != Some(points.len()) || normals.len() != points.len()
    {
        return (DVec3::ZERO, DVec3::ZERO);
    }
    let u_span = u_range.1 - u_range.0;
    let v_span = v_range.1 - v_range.0;
    let tu = if u_span.abs() <= parametric::SPAN_EPS { 0.0 } else { ((u - u_range.0) / u_span).clamp(0.0, 1.0) };
    let tv = if v_span.abs() <= parametric::SPAN_EPS { 0.0 } else { ((v - v_range.0) / v_span).clamp(0.0, 1.0) };

    let fu = tu * (u_count.saturating_sub(1)) as f64;
    let fv = tv * (v_count.saturating_sub(1)) as f64;
    let iu0 = (fu.floor() as usize).min(u_count.saturating_sub(2));
    let iv0 = (fv.floor() as usize).min(v_count.saturating_sub(2));
    let iu1 = (iu0 + 1).min(u_count - 1);
    let iv1 = (iv0 + 1).min(v_count - 1);
    let du = (fu - iu0 as f64).clamp(0.0, 1.0);
    let dv = (fv - iv0 as f64).clamp(0.0, 1.0);

    let idx = |iv: usize, iu: usize| iv * u_count + iu;
    let p00 = DVec3::from_array(points[idx(iv0, iu0)]);
    let p10 = DVec3::from_array(points[idx(iv0, iu1)]);
    let p01 = DVec3::from_array(points[idx(iv1, iu0)]);
    let p11 = DVec3::from_array(points[idx(iv1, iu1)]);
    let pos = p00.lerp(p10, du).lerp(p01.lerp(p11, du), dv);

    let n00 = DVec3::from_array(normals[idx(iv0, iu0)]);
    let n10 = DVec3::from_array(normals[idx(iv0, iu1)]);
    let n01 = DVec3::from_array(normals[idx(iv1, iu0)]);
    let n11 = DVec3::from_array(normals[idx(iv1, iu1)]);
    let n = n00.lerp(n10, du).lerp(n01.lerp(n11, du), dv).normalize_or_zero();
    (pos, n)
}

pub(crate) fn fresh_host_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1 << 63);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl ParametricHost {
    pub fn cylinder(host_id: u64, center: [f64; 3], radius: f64, z_range: (f64, f64)) -> Self {
        Self {
            host_id,
            ring_axis: Some(RingAxis::U),
            kind: HostKind::Cylinder { center, radius, z_range },
            u_periodic: Some(PeriodicRange { min: -PI, max: PI }),
            v_periodic: None,
            clip_planes: Vec::new(),
            transform: identity_mat4(),
        }
    }

    pub fn sphere(host_id: u64, center: [f64; 3], radius: f64) -> Self {
        Self {
            host_id,
            ring_axis: Some(RingAxis::U),
            kind: HostKind::Sphere { center, radius },
            u_periodic: Some(PeriodicRange { min: -PI, max: PI }),
            v_periodic: None,
            clip_planes: Vec::new(),
            transform: identity_mat4(),
        }
    }

    /// Returns true if the host surface is flat (enables zero-subdivision planar fast-path).
    pub fn is_planar(&self) -> bool {
        matches!(self.kind, HostKind::ParamGrid { is_planar: true, .. })
    }

    /// Returns the natural ((u_min, u_max), (v_min, v_max)) parameter bounds of this host.
    /// Returns true if world-space point `p` lies within all recorded clip half-spaces.
    pub fn is_point_inside_clip_planes(&self, p: DVec3) -> bool {
        self.clip_planes
            .iter()
            .all(|pl| pl[0] * p.x + pl[1] * p.y + pl[2] * p.z + pl[3] >= -WorldTolerance::PLANE_COPLANAR_EPS)
    }

    pub fn uv_bounds(&self) -> ((f64, f64), (f64, f64)) {
        match &self.kind {
            HostKind::Cylinder { z_range, .. } => ((-PI, PI), *z_range),
            HostKind::Sphere { .. } => ((-PI, PI), (0.0, PI)),
            HostKind::ParamGrid { u_range, v_range, .. } => (*u_range, *v_range),
        }
    }

    /// Evaluates world-space (position, unit normal) at parameter (u, v).
    pub fn eval_uv(&self, u: f64, v: f64) -> (DVec3, DVec3) {
        let (local_pos, local_n) = match &self.kind {
            HostKind::Cylinder { center, radius, .. } => {
                let (su, cu) = u.sin_cos();
                let pos = DVec3::new(center[0] + radius * cu, center[1] + radius * su, center[2] + v);
                (pos, DVec3::new(cu, su, 0.0))
            }
            HostKind::Sphere { center, radius } => {
                let (st, ct) = u.sin_cos();
                let (sp, cp) = v.sin_cos();
                let n = DVec3::new(sp * ct, sp * st, cp);
                (DVec3::from_array(*center) + n * *radius, n)
            }
            HostKind::ParamGrid { u_count, v_count, u_range, v_range, points, normals, .. } => {
                let wrap = |x: f64, range: Option<PeriodicRange>| {
                    range.map_or(x, |r| {
                        let span = r.max - r.min;
                        if span == 0. {
                            return x;
                        }
                        r.min + ((x - r.min) / span).rem_euclid(1.) * span
                    })
                };
                let (u, v) = (wrap(u, self.u_periodic), wrap(v, self.v_periodic));
                eval_grid_bilinear((*u_count, *v_count), *u_range, *v_range, points, normals, u, v)
            }
        };

        let mat = DMat4::from_cols_array(&self.transform);
        let world_pos = mat.transform_point3(local_pos);
        let lin = DMat3::from_mat4(mat);
        let norm_mat = lin.inverse().transpose();
        let world_n = (norm_mat * local_n).normalize_or_zero();
        (world_pos, world_n)
    }

    /// Maps a world-space 3D point back into the host's (u, v) parameter space.
    pub fn inverse_uv(&self, world_p: DVec3) -> DVec2 {
        self.recover_uv(world_p, None, false).unwrap_or(DVec2::ZERO)
    }

    pub(crate) fn curve_uv(&self, world: DVec3, hint: Option<DVec2>) -> Result<DVec2, &'static str> {
        self.recover_uv(world, hint, true)
    }

    // Only curves without source UVs need a second search for ambiguous projections.
    fn recover_uv(&self, world: DVec3, hint: Option<DVec2>, check_unique: bool) -> Result<DVec2, &'static str> {
        let p = DMat4::from_cols_array(&self.transform).inverse().transform_point3(world);
        if !p.is_finite() {
            return Err("MISSING_UV");
        }
        match &self.kind {
            HostKind::Cylinder { center, radius, .. } | HostKind::Sphere { center, radius } => {
                let d = p - DVec3::from_array(*center);
                if check_unique && d.truncate().length() <= radius.abs() * WorldTolerance::POLE_RADIUS_RATIO {
                    return Err("AMBIGUOUS_UV");
                }
                let v = match self.kind {
                    HostKind::Sphere { .. } => {
                        (d.z / d.length().max(WorldTolerance::RADIAL_LEN_MIN)).clamp(-1., 1.).acos()
                    }
                    _ => d.z,
                };
                Ok(DVec2::new(d.y.atan2(d.x), v))
            }
            HostKind::ParamGrid { u_count, v_count, u_range, v_range, points, normals, index, .. } => {
                let (n, m) = (*u_count, *v_count);
                if n < 2 || m < 2 || n.checked_mul(m) != Some(points.len()) {
                    return Err("MISSING_UV");
                }
                let tree = index.get_or_init(|| std::sync::Arc::new(super::grid::GridIndex::build(points, n)));
                let origin = DVec2::new(u_range.0, v_range.0);
                let extent = DVec2::new(u_range.1 - u_range.0, v_range.1 - v_range.0);
                let size = DVec2::new((n - 1) as f64, (m - 1) as f64);
                let best = tree.nearest(points, n, p, hint.map(|uv| (uv - origin) * size / extent));
                let cell = if check_unique {
                    let periodic = [self.u_periodic.is_some(), self.v_periodic.is_some()];
                    super::grid::CurveGrid { points, normals, n, periodic }.resolve(tree, p, best)?
                } else {
                    best.1
                };
                Ok(origin + cell * extent / size)
            }
        }
    }

    /// Applies a world-space affine transform to the host and its clip planes.
    pub fn with_transform(&self, mat: DMat4) -> Self {
        let mut updated = self.clone();
        let cur = DMat4::from_cols_array(&self.transform);
        if mat != DMat4::IDENTITY {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.host_id.hash(&mut h);
            mat.to_cols_array().map(f64::to_bits).hash(&mut h);
            updated.host_id = h.finish();
        }
        updated.transform = (mat * cur).to_cols_array();

        let inv_t = mat.inverse().transpose();
        for plane in &mut updated.clip_planes {
            let v = inv_t * glam::DVec4::from_array(*plane);
            let n_len = DVec3::new(v.x, v.y, v.z).length().max(angular::DIRECTION_LEN_MIN);
            *plane = [v.x / n_len, v.y / n_len, v.z / n_len, v.w / n_len];
        }
        updated
    }
}

/// User-facing geometry solver override (defaults to Auto).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum GeometrySolver {
    Auto,
    LightCut,
    Manifold,
}

/// Three transparency rendering modes defined in docs/ARCHITECTURE.md (PDF and SVG compositing).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum TransparencyMode {
    /// Per-triangle alpha blending, paired with deduplicated mesh edges.
    PerFacet,
    /// Separate front/back Isolated Transparency Groups (opaque + 0.12pt bevel inside).
    PerSheetGroup,
    /// Single transparency group for the entire solid (occludes back walls).
    WholeObjectGroup,
}

/// Final PDF shading mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ShadingMode {
    Faceted,
    Gouraud,
}

/// Normalized RGBA color in [0.0, 1.0].
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct ColorRgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl ColorRgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    pub const fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }
}

/// Vector stroke style with all widths and dash lengths in physical pt.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StrokeStyle {
    pub color: ColorRgba,
    pub width_pt: f32,
    pub dash_pt: Vec<f32>,
}

impl StrokeStyle {
    /// Distance into the dash cycle. Odd-length patterns repeat twice.
    pub fn dash_phase(&self, length_pt: f64) -> f32 {
        let period = self.dash_pt.iter().map(|&d| f64::from(d)).sum::<f64>()
            * if self.dash_pt.len().is_multiple_of(2) { 1. } else { 2. };
        if period > 0. {
            length_pt.rem_euclid(period) as f32
        } else {
            0.
        }
    }

    pub fn solid(color: ColorRgba, width_pt: f32) -> Self {
        Self { color, width_pt, dash_pt: Vec::new() }
    }

    pub fn dashed(color: ColorRgba, width_pt: f32, on_pt: f32, off_pt: f32) -> Self {
        Self { color, width_pt, dash_pt: vec![on_pt, off_pt] }
    }
}

fn default_shininess() -> f32 {
    24.0
}

fn default_crease_angle_deg() -> f64 {
    32.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "stroke")]
pub enum MeshEdge {
    TriangleEdges(StrokeStyle),
    ParameterGrid(StrokeStyle),
}

impl MeshEdge {
    pub fn style(&self) -> &StrokeStyle {
        match self {
            Self::TriangleEdges(s) | Self::ParameterGrid(s) => s,
        }
    }
}

/// Rendering material decoupled from underlying geometry.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MaterialSpec {
    pub base_color: ColorRgba,
    pub back_color: Option<ColorRgba>,
    pub specular: f32,
    #[serde(default = "default_shininess")]
    pub shininess: f32,
    #[serde(default = "default_crease_angle_deg")]
    pub crease_angle_deg: f64,
    pub cel_bands: Option<u8>,
    pub mesh_edge: Option<MeshEdge>,
    pub transparency: TransparencyMode,
    pub shading: ShadingMode,
}

/// Scene-level numerical and export tuning parameters (Tier 2 escape hatches).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TuningSpec {
    pub hlr_ray_bias: f64,
    pub hlr_ray_bias_min: f64,
    pub hlr_pierce_eps: f64,
    pub sil_open_ray_bias: f64,
    pub sil_smooth_normal_bias: f64,
    pub sil_smooth_view_bias: f64,
    pub sil_corner_split_deg: f64,
    pub sil_simplify_pt: f64,
    pub raster_max_px: u32,
    pub anti_seam_bevel_pt: f32,
    pub panel_border_width_pt: f32,
}

impl Default for TuningSpec {
    fn default() -> Self {
        Self {
            hlr_ray_bias: 0.0025,
            hlr_ray_bias_min: 0.012,
            hlr_pierce_eps: WorldTolerance::HLR_PIERCE_DEFAULT,
            sil_open_ray_bias: 0.004,
            sil_smooth_normal_bias: 0.0015,
            sil_smooth_view_bias: 0.0004,
            sil_corner_split_deg: 41.4,
            sil_simplify_pt: 0.35,
            raster_max_px: 420,
            anti_seam_bevel_pt: 0.18,
            panel_border_width_pt: 0.5,
        }
    }
}

/// Options controlling Bezier curve flattening and stroke miter clamping for 2D vector assets.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AssetFlattenSpec {
    pub curve_steps: usize,
    pub miter_min_cos: f64,
}

impl Default for AssetFlattenSpec {
    fn default() -> Self {
        Self { curve_steps: 10, miter_min_cos: 0.35 }
    }
}

/// Boundary closure options for surfaces of revolution (`revolve`).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct RevolveSpec {
    pub clamp_full_turn: bool,
    pub closed_v: bool,
}

impl Default for RevolveSpec {
    fn default() -> Self {
        Self { clamp_full_turn: true, closed_v: false }
    }
}

/// Parametric UV target rectangle for wrapWith.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct UVRect {
    pub u_min: f64,
    pub u_max: f64,
    pub v_min: f64,
    pub v_max: f64,
}

/// Single 2D vector shape with optional interior holes and fill/stroke styles in normalized [0, 1]^2.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VectorShape2D {
    pub exterior: Vec<[f64; 2]>,
    pub holes: Vec<Vec<[f64; 2]>>,
    pub fill: Option<ColorRgba>,
    pub stroke: Option<StrokeStyle>,
}

fn default_interpolate_true() -> bool {
    true
}

/// Decoded RGBA8 raster image for 2D stamping and curved-surface UV mapping.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RasterImage2D {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    #[serde(default = "default_interpolate_true")]
    pub interpolate: bool,
}

/// Unified 2D external or synthesized asset (SVG, PDF page, PNG/JPG, or plain text outlines).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Asset2D {
    Vector { width_pt: f64, height_pt: f64, shapes: Vec<VectorShape2D> },
    Raster { width_pt: f64, height_pt: f64, image: RasterImage2D },
}

impl Asset2D {
    pub fn size_pt(&self) -> (f64, f64) {
        match self {
            Self::Vector { width_pt, height_pt, .. } => (*width_pt, *height_pt),
            Self::Raster { width_pt, height_pt, .. } => (*width_pt, *height_pt),
        }
    }
}
