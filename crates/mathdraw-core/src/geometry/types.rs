fn default_capped_true() -> bool { true }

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
}

/// Unified geometry input accepting either a cached handle or an inline primitive.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum GeomInput {
    Handle(GeomHandle),
    Inline(PrimitiveSpec),
}

/// Periodic parameter range used for seam splitting in unwrapUV and wrapOnto.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct PeriodicRange {
    pub min: f64,
    pub max: f64,
}

/// Surface representation backing a ParametricHost for generalized wrapOnto and unwrapUV.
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
    },
}

fn identity_mat4() -> [f64; 16] {
    DMat4::IDENTITY.to_cols_array()
}

/// Analytic or grid parametric host metadata preserved across transforms, plane cuts, and booleans.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ParametricHost {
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

#[allow(clippy::too_many_arguments)]
fn eval_grid_bilinear(
    u_count: usize,
    v_count: usize,
    u_range: (f64, f64),
    v_range: (f64, f64),
    points: &[[f64; 3]],
    normals: &[[f64; 3]],
    u: f64,
    v: f64,
) -> (DVec3, DVec3) {
    let u_span = u_range.1 - u_range.0;
    let v_span = v_range.1 - v_range.0;
    let tu = if u_span.abs() <= 1e-12 { 0.0 } else { ((u - u_range.0) / u_span).clamp(0.0, 1.0) };
    let tv = if v_span.abs() <= 1e-12 { 0.0 } else { ((v - v_range.0) / v_span).clamp(0.0, 1.0) };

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

fn inverse_grid_uv(
    u_count: usize,
    v_count: usize,
    u_range: (f64, f64),
    v_range: (f64, f64),
    points: &[[f64; 3]],
    local_p: DVec3,
) -> DVec2 {
    let mut best_dist = f64::INFINITY;
    let mut best_iu = 0usize;
    let mut best_iv = 0usize;
    for iv in 0..v_count {
        for iu in 0..u_count {
            let p = DVec3::from_array(points[iv * u_count + iu]);
            let d = p.distance_squared(local_p);
            if d < best_dist {
                best_dist = d;
                best_iu = iu;
                best_iv = iv;
            }
        }
    }
    let tu = best_iu as f64 / (u_count.saturating_sub(1).max(1)) as f64;
    let tv = best_iv as f64 / (v_count.saturating_sub(1).max(1)) as f64;
    let mut u = u_range.0 + tu * (u_range.1 - u_range.0);
    let mut v = v_range.0 + tv * (v_range.1 - v_range.0);

    // Local tangent refinement checking both forward and backward grid neighbors.
    let du = (u_range.1 - u_range.0) / (u_count.saturating_sub(1).max(1)) as f64;
    let dv = (v_range.1 - v_range.0) / (v_count.saturating_sub(1).max(1)) as f64;
    let (u_lo, u_hi) = (u_range.0.min(u_range.1), u_range.0.max(u_range.1));
    let (v_lo, v_hi) = (v_range.0.min(v_range.1), v_range.0.max(v_range.1));
    let p_cur = DVec3::from_array(points[best_iv * u_count + best_iu]);
    let dp = local_p - p_cur;

    let mut pu_step = 0.0_f64;
    if best_iu + 1 < u_count {
        let pu = DVec3::from_array(points[best_iv * u_count + best_iu + 1]) - p_cur;
        let len2 = pu.length_squared();
        if len2 > 1e-12 {
            let s = dp.dot(pu) / len2;
            if s > 0.0 || best_iu == 0 {
                pu_step = s.clamp(-1.0, 1.0);
            }
        }
    }
    if pu_step == 0.0 && best_iu > 0 {
        let pu_back = p_cur - DVec3::from_array(points[best_iv * u_count + best_iu - 1]);
        let len2 = pu_back.length_squared();
        if len2 > 1e-12 {
            pu_step = (dp.dot(pu_back) / len2).clamp(-1.0, 1.0);
        }
    }
    u = (u + pu_step * du).clamp(u_lo, u_hi);

    let mut pv_step = 0.0_f64;
    if best_iv + 1 < v_count {
        let pv = DVec3::from_array(points[(best_iv + 1) * u_count + best_iu]) - p_cur;
        let len2 = pv.length_squared();
        if len2 > 1e-12 {
            let s = dp.dot(pv) / len2;
            if s > 0.0 || best_iv == 0 {
                pv_step = s.clamp(-1.0, 1.0);
            }
        }
    }
    if pv_step == 0.0 && best_iv > 0 {
        let pv_back = p_cur - DVec3::from_array(points[(best_iv - 1) * u_count + best_iu]);
        let len2 = pv_back.length_squared();
        if len2 > 1e-12 {
            pv_step = (dp.dot(pv_back) / len2).clamp(-1.0, 1.0);
        }
    }
    v = (v + pv_step * dv).clamp(v_lo, v_hi);
    DVec2::new(u, v)
}

impl ParametricHost {
    pub fn cylinder(host_id: u64, center: [f64; 3], radius: f64, z_range: (f64, f64)) -> Self {
        Self {
            host_id,
            kind: HostKind::Cylinder {
                center,
                radius,
                z_range,
            },
            u_periodic: Some(PeriodicRange { min: -PI, max: PI }),
            v_periodic: None,
            clip_planes: Vec::new(),
            transform: identity_mat4(),
        }
    }

    pub fn sphere(host_id: u64, center: [f64; 3], radius: f64) -> Self {
        Self {
            host_id,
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
        self.clip_planes.iter().all(|pl| {
            pl[0] * p.x + pl[1] * p.y + pl[2] * p.z + pl[3] >= -1e-6
        })
    }

    pub fn uv_bounds(&self) -> ((f64, f64), (f64, f64)) {
        match &self.kind {
            HostKind::Cylinder { z_range, .. } => ((-PI, PI), *z_range),
            HostKind::Sphere { .. } => ((-PI, PI), (0.0, PI)),
            HostKind::ParamGrid {
                u_range, v_range, ..
            } => (*u_range, *v_range),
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
            HostKind::ParamGrid {
                u_count,
                v_count,
                u_range,
                v_range,
                points,
                normals,
                ..
            } => eval_grid_bilinear(
                *u_count, *v_count, *u_range, *v_range, points, normals, u, v,
            ),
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
        let inv = DMat4::from_cols_array(&self.transform).inverse();
        let p = inv.transform_point3(world_p);
        match &self.kind {
            HostKind::Cylinder { center, .. } => {
                let u = (p.y - center[1]).atan2(p.x - center[0]);
                DVec2::new(u, p.z - center[2])
            }
            HostKind::Sphere { center, .. } => {
                let d = p - DVec3::from_array(*center);
                let r = d.length().max(1e-12);
                let theta = d.y.atan2(d.x);
                let phi = (d.z / r).clamp(-1.0, 1.0).acos();
                DVec2::new(theta, phi)
            }
            HostKind::ParamGrid {
                u_count,
                v_count,
                u_range,
                v_range,
                points,
                ..
            } => inverse_grid_uv(*u_count, *v_count, *u_range, *v_range, points, p),
        }
    }

    /// Applies a world-space affine transform to the host and its clip planes.
    pub fn with_transform(&self, mat: DMat4) -> Self {
        let mut updated = self.clone();
        let cur = DMat4::from_cols_array(&self.transform);
        updated.transform = (mat * cur).to_cols_array();

        let inv_t = mat.inverse().transpose();
        for plane in &mut updated.clip_planes {
            let v = inv_t * glam::DVec4::from_array(*plane);
            let n_len = DVec3::new(v.x, v.y, v.z).length().max(1e-12);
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
    Cgal,
}

/// Three transparency rendering modes defined in ARCHITECTURE.md section 4.4.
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
    pub fn solid(color: ColorRgba, width_pt: f32) -> Self {
        Self {
            color,
            width_pt,
            dash_pt: Vec::new(),
        }
    }

    pub fn dashed(color: ColorRgba, width_pt: f32, on_pt: f32, off_pt: f32) -> Self {
        Self {
            color,
            width_pt,
            dash_pt: vec![on_pt, off_pt],
        }
    }
}

fn default_shininess() -> f32 {
    24.0
}

fn default_crease_angle_deg() -> f64 {
    32.0
}

/// Rendering material decoupled from underlying geometry.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MaterialSpec {
    pub base_color: ColorRgba,
    pub specular: f32,
    #[serde(default = "default_shininess")]
    pub shininess: f32,
    #[serde(default = "default_crease_angle_deg")]
    pub crease_angle_deg: f64,
    pub cel_bands: Option<u8>,
    pub mesh_edge: Option<StrokeStyle>,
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
            hlr_pierce_eps: 1e-4,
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
pub struct AssetFlattenOpts {
    pub curve_steps: usize,
    pub miter_min_cos: f64,
}

impl Default for AssetFlattenOpts {
    fn default() -> Self {
        Self {
            curve_steps: 10,
            miter_min_cos: 0.35,
        }
    }
}

/// Boundary closure options for surfaces of revolution (`revolve`).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct RevolveOptions {
    pub clamp_full_turn: bool,
    pub closed_v: bool,
}

impl Default for RevolveOptions {
    fn default() -> Self {
        Self {
            clamp_full_turn: true,
            closed_v: false,
        }
    }
}

/// Parametric UV target rectangle for wrapOnto.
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

/// Decoded RGBA8 raster image for curved-surface UV mapping.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RasterImage2D {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Unified 2D external or synthesized asset (SVG, PDF page, PNG/JPG, or plain text outlines).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Asset2D {
    Vector {
        width_pt: f64,
        height_pt: f64,
        shapes: Vec<VectorShape2D>,
    },
    Raster {
        width_pt: f64,
        height_pt: f64,
        image: RasterImage2D,
    },
}

impl Asset2D {
    pub fn size_pt(&self) -> (f64, f64) {
        match self {
            Self::Vector {
                width_pt,
                height_pt,
                ..
            } => (*width_pt, *height_pt),
            Self::Raster {
                width_pt,
                height_pt,
                ..
            } => (*width_pt, *height_pt),
        }
    }
}
