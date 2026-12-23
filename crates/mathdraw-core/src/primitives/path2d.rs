use crate::tolerance::ScreenTolerancePt;
use glam::DVec2;
use serde::{Deserialize, Serialize};

use crate::asset::{load_svg_bytes, load_svg_bytes_with};
use crate::region2::FillRule;
use crate::scene::ProjectedTri2D;
use crate::types::{Asset2D, AssetFlattenSpec, VectorShape2D};
use crate::types::{ColorRgba, StrokeStyle};

/// PDF-native 2D path command (1:1 mapping to PDF m/l/c/h operators plus quad/arc helpers).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum PathCmd {
    MoveTo { x: f64, y: f64 },
    LineTo { x: f64, y: f64 },
    CubicTo { x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64 },
    QuadTo { x1: f64, y1: f64, x: f64, y: f64 },
    ArcTo { rx: f64, ry: f64, x_rot_deg: f64, large_arc: bool, sweep: bool, x: f64, y: f64 },
    Close,
}

/// Styled 2D path primitive carrying optional fill, fill rule, and stroke.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Path2DItem {
    pub cmds: Vec<PathCmd>,
    #[serde(default)]
    pub fill: Option<ColorRgba>,
    #[serde(default)]
    pub fill_rule: FillRule,
    #[serde(default)]
    pub stroke: Option<StrokeStyle>,
    #[serde(default)]
    pub dash_offset_pt: f32,
}

/// Ordered 2D scene-graph node inside an `Overlay2DLayer`.
#[derive(Clone, Debug)]
pub enum OverlayNode {
    Path(Path2DItem),
    Stamp(StampedAsset2D),
    TriBatch(Vec<ProjectedTri2D>),
    Group(Overlay2DLayer),
}

/// Unified recursive 2D layer with clip rule, isolated transparency group, and ordered nodes.
#[derive(Clone, Debug)]
pub struct Overlay2DLayer {
    pub clip_cmds: Option<Vec<PathCmd>>,
    pub clip_rule: FillRule,
    pub opacity: f32,
    pub nodes: Vec<OverlayNode>,
}

impl Default for Overlay2DLayer {
    fn default() -> Self {
        Self { clip_cmds: None, clip_rule: FillRule::NonZero, opacity: 1.0, nodes: Vec::new() }
    }
}

impl Overlay2DLayer {
    /// Creates an unclipped opaque layer from ordered nodes.
    pub fn from_nodes(nodes: Vec<OverlayNode>) -> Self {
        Self { nodes, ..Self::default() }
    }
}

#[derive(Clone, Debug)]
pub enum StampContent {
    Vector(Vec<VectorShape2D>),
    Text(crate::text::TextAsset),
    Raster(Box<crate::ProjectedRaster2D>),
}

#[derive(Clone, Debug)]
pub struct StampedAsset2D {
    pub rect: [f64; 4],
    pub content: StampContent,
}

impl StampedAsset2D {
    pub fn from_asset(asset: &Asset2D, rect: [f64; 4], color: Option<ColorRgba>) -> Self {
        let content = match asset {
            Asset2D::Text(text) => {
                StampContent::Text(crate::text::TextAsset { run: text.run.clone(), color: color.unwrap_or(text.color) })
            }
            Asset2D::Vector { shapes, .. } => {
                let mut v = shapes.clone();
                for shape in &mut v {
                    shape.fill = shape.fill.map(|c| color.unwrap_or(c));
                }
                StampContent::Vector(v)
            }
            Asset2D::Raster { image, .. } => {
                StampContent::Raster(Box::new(crate::raster_proj::project_stamp(image, rect)))
            }
        };
        Self { rect, content }
    }
}

/// Formats a list of PathCmd into an SVG `d` string so usvg can handle arcs, strokes, and holes.
pub fn path_cmds_to_svg_d(cmds: &[PathCmd]) -> String {
    let mut d = String::new();
    for cmd in cmds {
        match cmd {
            PathCmd::MoveTo { x, y } => d.push_str(&format!("M{} {} ", x, y)),
            PathCmd::LineTo { x, y } => d.push_str(&format!("L{} {} ", x, y)),
            PathCmd::CubicTo { x1, y1, x2, y2, x, y } => {
                d.push_str(&format!("C{} {} {} {} {} {} ", x1, y1, x2, y2, x, y));
            }
            PathCmd::QuadTo { x1, y1, x, y } => {
                d.push_str(&format!("Q{} {} {} {} ", x1, y1, x, y));
            }
            PathCmd::ArcTo { rx, ry, x_rot_deg, large_arc, sweep, x, y } => {
                let la = if *large_arc { 1 } else { 0 };
                let sw = if *sweep { 1 } else { 0 };
                d.push_str(&format!("A{} {} {} {} {} {} {} ", rx, ry, x_rot_deg, la, sw, x, y));
            }
            PathCmd::Close => d.push_str("Z "),
        }
    }
    d
}

fn color_to_hex(c: ColorRgba) -> String {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

fn path_paint(fill: Option<ColorRgba>, stroke: Option<&StrokeStyle>) -> String {
    let fill = fill.map_or_else(
        || r#"fill="none""#.to_owned(),
        |c| format!(r#"fill="{}" fill-opacity="{}""#, color_to_hex(c), c.a),
    );
    let Some(st) = stroke else { return fill };
    format!(
        r#"{fill} stroke="{}" stroke-opacity="{}" stroke-width="{}" {}"#,
        color_to_hex(st.color),
        st.color.a,
        st.width_pt,
        st.svg_pen_attrs()
    )
}

/// Compiles structured PDF-native Path2D items into a normalized Asset2D (fills, holes, strokes).
pub fn build_path2d_asset(items: &[Path2DItem]) -> Result<Asset2D, String> {
    if items.is_empty() {
        return Err("path2d requires at least one Path2DItem".to_string());
    }
    let mut svg = String::from("<svg xmlns=\"http://www.w3.org/2000/svg\">");
    for item in items {
        let d = path_cmds_to_svg_d(&item.cmds);
        let paint = path_paint(item.fill, item.stroke.as_ref());
        // Convert mathematical Y-up input to SVG Y-down.
        svg.push_str(&format!(r#"<path transform="scale(1,-1)" d="{d}" {paint}/>"#));
    }
    svg.push_str("</svg>");
    load_svg_bytes(svg.as_bytes())
}

/// Parses an SVG path `d` string with optional fill & stroke directly into an Asset2D via usvg.
pub fn parse_svg_path_asset(d: &str, fill: Option<ColorRgba>, stroke: Option<StrokeStyle>) -> Result<Asset2D, String> {
    parse_svg_path_asset_with(d, fill, stroke, &AssetFlattenSpec::default())
}

/// Parses an SVG path `d` string with optional fill, stroke, and flatten options into an Asset2D.
pub fn parse_svg_path_asset_with(
    d: &str,
    fill: Option<ColorRgba>,
    stroke: Option<StrokeStyle>,
    flatten: &AssetFlattenSpec,
) -> Result<Asset2D, String> {
    let paint = path_paint(fill, stroke.as_ref());
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="{d}" {paint}/></svg>"#);
    load_svg_bytes_with(svg.as_bytes(), flatten)
}

/// Flattens a PathCmd sequence into PDF-native cubic/line segments (converting QuadTo and ArcTo).
pub fn flatten_cmd_to_pdf_ops(cmds: &[PathCmd]) -> Vec<PathCmd> {
    let mut out = Vec::with_capacity(cmds.len());
    let mut cur = DVec2::ZERO;
    let mut start = DVec2::ZERO;
    for cmd in cmds {
        match *cmd {
            PathCmd::MoveTo { x, y } => {
                cur = DVec2::new(x, y);
                start = cur;
                out.push(PathCmd::MoveTo { x, y });
            }
            PathCmd::LineTo { x, y } => {
                cur = DVec2::new(x, y);
                out.push(PathCmd::LineTo { x, y });
            }
            PathCmd::CubicTo { x1, y1, x2, y2, x, y } => {
                cur = DVec2::new(x, y);
                out.push(PathCmd::CubicTo { x1, y1, x2, y2, x, y });
            }
            PathCmd::QuadTo { x1, y1, x, y } => {
                // Exact degree elevation from quadratic Bezier to PDF native cubic Bezier.
                let q = DVec2::new(x1, y1);
                let p2 = DVec2::new(x, y);
                let c1 = cur + (q - cur) * (2.0 / 3.0);
                let c2 = p2 + (q - p2) * (2.0 / 3.0);
                cur = p2;
                out.push(PathCmd::CubicTo { x1: c1.x, y1: c1.y, x2: c2.x, y2: c2.y, x, y });
            }
            PathCmd::ArcTo { rx, ry, x_rot_deg, large_arc, sweep, x, y } => {
                let end = DVec2::new(x, y);
                append_arc_lines(&mut out, cur, end, DVec2::new(rx, ry), x_rot_deg, large_arc, sweep);
                cur = end;
            }
            PathCmd::Close => {
                cur = start;
                out.push(PathCmd::Close);
            }
        }
    }
    out
}

fn append_arc_lines(
    out: &mut Vec<PathCmd>,
    p0: DVec2,
    p1: DVec2,
    radii: DVec2,
    x_rot_deg: f64,
    large_arc: bool,
    sweep: bool,
) {
    let mut rx = radii.x.abs();
    let mut ry = radii.y.abs();
    if rx < ScreenTolerancePt::ARC_LENGTH_MIN_PT
        || ry < ScreenTolerancePt::ARC_LENGTH_MIN_PT
        || p0.distance(p1) < ScreenTolerancePt::ARC_LENGTH_MIN_PT
    {
        out.push(PathCmd::LineTo { x: p1.x, y: p1.y });
        return;
    }
    let phi = x_rot_deg.to_radians();
    let (sp, cp) = phi.sin_cos();
    let d = (p0 - p1) * 0.5;
    let x1p = cp * d.x + sp * d.y;
    let y1p = -sp * d.x + cp * d.y;
    let lam = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lam > 1.0 {
        let s = lam.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = (rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p).max(0.0);
    let den = (rx * rx * y1p * y1p + ry * ry * x1p * x1p).max(ScreenTolerancePt::ARC_DENOMINATOR_MIN_PT4);
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let coef = sign * (num / den).sqrt();
    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * (-ry * x1p / rx);
    let mid = (p0 + p1) * 0.5;
    let cx = cp * cxp - sp * cyp + mid.x;
    let cy = sp * cxp + cp * cyp + mid.y;

    let v1 = DVec2::new((x1p - cxp) / rx, (y1p - cyp) / ry);
    let v2 = DVec2::new((-x1p - cxp) / rx, (-y1p - cyp) / ry);
    let t1 = v1.y.atan2(v1.x);
    let mut dt = v2.y.atan2(v2.x) - t1;
    if sweep && dt < 0.0 {
        dt += std::f64::consts::TAU;
    } else if !sweep && dt > 0.0 {
        dt -= std::f64::consts::TAU;
    }
    let segs = ((dt.abs() / (std::f64::consts::PI / 16.0)).ceil() as usize).clamp(4, 64);
    for i in 1..=segs {
        let a = t1 + dt * (i as f64) / (segs as f64);
        let (sa, ca) = a.sin_cos();
        let lx = rx * ca;
        let ly = ry * sa;
        let wx = cp * lx - sp * ly + cx;
        let wy = sp * lx + cp * ly + cy;
        let point = if i == segs { p1 } else { DVec2::new(wx, wy) };
        out.push(PathCmd::LineTo { x: point.x, y: point.y });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path2d_and_svg_path_build_vector_assets() {
        let items = vec![Path2DItem {
            cmds: vec![
                PathCmd::MoveTo { x: 0.0, y: 0.0 },
                PathCmd::LineTo { x: 10.0, y: 0.0 },
                PathCmd::CubicTo { x1: 12.0, y1: 4.0, x2: 8.0, y2: 10.0, x: 5.0, y: 10.0 },
                PathCmd::Close,
            ],
            fill: Some(ColorRgba::new(0.2, 0.4, 0.8, 1.0)),
            fill_rule: FillRule::NonZero,
            stroke: None,
            dash_offset_pt: 0.0,
        }];
        let a1 = build_path2d_asset(&items).unwrap();
        assert!(matches!(a1, Asset2D::Vector { .. }));
        let a2 =
            parse_svg_path_asset("M0 0 L10 5 L0 10 L3 5 Z", Some(ColorRgba::new(0.8, 0.1, 0.1, 1.0)), None).unwrap();
        assert!(matches!(a2, Asset2D::Vector { .. }));
    }
}
