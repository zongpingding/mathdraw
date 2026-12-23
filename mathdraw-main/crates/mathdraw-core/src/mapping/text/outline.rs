use super::{FontInstance, GlyphRun, PositionedGlyph, TextError};
use crate::PathCmd;
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};
use std::collections::HashMap;
use ttf_parser::{Face, GlyphId, OutlineBuilder};

pub const MAX_COMMANDS: usize = 512 * 1024;

#[derive(Default)]
struct Collector {
    path: BezPath,
    overflow: bool,
}

impl Collector {
    fn push(&mut self, element: PathEl) {
        if self.path.elements().len() >= MAX_COMMANDS {
            self.overflow = true;
        } else {
            self.path.push(element);
        }
    }
}

fn point(x: f32, y: f32) -> Point {
    Point::new(x.into(), y.into())
}

impl OutlineBuilder for Collector {
    fn move_to(&mut self, x: f32, y: f32) {
        self.push(PathEl::MoveTo(point(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.push(PathEl::LineTo(point(x, y)));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.push(PathEl::QuadTo(point(x1, y1), point(x, y)));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.push(PathEl::CurveTo(point(x1, y1), point(x2, y2), point(x, y)));
    }
    fn close(&mut self) {
        self.push(PathEl::ClosePath);
    }
}

fn read(face: &Face<'_>, gid: u16) -> Result<BezPath, TextError> {
    if gid >= face.number_of_glyphs() {
        return Err(TextError::new("INVALID_GLYPH", format!("GID {gid} outside face")));
    }
    let id = GlyphId(gid);
    let mut collector = Collector::default();
    let bounds = face.outline_glyph(id, &mut collector);
    if collector.overflow {
        return Err(TextError::limit("glyph path"));
    }
    if face.is_color_glyph(id)
        || face.glyph_svg_image(id).is_some()
        || (bounds.is_none() && face.glyph_raster_image(id, u16::MAX).is_some())
    {
        return Err(TextError::new("UNSUPPORTED_GLYPH", format!("image glyph {gid}")));
    }
    if bounds.is_none() && !collector.path.elements().is_empty() {
        return Err(TextError::new("INVALID_OUTLINE", format!("incomplete glyph {gid}")));
    }
    Ok(collector.path)
}

fn matrix(item: &PositionedGlyph, scale: f64) -> Affine {
    let [a, b, c, d] = item.transform.map(|x| x * scale);
    Affine::new([a, b, c, d, item.origin[0], item.origin[1]])
}

pub(super) fn bounds(face: &Face<'_>, items: &[PositionedGlyph], scale: f64) -> Result<Option<[f64; 4]>, TextError> {
    let mut cache = HashMap::new();
    let mut union: Option<Rect> = None;
    let mut budget = MAX_COMMANDS;
    for (i, item) in items.iter().enumerate() {
        let path = match cache.entry(item.gid) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => entry.insert(read(face, item.gid)?),
        };
        budget = budget.checked_sub(path.elements().len()).ok_or_else(|| TextError::limit("run path commands"))?;
        if path.is_empty() {
            continue;
        }
        let mut placed = path.clone();
        placed.apply_affine(matrix(item, scale));
        if !placed.is_finite() {
            return Err(TextError::new("INVALID_POSITION", format!("glyph {i}: coordinate overflow")));
        }
        let r = placed.bounding_box();
        if !r.is_finite() {
            return Err(TextError::limit("ink range"));
        }
        union = Some(union.map_or(r, |u| u.union(r)));
    }
    Ok(union.map(|r| [r.x0, r.y0, r.x1, r.y1]))
}

fn place(path: &BezPath, matrix: Affine) -> Vec<PathCmd> {
    let x = |p: Point| (matrix * p).x;
    let y = |p: Point| (matrix * p).y;
    path.elements()
        .iter()
        .map(|el| match *el {
            PathEl::MoveTo(p) => PathCmd::MoveTo { x: x(p), y: y(p) },
            PathEl::LineTo(p) => PathCmd::LineTo { x: x(p), y: y(p) },
            PathEl::QuadTo(a, p) => PathCmd::QuadTo { x1: x(a), y1: y(a), x: x(p), y: y(p) },
            PathEl::CurveTo(a, b, p) => PathCmd::CubicTo { x1: x(a), y1: y(a), x2: x(b), y2: y(b), x: x(p), y: y(p) },
            PathEl::ClosePath => PathCmd::Close,
        })
        .collect()
}

impl FontInstance {
    pub fn glyph_outline(&self, gid: u16) -> Result<Vec<PathCmd>, TextError> {
        let face = self.face()?;
        let path = read(&face, gid).map_err(|e| e.context(self, "glyphOutline"))?;
        Ok(place(&path, Affine::scale(1. / f64::from(face.units_per_em()))))
    }
}

impl GlyphRun {
    pub fn outlines(&self) -> Result<Vec<Vec<PathCmd>>, TextError> {
        let face = self.font.face()?;
        let scale = self.size_pt / f64::from(face.units_per_em());
        let mut remaining = MAX_COMMANDS;
        let mut paths = HashMap::new();
        let mut output = Vec::with_capacity(self.items.len());
        for item in &self.items {
            let path = match paths.entry(item.gid) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => entry.insert(read(&face, item.gid)?),
            };
            remaining =
                remaining.checked_sub(path.elements().len()).ok_or_else(|| TextError::limit("run outline commands"))?;
            output.push(place(path, matrix(item, scale)));
        }
        Ok(output)
    }
}
