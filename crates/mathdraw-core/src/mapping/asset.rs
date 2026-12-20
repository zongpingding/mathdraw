use crate::tolerance::asset;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use glam::DVec2;
use hayro_svg::hayro_interpret::InterpreterSettings;
use hayro_svg::hayro_syntax::Pdf;
use hayro_svg::{RenderCache, SvgRenderSettings};

use crate::FillRule;
use usvg::tiny_skia_path::{Path as VectorPath, PathSegment, PathStroker};

use crate::types::{Asset2D, AssetFlattenSpec, ColorRgba, RasterImage2D, VectorShape2D};

pub(super) static DEFAULT_FONT_BYTES: &[u8] = include_bytes!("../../assets/LiberationSans-Regular.ttf");

/// Cached pure-Rust PDF document supporting repeated 1-based page extraction.
#[derive(Clone, Debug)]
pub struct PdfDocData {
    pub bytes: Arc<Vec<u8>>,
    pub page_count: usize,
}

/// Group compound subpaths by even-odd parity using the same regularizer as assets.
pub fn group_rings_with_holes(rings: Vec<Vec<DVec2>>) -> Vec<(Vec<DVec2>, Vec<Vec<DVec2>>)> {
    let points = |ring: Vec<[f64; 2]>| ring.into_iter().map(DVec2::from).collect();
    regularize(rings, FillRule::EvenOdd)
        .into_iter()
        .map(|r| (points(r.outer), r.holes.into_iter().map(points).collect()))
        .collect()
}

fn regularize(rings: Vec<Vec<DVec2>>, rule: FillRule) -> Vec<crate::ProfileRegion> {
    let rings = rings.into_iter().map(|r| r.into_iter().map(|p| p.to_array()).collect()).collect::<Vec<_>>();
    crate::region2::regularize_rings(&rings, rule).components
}

fn push_dedup(ring: &mut Vec<DVec2>, pt: DVec2) {
    if ring.last().is_none_or(|&q| q.distance_squared(pt) > asset::RING_DEDUP_SQ) {
        ring.push(pt);
    }
}

fn flatten_quad(ring: &mut Vec<DVec2>, p0: DVec2, p1: DVec2, p2: DVec2, steps: usize) {
    for s in 1..=steps {
        let t = s as f64 / steps as f64;
        let mt = 1.0 - t;
        let pt = p0 * (mt * mt) + p1 * (2.0 * mt * t) + p2 * (t * t);
        push_dedup(ring, pt);
    }
}

fn flatten_cubic(ring: &mut Vec<DVec2>, p0: DVec2, p1: DVec2, p2: DVec2, p3: DVec2, steps: usize) {
    for s in 1..=steps {
        let t = s as f64 / steps as f64;
        let mt = 1.0 - t;
        let pt = p0 * (mt * mt * mt) + p1 * (3.0 * mt * mt * t) + p2 * (3.0 * mt * t * t) + p3 * (t * t * t);
        push_dedup(ring, pt);
    }
}

fn apply_usvg_xf(xf: usvg::Transform, x: f32, y: f32) -> DVec2 {
    let tx = xf.sx as f64 * x as f64 + xf.kx as f64 * y as f64 + xf.tx as f64;
    let ty = xf.ky as f64 * x as f64 + xf.sy as f64 * y as f64 + xf.ty as f64;
    DVec2::new(tx, ty)
}

fn extract_usvg_rings(path: &VectorPath, xf: usvg::Transform, curve_steps: usize) -> Vec<Vec<DVec2>> {
    let q_steps = curve_steps.max(2);
    let c_steps = curve_steps.max(2);
    let mut rings: Vec<Vec<DVec2>> = Vec::new();
    let mut cur: Vec<DVec2> = Vec::new();
    let mut last = DVec2::ZERO;

    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(p) => {
                if cur.len() >= 2 {
                    rings.push(std::mem::take(&mut cur));
                } else {
                    cur.clear();
                }
                last = apply_usvg_xf(xf, p.x, p.y);
                cur.push(last);
            }
            PathSegment::LineTo(p) => {
                last = apply_usvg_xf(xf, p.x, p.y);
                push_dedup(&mut cur, last);
            }
            PathSegment::QuadTo(p1, p2) => {
                let c1 = apply_usvg_xf(xf, p1.x, p1.y);
                let c2 = apply_usvg_xf(xf, p2.x, p2.y);
                flatten_quad(&mut cur, last, c1, c2, q_steps);
                last = c2;
            }
            PathSegment::CubicTo(p1, p2, p3) => {
                let c1 = apply_usvg_xf(xf, p1.x, p1.y);
                let c2 = apply_usvg_xf(xf, p2.x, p2.y);
                let c3 = apply_usvg_xf(xf, p3.x, p3.y);
                flatten_cubic(&mut cur, last, c1, c2, c3, c_steps);
                last = c3;
            }
            PathSegment::Close => {
                if cur.len() < 2 {
                    cur.clear();
                    continue;
                }
                if cur.len() > 2 && cur.first().unwrap().distance(*cur.last().unwrap()) < asset::CONTOUR_CLOSE {
                    cur.pop();
                }
                rings.push(std::mem::take(&mut cur));
            }
        }
    }
    if cur.len() >= 2 {
        rings.push(cur);
    }
    rings
}

fn paint_to_rgba(paint: &usvg::Paint, opacity: f32) -> Option<ColorRgba> {
    match paint {
        usvg::Paint::Color(c) => Some(ColorRgba::new(
            c.red as f32 / 255.0,
            c.green as f32 / 255.0,
            c.blue as f32 / 255.0,
            opacity.clamp(0.0, 1.0),
        )),
        usvg::Paint::LinearGradient(g) => g.stops().first().map(|s| {
            let c = s.color();
            ColorRgba::new(
                c.red as f32 / 255.0,
                c.green as f32 / 255.0,
                c.blue as f32 / 255.0,
                (opacity * s.opacity().get()).clamp(0.0, 1.0),
            )
        }),
        usvg::Paint::RadialGradient(g) => g.stops().first().map(|s| {
            let c = s.color();
            ColorRgba::new(
                c.red as f32 / 255.0,
                c.green as f32 / 255.0,
                c.blue as f32 / 255.0,
                (opacity * s.opacity().get()).clamp(0.0, 1.0),
            )
        }),
        usvg::Paint::Pattern(_) => None,
    }
}

struct VectorCollector {
    shapes: Vec<VectorShape2D>,
    steps: usize,
}

impl VectorCollector {
    fn group(&mut self, group: &usvg::Group, parent: usvg::Transform, opacity: f32) -> Result<(), String> {
        // Compose local transforms once, including viewBox and nested use nodes.
        let xf = parent.pre_concat(group.transform());
        let alpha = opacity * group.opacity().get();
        for node in group.children() {
            match node {
                usvg::Node::Group(g) => self.group(g, xf, alpha)?,
                usvg::Node::Path(p) if p.is_visible() => self.path(p, xf, alpha)?,
                _ => {}
            }
        }
        Ok(())
    }

    fn path(&mut self, p: &usvg::Path, xf: usvg::Transform, alpha: f32) -> Result<(), String> {
        let first = self.shapes.len();
        if let Some(fill) = p.fill() {
            let rule = match fill.rule() {
                usvg::FillRule::NonZero => FillRule::NonZero,
                usvg::FillRule::EvenOdd => FillRule::EvenOdd,
            };
            let color = paint_to_rgba(fill.paint(), alpha * fill.opacity().get());
            self.paint(p.data(), xf, rule, color);
        }
        let split = self.shapes.len();
        if let Some(stroke) = p.stroke() {
            let color = paint_to_rgba(stroke.paint(), alpha * stroke.opacity().get());
            if let Some(outline) = stroke_outline(p.data(), stroke, xf)? {
                self.paint(&outline, xf, FillRule::NonZero, color);
            }
        }
        if p.paint_order() == usvg::PaintOrder::StrokeAndFill {
            self.shapes[first..].rotate_left(split - first);
        }
        Ok(())
    }

    fn paint(&mut self, path: &VectorPath, xf: usvg::Transform, rule: FillRule, fill: Option<ColorRgba>) {
        if fill.is_none() {
            return;
        }
        let rings = extract_usvg_rings(path, xf, self.steps);
        self.shapes.extend(regularize(rings, rule).into_iter().map(|r| VectorShape2D {
            exterior: r.outer,
            holes: r.holes,
            fill,
            stroke: None,
        }));
    }

    fn finish(mut self, size: usvg::Size, page: bool) -> Asset2D {
        let canvas = DVec2::new(size.width().into(), size.height().into());
        let mut lo = DVec2::ZERO;
        let mut extent = canvas;
        if !page && !self.shapes.is_empty() {
            lo = DVec2::splat(f64::INFINITY);
            let mut hi = -lo;
            for p in self.shapes.iter().flat_map(|s| &s.exterior).copied().map(DVec2::from) {
                lo = lo.min(p);
                hi = hi.max(p);
            }
            extent = (hi - lo).max(DVec2::splat(asset::EXTENT_MIN));
        }
        for shape in &mut self.shapes {
            for p in shape.exterior.iter_mut().chain(shape.holes.iter_mut().flatten()) {
                let pos = (DVec2::from(*p) - lo) / extent;
                *p = [pos.x, 1. - pos.y];
            }
        }
        let shapes = if page { clip_page(self.shapes) } else { self.shapes };
        Asset2D::Vector { width_pt: extent.x, height_pt: extent.y, shapes }
    }
}

/// Dash and expand in local coordinates so a nonuniform transform acts on the entire ink.
fn stroke_outline(path: &VectorPath, stroke: &usvg::Stroke, xf: usvg::Transform) -> Result<Option<VectorPath>, String> {
    // With flat caps a pattern consisting solely of dots has no ink.
    if stroke.linecap() == usvg::LineCap::Butt
        && stroke.dasharray().is_some_and(|ds| ds.iter().step_by(2).all(|&d| d == 0.))
    {
        return Ok(None);
    }
    let mut pen = stroke.to_tiny_skia();
    let scale = PathStroker::compute_resolution_scale(&xf);
    let dashed;
    let center = if let Some(pattern) = pen.dash.take() {
        dashed = path.dash(&pattern, scale);
        match &dashed {
            Some(p) => p,
            None if entirely_in_gap(path, stroke) => return Ok(None),
            None => return Err("Cannot dash path within the vector expansion budget".into()),
        }
    } else {
        path
    };
    if let Some(outline) = center.stroke(&pen, scale) {
        return Ok(Some(outline));
    }
    if center.bounds().width() == 0. && center.bounds().height() == 0. {
        return Ok(None);
    }
    Err("Could not expand vector stroke".into())
}

fn entirely_in_gap(path: &VectorPath, stroke: &usvg::Stroke) -> bool {
    let Some(dashes) = stroke.dasharray() else { return false };
    let mut phase = stroke.dashoffset().rem_euclid(dashes.iter().sum());
    for (index, length) in dashes.iter().enumerate() {
        if phase < *length {
            let length_left = length - phase;
            // The control polygon bounds arc length from above, including a closing edge.
            let length = path.points().windows(2).map(|p| p[0].distance(p[1])).sum::<f32>();
            let closed = path.verbs().contains(&usvg::tiny_skia_path::PathVerb::Close);
            return index % 2 == 1 && length * if closed { 2. } else { 1. } <= length_left;
        }
        phase -= length;
    }
    false
}

// Clip crossings at the page edges without moving individual control vertices.
fn clip_page(shapes: Vec<VectorShape2D>) -> Vec<VectorShape2D> {
    use crate::{region_bool, ProfileRegion, Region2Data, RegionOp};
    let page = Region2Data {
        components: vec![ProfileRegion { outer: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]], holes: vec![] }],
    };
    let mut result = vec![];
    for shape in shapes {
        if shape.exterior.iter().flatten().all(|x| (0.0..=1.0).contains(x)) {
            result.push(shape);
            continue;
        }
        let src = Region2Data { components: vec![ProfileRegion { outer: shape.exterior, holes: shape.holes }] };
        for part in region_bool(RegionOp::Intersect, &src, &page).components {
            result.push(VectorShape2D {
                exterior: part.outer,
                holes: part.holes,
                fill: shape.fill,
                stroke: shape.stroke.clone(),
            });
        }
    }
    result
}

/// Parses raw SVG bytes into a normalized multi-color Vector Asset2D using pure Rust `usvg`.
pub fn load_svg_bytes(bytes: &[u8]) -> Result<Asset2D, String> {
    load_svg_bytes_with(bytes, &AssetFlattenSpec::default())
}

/// Parses raw SVG bytes into a normalized Asset2D with explicit curve flattening options.
pub fn load_svg_bytes_with(bytes: &[u8], flatten: &AssetFlattenSpec) -> Result<Asset2D, String> {
    parse_vector(bytes, flatten, false)
}

fn parse_vector(bytes: &[u8], flatten: &AssetFlattenSpec, page: bool) -> Result<Asset2D, String> {
    let mut opts = usvg::Options::default();
    opts.fontdb_mut().load_font_data(DEFAULT_FONT_BYTES.to_vec());
    let tree = usvg::Tree::from_data(bytes, &opts).map_err(|e| format!("usvg parse error: {}", e))?;
    let size = tree.size();
    let mut collector = VectorCollector { shapes: Vec::new(), steps: flatten.curve_steps };
    collector.group(tree.root(), usvg::Transform::default(), 1.)?;
    Ok(collector.finish(size, page))
}

/// Loads an SVG file from disk into a normalized multi-color Vector Asset2D.
pub fn load_svg_file(path: &Path) -> Result<Asset2D, String> {
    let bytes = fs::read(path).map_err(|e| format!("failed to read SVG {}: {}", path.display(), e))?;
    load_svg_bytes(&bytes)
}

/// Loads a multi-page PDF into memory using pure Rust `hayro-syntax` (zero external CLI).
pub fn load_pdf_doc(path: &Path) -> Result<PdfDocData, String> {
    let bytes = fs::read(path).map_err(|e| format!("failed to read PDF {}: {}", path.display(), e))?;
    let arc_bytes = Arc::new(bytes);
    let pdf = Pdf::new(Arc::clone(&arc_bytes)).map_err(|e| format!("PDF parse error {}: {:?}", path.display(), e))?;
    let page_count = pdf.pages().len();
    if page_count == 0 {
        return Err(format!("PDF {} contains 0 pages", path.display()));
    }
    Ok(PdfDocData { bytes: arc_bytes, page_count })
}

/// Extracts a 1-based page from a loaded PdfDocData into a pure-vector Asset2D via `hayro-svg`.
pub fn extract_pdf_page(doc: &PdfDocData, page_1based: usize) -> Result<Asset2D, String> {
    if page_1based == 0 || page_1based > doc.page_count {
        return Err(format!("PDF page {} out of range (1..={})", page_1based, doc.page_count));
    }
    let pdf = Pdf::new(Arc::clone(&doc.bytes)).map_err(|e| format!("PDF reopen error: {:?}", e))?;
    let page = pdf.pages().get(page_1based - 1).ok_or_else(|| format!("missing PDF page {}", page_1based))?;
    let cache = RenderCache::new();
    let svg = hayro_svg::convert(page, &cache, &InterpreterSettings::default(), &SvgRenderSettings::default());
    parse_vector(svg.as_bytes(), &AssetFlattenSpec::default(), true)
}

/// Loads a PNG or JPEG raster image using pure Rust `image` crate.
pub fn load_raster_image(path: &Path) -> Result<Asset2D, String> {
    let dyn_img = image::open(path).map_err(|e| format!("failed to decode image {}: {}", path.display(), e))?;
    let rgba_img = dyn_img.to_rgba8();
    let (width, height) = rgba_img.dimensions();
    Ok(Asset2D::Raster {
        width_pt: width as f64,
        height_pt: height as f64,
        image: RasterImage2D { width, height, rgba: rgba_img.into_raw(), interpolate: true },
    })
}

/// Auto-dispatches `.svg`, `.pdf` (default page 1), `.png`, `.jpg`, `.jpeg` into Asset2D.
pub fn load_asset_auto(path: &Path) -> Result<Asset2D, (String, String)> {
    let ext = path.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "svg" => load_svg_file(path).map_err(|m| ("ASSET_PARSE_ERROR".to_string(), m)),
        "pdf" => {
            let doc = load_pdf_doc(path).map_err(|m| ("ASSET_PARSE_ERROR".to_string(), m))?;
            extract_pdf_page(&doc, 1).map_err(|m| ("ASSET_PARSE_ERROR".to_string(), m))
        }
        "png" | "jpg" | "jpeg" => load_raster_image(path).map_err(|m| ("ASSET_PARSE_ERROR".to_string(), m)),
        _ => Err((
            "UNSUPPORTED_ASSET_FORMAT".to_string(),
            format!("unsupported asset extension '.{}' for {}", ext, path.display()),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_outline_preserves_holes_in_letter_o() {
        let spec = crate::text::TextSpec { size_pt: 12., font: Default::default(), shaping: Default::default() };
        let run = std::sync::Arc::new(crate::text::shape_text(&spec, "OA0").unwrap());
        let Asset2D::Text(text) = run.asset(ColorRgba::rgb(0.1, 0.1, 0.1)) else { panic!() };
        let asset = text.geometry(Default::default()).unwrap();
        match asset {
            Asset2D::Vector { shapes, width_pt, .. } => {
                assert!(width_pt > 10.0);
                let with_holes = shapes.iter().filter(|s| !s.holes.is_empty()).count();
                assert!(with_holes >= 3, "expected O, A, 0 to have interior holes");
            }
            _ => panic!("expected vector asset"),
        }
    }

    #[test]
    fn svg_parser_preserves_multicolor_and_holes() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
            <rect x="0" y="0" width="100" height="100" fill="#2266aa"/>
            <path d="M20,20 H80 V80 H20 Z M35,35 H65 V65 H35 Z" fill="#ee4422" fill-rule="evenodd"/>
        </svg>"##;
        let asset = load_svg_bytes(svg.as_bytes()).unwrap();
        match asset {
            Asset2D::Vector { shapes, .. } => {
                assert_eq!(shapes.len(), 2);
                assert_eq!(shapes[1].holes.len(), 1);
            }
            _ => panic!("expected vector asset"),
        }
    }
    #[test]
    fn transformed_references_use_local_matrices_once() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"
            width="100" height="50" viewBox="0 0 100 50">
            <defs><path id="g" d="M0 0 L600 0 L0 500 Z"/></defs>
            <g transform="translate(10 5)">
            <use xlink:href="#g" transform="matrix(0.01 0 0 -0.01 20 25)"/>
            <path transform="translate(20 25)" d="M0 0 L6 0 L0 -5 Z"/>
            </g></svg>"##;
        let Asset2D::Vector { shapes, .. } = parse_vector(svg, &Default::default(), true).unwrap() else { panic!() };
        assert_eq!(shapes.len(), 2);
        for s in shapes {
            // Regularization can rotate and reverse the ring.
            assert_eq!(s.exterior.len(), 3);
            for ref_pt in [[0.30, 0.40], [0.36, 0.40], [0.30, 0.50]] {
                assert!(s.exterior.iter().any(|p| DVec2::from(*p).distance(DVec2::from(ref_pt)) < 0.000001));
            }
        }
    }

    #[test]
    fn atlas_retains_page_size_and_margins() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/p35_samples/atlas_multipage.pdf");
        let doc = load_pdf_doc(&file).unwrap();
        for (page, margin) in [(1, 10.), (2, 8.)] {
            let asset = extract_pdf_page(&doc, page).unwrap();
            assert_eq!(asset.size_pt(), (200., 120.));
            let Asset2D::Vector { shapes, .. } = asset else { panic!() };
            assert_eq!(shapes.len(), 6);
            let left = shapes[0].exterior.iter().map(|p| p[0]).fold(1., f64::min);
            assert_eq!(left * 200., margin);
        }
        assert!(extract_pdf_page(&doc, 0).is_err());
        assert!(extract_pdf_page(&doc, 3).is_err());
    }
}
