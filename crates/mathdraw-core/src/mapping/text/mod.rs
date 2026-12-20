//! Single-run OpenType shaping. Positions are baseline-relative PostScript points.
mod asset;
pub use asset::{Placement, TextAsset};
mod font;
mod outline;
mod positioned;
pub use positioned::{GlyphTransform, PositionedRunSpec, IDENTITY};
mod shape;

pub use font::{FontInstance, FontKey, FontSpec, MAX_FONT_BYTES};
pub use outline::MAX_COMMANDS;
pub use shape::{
    shape_text, GlyphRun, PositionedGlyph, ShapingSpec, TextDirection, TextMetrics, TextSpec, MAX_GLYPHS,
    MAX_TEXT_BYTES,
};

#[derive(Debug, Clone)]
pub struct TextError {
    pub code: &'static str,
    pub message: String,
}

impl TextError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }

    fn limit(what: &str) -> Self {
        Self::new("TEXT_LIMIT", format!("{what} exceeds budget"))
    }

    fn context(mut self, font: &FontInstance, operation: &str) -> Self {
        self.message = format!("{operation} font {}: {}", font.short_id(), self.message);
        self
    }
}

impl std::fmt::Display for TextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for TextError {}
