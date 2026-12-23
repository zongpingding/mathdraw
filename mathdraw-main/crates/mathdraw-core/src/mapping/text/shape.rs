use super::{font::tag, positioned, FontInstance, FontSpec, TextError};
use rustybuzz::{Direction, Feature, UnicodeBuffer};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use ttf_parser::Tag;

pub const MAX_TEXT_BYTES: usize = 256 * 1024;
pub const MAX_GLYPHS: usize = 65536;
const MAX_FEATURES: usize = 128;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum TextDirection {
    LeftToRight,
    RightToLeft,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct ShapingSpec {
    pub features: Vec<(String, u32)>,
    pub language: Option<String>,
    pub script: Option<String>,
    pub direction: Option<TextDirection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextSpec {
    pub font: FontSpec,
    pub shaping: ShapingSpec,
    pub size_pt: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TextMetrics {
    pub advance: [f64; 2],
    pub ink: Option<[f64; 4]>,
    pub ascent: f64,
    pub descent: f64,
    pub line_gap: f64,
    pub baseline: [f64; 2],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PositionedGlyph {
    pub gid: u16,
    pub cluster: Option<[usize; 2]>,
    pub transform: super::GlyphTransform,
    pub font_id: Option<[u8; 32]>,
    pub advance: [f64; 2],
    pub offset: [f64; 2],
    pub origin: [f64; 2],
}

#[derive(Clone)]
pub struct GlyphRun {
    pub font: Arc<FontInstance>,
    pub text: Option<String>,
    pub size_pt: f64,
    pub metrics: TextMetrics,
    pub items: Vec<PositionedGlyph>,
}

impl std::fmt::Debug for GlyphRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlyphRun")
            .field("font", &self.font)
            .field("metrics", &self.metrics)
            .field("glyphs", &self.items.len())
            .finish()
    }
}

fn features(spec: &ShapingSpec) -> Result<Vec<Feature>, TextError> {
    if spec.features.len() > MAX_FEATURES {
        return Err(TextError::limit("OpenType features"));
    }
    let mut seen = HashSet::new();
    spec.features
        .iter()
        .map(|(name, value)| {
            let bytes = tag(name)
                .filter(|bytes| seen.insert(*bytes))
                .ok_or_else(|| TextError::new("INVALID_FEATURE", "invalid or repeated OpenType tag"))?;
            Ok(Feature::new(Tag::from_bytes(&bytes), *value, ..))
        })
        .collect()
}

fn buffer(spec: &ShapingSpec, text: &str) -> Result<UnicodeBuffer, TextError> {
    if text.len() > MAX_TEXT_BYTES || text.chars().count() > MAX_GLYPHS {
        return Err(TextError::limit("UTF-8 input or scalar count"));
    }
    if let Some((i, c)) = text.char_indices().find(|(_, c)| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')) {
        return Err(TextError::new(
            "INVALID_TEXT",
            format!("control or line break at bytes {i}..{}", i + c.len_utf8()),
        ));
    }
    let mut b = UnicodeBuffer::new();
    b.push_str(text);
    if let Some(d) = spec.direction {
        b.set_direction(match d {
            TextDirection::LeftToRight => Direction::LeftToRight,
            TextDirection::RightToLeft => Direction::RightToLeft,
        });
    }
    if let Some(s) = &spec.script {
        let err = || TextError::new("INVALID_SCRIPT", "expected four ASCII letters");
        if s.len() != 4 || !s.bytes().all(|c| c.is_ascii_alphabetic()) {
            return Err(err());
        }
        b.set_script(s.parse().map_err(|_| err())?);
    }
    if let Some(s) = &spec.language {
        let err = || TextError::new("INVALID_LANGUAGE", "invalid language tag");
        let valid = |part: &str| (1..=8).contains(&part.len()) && part.bytes().all(|c| c.is_ascii_alphanumeric());
        if s.len() > 63 || !s.starts_with(|c: char| c.is_ascii_alphabetic()) || !s.split('-').all(valid) {
            return Err(err());
        }
        b.set_language(s.parse().map_err(|_| err())?);
    }
    b.guess_segment_properties();
    Ok(b)
}

fn clusters(shaped: &rustybuzz::GlyphBuffer, text: &str) -> Result<BTreeMap<usize, usize>, TextError> {
    if shaped.len() > MAX_GLYPHS {
        return Err(TextError::limit("shaped glyph count"));
    }
    let mut ends = BTreeMap::new();
    for info in shaped.glyph_infos() {
        let start = info.cluster as usize;
        if start >= text.len() || !text.is_char_boundary(start) {
            return Err(TextError::new("INVALID_CLUSTER", "not a UTF-8 source boundary"));
        }
        ends.insert(start, 0);
    }
    let mut next = text.len();
    for (&start, end) in ends.iter_mut().rev() {
        *end = next;
        next = start;
    }
    if next != 0 {
        return Err(TextError::new("INVALID_CLUSTER", "missing source prefix"));
    }
    Ok(ends)
}

fn positions(
    shaped: &rustybuzz::GlyphBuffer,
    text: &str,
    scale: f64,
) -> Result<(Vec<PositionedGlyph>, [f64; 2]), TextError> {
    let ends = clusters(shaped, text)?;
    let mut pen = [0., 0.];
    let mut items = Vec::with_capacity(shaped.len());
    let pair = |x: i32, y: i32| [f64::from(x) * scale, f64::from(y) * scale];
    for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
        let start = info.cluster as usize;
        let end = ends[&start];
        let gid = u16::try_from(info.glyph_id).map_err(|_| TextError::new("INVALID_GLYPH", "GID exceeds 16 bits"))?;
        if gid == 0 {
            return Err(TextError::new("MISSING_GLYPH", format!("missing glyph at bytes {start}..{end}")));
        }
        let offset = pair(pos.x_offset, pos.y_offset);
        let advance = pair(pos.x_advance, pos.y_advance);
        let origin = [pen[0] + offset[0], pen[1] + offset[1]];
        pen = [pen[0] + advance[0], pen[1] + advance[1]];
        if !origin.iter().chain(&pen).all(|n| n.is_finite()) {
            return Err(TextError::limit("position range"));
        }
        items.push(PositionedGlyph {
            gid,
            cluster: Some([start, end]),
            transform: super::IDENTITY,
            font_id: None,
            offset,
            advance,
            origin,
        });
    }
    Ok((items, pen))
}

impl FontInstance {
    pub fn shape(self: &Arc<Self>, spec: &ShapingSpec, size_pt: f64, text: &str) -> Result<GlyphRun, TextError> {
        self.shape_inner(spec, size_pt, text).map_err(|e| e.context(self, "shapeText"))
    }

    fn shape_inner(self: &Arc<Self>, spec: &ShapingSpec, size_pt: f64, text: &str) -> Result<GlyphRun, TextError> {
        let face = rustybuzz::Face::from_face(self.face()?);
        let scale = positioned::scale(size_pt, face.as_ref().units_per_em())?;
        #[cfg(test)]
        SHAPES.with(|n| n.set(n.get() + 1));
        let shaped = rustybuzz::shape(&face, &features(spec)?, buffer(spec, text)?);
        let (items, advance) = positions(&shaped, text, scale)?;
        self.assemble(&face, size_pt, advance, Some(text.into()), items)
    }
}

#[cfg(test)]
thread_local! { static SHAPES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

pub fn shape_text(spec: &TextSpec, text: &str) -> Result<GlyphRun, TextError> {
    Arc::new(FontInstance::load(&spec.font)?).shape(&spec.shaping, spec.size_pt, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positioned_round_trip_does_not_shape_or_reapply_offsets() {
        let font = Arc::new(FontInstance::load(&FontSpec::default()).unwrap());
        let original = font.shape(&ShapingSpec::default(), 12., "AV To").unwrap();
        let n = SHAPES.get();
        let rebuild = |items, advance| font.positioned(12., advance, original.text.clone(), items).unwrap();
        let copy = rebuild(original.items.clone(), original.metrics.advance);
        assert_eq!(original.metrics, copy.metrics);
        assert_eq!(original.items, copy.items);
        let before = original.outlines().unwrap();
        let encode = |paths: &Vec<crate::PathCmd>| serde_json::to_vec(paths).unwrap();
        assert!(before.iter().zip(copy.outlines().unwrap()).all(|(a, b)| encode(a) == encode(&b)));
        let mut items = copy.items;
        items[1].origin[1] += 3.;
        items[1].offset = [4., 9.];
        let moved = rebuild(items, [55., -2.]);
        assert_eq!(moved.metrics.advance, [55., -2.]);
        assert_eq!(moved.items[1].origin[1], 3.);
        assert_eq!(original.items[1].origin[1], 0.);
        for (i, path) in moved.outlines().unwrap().iter().enumerate() {
            if i != 1 {
                assert_eq!(encode(path), encode(&before[i]));
                assert_eq!(moved.items[i], original.items[i]);
            }
        }
        let first = |path: &[crate::PathCmd]| match path[0] {
            crate::PathCmd::MoveTo { x, y } => [x, y],
            _ => panic!("expected initial move"),
        };
        let [x, y] = first(&before[1]);
        assert_eq!(first(&moved.outlines().unwrap()[1]), [x, y + 3.]);
        assert_eq!(SHAPES.get(), n);
    }
}
