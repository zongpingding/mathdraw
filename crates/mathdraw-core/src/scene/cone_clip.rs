//! HLR clips centerlines. Limit the physical stroke at a visible-to-hidden
//! transition so its round cap cannot overpaint the face or the rim of a cone.
use super::*;
use i_overlay::mesh::float::{outline::offset::OutlineOffset, style::OutlineStyle};

pub(super) struct Head {
    rim: Vec<DVec2>,
    ink: Vec<Vec<[f64; 2]>>,
    half_width: f64,
}

pub(super) fn project(cones: &[&SceneMesh], camera: &CameraSpec, vp: (f64, f64)) -> Vec<Head> {
    let mut out = Vec::new();
    for cone in cones.iter().filter(|m| m.material.base_color.a >= 0.999) {
        let half_width = cone.silhouette_stroke.as_ref().map_or(0., |s| 0.5 * f64::from(s.width_pt));
        let mesh = &cone.mesh;
        let screen: Vec<_> = mesh.vertices.iter().map(|v| camera.project_point(v.pos, vp).map(|q| q.0)).collect();
        let triangles: Vec<_> = mesh
            .indices
            .iter()
            .filter_map(|ids| {
                let [Some(a), Some(b), Some(c)] = ids.map(|i| screen[i]) else { return None };
                Some([a, b, c])
            })
            .collect();
        for rim in dissolve_tris_to_contours(&triangles) {
            let path: Vec<_> = rim.iter().map(|p| p.to_array()).collect();
            let ink = path.outline(&OutlineStyle::new(half_width)).into_iter().flatten().collect();
            out.push(Head { rim, ink, half_width });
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
        if marker.position <= 0.001 {
            points.extend(segments.first().filter(|s| s.visible).and_then(|s| s.points.first()).copied());
        } else if marker.position >= 0.999 {
            points.extend(segments.last().filter(|s| s.visible).and_then(|s| s.points.last()).copied());
        }
    }
    points
}

pub(super) fn stroke_clip(
    heads: &[Head],
    curve: &Curve3D,
    segments: &[CurveSegment2D],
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
            let reach = DVec2::splat(f64::from(curve.visible_stroke.width_pt) + head.half_width);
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
