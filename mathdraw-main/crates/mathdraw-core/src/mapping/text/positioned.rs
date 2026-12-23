use super::{
    outline, FontInstance, FontSpec, GlyphRun, PositionedGlyph, TextError, TextMetrics, MAX_GLYPHS, MAX_TEXT_BYTES,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Arc;
use ttf_parser::Face;

pub type GlyphTransform = [f64; 4];
pub const IDENTITY: GlyphTransform = [1., 0., 0., 1.];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PositionedRunSpec {
    pub font: FontSpec,
    pub size_pt: f64,
    pub advance: [f64; 2],
    pub text: Option<String>,
}

pub(super) fn scale(size_pt: f64, upem: u16) -> Result<f64, TextError> {
    let scale = size_pt / f64::from(upem);
    if !size_pt.is_finite() || scale <= 0. || !(scale * f64::from(u16::MAX)).is_finite() {
        return Err(TextError::new("INVALID_TEXT_SIZE", "expected a representable positive point size"));
    }
    Ok(scale)
}

fn validate_item(item: &PositionedGlyph, i: usize, count: u16, font_id: &[u8; 32]) -> Result<(), TextError> {
    let error = |code, reason: &str| TextError::new(code, format!("glyph {i}: {reason}"));
    if item.gid >= count {
        return Err(error("INVALID_GLYPH", "GID outside font face"));
    }
    if item.font_id.as_ref().is_some_and(|key| key != font_id) {
        return Err(error("FONT_MISMATCH", "font instance differs from original"));
    }
    if !item.origin.iter().chain(&item.advance).chain(&item.offset).chain(&item.transform).all(|v| v.is_finite()) {
        return Err(error("INVALID_POSITION", "non-finite position or transform"));
    }
    let [a, b, c, d] = item.transform;
    let determinant = a * d - b * c;
    if !determinant.is_finite() || determinant == 0. {
        return Err(error("INVALID_POSITION", "singular or unrepresentable matrix"));
    }
    Ok(())
}

fn validate_mapping(text: Option<&str>, items: &[PositionedGlyph]) -> Result<(), TextError> {
    let mut ranges = BTreeSet::new();
    for (i, item) in items.iter().enumerate() {
        match (text, item.cluster) {
            (None, None) => (),
            (Some(s), Some([a, b])) if a < b && s.get(a..b).is_some() => {
                ranges.insert((a, b));
            }
            _ => {
                return Err(TextError::new(
                    "INVALID_CLUSTER",
                    format!("glyph {i}: missing or inconsistent source range"),
                ))
            }
        }
    }
    let mut next = 0;
    for (a, b) in ranges {
        if a != next {
            return Err(TextError::new("INVALID_CLUSTER", format!("gap or overlap at byte {a}")));
        }
        next = b;
    }
    if next != text.map_or(0, str::len) {
        return Err(TextError::new("INVALID_CLUSTER", format!("unmapped source after byte {next}")));
    }
    Ok(())
}

impl FontInstance {
    pub fn positioned(
        self: &Arc<Self>,
        size_pt: f64,
        advance: [f64; 2],
        text: Option<String>,
        items: Vec<PositionedGlyph>,
    ) -> Result<GlyphRun, TextError> {
        self.assemble(&self.face()?, size_pt, advance, text, items)
            .map_err(|e| e.context(self, "glyphRunFromPositioned"))
    }

    pub(super) fn assemble(
        self: &Arc<Self>,
        face: &Face<'_>,
        size_pt: f64,
        advance: [f64; 2],
        text: Option<String>,
        mut items: Vec<PositionedGlyph>,
    ) -> Result<GlyphRun, TextError> {
        let scale = scale(size_pt, face.units_per_em())?;
        if items.len() > MAX_GLYPHS || text.as_ref().is_some_and(|s| s.len() > MAX_TEXT_BYTES) {
            return Err(TextError::limit("positioned glyphs or UTF-8 mapping"));
        }
        if !advance.iter().all(|c| c.is_finite()) {
            return Err(TextError::new("INVALID_POSITION", "non-finite logical advance"));
        }
        let id = self.key().fingerprint();
        for (i, item) in items.iter_mut().enumerate() {
            validate_item(item, i, face.number_of_glyphs(), &id)?;
            item.font_id = Some(id);
        }
        validate_mapping(text.as_deref(), &items)?;
        let metrics = TextMetrics {
            advance,
            ink: outline::bounds(face, &items, scale)?,
            ascent: f64::from(face.ascender()).abs() * scale,
            descent: -f64::from(face.descender()).abs() * scale,
            line_gap: f64::from(face.line_gap()) * scale,
            baseline: [0.; 2],
        };
        Ok(GlyphRun { font: self.clone(), text, size_pt, metrics, items })
    }
}
