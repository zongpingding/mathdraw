use glam::{DMat4, DQuat, DVec2, DVec3};

use crate::camera::CameraSpec;
use crate::hlr::clip_curve_hlr;
use crate::mesh::TriMesh3D;
use crate::scene::{ProjectedPoly2D, SceneMesh};
use crate::solids::build_cone;
use crate::types::{Asset2D, ColorRgba, MaterialSpec, ShadingMode, StrokeStyle, TransparencyMode};

/// Kind of marker attached to a 3D curve endpoint or midpoint.
#[derive(Clone, Debug)]
pub enum MarkerKind {
    ScreenAsset {
        asset: Asset2D,
        width_pt: f64,
        height_pt: f64,
        color: Option<ColorRgba>,
    },
    Cone3D {
        radius: f64,
        length: f64,
        color: ColorRgba,
    },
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
    if total <= 1e-12 {
        return None;
    }
    let target = total * frac.clamp(0.0, 1.0);
    let idx = acc
        .partition_point(|&d| d < target)
        .saturating_sub(1)
        .min(pts.len() - 2);
    let seg_len = (acc[idx + 1] - acc[idx]).max(1e-12);
    let t = ((target - acc[idx]) / seg_len).clamp(0.0, 1.0);
    let pos = pts[idx].lerp(pts[idx + 1], t);
    let tan = (pts[idx + 1] - pts[idx]).normalize_or_zero();
    Some((pos, if tan.length_squared() > 1e-12 { tan } else { DVec3::X }))
}

/// Builds an oriented 3D cone arrowhead mesh with apex at `pos` pointing along `tangent`.
pub fn build_curve_cone_mesh(
    pos: DVec3,
    tangent: DVec3,
    radius: f64,
    length: f64,
    color: ColorRgba,
) -> SceneMesh {
    let dir = tangent.normalize_or_zero();
    let local_cone = build_cone(DVec3::ZERO, radius, 0.0, length, 24, 2, true);
    let rot = if dir.dot(DVec3::Z) < -0.9999 {
        DQuat::from_axis_angle(DVec3::X, std::f64::consts::PI)
    } else {
        DQuat::from_rotation_arc(DVec3::Z, dir)
    };
    let base_pos = pos - dir * length;
    let mat = DMat4::from_translation(base_pos) * DMat4::from_quat(rot);
    let mesh = local_cone.transform_affine(mat);
    SceneMesh {
        mesh,
        material: MaterialSpec {
            base_color: color,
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
    }
}

fn is_point_visible(
    pos: DVec3,
    occluders: &[&TriMesh3D],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> bool {
    if occluders.is_empty() {
        return true;
    }
    let eps = 1e-3;
    let probe = [pos - DVec3::new(eps, 0.0, 0.0), pos + DVec3::new(eps, 0.0, 0.0)];
    let hlr = clip_curve_hlr(&probe, occluders, camera, viewport_pt);
    hlr.polylines.iter().any(|seg| seg.visible)
}

/// Projects a 2D vector Asset2D marker onto screen space (with optional tangent rotation & depth test).
#[allow(clippy::too_many_arguments)]
pub fn project_screen_marker(
    pos: DVec3,
    tangent_opt: Option<DVec3>,
    asset: &Asset2D,
    width_pt: f64,
    height_pt: f64,
    color_override: Option<ColorRgba>,
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    occluders: &[&TriMesh3D],
    depth_test: bool,
    out_visible: &mut Vec<ProjectedPoly2D>,
    out_hidden: &mut Vec<ProjectedPoly2D>,
) {
    let Asset2D::Vector { shapes, .. } = asset else {
        return;
    };
    let Some((anchor_2d, _)) = camera.project_point(pos, viewport_pt) else {
        return;
    };
    let visible = !depth_test || is_point_visible(pos, occluders, camera, viewport_pt);
    let angle = if let Some(tan) = tangent_opt {
        if let Some((tip_2d, _)) = camera.project_point(pos + tan * 0.05, viewport_pt) {
            let d = tip_2d - anchor_2d;
            if d.length_squared() > 1e-10 {
                d.y.atan2(d.x)
            } else {
                0.0
            }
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
                    let lx = (p[0] - 0.5) * width_pt;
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
        target.push(ProjectedPoly2D {
            tris: Vec::new(),
            contours,
            color: col,
            front_facing: visible,
        });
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
        if let MarkerKind::Cone3D { length, .. } = mk.kind {
            if length > 0.0 {
                if mk.position >= 0.999 {
                    trim_end = trim_end.max(length);
                } else if mk.position <= 0.001 {
                    trim_start = trim_start.max(length);
                }
            }
        }
    }
    if trim_start <= 0.0 && trim_end <= 0.0 {
        return (points.to_vec(), colors.map(|c| c.to_vec()));
    }

    let mut cum = Vec::with_capacity(points.len());
    cum.push(0.0_f64);
    for i in 1..points.len() {
        cum.push(cum[i - 1] + (points[i] - points[i - 1]).length());
    }
    let total = *cum.last().unwrap_or(&0.0);
    if total <= trim_start + trim_end + 1e-6 {
        return (Vec::new(), colors.map(|_| Vec::new()));
    }
    let s0 = trim_start;
    let s1 = total - trim_end;

    let sample_at = |s: f64| -> (DVec3, Option<ColorRgba>) {
        let mut idx = 0;
        while idx + 1 < cum.len() && cum[idx + 1] < s {
            idx += 1;
        }
        let seg_len = (cum[idx + 1] - cum[idx]).max(1e-12);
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
        if cum[i] > s0 + 1e-9 && cum[i] < s1 - 1e-9 {
            out_pts.push(points[i]);
            if let (Some(ref mut oc), Some(cs)) = (&mut out_cols, colors) {
                if i < cs.len() {
                    oc.push(cs[i]);
                }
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
            },
        }];
        let (trimmed, _) = trim_polyline_for_cone_markers(&pts, None, &mks);
        assert_eq!(trimmed.len(), 2);
        assert!((trimmed[0].z - 0.0).abs() < 1e-9);
        assert!((trimmed[1].z - 4.58).abs() < 1e-9);
    }
}
