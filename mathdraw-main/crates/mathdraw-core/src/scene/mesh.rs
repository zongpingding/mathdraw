use crate::tolerance::angular;
use std::collections::HashSet;

use glam::{DVec2, DVec3};

use crate::camera::CameraSpec;
use crate::mesh::{MeshVertex, TriMesh3D};
use crate::silhouette::{
    extract_crease_edges_hlr_with_tuning_cached, extract_smooth_silhouettes_hlr_with_tuning_cached,
};
use crate::types::{ColorRgba, MaterialSpec, ShadingMode, TuningSpec};

use super::{order, LightingSpec, ProjectedEdge2D, ProjectedMesh2D, ProjectedTri2D, SceneMesh};

use crate::geometry::edge::EdgeKey;

struct MeshProjectionAcc {
    record_edges: bool,
    back_tris: Vec<ProjectedTri2D>,
    front_tris: Vec<ProjectedTri2D>,
    back_edge_set: HashSet<EdgeKey>,
    front_edge_set: HashSet<EdgeKey>,
    back_mesh_edges: Vec<ProjectedEdge2D>,
    front_mesh_edges: Vec<ProjectedEdge2D>,
    depth_sum: f64,
    depth_cnt: usize,
}

impl MeshProjectionAcc {
    fn new(sm: &SceneMesh) -> Self {
        Self {
            record_edges: sm.material.mesh_edge.is_some(),
            back_tris: Vec::new(),
            front_tris: Vec::new(),
            back_edge_set: HashSet::new(),
            front_edge_set: HashSet::new(),
            back_mesh_edges: Vec::new(),
            front_mesh_edges: Vec::new(),
            depth_sum: 0.0,
            depth_cnt: 0,
        }
    }

    fn record_edge(&mut self, mesh: &TriMesh3D, ia: usize, ib: usize, edge: ProjectedEdge2D, front: bool) {
        if !self.record_edges {
            return;
        }
        let key = EdgeKey::new(mesh.topology_id(ia), mesh.topology_id(ib));
        if mesh.edges.as_ref().is_some_and(|t| t.is_view_artifact(key)) {
            return;
        }
        let (set, list) = if front {
            (&mut self.front_edge_set, &mut self.front_mesh_edges)
        } else {
            (&mut self.back_edge_set, &mut self.back_mesh_edges)
        };
        if set.insert(key) {
            list.push(edge);
        }
    }
}

fn shade_color(
    base: ColorRgba,
    normal: DVec3,
    geo_normal: DVec3,
    view_dir: DVec3,
    light: LightingSpec,
    material: &MaterialSpec,
) -> ColorRgba {
    let mut n = normal.normalize_or_zero();
    // The winding determines the material side for the whole triangle.
    // A smooth vertex normal can cross the horizon within the same face.
    let is_back = geo_normal.dot(view_dir) < 0.0;
    if n.dot(geo_normal) < 0.0 {
        n = -n;
    }
    if is_back {
        n = -n;
    }
    let l = light.dir.normalize_or_zero();
    let raw_ndotl = n.dot(l).max(0.0) as f32;
    let ndotl = match material.cel_bands {
        Some(k) if k >= 2 => {
            let steps = k as f32;
            ((raw_ndotl * steps).floor() / (steps - 1.0)).clamp(0.0, 1.0)
        }
        _ => raw_ndotl,
    };
    let half_vec = (l + view_dir).normalize_or_zero();
    let spec = if material.specular > 0.0 && material.cel_bands.is_none() {
        (n.dot(half_vec).max(0.0).powf(material.shininess.max(1.0) as f64) as f32) * material.specular
    } else {
        0.0
    };
    // Slightly attenuate back-facing walls to clarify front/back depth perception.
    let back_atten = if is_back && material.back_color.is_none() { 0.88 } else { 1.0 };
    let intensity = ((light.ambient + light.diffuse * ndotl) * back_atten).clamp(0.0, 1.15);

    ColorRgba {
        r: (base.r * intensity + spec).clamp(0.0, 1.0),
        g: (base.g * intensity + spec).clamp(0.0, 1.0),
        b: (base.b * intensity + spec).clamp(0.0, 1.0),
        a: base.a,
    }
}

fn shade_vertex(
    v: MeshVertex,
    base_col: ColorRgba,
    geo_normal: DVec3,
    material: &MaterialSpec,
    camera: &CameraSpec,
    lighting: LightingSpec,
) -> ColorRgba {
    let n = if v.normal.length_squared() > 0.25 { v.normal } else { geo_normal };
    let view_dir = camera.view_dir_from(v.pos);
    shade_color(base_col, n, geo_normal, view_dir, lighting, material)
}

fn process_mesh_triangle(
    sm: &SceneMesh,
    source_face: usize,
    camera: &CameraSpec,
    lighting: LightingSpec,
    screen: &[Option<(DVec2, f64)>],
    acc: &mut MeshProjectionAcc,
) {
    let [i0, i1, i2] = sm.mesh.indices[source_face];
    let (v0, v1, v2) = (sm.mesh.vertices[i0], sm.mesh.vertices[i1], sm.mesh.vertices[i2]);
    let (Some((s0, z0)), Some((s1, z1)), Some((s2, z2))) = (screen[i0], screen[i1], screen[i2]) else {
        return;
    };

    let geo_normal = (v1.pos - v0.pos).cross(v2.pos - v0.pos).normalize_or_zero();
    if geo_normal.length_squared() < 0.25 {
        return;
    }

    let centroid = (v0.pos + v1.pos + v2.pos) / 3.0;
    let view_dir = camera.view_dir_from(centroid);
    let front_facing = geo_normal.dot(view_dir) >= 0.0;
    let avg_normal = (v0.normal + v1.normal + v2.normal).normalize_or_zero();
    let shade_normal = if sm.material.shading == ShadingMode::Gouraud && avg_normal.length_squared() > 0.25 {
        avg_normal
    } else {
        geo_normal
    };

    let depth = (z0 + z1 + z2) / 3.0;
    acc.depth_sum += depth;
    acc.depth_cnt += 1;

    let vbase = |idx: usize| -> ColorRgba {
        if let Some(mut color) = sm.material.back_color.filter(|_| !front_facing) {
            color.a = sm.material.base_color.a;
            return color;
        }
        if let Some(ref vcs) = sm.mesh.vertex_colors {
            if let Some(&rgb) = vcs.get(idx) {
                return ColorRgba::new(rgb[0], rgb[1], rgb[2], sm.material.base_color.a);
            }
        }
        sm.material.base_color
    };
    let (b0, b1, b2) = (vbase(i0), vbase(i1), vbase(i2));
    let avg_base = ColorRgba::new(
        (b0.r + b1.r + b2.r) / 3.0,
        (b0.g + b1.g + b2.g) / 3.0,
        (b0.b + b1.b + b2.b) / 3.0,
        sm.material.base_color.a,
    );
    let color = shade_color(avg_base, shade_normal, geo_normal, view_dir, lighting, &sm.material);
    let vertex_colors = if sm.material.shading == ShadingMode::Faceted {
        [color; 3]
    } else {
        [
            shade_vertex(v0, b0, geo_normal, &sm.material, camera, lighting),
            shade_vertex(v1, b1, geo_normal, &sm.material, camera, lighting),
            shade_vertex(v2, b2, geo_normal, &sm.material, camera, lighting),
        ]
    };

    let depth_key = order::depth_key([z0, z1, z2], !camera.is_orthographic());
    let tri = ProjectedTri2D {
        source_face: source_face as u32,
        p: [s0, s1, s2],
        depth,
        depth_key,
        color,
        vertex_colors,
        front_facing,
    };
    if front_facing {
        acc.front_tris.push(tri);
    } else {
        acc.back_tris.push(tri);
    }

    if !acc.record_edges {
        return;
    }
    let edges =
        [(i0, i1, s0, s1, 0.5 * (z0 + z1)), (i1, i2, s1, s2, 0.5 * (z1 + z2)), (i2, i0, s2, s0, 0.5 * (z2 + z0))];
    let mask = sm.mesh.grid_edges.as_ref().and_then(|m| m.get(source_face)).copied().unwrap_or(0);
    for (i, (ia, ib, sa, sb, ez)) in edges.into_iter().enumerate() {
        if matches!(sm.material.mesh_edge, Some(crate::MeshEdge::ParameterGrid(_))) && mask & (1 << i) == 0 {
            continue;
        }
        acc.record_edge(
            &sm.mesh,
            ia,
            ib,
            ProjectedEdge2D { source_face: source_face as u32, a: sa, b: sb, depth: ez },
            front_facing,
        );
    }
}

pub(super) fn apply_fog(mesh: &mut ProjectedMesh2D, fog: crate::FogSpec, ortho: bool) {
    for tri in mesh.front_tris.iter_mut().chain(&mut mesh.back_tris) {
        tri.color = fog.mix(tri.depth, tri.color);
        if mesh.material.shading == ShadingMode::Faceted {
            tri.vertex_colors = [tri.color; 3];
            continue;
        }
        for (color, z) in tri.vertex_colors.iter_mut().zip(tri.depth_key.to_array()) {
            *color = fog.mix(if ortho { -z } else { z.recip() }, *color);
        }
    }
}

pub(super) fn project_mesh_2d(
    source_mesh: usize,
    sm: &SceneMesh,
    occluders: &[crate::silhouette::Blocker<'_>],
    camera: &CameraSpec,
    lighting: LightingSpec,
    viewport_pt: (f64, f64),
    tuning: &TuningSpec,
) -> ProjectedMesh2D {
    let mut acc = MeshProjectionAcc::new(sm);
    // A ring vertex belongs to several faces. Project once per indexed vertex.
    let screen: Vec<_> = sm.mesh.vertices.iter().map(|v| camera.project_point(v.pos, viewport_pt)).collect();
    for tri_idx in 0..sm.mesh.indices.len() {
        process_mesh_triangle(sm, tri_idx, camera, lighting, &screen, &mut acc);
    }

    let use_smooth =
        sm.material.shading == ShadingMode::Gouraud && !crate::geometry::rotation::straight_generators(&sm.mesh);
    let want_sil = sm.silhouette_stroke.is_some() || sm.hidden_silhouette_stroke.is_some();
    let (smooth_silhouettes, hidden_smooth_silhouettes) = if want_sil {
        let (mut vis, mut hid) = if use_smooth {
            extract_smooth_silhouettes_hlr_with_tuning_cached(&sm.mesh, occluders, camera, viewport_pt, tuning)
        } else {
            Default::default()
        };
        let (c_vis, c_hid) = extract_crease_edges_hlr_with_tuning_cached(
            &sm.mesh,
            occluders,
            camera,
            viewport_pt,
            sm.material.crease_angle_deg,
            tuning,
            !use_smooth,
        );
        vis.append(c_vis);
        hid.append(c_hid);
        let vis_out = if sm.silhouette_stroke.is_some() { vis } else { Default::default() };
        let hid_out = if sm.hidden_silhouette_stroke.is_some() { hid } else { Default::default() };
        (vis_out, hid_out)
    } else {
        (Default::default(), Default::default())
    };
    let avg_depth = if acc.depth_cnt > 0 { acc.depth_sum / acc.depth_cnt as f64 } else { 0.0 };

    ProjectedMesh2D {
        source_mesh,
        surface_ids: sm.mesh.surface_ids(),

        material: sm.material.clone(),
        back_tris: acc.back_tris,
        front_tris: acc.front_tris,
        back_clip_contours: vec![],
        front_clip_contours: vec![],
        back_mesh_edges: acc.back_mesh_edges,
        front_mesh_edges: acc.front_mesh_edges,
        smooth_silhouettes,
        hidden_smooth_silhouettes,
        silhouette_stroke: sm.silhouette_stroke.clone(),
        hidden_silhouette_stroke: sm.hidden_silhouette_stroke.clone(),
        avg_depth,
    }
}

/// Detects if a 3D mesh is planar within mesh position tolerance and returns `(point_on_plane, normal_toward_camera)`.
pub(super) fn detect_mesh_plane(mesh: &TriMesh3D, camera: &CameraSpec) -> Option<(DVec3, DVec3)> {
    if mesh.indices.is_empty() || mesh.vertices.len() < 3 {
        return None;
    }
    let mut best_n = DVec3::ZERO;
    let mut best_area2 = 0.0;
    let mut p0 = DVec3::ZERO;
    for &[i0, i1, i2] in &mesh.indices {
        let a = mesh.vertices[i0].pos;
        let b = mesh.vertices[i1].pos;
        let c = mesh.vertices[i2].pos;
        let cross = (b - a).cross(c - a);
        let a2 = cross.length_squared();
        if a2 > best_area2 {
            best_area2 = a2;
            best_n = cross;
            p0 = a;
        }
    }
    let tol = crate::WorldTolerance::for_mesh(mesh);
    if best_area2 <= tol.degen_area_eps.powi(2) {
        return None;
    }
    let mut n = best_n.normalize();
    let mut max_dev = 0.0_f64;
    for v in &mesh.vertices {
        let d = (v.pos - p0).dot(n).abs();
        if d > max_dev {
            max_dev = d;
            if max_dev > tol.position_eps {
                return None;
            }
        }
    }
    // Orient normal toward the camera.
    let to_cam = if matches!(camera.projection, crate::camera::Projection::Orthographic { .. }) {
        camera.eye - camera.target
    } else {
        camera.eye - p0
    };
    let dot_cam = n.dot(to_cam);
    if dot_cam.abs() < angular::VIEW_DOT_EPS {
        return None;
    }
    if dot_cam < 0.0 {
        n = -n;
    }
    Some((p0, n))
}

/// Tests whether all vertices of `other` lie strictly on one side of the camera-facing plane `(p0, n)`.
/// Returns `Some(true)` if `other` is behind the plane, `Some(false)` if in front, `None` if straddling.
pub(super) fn classify_mesh_vs_plane(other: &TriMesh3D, p0: DVec3, n: DVec3) -> Option<bool> {
    let eps = crate::WorldTolerance::for_mesh(other).position_eps;
    let mut min_s = f64::INFINITY;
    let mut max_s = f64::NEG_INFINITY;
    for v in &other.vertices {
        let s = (v.pos - p0).dot(n);
        if s < min_s {
            min_s = s;
        }
        if s > max_s {
            max_s = s;
        }
    }
    if !min_s.is_finite() || !max_s.is_finite() {
        return None;
    }
    if max_s <= eps && min_s < -eps {
        Some(true)
    } else if min_s >= -eps && max_s > eps {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_normals_crossing_the_horizon_keep_the_face_side() {
        let base = ColorRgba::new(1., 1., 1., 0.5);
        let mat = MaterialSpec {
            base_color: base,
            back_color: None,
            specular: 0.,
            shininess: 24.,
            crease_angle_deg: 30.,
            cel_bands: None,
            mesh_edge: None,
            transparency: crate::TransparencyMode::PerFacet,
            shading: ShadingMode::Gouraud,
        };
        let lighting = LightingSpec { dir: DVec3::X, ambient: 0.2, diffuse: 0.8 };
        let geo = DVec3::new(1., 0., 0.1).normalize();
        let vertex = DVec3::new(1., 0., -0.1).normalize();
        let front = shade_color(base, vertex, geo, DVec3::Z, lighting, &mat);
        let back = shade_color(base, vertex, geo, -DVec3::Z, lighting, &mat);
        assert!(front.r > 0.99);
        assert_eq!(back.r, lighting.ambient * 0.88);
        assert_eq!((front.a, back.a), (base.a, base.a));
    }
}
