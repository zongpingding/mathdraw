use std::fs;
use std::path::Path;
use std::sync::Arc;

use glam::DVec2;
use hayro_svg::hayro_interpret::InterpreterSettings;
use hayro_svg::hayro_syntax::Pdf;
use hayro_svg::{RenderCache, SvgRenderSettings};
use ttf_parser::{Face, OutlineBuilder};
use usvg::tiny_skia_path::PathSegment;

use crate::types::{Asset2D, AssetFlattenOpts, ColorRgba, RasterImage2D, StrokeStyle, VectorShape2D};

static DEFAULT_FONT_BYTES: &[u8] = include_bytes!("../../assets/LiberationSans-Regular.ttf");

/// Cached pure-Rust PDF document supporting repeated 1-based page extraction.
#[derive(Clone, Debug)]
pub struct PdfDocData {
    pub bytes: Arc<Vec<u8>>,
    pub page_count: usize,
}

#[derive(Clone, Debug)]
struct RawShape2D {
    rings: Vec<(Vec<DVec2>, bool)>,
    fill: Option<ColorRgba>,
    stroke: Option<StrokeStyle>,
}

fn signed_area(ring: &[DVec2]) -> f64 {
    if ring.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        sum += a.x * b.y - b.x * a.y;
    }
    0.5 * sum
}

fn point_in_ring(pt: DVec2, ring: &[DVec2]) -> bool {
    let mut inside = false;
    let n = ring.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let a = ring[i];
        let b = ring[j];
        let crosses = (a.y > pt.y) != (b.y > pt.y);
        if crosses {
            let x_int = (b.x - a.x) * (pt.y - a.y) / (b.y - a.y) + a.x;
            if pt.x < x_int {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Groups compound subpaths into (exterior, holes) pairs via nesting parity.
pub fn group_rings_with_holes(rings: Vec<Vec<DVec2>>) -> Vec<(Vec<DVec2>, Vec<Vec<DVec2>>)> {
    let valid: Vec<Vec<DVec2>> = rings
        .into_iter()
        .filter(|r| r.len() >= 3 && signed_area(r).abs() > 1e-10)
        .collect();
    if valid.is_empty() {
        return Vec::new();
    }

    let areas: Vec<f64> = valid.iter().map(|r| signed_area(r).abs()).collect();
    let n = valid.len();
    let mut parent: Vec<Option<usize>> = vec![None; n];
    let mut depth: Vec<usize> = vec![0; n];

    for i in 0..n {
        let sample = valid[i][0];
        let mut best_parent: Option<usize> = None;
        let mut best_area = f64::INFINITY;
        for j in 0..n {
            if i == j || areas[j] <= areas[i] {
                continue;
            }
            if point_in_ring(sample, &valid[j]) {
                depth[i] += 1;
                if areas[j] < best_area {
                    best_area = areas[j];
                    best_parent = Some(j);
                }
            }
        }
        parent[i] = best_parent;
    }

    let mut out_map: Vec<Option<usize>> = vec![None; n];
    let mut result: Vec<(Vec<DVec2>, Vec<Vec<DVec2>>)> = Vec::new();
    for i in 0..n {
        if depth[i].is_multiple_of(2) {
            out_map[i] = Some(result.len());
            result.push((valid[i].clone(), Vec::new()));
        }
    }
    for i in 0..n {
        if depth[i] % 2 == 1 {
            if let Some(p) = parent[i] {
                if let Some(slot) = out_map[p] {
                    result[slot].1.push(valid[i].clone());
                }
            }
        }
    }
    result
}

fn push_dedup(ring: &mut Vec<DVec2>, pt: DVec2) {
    if ring.last().is_none_or(|&q| q.distance_squared(pt) > 1e-10) {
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

fn flatten_cubic(
    ring: &mut Vec<DVec2>,
    p0: DVec2,
    p1: DVec2,
    p2: DVec2,
    p3: DVec2,
    steps: usize,
) {
    for s in 1..=steps {
        let t = s as f64 / steps as f64;
        let mt = 1.0 - t;
        let pt = p0 * (mt * mt * mt)
            + p1 * (3.0 * mt * mt * t)
            + p2 * (3.0 * mt * t * t)
            + p3 * (t * t * t);
        push_dedup(ring, pt);
    }
}

fn apply_usvg_xf(xf: usvg::Transform, x: f32, y: f32) -> DVec2 {
    let tx = xf.sx as f64 * x as f64 + xf.kx as f64 * y as f64 + xf.tx as f64;
    let ty = xf.ky as f64 * x as f64 + xf.sy as f64 * y as f64 + xf.ty as f64;
    DVec2::new(tx, ty)
}

fn extract_usvg_rings(path: &usvg::Path, curve_steps: usize) -> Vec<(Vec<DVec2>, bool)> {
    let q_steps = curve_steps.max(2);
    let c_steps = curve_steps.max(2);
    let xf = path.abs_transform();
    let mut rings: Vec<(Vec<DVec2>, bool)> = Vec::new();
    let mut cur: Vec<DVec2> = Vec::new();
    let mut last = DVec2::ZERO;

    for seg in path.data().segments() {
        match seg {
            PathSegment::MoveTo(p) => {
                if cur.len() >= 2 {
                    rings.push((std::mem::take(&mut cur), false));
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
                if cur.len() >= 2 {
                    if cur.len() > 2 && cur.first().unwrap().distance(*cur.last().unwrap()) < 1e-6 {
                        cur.pop();
                    }
                    rings.push((std::mem::take(&mut cur), true));
                } else {
                    cur.clear();
                }
            }
        }
    }
    if cur.len() >= 2 {
        rings.push((cur, false));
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

fn collect_usvg_group(group: &usvg::Group, group_opacity: f32, curve_steps: usize, out: &mut Vec<RawShape2D>) {
    let eff_op = group_opacity * group.opacity().get();
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => collect_usvg_group(g, eff_op, curve_steps, out),
            usvg::Node::Path(p) => {
                if !p.is_visible() {
                    continue;
                }
                let fill = p
                    .fill()
                    .and_then(|f| paint_to_rgba(f.paint(), f.opacity().get() * eff_op));
                let stroke = p.stroke().and_then(|s| {
                    paint_to_rgba(s.paint(), s.opacity().get() * eff_op)
                        .map(|c| StrokeStyle::solid(c, s.width().get()))
                });
                if fill.is_none() && stroke.is_none() {
                    continue;
                }
                let rings = extract_usvg_rings(p, curve_steps);
                if !rings.is_empty() {
                    out.push(RawShape2D { rings, fill, stroke });
                }
            }
            _ => {}
        }
    }
}

fn miter_offset(prev_dir: DVec2, next_dir: DVec2, half_w: f64, miter_min_cos: f64) -> DVec2 {
    let n_prev = DVec2::new(-prev_dir.y, prev_dir.x);
    let n_next = DVec2::new(-next_dir.y, next_dir.x);
    let bis = n_prev + n_next;
    if bis.length_squared() < 1e-10 {
        return n_prev * half_w;
    }
    let m = bis.normalize();
    let denom = m.dot(n_prev).abs().max(miter_min_cos.clamp(0.05, 1.0));
    m * (half_w / denom)
}

fn expand_stroke_shape(
    pts: &[DVec2],
    closed: bool,
    half_w: f64,
    miter_min_cos: f64,
) -> Option<(Vec<DVec2>, Vec<Vec<DVec2>>)> {
    let n = pts.len();
    if n < 2 {
        return None;
    }
    if closed && n >= 3 {
        let mut left = Vec::with_capacity(n);
        let mut right = Vec::with_capacity(n);
        for i in 0..n {
            let p_prev = pts[(i + n - 1) % n];
            let p_cur = pts[i];
            let p_next = pts[(i + 1) % n];
            let d_prev = (p_cur - p_prev).normalize_or_zero();
            let d_next = (p_next - p_cur).normalize_or_zero();
            let off = miter_offset(d_prev, d_next, half_w, miter_min_cos);
            left.push(p_cur + off);
            right.push(p_cur - off);
        }
        return if signed_area(&left).abs() >= signed_area(&right).abs() {
            Some((left, vec![right]))
        } else {
            Some((right, vec![left]))
        };
    }
    let mut left = Vec::with_capacity(n);
    let mut right = Vec::with_capacity(n);
    for i in 0..n {
        let off = if i == 0 {
            let d = (pts[1] - pts[0]).normalize_or_zero();
            DVec2::new(-d.y, d.x) * half_w
        } else if i + 1 == n {
            let d = (pts[i] - pts[i - 1]).normalize_or_zero();
            DVec2::new(-d.y, d.x) * half_w
        } else {
            let d_prev = (pts[i] - pts[i - 1]).normalize_or_zero();
            let d_next = (pts[i + 1] - pts[i]).normalize_or_zero();
            miter_offset(d_prev, d_next, half_w, miter_min_cos)
        };
        left.push(pts[i] + off);
        right.push(pts[i] - off);
    }
    right.reverse();
    left.extend(right);
    Some((left, Vec::new()))
}

fn normalize_raw_shapes(
    raw_shapes: Vec<RawShape2D>,
    fallback_w: f64,
    fallback_h: f64,
    flip_y: bool,
    miter_min_cos: f64,
) -> Asset2D {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut max_stroke_pad = 0.0_f64;
    for s in &raw_shapes {
        if let Some(st) = &s.stroke {
            max_stroke_pad = max_stroke_pad.max(st.width_pt as f64 * 1.45);
        }
        for (r, _) in &s.rings {
            for p in r {
                min_x = min_x.min(p.x);
                min_y = min_y.min(p.y);
                max_x = max_x.max(p.x);
                max_y = max_y.max(p.y);
            }
        }
    }
    if !min_x.is_finite() {
        return Asset2D::Vector {
            width_pt: fallback_w.max(1.0),
            height_pt: fallback_h.max(1.0),
            shapes: Vec::new(),
        };
    }

    min_x -= max_stroke_pad;
    min_y -= max_stroke_pad;
    max_x += max_stroke_pad;
    max_y += max_stroke_pad;
    let w = (max_x - min_x).max(1e-6);
    let h = (max_y - min_y).max(1e-6);
    let norm_pt = |p: DVec2| -> [f64; 2] {
        let nx = ((p.x - min_x) / w).clamp(0.0, 1.0);
        let ny_raw = ((p.y - min_y) / h).clamp(0.0, 1.0);
        let ny = if flip_y { 1.0 - ny_raw } else { ny_raw };
        [nx, ny]
    };

    let mut shapes = Vec::new();
    for s in raw_shapes {
        if let Some(fill_col) = s.fill {
            let plain_rings: Vec<Vec<DVec2>> = s.rings.iter().map(|(r, _)| r.clone()).collect();
            let grouped = group_rings_with_holes(plain_rings);
            for (ext, holes) in grouped {
                shapes.push(VectorShape2D {
                    exterior: ext.into_iter().map(norm_pt).collect(),
                    holes: holes
                        .into_iter()
                        .map(|hr| hr.into_iter().map(norm_pt).collect())
                        .collect(),
                    fill: Some(fill_col),
                    stroke: None,
                });
            }
        }
        if let Some(st) = s.stroke {
            let half_w = (st.width_pt as f64 * 0.5).max(0.004 * w.max(h));
            for (ring, closed) in &s.rings {
                if let Some((ext, holes)) = expand_stroke_shape(ring, *closed, half_w, miter_min_cos) {
                    shapes.push(VectorShape2D {
                        exterior: ext.into_iter().map(norm_pt).collect(),
                        holes: holes
                            .into_iter()
                            .map(|hr| hr.into_iter().map(norm_pt).collect())
                            .collect(),
                        fill: Some(st.color),
                        stroke: None,
                    });
                }
            }
        }
    }

    Asset2D::Vector {
        width_pt: w,
        height_pt: h,
        shapes,
    }
}

/// Parses raw SVG bytes into a normalized multi-color Vector Asset2D using pure Rust `usvg`.
pub fn load_svg_bytes(bytes: &[u8]) -> Result<Asset2D, String> {
    load_svg_bytes_with_opts(bytes, &AssetFlattenOpts::default())
}

/// Parses raw SVG bytes into a normalized Asset2D with explicit curve flattening and miter options.
pub fn load_svg_bytes_with_opts(bytes: &[u8], flatten: &AssetFlattenOpts) -> Result<Asset2D, String> {
    let mut opts = usvg::Options::default();
    opts.fontdb_mut()
        .load_font_data(DEFAULT_FONT_BYTES.to_vec());
    let tree = usvg::Tree::from_data(bytes, &opts)
        .map_err(|e| format!("usvg parse error: {}", e))?;
    let size = tree.size();
    let mut raw = Vec::new();
    collect_usvg_group(tree.root(), 1.0, flatten.curve_steps, &mut raw);
    Ok(normalize_raw_shapes(
        raw,
        size.width() as f64,
        size.height() as f64,
        true,
        flatten.miter_min_cos,
    ))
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
    let pdf = Pdf::new(Arc::clone(&arc_bytes))
        .map_err(|e| format!("PDF parse error {}: {:?}", path.display(), e))?;
    let page_count = pdf.pages().len();
    if page_count == 0 {
        return Err(format!("PDF {} contains 0 pages", path.display()));
    }
    Ok(PdfDocData {
        bytes: arc_bytes,
        page_count,
    })
}

/// Extracts a 1-based page from a loaded PdfDocData into a pure-vector Asset2D via `hayro-svg`.
pub fn extract_pdf_page(doc: &PdfDocData, page_1based: usize) -> Result<Asset2D, String> {
    if page_1based == 0 || page_1based > doc.page_count {
        return Err(format!(
            "PDF page {} out of range (1..={})",
            page_1based, doc.page_count
        ));
    }
    let pdf = Pdf::new(Arc::clone(&doc.bytes))
        .map_err(|e| format!("PDF reopen error: {:?}", e))?;
    let page = pdf
        .pages()
        .get(page_1based - 1)
        .ok_or_else(|| format!("missing PDF page {}", page_1based))?;
    let cache = RenderCache::new();
    let svg = hayro_svg::convert(
        page,
        &cache,
        &InterpreterSettings::default(),
        &SvgRenderSettings::default(),
    );
    load_svg_bytes(svg.as_bytes())
}

/// Loads a PNG or JPEG raster image using pure Rust `image` crate.
pub fn load_raster_image(path: &Path) -> Result<Asset2D, String> {
    let dyn_img = image::open(path)
        .map_err(|e| format!("failed to decode image {}: {}", path.display(), e))?;
    let rgba_img = dyn_img.to_rgba8();
    let (width, height) = rgba_img.dimensions();
    Ok(Asset2D::Raster {
        width_pt: width as f64,
        height_pt: height as f64,
        image: RasterImage2D {
            width,
            height,
            rgba: rgba_img.into_raw(),
        },
    })
}

/// Auto-dispatches `.svg`, `.pdf` (default page 1), `.png`, `.jpg`, `.jpeg` into Asset2D.
pub fn load_asset_auto(path: &Path) -> Result<Asset2D, (String, String)> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "svg" => load_svg_file(path).map_err(|m| ("ASSET_PARSE_ERROR".to_string(), m)),
        "pdf" => {
            let doc = load_pdf_doc(path).map_err(|m| ("ASSET_PARSE_ERROR".to_string(), m))?;
            extract_pdf_page(&doc, 1).map_err(|m| ("ASSET_PARSE_ERROR".to_string(), m))
        }
        "png" | "jpg" | "jpeg" => {
            load_raster_image(path).map_err(|m| ("ASSET_PARSE_ERROR".to_string(), m))
        }
        _ => Err((
            "UNSUPPORTED_ASSET_FORMAT".to_string(),
            format!("unsupported asset extension '.{}' for {}", ext, path.display()),
        )),
    }
}

struct GlyphCollector {
    offset: DVec2,
    scale: f64,
    curve_steps: usize,
    rings: Vec<Vec<DVec2>>,
    cur: Vec<DVec2>,
    last: DVec2,
}

impl GlyphCollector {
    fn map(&self, x: f32, y: f32) -> DVec2 {
        DVec2::new(self.offset.x + x as f64 * self.scale, self.offset.y + y as f64 * self.scale)
    }
}

impl OutlineBuilder for GlyphCollector {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.cur.len() >= 3 {
            self.rings.push(std::mem::take(&mut self.cur));
        } else {
            self.cur.clear();
        }
        self.last = self.map(x, y);
        self.cur.push(self.last);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.last = self.map(x, y);
        push_dedup(&mut self.cur, self.last);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let c1 = self.map(x1, y1);
        let c2 = self.map(x, y);
        flatten_quad(&mut self.cur, self.last, c1, c2, self.curve_steps.max(2));
        self.last = c2;
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let c1 = self.map(x1, y1);
        let c2 = self.map(x2, y2);
        let c3 = self.map(x, y);
        flatten_cubic(&mut self.cur, self.last, c1, c2, c3, self.curve_steps.max(2));
        self.last = c3;
    }

    fn close(&mut self) {
        if self.cur.len() >= 3 {
            self.rings.push(std::mem::take(&mut self.cur));
        } else {
            self.cur.clear();
        }
    }
}

/// Vectorizes plain text into normalized Asset2D outlines (with holes) using pure Rust `ttf-parser`.
pub fn layout_plain_text(
    text: &str,
    font_size_pt: f64,
    font_path: Option<&Path>,
    color: ColorRgba,
) -> Result<Asset2D, String> {
    layout_plain_text_with_opts(text, font_size_pt, font_path, color, &AssetFlattenOpts { curve_steps: 6, miter_min_cos: 0.35 })
}

/// Vectorizes plain text into normalized Asset2D outlines with explicit flattening options.
pub fn layout_plain_text_with_opts(
    text: &str,
    font_size_pt: f64,
    font_path: Option<&Path>,
    color: ColorRgba,
    flatten: &AssetFlattenOpts,
) -> Result<Asset2D, String> {
    let custom_bytes = match font_path {
        Some(p) => Some(fs::read(p).map_err(|e| format!("failed to read font {}: {}", p.display(), e))?),
        None => None,
    };
    let font_bytes: &[u8] = custom_bytes.as_deref().unwrap_or(DEFAULT_FONT_BYTES);
    let face = Face::parse(font_bytes, 0).map_err(|e| format!("TTF parse error: {:?}", e))?;
    let scale = font_size_pt.max(1.0) / face.units_per_em() as f64;
    let line_height = font_size_pt.max(1.0) * 1.25;

    let mut raw_shapes = Vec::new();
    for (line_idx, line) in text.lines().enumerate() {
        let mut cursor_x = 0.0;
        let baseline_y = -(line_idx as f64) * line_height;
        for ch in line.chars() {
            let Some(gid) = face.glyph_index(ch) else {
                cursor_x += font_size_pt * 0.4;
                continue;
            };
            let mut collector = GlyphCollector {
                offset: DVec2::new(cursor_x, baseline_y),
                scale,
                curve_steps: flatten.curve_steps.max(2),
                rings: Vec::new(),
                cur: Vec::new(),
                last: DVec2::ZERO,
            };
            face.outline_glyph(gid, &mut collector);
            if !collector.rings.is_empty() {
                raw_shapes.push(RawShape2D {
                    rings: collector.rings.into_iter().map(|r| (r, true)).collect(),
                    fill: Some(color),
                    stroke: None,
                });
            }
            let adv = face.glyph_hor_advance(gid).unwrap_or(face.units_per_em() / 2);
            cursor_x += adv as f64 * scale;
        }
    }

    Ok(normalize_raw_shapes(raw_shapes, font_size_pt, font_size_pt, false, flatten.miter_min_cos))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_outline_preserves_holes_in_letter_o() {
        let asset = layout_plain_text("OA0", 12.0, None, ColorRgba::rgb(0.1, 0.1, 0.1)).unwrap();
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
            <path d="M20,20 H80 V80 H20 Z M35,35 H65 V65 H35 Z" fill="#ee4422"/>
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
}
