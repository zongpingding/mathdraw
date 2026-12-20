use crate::surface::TransformError;
use crate::tolerance::{angular, parametric, ScreenTolerancePt, WorldTolerance};
use glam::{DMat4, DQuat, DVec2, DVec3};

use crate::scene::{ProjectedPoly2D, SceneMesh};
use crate::solids::{build_cone, ConeSpec};
use crate::types::{Asset2D, ColorRgba, MaterialSpec, ShadingMode, StrokeStyle, TransparencyMode};

/// Alignment strategy for 3D cone arrowheads placed on curved paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ConeAlign {
    /// Chord/secant alignment: base center sits at the trimmed curve end, apex stays pinned at the endpoint.
    #[default]
    Chord,
    /// Base-tangent alignment: base center sits at the trimmed curve end and the cone axis matches
    /// the incoming curve tangent at the base (strictly perpendicular to the trimmed shaft).
    BaseTangent,
}

/// Kind of marker attached to a 3D curve endpoint or midpoint.
#[derive(Clone, Debug)]
pub enum MarkerKind {
    ScreenAsset { tip: bool, asset: Asset2D, width_pt: f64, height_pt: f64, color: Option<ColorRgba> },
    Cone3D { radius: f64, length: f64, color: ColorRgba, align: ConeAlign },
}

/// Marker placed along a 3D curve at arc-length fraction `position` in [0, 1].
#[derive(Clone, Debug)]
pub struct CurveMarker {
    pub position: f64,
    pub kind: MarkerKind,
}

/// Lightweight 3D-anchored 2D physical-pt symbol participating in depth occlusion.
#[derive(Clone, Debug)]
pub struct Marker3D {
    pub position: DVec3,
    pub asset: Asset2D,
    pub width_pt: f64,
    pub height_pt: f64,
    pub color: Option<ColorRgba>,
    pub depth_test: bool,
}

/// Evaluates position and unit tangent along a 3D polyline at arc-length fraction `frac` in [0, 1].
pub fn eval_polyline_point_tangent(pts: &[DVec3], frac: f64) -> Option<(DVec3, DVec3)> {
    if pts.len() < 2 {
        return None;
    }
    let mut acc = vec![0.0; pts.len()];
    for i in 1..pts.len() {
        acc[i] = acc[i - 1] + pts[i].distance(pts[i - 1]);
    }
    let total = *acc.last()?;
    if total <= WorldTolerance::ARC_LENGTH_MIN {
        return None;
    }
    let target = total * frac.clamp(0.0, 1.0);
    let idx = acc.partition_point(|&d| d < target).saturating_sub(1).min(pts.len() - 2);
    let seg_len = (acc[idx + 1] - acc[idx]).max(WorldTolerance::ARC_LENGTH_MIN);
    let t = ((target - acc[idx]) / seg_len).clamp(0.0, 1.0);
    let pos = pts[idx].lerp(pts[idx + 1], t);
    let tan = (pts[idx + 1] - pts[idx]).normalize_or_zero();
    Some((pos, if tan.length_squared() > angular::DIRECTION_LEN_SQ_MIN { tan } else { DVec3::X }))
}

/// Evaluates position and forward unit tangent at absolute arc length `s` along a 3D polyline.
fn eval_polyline_at_arc_length(pts: &[DVec3], acc: &[f64], s: f64) -> Option<(DVec3, DVec3)> {
    if pts.len() < 2 || acc.len() != pts.len() {
        return None;
    }
    let total = *acc.last()?;
    if total <= WorldTolerance::ARC_LENGTH_MIN {
        return None;
    }
    let target = s.clamp(0.0, total);
    let idx = acc.partition_point(|&d| d < target).saturating_sub(1).min(pts.len() - 2);
    let seg_len = (acc[idx + 1] - acc[idx]).max(WorldTolerance::ARC_LENGTH_MIN);
    let t = ((target - acc[idx]) / seg_len).clamp(0.0, 1.0);
    let pos = pts[idx].lerp(pts[idx + 1], t);
    let tan = (pts[idx + 1] - pts[idx]).normalize_or_zero();
    Some((pos, if tan.length_squared() > angular::DIRECTION_LEN_SQ_MIN { tan } else { DVec3::X }))
}

/// Computes `(base_pos, unit_dir, effective_length)` for a `Cone3D` marker placed at
/// arc-length fraction `position` along `pts`, using `align` (`Chord` or `BaseTangent`).
pub fn eval_cone_marker_pose(
    pts: &[DVec3],
    position: f64,
    length: f64,
    align: ConeAlign,
) -> Option<(DVec3, DVec3, f64)> {
    if pts.len() < 2 || length <= WorldTolerance::MARKER_LENGTH_MIN {
        return None;
    }
    let mut acc = vec![0.0; pts.len()];
    for i in 1..pts.len() {
        acc[i] = acc[i - 1] + pts[i].distance(pts[i - 1]);
    }
    let total = *acc.last()?;
    if total <= WorldTolerance::ARC_LENGTH_MIN {
        return None;
    }
    let frac = position.clamp(0.0, 1.0);
    if frac <= parametric::MARKER_ENDPOINT_EPS {
        // Start marker: shaft is trimmed at s = length; cone points backward toward pts[0].
        let (p_tip, tan_tip) = eval_polyline_at_arc_length(pts, &acc, 0.0)?;
        let (p_base, tan_base) = eval_polyline_at_arc_length(pts, &acc, length.min(total))?;
        match align {
            ConeAlign::Chord => {
                let delta = p_tip - p_base;
                let dlen = delta.length();
                if dlen > WorldTolerance::MARKER_LENGTH_MIN {
                    Some((p_base, delta / dlen, dlen))
                } else {
                    Some((p_tip + tan_tip * length, -tan_tip, length))
                }
            }
            ConeAlign::BaseTangent => Some((p_base, -tan_base, length)),
        }
    } else {
        // End or mid marker: base sits at s_tip - length, cone points forward along curve.
        let s_tip = total * frac;
        let (p_tip, tan_tip) = eval_polyline_at_arc_length(pts, &acc, s_tip)?;
        let (p_base, tan_base) = eval_polyline_at_arc_length(pts, &acc, (s_tip - length).max(0.0))?;
        match align {
            ConeAlign::Chord => {
                let delta = p_tip - p_base;
                let dlen = delta.length();
                if dlen > WorldTolerance::MARKER_LENGTH_MIN {
                    Some((p_base, delta / dlen, dlen))
                } else {
                    Some((p_tip - tan_tip * length, tan_tip, length))
                }
            }
            ConeAlign::BaseTangent => Some((p_base, tan_base, length)),
        }
    }
}

/// Builds an oriented 3D cone arrowhead mesh with base center at `base_pos` pointing along `dir`.
pub fn build_curve_cone_mesh_from_base(
    base_pos: DVec3,
    dir: DVec3,
    radius: f64,
    length: f64,
    color: ColorRgba,
) -> Result<SceneMesh, TransformError> {
    if !radius.is_finite() || !length.is_finite() || !dir.is_finite() || !base_pos.is_finite() {
        return Err(TransformError::NonFinite);
    }
    let dir = dir.try_normalize().ok_or(TransformError::SingularOrIllConditioned)?;
    if radius <= 0. || length <= 0. {
        return Err(TransformError::SingularOrIllConditioned);
    }
    let local_cone = build_cone(ConeSpec {
        center: DVec3::ZERO,
        r_bottom: radius,
        r_top: 0.0,
        height: length,
        u_segs: 24,
        v_segs: 2,
        capped: true,
        apex_eps_ratio: 0.,
    });
    let rot = if dir.dot(DVec3::Z) < angular::MARKER_ANTIPARALLEL_COS {
        DQuat::from_axis_angle(DVec3::X, std::f64::consts::PI)
    } else {
        DQuat::from_rotation_arc(DVec3::Z, dir)
    };
    let mat = DMat4::from_translation(base_pos) * DMat4::from_quat(rot);
    let mesh = local_cone.transform_affine(mat)?;
    Ok(SceneMesh {
        mesh,
        material: MaterialSpec {
            base_color: color,
            back_color: None,
            specular: 0.25,
            shininess: 24.0,
            crease_angle_deg: 32.0,
            mesh_edge: None,
            transparency: TransparencyMode::PerFacet,
            shading: ShadingMode::Gouraud,
            cel_bands: None,
        },
        silhouette_stroke: Some(StrokeStyle {
            color: ColorRgba::new(color.r * 0.35, color.g * 0.35, color.b * 0.35, color.a),
            width_pt: 0.45,
            dash_pt: Vec::new(),
        }),
        hidden_silhouette_stroke: None,
    })
}

/// Builds an oriented 3D cone arrowhead mesh with apex at `pos` pointing along `tangent`.
pub fn build_curve_cone_mesh(
    pos: DVec3,
    tangent: DVec3,
    radius: f64,
    length: f64,
    color: ColorRgba,
) -> Result<SceneMesh, TransformError> {
    let dir = tangent.normalize_or_zero();
    build_curve_cone_mesh_from_base(pos - dir * length, dir, radius, length, color)
}

/// Input specification for projecting a 2D vector marker onto screen space.
pub struct ScreenMarkerSpec<'a> {
    pub tip: bool,
    pub pos: DVec3,
    pub tangent: Option<DVec3>,
    pub asset: &'a Asset2D,
    pub width_pt: f64,
    pub height_pt: f64,
    pub color_override: Option<ColorRgba>,
}

/// Projects a 2D vector Asset2D marker onto screen space (with optional tangent rotation & depth test).
pub fn project_screen_marker(
    spec: &ScreenMarkerSpec<'_>,
    ctx: &crate::VisibilityContext,
    depth_test: bool,
    out_visible: &mut Vec<ProjectedPoly2D>,
    out_hidden: &mut Vec<ProjectedPoly2D>,
) {
    let visible = !depth_test || ctx.point_visible(spec.pos);
    let (camera, viewport_pt) = (&ctx.camera, ctx.viewport_pt);
    let ScreenMarkerSpec { tip, pos, tangent: tangent_opt, asset, width_pt, height_pt, color_override } = *spec;
    let geometry;
    let asset = if let Asset2D::Text(text) = asset {
        geometry = text.geometry(crate::AssetFlattenSpec::default());
        geometry.as_ref().unwrap_or(asset)
    } else {
        asset
    };
    let Asset2D::Vector { shapes, .. } = asset else {
        return;
    };
    let Some((anchor_2d, _)) = camera.project_point(pos, viewport_pt) else {
        return;
    };

    let angle = if let Some(tan) = tangent_opt {
        if let Some((tip_2d, _)) = camera.project_point(pos + tan * WorldTolerance::MARKER_TANGENT_STEP, viewport_pt) {
            let d = tip_2d - anchor_2d;
            if d.length_squared() > ScreenTolerancePt::SEG_LEN_SQ_MIN_PT2 {
                d.y.atan2(d.x)
            } else if tip {
                return;
            } else {
                0.0
            }
        } else if tip {
            return;
        } else {
            0.0
        }
    } else {
        0.0
    };
    let (sa, ca) = angle.sin_cos();

    let target = if visible { out_visible } else { out_hidden };
    for shape in shapes {
        if shape.exterior.len() < 3 {
            continue;
        }
        let map_ring = |ring: &[[f64; 2]]| -> Vec<DVec2> {
            ring.iter()
                .map(|&p| {
                    let lx = (p[0] - if tip { 1.0 } else { 0.5 }) * width_pt;
                    let ly = (p[1] - 0.5) * height_pt;
                    DVec2::new(anchor_2d.x + lx * ca - ly * sa, anchor_2d.y + lx * sa + ly * ca)
                })
                .collect()
        };
        let mut contours = Vec::with_capacity(1 + shape.holes.len());
        contours.push(map_ring(&shape.exterior));
        for hole in &shape.holes {
            if hole.len() >= 3 {
                contours.push(map_ring(hole));
            }
        }
        let mut col = color_override.or(shape.fill).unwrap_or(ColorRgba::new(0.12, 0.16, 0.22, 1.0));
        if !visible {
            col.a *= 0.45;
        }
        target.push(ProjectedPoly2D { tris: Vec::new(), contours, color: col, front_facing: visible });
    }
}

/// Trims a 3D polyline (and optional per-vertex colors) back from endpoints that carry
/// `Cone3D` markers so the shaft terminates cleanly at the cone base and never pokes
/// through the cone body or apex.
pub fn trim_polyline_for_cone_markers(
    points: &[DVec3],
    colors: Option<&[ColorRgba]>,
    markers: &[CurveMarker],
) -> (Vec<DVec3>, Option<Vec<ColorRgba>>) {
    if points.len() < 2 {
        return (points.to_vec(), colors.map(|c| c.to_vec()));
    }
    let mut trim_start = 0.0_f64;
    let mut trim_end = 0.0_f64;
    for mk in markers {
        let MarkerKind::Cone3D { length, .. } = mk.kind else { continue };
        if length > 0. {
            if mk.position >= 1.0 - parametric::MARKER_ENDPOINT_EPS {
                trim_end = trim_end.max(length);
            } else if mk.position <= parametric::MARKER_ENDPOINT_EPS {
                trim_start = trim_start.max(length);
            }
        }
    }
    trim_range(points, colors, trim_start, trim_end)
}

// A tip-anchored asset has its nose at (1, 0.5). Find where the shaft
// enters the filled contour on its centerline, including a concave notch.
fn shaft_inset(asset: &Asset2D, width_pt: f64, radius: f64) -> f64 {
    let geometry;
    let asset = if let Asset2D::Text(text) = asset {
        geometry = text.geometry(crate::AssetFlattenSpec::default());
        geometry.as_ref().unwrap_or(asset)
    } else {
        asset
    };
    let Asset2D::Vector { shapes, .. } = asset else { return 0. };
    let mut entry = 1.0_f64;
    for shape in shapes {
        let pts = &shape.exterior;
        for (&[x, y], &[u, v]) in pts.iter().zip(pts.iter().cycle().skip(1)) {
            if (y > 0.5) != (v > 0.5) {
                entry = entry.min(x + (u - x) * (0.5 - y) / (v - y));
            }
        }
    }
    if entry >= 1. {
        return 0.;
    }
    ((1. - entry) * width_pt).max(radius)
}

// Measure the setback in screen space but cut the original 3D polyline
// so depth events and vertex colors continue to use world parameters.
fn world_setback<'a>(
    points: impl Iterator<Item = &'a DVec3>,
    mut remaining: f64,
    ctx: &crate::VisibilityContext,
) -> f64 {
    let mut it = points.copied();
    let Some(mut a) = it.next() else { return 0. };
    let project = |p| ctx.camera.project_point(p, ctx.viewport_pt);
    let Some((mut pa, mut za)) = project(a) else { return 0. };
    let mut length = 0.;
    for b in it {
        let Some((pb, zb)) = project(b) else { break };
        let segment = pa.distance(pb);
        if segment > ScreenTolerancePt::ARC_LENGTH_MIN_PT && segment >= remaining {
            let t = crate::hlr::screen_s_to_world_t(remaining / segment, za, zb, ctx.camera.is_orthographic());
            return length + a.distance(b) * t;
        }
        length += a.distance(b);
        remaining -= segment;
        (a, pa, za) = (b, pb, zb);
    }
    length
}

pub(crate) fn trim_shaft(
    curve: &crate::Curve3D,
    ctx: &crate::VisibilityContext,
) -> (Vec<DVec3>, Option<Vec<ColorRgba>>) {
    let (mut start, mut end) = (0.0_f64, 0.0_f64);
    let radius = 0.5 * f64::from(curve.visible_stroke.width_pt);
    for m in &curve.markers {
        let MarkerKind::ScreenAsset { tip: true, ref asset, width_pt, .. } = m.kind else { continue };
        let inset = shaft_inset(asset, width_pt, radius);
        if m.position == 0. {
            start = start.max(inset);
        } else if m.position == 1. {
            end = end.max(inset);
        }
    }
    let (points, colors) =
        trim_polyline_for_cone_markers(&curve.points, curve.vertex_colors.as_deref(), &curve.markers);
    if start <= 0. && end <= 0. || points.len() < 2 {
        return (points, colors);
    }
    let a = if start > 0. { world_setback(points.iter(), start, ctx) } else { 0. };
    let b = if end > 0. { world_setback(points.iter().rev(), end, ctx) } else { 0. };
    trim_range(&points, colors.as_deref(), a, b)
}

fn trim_range(
    points: &[DVec3],
    colors: Option<&[ColorRgba]>,
    trim_start: f64,
    trim_end: f64,
) -> (Vec<DVec3>, Option<Vec<ColorRgba>>) {
    if trim_start <= 0.0 && trim_end <= 0.0 {
        return (points.to_vec(), colors.map(|c| c.to_vec()));
    }

    let mut cum = Vec::with_capacity(points.len());
    cum.push(0.0_f64);
    for i in 1..points.len() {
        cum.push(cum[i - 1] + (points[i] - points[i - 1]).length());
    }
    let total = *cum.last().unwrap_or(&0.0);
    if total <= trim_start + trim_end + WorldTolerance::TRIM_REMAINDER_MIN {
        return (Vec::new(), colors.map(|_| Vec::new()));
    }
    let s0 = trim_start;
    let s1 = total - trim_end;

    let sample_at = |s: f64| -> (DVec3, Option<ColorRgba>) {
        let mut idx = 0;
        while idx + 1 < cum.len() && cum[idx + 1] < s {
            idx += 1;
        }
        let seg_len = (cum[idx + 1] - cum[idx]).max(WorldTolerance::ARC_LENGTH_MIN);
        let t = ((s - cum[idx]) / seg_len).clamp(0.0, 1.0);
        let p = points[idx].lerp(points[idx + 1], t);
        let col = colors.and_then(|cs| {
            if cs.len() == points.len() {
                let a = cs[idx];
                let b = cs[idx + 1];
                let tf = t as f32;
                Some(ColorRgba::new(
                    a.r + (b.r - a.r) * tf,
                    a.g + (b.g - a.g) * tf,
                    a.b + (b.b - a.b) * tf,
                    a.a + (b.a - a.a) * tf,
                ))
            } else {
                None
            }
        });
        (p, col)
    };

    let mut out_pts = Vec::new();
    let mut out_cols = colors.map(|_| Vec::new());

    let (p_start, c_start) = sample_at(s0);
    out_pts.push(p_start);
    if let (Some(ref mut oc), Some(c)) = (&mut out_cols, c_start) {
        oc.push(c);
    }

    for i in 1..(points.len() - 1) {
        if cum[i] > s0 + WorldTolerance::TRIM_ENDPOINT_EPS && cum[i] < s1 - WorldTolerance::TRIM_ENDPOINT_EPS {
            out_pts.push(points[i]);
            if let (Some(oc), Some(c)) = (&mut out_cols, colors.and_then(|cs| cs.get(i))) {
                oc.push(*c);
            }
        }
    }

    let (p_end, c_end) = sample_at(s1);
    out_pts.push(p_end);
    if let (Some(ref mut oc), Some(c)) = (&mut out_cols, c_end) {
        oc.push(c);
    }

    (out_pts, out_cols)
}

#[cfg(test)]
mod cone_trim_tests {
    use super::*;

    #[test]
    fn end_cone_marker_trims_shaft_to_cone_base() {
        let pts = vec![DVec3::new(0.0, 0.0, 0.0), DVec3::new(0.0, 0.0, 5.0)];
        let mks = vec![CurveMarker {
            position: 1.0,
            kind: MarkerKind::Cone3D {
                radius: 0.13,
                length: 0.42,
                color: ColorRgba::new(1.0, 0.8, 0.1, 1.0),
                align: ConeAlign::Chord,
            },
        }];
        let (trimmed, _) = trim_polyline_for_cone_markers(&pts, None, &mks);
        assert_eq!(trimmed.len(), 2);
        assert!((trimmed[0].z - 0.0).abs() < 1e-9);
        assert!((trimmed[1].z - 4.58).abs() < 1e-9);
    }

    #[test]
    fn curved_path_cone_align_chord_and_base_tangent() {
        let n = 120;
        let pts: Vec<DVec3> = (0..=n)
            .map(|i| {
                let t = std::f64::consts::FRAC_PI_2 * (i as f64) / (n as f64);
                DVec3::new(t.cos(), t.sin(), 0.0)
            })
            .collect();
        let len = 0.28;
        let mks = vec![CurveMarker {
            position: 1.0,
            kind: MarkerKind::Cone3D {
                radius: 0.09,
                length: len,
                color: ColorRgba::new(0.8, 0.1, 0.2, 1.0),
                align: ConeAlign::BaseTangent,
            },
        }];
        let (trimmed, _) = trim_polyline_for_cone_markers(&pts, None, &mks);
        let p_trim = *trimmed.last().unwrap();
        let incoming_tan = (p_trim - trimmed[trimmed.len() - 2]).normalize();

        let (base_c, dir_c, eff_c) = eval_cone_marker_pose(&pts, 1.0, len, ConeAlign::Chord).unwrap();
        assert!((base_c - p_trim).length() < 1e-9);
        assert!(((base_c + dir_c * eff_c) - *pts.last().unwrap()).length() < 1e-9);

        let (base_b, dir_b, eff_b) = eval_cone_marker_pose(&pts, 1.0, len, ConeAlign::BaseTangent).unwrap();
        assert!((base_b - p_trim).length() < 1e-9);
        assert!((eff_b - len).abs() < 1e-9);
        assert!(dir_b.dot(incoming_tan) > 0.9999);
    }
}
