pub mod camera;
pub mod clip_contour;
pub mod context;
pub(crate) mod crease_fit;
mod grid_hit;
pub mod hlr;
pub mod newell;
pub mod silhouette;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LineVisibility {
    HiddenLine,
    OpaqueOnly,
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind")]
pub enum FogSpec {
    Linear { color: crate::ColorRgba, start: f64, end: f64 },
    Exponential { color: crate::ColorRgba, start: f64, density: f64 },
}

impl FogSpec {
    pub fn valid(self) -> bool {
        match self {
            Self::Linear { start, end, .. } => start.is_finite() && end.is_finite() && end > start,
            Self::Exponential { start, density, .. } => start.is_finite() && density.is_finite() && density >= 0.,
        }
    }
    pub(crate) fn mix(self, depth: f64, mut shaded: crate::ColorRgba) -> crate::ColorRgba {
        let (color, amount) = match self {
            Self::Linear { color, start, end } => (color, (depth - start) / (end - start)),
            Self::Exponential { color, start, density } => (color, 1. - (-density * (depth - start).max(0.)).exp()),
        };
        let t = amount.clamp(0., 1.) as f32;
        shaded.r += (color.r - shaded.r) * t;
        shaded.g += (color.g - shaded.g) * t;
        shaded.b += (color.b - shaded.b) * t;
        shaded
    }
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct RenderSpec {
    pub background: Option<crate::ColorRgba>,
    pub fog: Option<FogSpec>,
    pub curve_visibility: LineVisibility,
    pub outline_visibility: LineVisibility,
}
impl Default for RenderSpec {
    fn default() -> Self {
        Self {
            background: None,
            fog: None,
            curve_visibility: LineVisibility::HiddenLine,
            outline_visibility: LineVisibility::OpaqueOnly,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opacity {
    Invisible,
    Translucent,
    Opaque,
}
impl Opacity {
    pub fn of(a: f32) -> Self {
        if a >= 1. {
            Self::Opaque
        } else if a > 0. {
            Self::Translucent
        } else {
            Self::Invisible
        }
    }
    pub fn blocks(self, policy: LineVisibility) -> bool {
        self == Self::Opaque || (self == Self::Translucent && policy == LineVisibility::HiddenLine)
    }
}
