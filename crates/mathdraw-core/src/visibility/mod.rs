pub mod camera;
pub mod clip_contour;
pub mod context;
pub mod hlr;
pub mod newell;
pub mod silhouette;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LineVisibility {
    HiddenLine,
    OpaqueOnly,
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct RenderOptions {
    pub curve_visibility: LineVisibility,
    pub outline_visibility: LineVisibility,
}
impl Default for RenderOptions {
    fn default() -> Self {
        Self { curve_visibility: LineVisibility::HiddenLine, outline_visibility: LineVisibility::OpaqueOnly }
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
