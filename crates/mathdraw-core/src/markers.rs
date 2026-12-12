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
        let mut flat = Vec::with_capacity((shape.exterior.len() + shape.holes.iter().map(|h| h.len()).sum::<usize>()) * 2);
        let mut hole_idx = Vec::with_capacity(shape.holes.len());
        let mut pts_2d = Vec::new();
        for &p in &shape.exterior {
            let lx = (p[0] - 0.5) * width_pt;
            let ly = (p[1] - 0.5) * height_pt;
            let sx = anchor_2d.x + lx * ca - ly * sa;
            let sy = anchor_2d.y + lx * sa + ly * ca;
            flat.push(sx);
            flat.push(sy);
            pts_2d.push(DVec2::new(sx, sy));
        }
        for hole in &shape.holes {
            if hole.len() < 3 {
                continue;
            }
            hole_idx.push(pts_2d.len());
            for &p in hole {
                let lx = (p[0] - 0.5) * width_pt;
                let ly = (p[1] - 0.5) * height_pt;
                let sx = anchor_2d.x + lx * ca - ly * sa;
                let sy = anchor_2d.y + lx * sa + ly * ca;
                flat.push(sx);
                flat.push(sy);
                pts_2d.push(DVec2::new(sx, sy));
            }
        }
        let Ok(ear) = earcutr::earcut(&flat, &hole_idx, 2) else {
            continue;
        };
        let mut tris = Vec::with_capacity(ear.len() / 3);
        for tri in ear.chunks_exact(3) {
            tris.push([pts_2d[tri[0]], pts_2d[tri[1]], pts_2d[tri[2]]]);
        }
        if !tris.is_empty() {
            let mut col = color_override.or(shape.fill).unwrap_or(ColorRgba::new(0.12, 0.16, 0.22, 1.0));
            if !visible {
                col.a *= 0.45;
            }
            target.push(ProjectedPoly2D {
                tris,
                color: col,
                front_facing: visible,
            });
        }
    }
}
