use crate::tolerance::WorldTolerance;
fn default_capped_true() -> bool {
    true
}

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

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum RingAxis {
    U,
    V,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineJoin {
    Miter,
    Round,
    Bevel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineCap {
    Butt,
    Round,
    Square,
}

fn read_width<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    let value = f64::deserialize(d)?;
    let width = value as f32;
    if !width.is_finite() || value < 0. || (value > 0. && width == 0.) {
        return Err(serde::de::Error::custom("width_pt must be a finite nonnegative stroke width"));
    }
    Ok(width)
}

fn read_miter<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    let value = f64::deserialize(d)?;
    if value < 1. || !(value as f32).is_finite() {
        return Err(serde::de::Error::custom("miter_limit must be finite and at least one"));
    }
    Ok(value as f32)
}

fn read_dash<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<f32>, D::Error> {
    let dash = Vec::<f32>::deserialize(d)?;
    let period = dash.iter().sum::<f32>() * if dash.len().is_multiple_of(2) { 1. } else { 2. };
    if !dash.is_empty() && (!period.is_finite() || period <= 0. || dash.iter().any(|v| *v < 0.)) {
        return Err(serde::de::Error::custom("dash_pt requires nonnegative lengths and a finite positive period"));
    }
    Ok(dash)
}

/// Vector stroke style with all widths and dash lengths in physical pt.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StrokeStyle {
    pub color: ColorRgba,
    #[serde(deserialize_with = "read_width")]
    pub width_pt: f32,
    #[serde(deserialize_with = "read_dash")]
    pub dash_pt: Vec<f32>,
    pub line_join: LineJoin,
    pub line_cap: LineCap,
    #[serde(deserialize_with = "read_miter")]
    pub miter_limit: f32,
}

impl StrokeStyle {
    /// Shared SVG attributes for native paths and vector asset construction.
    pub fn svg_pen_attrs(&self) -> String {
        let join = match self.line_join {
            LineJoin::Miter => "miter",
            LineJoin::Round => "round",
            LineJoin::Bevel => "bevel",
        };
        let cap = match self.line_cap {
            LineCap::Butt => "butt",
            LineCap::Round => "round",
            LineCap::Square => "square",
        };
        let mut attrs =
            format!(r#"stroke-linecap="{cap}" stroke-linejoin="{join}" stroke-miterlimit="{}""#, self.miter_limit);
        if !self.dash_pt.is_empty() {
            let dash = self.dash_pt.iter().map(f32::to_string).collect::<Vec<_>>().join(" ");
            attrs.push_str(&format!(r#" stroke-dasharray="{dash}""#));
        }
        attrs
    }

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
        Self {
            color,
            width_pt,
            dash_pt: Vec::new(),
            line_join: LineJoin::Round,
            line_cap: LineCap::Round,
            miter_limit: crate::tolerance::asset::STROKE_MITER_DEFAULT as f32,
        }
    }

    pub fn dashed(color: ColorRgba, width_pt: f32, on_pt: f32, off_pt: f32) -> Self {
        Self { dash_pt: vec![on_pt, off_pt], ..Self::solid(color, width_pt) }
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

/// Options controlling Bezier curve flattening for 2D vector assets.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AssetFlattenSpec {
    pub curve_steps: usize,
}

impl Default for AssetFlattenSpec {
    fn default() -> Self {
        Self { curve_steps: 10 }
    }
}

/// Normal construction for indexed polygon meshes. None preserves the normal of each polygon.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolyhedronSpec {
    pub crease_angle_deg: Option<f64>,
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

/// Runtime assets retain immutable font snapshots. Only handles cross the wire.
#[derive(Clone, Debug)]
pub enum Asset2D {
    Text(crate::text::TextAsset),
    Vector { width_pt: f64, height_pt: f64, shapes: Vec<VectorShape2D> },
    Raster { width_pt: f64, height_pt: f64, image: RasterImage2D },
}

impl Asset2D {
    pub fn size_pt(&self) -> (f64, f64) {
        match self {
            Self::Text(text) => text.size_pt(),
            Self::Vector { width_pt, height_pt, .. } => (*width_pt, *height_pt),
            Self::Raster { width_pt, height_pt, .. } => (*width_pt, *height_pt),
        }
    }
}
