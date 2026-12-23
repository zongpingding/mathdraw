//! HLR clips centerlines. Limit the physical stroke at a visible-to-hidden
//! transition so its cap cannot overpaint the face or the rim of a foreground surface.
use super::*;
use crate::tolerance::parametric;
use i_overlay::mesh::float::{outline::offset::OutlineOffset, style::OutlineStyle};

pub(super) struct Boundary {
    rim: Vec<DVec2>,
    ink: Vec<Vec<[f64; 2]>>,
    half_width: f64,
}

pub(super) fn boundaries(meshes: &[ProjectedMesh2D], needed: bool) -> Vec<Boundary> {
    let mut out = Vec::new();
    if !needed {
        return out;
    }
    for mesh in meshes.iter().filter(|m| Opacity::of(m.material.base_color.a) == Opacity::Opaque) {
        let half_width = mesh.silhouette_stroke.as_ref().map_or(0., |s| 0.5 * f64::from(s.width_pt));
        let triangles = mesh.front_tris.iter().chain(&mesh.back_tris).map(|t| t.p).collect::<Vec<_>>();
        for rim in dissolve_tris_to_contours(&triangles) {
            let path: Vec<_> = rim.iter().map(|p| p.to_array()).collect();
            let ink = if half_width > 0. {
                path.outline(&OutlineStyle::new(half_width)).into_iter().flatten().collect()
            } else {
                vec![path]
            };
            out.push(Boundary { rim, ink, half_width });
        }
    }
    out
}

fn on_rim(p: DVec2, ring: &[DVec2]) -> bool {
    ring.iter().zip(ring.iter().cycle().skip(1)).any(|(&a, &b)| {
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0., 1.);
        p.distance(a + t * ab) <= crate::ScreenTolerancePt::CONTOUR_SNAP_PT
    })
}

fn rect(lo: DVec2, hi: DVec2) -> [[f64; 2]; 4] {
    [lo.to_array(), [hi.x, lo.y], hi.to_array(), [lo.x, hi.y]]
}

fn contacts(curve: &Curve3D, segments: &[CurveSegment2D]) -> Vec<DVec2> {
    let mut points = Vec::new();
    for pair in segments.windows(2) {
        if pair[0].visible == pair[1].visible {
            continue;
        }
        if let (Some(&a), Some(&b)) = (pair[0].points.last(), pair[1].points.first()) {
            if a.distance(b) <= crate::ScreenTolerancePt::CONTOUR_SNAP_PT {
                points.push(a);
            }
        }
    }
    // In a side view a shaft can touch the rim without any hidden interval.
    for marker in &curve.markers {
        if !matches!(marker.kind, MarkerKind::Cone3D { .. }) {
            continue;
        }
        if marker.position <= parametric::MARKER_ENDPOINT_EPS {
            points.extend(segments.first().filter(|s| s.visible).and_then(|s| s.points.first()).copied());
        } else if marker.position >= 1.0 - parametric::MARKER_ENDPOINT_EPS {
            points.extend(segments.last().filter(|s| s.visible).and_then(|s| s.points.last()).copied());
        }
    }
    points
}

pub(super) fn stroke_clip(
    heads: &[Boundary],
    curve: &Curve3D,
    segments: &[CurveSegment2D],
    width_pt: f32,
    vp: (f64, f64),
) -> Vec<ClipContour2D> {
    if heads.is_empty() {
        return Vec::new();
    }
    let mut masks = Vec::new();
    for p in contacts(curve, segments) {
        for head in heads.iter().filter(|h| on_rim(p, &h.rim)) {
            // Keep the correction local. A later part of the same curve can
            // legitimately run in front of the arrowhead.
            let reach = DVec2::splat(f64::from(width_pt) + head.half_width);
            let window = rect(p - reach, p + reach);
            masks.extend(window.overlay(&head.ink, OverlayRule::Intersect, FillRule::NonZero).into_iter().flatten());
        }
    }
    if masks.is_empty() {
        return Vec::new();
    }
    let page = rect(DVec2::ZERO, DVec2::new(vp.0, vp.1));
    page.overlay(&masks, OverlayRule::Difference, FillRule::NonZero)
        .into_iter()
        .flatten()
        .map(|ring| ClipContour2D { points: ring.into_iter().map(DVec2::from_array).collect() })
        .collect()
}

impl RenderedScene2D {
    pub(crate) fn curve(&mut self, before: usize, mut curve: ProjectedCurve2D) {
        let ink = Ink::Curve(self.curves.len());
        let alpha = curve.visible_stroke.color.a;
        // Adjacent color samples can overlap at the join.
        // Composite the entire run before applying its opacity exactly once.
        let paint = if alpha < 1. && curve.segments.iter().any(|s| s.visible && s.colors.is_some()) {
            curve.visible_stroke.color.a = 1.;
            let child = Paint { before: 0, opacity: 1., ink };
            Paint { before, opacity: alpha, ink: Ink::Group(vec![child]) }
        } else {
            Paint { before, opacity: 1., ink }
        };
        self.paint.push(paint);
        self.curves.push(curve);
    }
}

pub(super) fn render(
    panel: &mut RenderedScene2D,
    curves: &[Curve3D],
    meshes: &[ProjectedMesh2D],
    ctx: &crate::VisibilityContext,
    cover: &order::Cover,
    policy: LineVisibility,
    translucent: bool,
) -> Result<(), crate::surface::TransformError> {
    let mut remaining = crate::ScreenTolerancePt::MAX_COLOR_DASH_INTERVALS;
    let rims = std::sync::OnceLock::new();
    let mut foreground = Vec::new();
    for curve in curves {
        let slots = route(curve, ctx, cover, policy, translucent);
        for ((before, hidden), segments) in slots {
            let visible_stroke = if hidden {
                let Some(style) = curve.hidden_stroke.clone() else {
                    continue;
                };
                style
            } else {
                curve.visible_stroke.clone()
            };
            for seg in segments.iter().filter(|s| s.needs_dash_expansion(&visible_stroke)) {
                remaining = remaining
                    .checked_sub(seg.dash_interval_bound(&visible_stroke))
                    .ok_or(crate::surface::TransformError::ColorDashOverflow)?;
            }
            let visible_clip = if contacts(curve, &segments).is_empty() {
                vec![]
            } else {
                stroke_clip(
                    rims.get_or_init(|| boundaries(meshes, true)),
                    curve,
                    &segments,
                    visible_stroke.width_pt,
                    panel.viewport_pt,
                )
            };
            let projected = ProjectedCurve2D { segments, visible_clip, visible_stroke };
            if before == cover.end && !hidden {
                foreground.push(projected);
            } else {
                panel.curve(before, projected);
            }
        }
    }
    for projected in foreground {
        panel.curve(cover.end, projected);
    }
    Ok(())
}

type Layer = (usize, bool);
type Runs = std::collections::BTreeMap<Layer, Vec<CurveSegment2D>>;

#[derive(Default)]
struct StrokeRun {
    layer: Option<Layer>,
    length: f64,
    tail: DVec2,
}

impl StrokeRun {
    // Preserve the phase across changes of paint layer, including a return
    // to an earlier layer. Never bridge a short gap left in another layer.
    fn push(&mut self, runs: &mut Runs, layer: Layer, piece: crate::hlr::HlrColorPiece) {
        let (a, b, visible, color) = piece;
        let contiguous = self.tail.distance(a) < crate::ScreenTolerancePt::CONTOUR_SNAP_PT;
        if !contiguous || self.layer.is_none_or(|last| last.1 != layer.1) {
            self.length = 0.;
        }
        let segments = runs.entry(layer).or_default();
        if self.layer != Some(layer) || !crate::hlr::try_append_piece(segments, a, b, visible, color) {
            segments.push(CurveSegment2D {
                points: vec![a, b],
                colors: color.map(|(ca, cb)| vec![ca, cb]),
                visible,
                dash_offset_pt: self.length,
            });
        }
        self.length += a.distance(b);
        self.layer = Some(layer);
        self.tail = b;
    }
}

fn route(
    curve: &Curve3D,
    ctx: &crate::VisibilityContext,
    cover: &order::Cover,
    policy: LineVisibility,
    translucent: bool,
) -> Runs {
    use crate::hlr::{lerp_rgba, split_curve_segment};
    let (points, cols) = crate::markers::trim_shaft(curve, ctx);
    let mut pieces = Vec::new();
    let mut slots = Runs::new();
    let mut run = StrokeRun::default();
    for (i, pair) in points.windows(2).enumerate() {
        pieces.clear();
        split_curve_segment(pair[0], pair[1], ctx, &mut pieces);
        for &(a, b, vis, lo, hi) in &pieces {
            let color = cols.as_ref().filter(|cs| cs.len() == points.len()).map(|cs| {
                let c = |t| lerp_rgba(cs[i], cs[i + 1], t);
                (c(lo), c(hi))
            });
            let mid = pair[0].lerp(pair[1], (lo + hi) * 0.5);
            if (vis || curve.engineering_lines) && cover.behind_marker(mid, ctx) {
                run.push(&mut slots, (cover.end, false), (a, b, false, color));
                continue;
            }
            let (slot, t) = if translucent && !vis {
                ctx.camera
                    .project_point(ctx.ray_origin(mid), ctx.viewport_pt)
                    .map_or((cover.end, 0.), |(p, z)| cover.at(p, z))
            } else {
                (cover.end, 0.)
            };
            let visible = vis || (policy == LineVisibility::OpaqueOnly && t > 0. && slot < cover.end);
            let engineering = curve.engineering_lines && t == 0. && curve.hidden_stroke.is_some();
            let routed = !visible && ((slot < cover.end && t > 0.) || engineering);
            let color = if engineering && routed { None } else { color };
            let layer = (if t > 0. { slot } else { cover.end }, routed);
            run.push(&mut slots, layer, (a, b, visible || routed, color));
        }
    }
    slots
}
