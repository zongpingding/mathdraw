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

/// Analytic parametric host metadata preserved across plane cuts and booleans.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ParametricHost {
    pub host_id: u64,
    pub center: [f64; 3],
    pub radius: f64,
    pub z_range: (f64, f64),
    pub u_periodic: Option<PeriodicRange>,
    pub v_periodic: Option<PeriodicRange>,
    /// Additional clipping half-spaces: ax + by + cz + d >= 0.
    pub clip_planes: Vec<[f64; 4]>,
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

/// Rendering material decoupled from underlying geometry.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MaterialSpec {
    pub base_color: ColorRgba,
    pub specular: f32,
    pub cel_bands: Option<u8>,
    pub mesh_edge: Option<StrokeStyle>,
    pub transparency: TransparencyMode,
    pub shading: ShadingMode,
}

/// Parametric UV target rectangle for wrapOnto.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct UVRect {
    pub u_min: f64,
    pub u_max: f64,
    pub v_min: f64,
    pub v_max: f64,
}
