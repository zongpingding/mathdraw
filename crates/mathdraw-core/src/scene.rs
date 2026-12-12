use std::collections::{HashMap, HashSet};

use glam::{DVec2, DVec3};

use crate::camera::CameraSpec;
use crate::hlr::{clip_curve_hlr_colored_with_tuning, CurveSegment2D};
use crate::markers::{build_curve_cone_mesh, eval_polyline_point_tangent, project_screen_marker, CurveMarker, Marker3D, MarkerKind};
use crate::mesh::{MeshVertex, TriMesh3D};
use crate::path2d::Overlay2DLayer;
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use crate::newell::{sort_newell_scc, NewellTri};
use crate::silhouette::{extract_crease_edges_hlr_with_tuning, extract_smooth_silhouettes_hlr_with_tuning, CubicBezier2D};
use crate::types::{ColorRgba, MaterialSpec, ShadingMode, StrokeStyle, TuningSpec};
use crate::raster_proj::{project_label_3d, project_wrapped_raster_2d_with_max_px, Label3D, ProjectedRaster2D};
use crate::wrap::{WrappedPolygon3D, WrappedRaster3D};

#[derive(Clone, Copy, Debug)]
pub struct LightingSpec {
    pub dir: DVec3,
    pub ambient: f32,
    pub diffuse: f32,
}

impl Default for LightingSpec {
    fn default() -> Self {
        Self {
            dir: DVec3::new(1.0, 1.0, 2.0).normalize(),
            ambient: 0.32,
            diffuse: 0.68,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Curve3D {
    pub points: Vec<DVec3>,
    pub visible_stroke: StrokeStyle,
    pub hidden_stroke: Option<StrokeStyle>,
    pub vertex_colors: Option<Vec<ColorRgba>>,
    pub markers: Vec<CurveMarker>,
}

#[derive(Clone, Debug)]
pub struct SceneMesh {
    pub mesh: TriMesh3D,
    pub material: MaterialSpec,
    pub silhouette_stroke: Option<StrokeStyle>,
    pub hidden_silhouette_stroke: Option<StrokeStyle>,
}

#[derive(Clone, Debug)]
pub struct SceneWrappedPoly {
    pub poly: WrappedPolygon3D,
}

#[derive(Clone, Debug)]
pub struct Scene3D {
    pub meshes: Vec<SceneMesh>,
    pub curves: Vec<Curve3D>,
    pub wrapped_polys: Vec<SceneWrappedPoly>,
    pub wrapped_rasters: Vec<WrappedRaster3D>,
    pub labels: Vec<Label3D>,
    pub markers_3d: Vec<Marker3D>,
    pub overlays_2d: Vec<Overlay2DLayer>,
    pub lighting: LightingSpec,
    pub camera: CameraSpec,
    pub tuning: TuningSpec,
}

#[derive(Clone, Debug)]
pub struct ProjectedTri2D {
    pub p: [DVec2; 3],
    pub depth: f64,
    pub color: ColorRgba,
    pub vertex_colors: [ColorRgba; 3],
    pub front_facing: bool,
}

#[derive(Clone, Debug)]
pub struct ProjectedEdge2D {
    pub a: DVec2,
    pub b: DVec2,
    pub depth: f64,
}

#[derive(Clone, Debug)]
pub struct ProjectedMesh2D {
    pub material: MaterialSpec,
    pub back_tris: Vec<ProjectedTri2D>,
    pub front_tris: Vec<ProjectedTri2D>,
    pub back_mesh_edges: Vec<ProjectedEdge2D>,
    pub front_mesh_edges: Vec<ProjectedEdge2D>,
    pub silhouette_edges: Vec<ProjectedEdge2D>,
    pub smooth_silhouettes: Vec<CubicBezier2D>,
    pub hidden_smooth_silhouettes: Vec<CubicBezier2D>,
    pub silhouette_stroke: Option<StrokeStyle>,
    pub hidden_silhouette_stroke: Option<StrokeStyle>,
    pub avg_depth: f64,
}

#[derive(Clone, Debug)]
pub struct ProjectedCurve2D {
    pub segments: Vec<CurveSegment2D>,
    pub visible_stroke: StrokeStyle,
    pub hidden_stroke: Option<StrokeStyle>,
}

#[derive(Clone, Debug)]
pub struct ProjectedPoly2D {
    pub tris: Vec<[DVec2; 3]>,
    pub contours: Vec<Vec<DVec2>>,
    pub color: ColorRgba,
    pub front_facing: bool,
}

#[derive(Clone, Debug)]
pub struct RenderedScene2D {
    pub viewport_pt: (f64, f64),
    pub meshes: Vec<ProjectedMesh2D>,
    pub curves: Vec<ProjectedCurve2D>,
    pub wrapped_polys: Vec<ProjectedPoly2D>,
    pub wrapped_rasters: Vec<ProjectedRaster2D>,
    pub labels: Vec<ProjectedPoly2D>,
    pub hidden_markers: Vec<ProjectedPoly2D>,
    pub overlays_2d: Vec<Overlay2DLayer>,
    pub tuning: TuningSpec,
}

type QuantPos = (i64, i64, i64);
type EdgeKey = (QuantPos, QuantPos);
type EdgeAdjEntry = (bool, DVec3, DVec2, DVec2, f64);

struct MeshProjectionAcc {
    back_tris: Vec<ProjectedTri2D>,
    front_tris: Vec<ProjectedTri2D>,
    back_edge_set: HashSet<EdgeKey>,
    front_edge_set: HashSet<EdgeKey>,
    back_mesh_edges: Vec<ProjectedEdge2D>,
    front_mesh_edges: Vec<ProjectedEdge2D>,
    edge_adj: HashMap<EdgeKey, Vec<EdgeAdjEntry>>,
    depth_sum: f64,
    depth_cnt: usize,
}

impl MeshProjectionAcc {
    fn new() -> Self {
        Self {
            back_tris: Vec::new(),
            front_tris: Vec::new(),
            back_edge_set: HashSet::new(),
            front_edge_set: HashSet::new(),
            back_mesh_edges: Vec::new(),
            front_mesh_edges: Vec::new(),
            edge_adj: HashMap::new(),
            depth_sum: 0.0,
            depth_cnt: 0,
        }
    }

    fn record_edge(
        &mut self,
        pa: DVec3,
        pb: DVec3,
        sa: DVec2,
        sb: DVec2,
        ez: f64,
        front_facing: bool,
        geo_normal: DVec3,
        collect_mesh_edges: bool,
    ) {
        let key = canonical_edge(pa, pb);
        if collect_mesh_edges {
            let (set, list) = if front_facing {
                (&mut self.front_edge_set, &mut self.front_mesh_edges)
            } else {
                (&mut self.back_edge_set, &mut self.back_mesh_edges)
            };
            if set.insert(key) {
                list.push(ProjectedEdge2D {
                    a: sa,
                    b: sb,
                    depth: ez,
                });
            }
        }
        self.edge_adj
            .entry(key)
            .or_default()
            .push((front_facing, geo_normal, sa, sb, ez));
    }
}

fn quantize_pos(p: DVec3) -> QuantPos {
    const SCALE: f64 = 1e4;
    (
        (p.x * SCALE).round() as i64,
        (p.y * SCALE).round() as i64,
        (p.z * SCALE).round() as i64,
    )
}

fn canonical_edge(a: DVec3, b: DVec3) -> EdgeKey {
    let qa = quantize_pos(a);
    let qb = quantize_pos(b);
    if qa <= qb {
        (qa, qb)
    } else {
        (qb, qa)
    }
}

#[allow(clippy::too_many_arguments)]
fn shade_color(
    base: ColorRgba,
    normal: DVec3,
    view_dir: DVec3,
    light: LightingSpec,
    specular: f32,
    shininess: f32,
    cel_bands: Option<u8>,
) -> ColorRgba {
    let mut n = normal.normalize_or_zero();
    let is_back = n.dot(view_dir) < 0.0;
    if is_back {
        n = -n;
    }
    let l = light.dir.normalize_or_zero();
    let raw_ndotl = n.dot(l).max(0.0) as f32;
    let ndotl = match cel_bands {
        Some(k) if k >= 2 => {
            let steps = k as f32;
            ((raw_ndotl * steps).floor() / (steps - 1.0)).clamp(0.0, 1.0)
        }
        _ => raw_ndotl,
    };
    let half_vec = (l + view_dir).normalize_or_zero();
    let spec = if specular > 0.0 && cel_bands.is_none() {
        (n.dot(half_vec).max(0.0).powf(shininess.max(1.0) as f64) as f32) * specular
    } else {
        0.0
    };
    // Slightly attenuate back-facing walls to clarify front/back depth perception.
    let back_atten = if is_back { 0.88 } else { 1.0 };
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
    let n = if v.normal.length_squared() > 0.25 {
        v.normal
    } else {
        geo_normal
    };
    let view_dir = camera.view_dir_from(v.pos);
    shade_color(base_col, n, view_dir, lighting, material.specular, material.shininess, material.cel_bands)
}

fn is_silhouette_or_crease(adj: &[EdgeAdjEntry], creases_only: bool, crease_cos: f64) -> bool {
    if adj.len() == 1 {
        return true;
    }
    let has_front = adj.iter().any(|x| x.0);
    let has_back = adj.iter().any(|x| !x.0);
    let is_crease = adj[0].1.dot(adj[1].1) < crease_cos;
    if creases_only {
        is_crease && has_front
    } else {
        (has_front && has_back) || (is_crease && has_front)
    }
}

fn extract_silhouette_edges(
    edge_adj: &HashMap<EdgeKey, Vec<EdgeAdjEntry>>,
    creases_only: bool,
    crease_angle_deg: f64,
) -> Vec<ProjectedEdge2D> {
    let crease_cos = crease_angle_deg.clamp(0.0, 180.0).to_radians().cos();
    let mut out = Vec::new();
    for adj in edge_adj.values() {
        if is_silhouette_or_crease(adj, creases_only, crease_cos) {
            let (_, _, sa, sb, ez) = adj[0];
            out.push(ProjectedEdge2D {
                a: sa,
                b: sb,
                depth: ez,
            });
        }
    }
    out
}

fn process_mesh_triangle(
    sm: &SceneMesh,
    tri_idx: [usize; 3],
    camera: &CameraSpec,
    lighting: LightingSpec,
    viewport_pt: (f64, f64),
    acc: &mut MeshProjectionAcc,
) {
    let [i0, i1, i2] = tri_idx;
    let (v0, v1, v2) = (
        sm.mesh.vertices[i0],
        sm.mesh.vertices[i1],
        sm.mesh.vertices[i2],
    );
    let (Some((s0, z0)), Some((s1, z1)), Some((s2, z2))) = (
        camera.project_point(v0.pos, viewport_pt),
        camera.project_point(v1.pos, viewport_pt),
        camera.project_point(v2.pos, viewport_pt),
    ) else {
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
    let shade_normal = if avg_normal.length_squared() > 0.25 {
        avg_normal
    } else {
        geo_normal
    };

    let depth = (z0 + z1 + z2) / 3.0;
    acc.depth_sum += depth;
    acc.depth_cnt += 1;

    let vbase = |idx: usize| -> ColorRgba {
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
    let color = shade_color(
        avg_base,
        shade_normal,
        view_dir,
        lighting,
        sm.material.specular,
        sm.material.shininess,
        sm.material.cel_bands,
    );
    let vertex_colors = [
        shade_vertex(v0, b0, geo_normal, &sm.material, camera, lighting),
        shade_vertex(v1, b1, geo_normal, &sm.material, camera, lighting),
        shade_vertex(v2, b2, geo_normal, &sm.material, camera, lighting),
    ];

    let tri = ProjectedTri2D {
        p: [s0, s1, s2],
        depth,
        color,
        vertex_colors,
        front_facing,
    };
    if front_facing {
        acc.front_tris.push(tri);
    } else {
        acc.back_tris.push(tri);
    }

    let collect_edges = sm.material.mesh_edge.is_some();
    let edges = [
        (v0.pos, v1.pos, s0, s1, 0.5 * (z0 + z1)),
        (v1.pos, v2.pos, s1, s2, 0.5 * (z1 + z2)),
        (v2.pos, v0.pos, s2, s0, 0.5 * (z2 + z0)),
    ];
    for (pa, pb, sa, sb, ez) in edges {
        acc.record_edge(pa, pb, sa, sb, ez, front_facing, geo_normal, collect_edges);
    }
}

fn project_mesh_2d(
    sm: &SceneMesh,
    occluders: &[&TriMesh3D],
    camera: &CameraSpec,
    lighting: LightingSpec,
    viewport_pt: (f64, f64),
    tuning: &TuningSpec,
) -> ProjectedMesh2D {
    let mut acc = MeshProjectionAcc::new();
    for &tri_idx in &sm.mesh.indices {
        process_mesh_triangle(sm, tri_idx, camera, lighting, viewport_pt, &mut acc);
    }

    // Painter's order: far-to-near depth sort.
    acc.back_tris.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    acc.front_tris.sort_by(|a, b| b.depth.total_cmp(&a.depth));

    let use_smooth = sm.material.shading == ShadingMode::Gouraud;
    let silhouette_edges = if sm.silhouette_stroke.is_some() && !use_smooth {
        extract_silhouette_edges(&acc.edge_adj, false, sm.material.crease_angle_deg)
    } else {
        Vec::new()
    };
    let want_sil = sm.silhouette_stroke.is_some() || sm.hidden_silhouette_stroke.is_some();
    let (smooth_silhouettes, hidden_smooth_silhouettes) = if want_sil && use_smooth {
        let (mut vis, mut hid) = extract_smooth_silhouettes_hlr_with_tuning(
            &sm.mesh,
            occluders,
            camera,
            viewport_pt,
            tuning,
        );
        let (c_vis, c_hid) = extract_crease_edges_hlr_with_tuning(
            &sm.mesh,
            occluders,
            camera,
            viewport_pt,
            sm.material.crease_angle_deg,
            tuning,
        );
        vis.extend(c_vis);
        hid.extend(c_hid);
        let vis_out = if sm.silhouette_stroke.is_some() { vis } else { Vec::new() };
        let hid_out = if sm.hidden_silhouette_stroke.is_some() { hid } else { Vec::new() };
        (vis_out, hid_out)
    } else {
        (Vec::new(), Vec::new())
    };
    let avg_depth = if acc.depth_cnt > 0 {
        acc.depth_sum / acc.depth_cnt as f64
    } else {
        0.0
    };

    ProjectedMesh2D {
        material: sm.material.clone(),
        back_tris: acc.back_tris,
        front_tris: acc.front_tris,
        back_mesh_edges: acc.back_mesh_edges,
        front_mesh_edges: acc.front_mesh_edges,
        silhouette_edges,
        smooth_silhouettes,
        hidden_smooth_silhouettes,
        silhouette_stroke: sm.silhouette_stroke.clone(),
        hidden_silhouette_stroke: sm.hidden_silhouette_stroke.clone(),
        avg_depth,
    }
}

fn project_wrapped_poly_2d(
    poly: &WrappedPolygon3D,
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    out: &mut Vec<ProjectedPoly2D>,
) {
    let mut front_tris = Vec::new();
    let mut back_tris = Vec::new();

    for &[i0, i1, i2] in &poly.triangles {
        let (p0, p1, p2) = (
            poly.vertices_3d[i0],
            poly.vertices_3d[i1],
            poly.vertices_3d[i2],
        );
        let (Some((s0, _)), Some((s1, _)), Some((s2, _))) = (
            camera.project_point(p0, viewport_pt),
            camera.project_point(p1, viewport_pt),
            camera.project_point(p2, viewport_pt),
        ) else {
            continue;
        };

        let n = (poly.normals_3d[i0] + poly.normals_3d[i1] + poly.normals_3d[i2])
            .normalize_or_zero();
        let view_dir = camera.view_dir_from((p0 + p1 + p2) / 3.0);
        if n.dot(view_dir) >= 0.0 {
            front_tris.push([s0, s1, s2]);
        } else {
            back_tris.push([s0, s1, s2]);
        }
    }

    if !back_tris.is_empty() {
        if let Some(color) = poly.fill_hidden {
            out.push(ProjectedPoly2D {
                tris: back_tris,
                contours: Vec::new(),
                color,
                front_facing: false,
            });
        }
    }
    if !front_tris.is_empty() {
        out.push(ProjectedPoly2D {
            tris: front_tris,
            contours: Vec::new(),
            color: poly.fill_visible,
            front_facing: true,
        });
    }
}

fn ccw_tri_2d(p0: DVec2, p1: DVec2, p2: DVec2) -> Option<Vec<[f64; 2]>> {
    let area2 = (p1.x - p0.x) * (p2.y - p0.y) - (p1.y - p0.y) * (p2.x - p0.x);
    if area2.abs() < 1e-10 {
        return None;
    }
    if area2 > 0.0 {
        Some(vec![[p0.x, p0.y], [p1.x, p1.y], [p2.x, p2.y]])
    } else {
        Some(vec![[p0.x, p0.y], [p2.x, p2.y], [p1.x, p1.y]])
    }
}

fn tri_bbox_2d(p: &[DVec2; 3]) -> (DVec2, DVec2) {
    let mn = p[0].min(p[1]).min(p[2]);
    let mx = p[0].max(p[1]).max(p[2]);
    (mn, mx)
}

fn eval_tri_depth_at(tri: &[DVec2; 3], z: [f64; 3], q: DVec2) -> Option<f64> {
    let v0 = tri[1] - tri[0];
    let v1 = tri[2] - tri[0];
    let v2 = q - tri[0];
    let det = v0.x * v1.y - v1.x * v0.y;
    if det.abs() < 1e-12 {
        return None;
    }
    let u = (v2.x * v1.y - v1.x * v2.y) / det;
    let v = (v0.x * v2.y - v2.x * v0.y) / det;
    let w = 1.0 - u - v;
    if u >= -0.05 && v >= -0.05 && w >= -0.05 {
        Some(w * z[0] + u * z[1] + v * z[2])
    } else {
        None
    }
}

fn occluder_tri_2d(
    p: [DVec3; 3],
    wp_pts: &[(DVec2, f64)],
    wp_min: DVec2,
    wp_max: DVec2,
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> Option<Vec<[f64; 2]>> {
    let geo_n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
    if geo_n.dot(camera.view_dir_from((p[0] + p[1] + p[2]) / 3.0)) < 0.0 {
        return None;
    }
    let (s0, z0) = camera.project_point(p[0], viewport_pt)?;
    let (s1, z1) = camera.project_point(p[1], viewport_pt)?;
    let (s2, z2) = camera.project_point(p[2], viewport_pt)?;
    let tri_s = [s0, s1, s2];
    let (tmin, tmax) = tri_bbox_2d(&tri_s);
    if tmax.x < wp_min.x || tmin.x > wp_max.x || tmax.y < wp_min.y || tmin.y > wp_max.y {
        return None;
    }
    let tri_z = [z0, z1, z2];
    let occludes = wp_pts
        .iter()
        .any(|&(q, zw)| eval_tri_depth_at(&tri_s, tri_z, q).map_or(false, |zt| zt < zw - 1e-3));
    if !occludes {
        return None;
    }
    ccw_tri_2d(s0, s1, s2)
}

fn collect_true_occluder_tris(
    wp_pts: &[(DVec2, f64)],
    wp_min: DVec2,
    wp_max: DVec2,
    scene_meshes: &[SceneMesh],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> Vec<Vec<[f64; 2]>> {
    let mut clips = Vec::new();
    for sm in scene_meshes {
        for &[i0, i1, i2] in &sm.mesh.indices {
            let p = [
                sm.mesh.vertices[i0].pos,
                sm.mesh.vertices[i1].pos,
                sm.mesh.vertices[i2].pos,
            ];
            if let Some(c) = occluder_tri_2d(p, wp_pts, wp_min, wp_max, camera, viewport_pt) {
                clips.push(c);
            }
        }
    }
    clips
}

pub(crate) fn dissolve_tris_to_contours(tris: &[[DVec2; 3]]) -> Vec<Vec<DVec2>> {
    if tris.is_empty() {
        return Vec::new();
    }
    let subj: Vec<Vec<[f64; 2]>> = tris
        .iter()
        .filter_map(|t| ccw_tri_2d(t[0], t[1], t[2]))
        .collect();
    if subj.is_empty() {
        return Vec::new();
    }
    let empty: Vec<Vec<[f64; 2]>> = Vec::new();
    let shapes = subj.overlay(&empty, OverlayRule::Union, FillRule::NonZero);
    let mut contours = Vec::new();
    for shape in shapes {
        for ring in shape {
            if ring.len() >= 3 {
                contours.push(ring.into_iter().map(|[x, y]| DVec2::new(x, y)).collect());
            }
        }
    }
    contours
}

fn clip_wrapped_to_contours(
    front_tris: &[[DVec2; 3]],
    wp_pts: &[(DVec2, f64)],
    scene_meshes: &[SceneMesh],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> Vec<Vec<DVec2>> {
    if front_tris.is_empty() {
        return Vec::new();
    }
    let subj: Vec<Vec<[f64; 2]>> = front_tris
        .iter()
        .filter_map(|t| ccw_tri_2d(t[0], t[1], t[2]))
        .collect();
    if subj.is_empty() {
        return Vec::new();
    }
    let clips = if wp_pts.is_empty() {
        Vec::new()
    } else {
        let mut wp_min = DVec2::splat(f64::INFINITY);
        let mut wp_max = DVec2::splat(f64::NEG_INFINITY);
        for &(q, _) in wp_pts {
            wp_min = wp_min.min(q);
            wp_max = wp_max.max(q);
        }
        collect_true_occluder_tris(wp_pts, wp_min, wp_max, scene_meshes, camera, viewport_pt)
    };
    let shapes = if clips.is_empty() {
        let empty: Vec<Vec<[f64; 2]>> = Vec::new();
        subj.overlay(&empty, OverlayRule::Union, FillRule::NonZero)
    } else {
        subj.overlay(&clips, OverlayRule::Difference, FillRule::NonZero)
    };
    let mut contours = Vec::new();
    for shape in shapes {
        for ring in shape {
            if ring.len() >= 3 {
                contours.push(ring.into_iter().map(|[x, y]| DVec2::new(x, y)).collect());
            }
        }
    }
    contours
}

fn order_meshes_newell(meshes: Vec<ProjectedMesh2D>) -> Vec<ProjectedMesh2D> {
    if meshes.len() <= 1 {
        return meshes;
    }
    let reps: Vec<NewellTri> = meshes
        .iter()
        .enumerate()
        .map(|(idx, m)| {
            let mut min_p = DVec2::splat(f64::INFINITY);
            let mut max_p = DVec2::splat(f64::NEG_INFINITY);
            for t in m.front_tris.iter().chain(m.back_tris.iter()) {
                for &p in &t.p {
                    min_p = min_p.min(p);
                    max_p = max_p.max(p);
                }
            }
            let z = -m.avg_depth;
            NewellTri::new(
                [
                    DVec3::new(min_p.x, min_p.y, z),
                    DVec3::new(max_p.x, min_p.y, z),
                    DVec3::new(max_p.x, max_p.y, z),
                ],
                [min_p, DVec2::new(max_p.x, min_p.y), max_p],
                idx,
            )
        })
        .collect();
    let order = sort_newell_scc(&reps);
    let mut slots: Vec<Option<ProjectedMesh2D>> = meshes.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| slots[i].take()).collect()
}

impl Scene3D {
    pub fn render_2d(&self, viewport_pt: (f64, f64)) -> RenderedScene2D {
        let mut cone_meshes = Vec::new();
        for c in &self.curves {
            for mk in &c.markers {
                if let MarkerKind::Cone3D { radius, length, color } = mk.kind {
                    if let Some((pos, tan)) = eval_polyline_point_tangent(&c.points, mk.position) {
                        cone_meshes.push(build_curve_cone_mesh(pos, tan, radius, length, color));
                    }
                }
            }
        }
        let all_meshes: Vec<&SceneMesh> = self.meshes.iter().chain(cone_meshes.iter()).collect();
        let occluders: Vec<&TriMesh3D> = all_meshes.iter().map(|m| &m.mesh).collect();
        let meshes: Vec<ProjectedMesh2D> = all_meshes
            .iter()
            .map(|sm| project_mesh_2d(sm, &occluders, &self.camera, self.lighting, viewport_pt, &self.tuning))
            .collect();
        let meshes = order_meshes_newell(meshes);

        let curves = self
            .curves
            .iter()
            .map(|c| ProjectedCurve2D {
                segments: clip_curve_hlr_colored_with_tuning(&c.points, c.vertex_colors.as_deref(), &occluders, &self.camera, viewport_pt, &self.tuning)
                    .polylines,
                visible_stroke: c.visible_stroke.clone(),
                hidden_stroke: c.hidden_stroke.clone(),
            })
            .collect();

        let mut wrapped_polys = Vec::new();
        for wp in &self.wrapped_polys {
            let start = wrapped_polys.len();
            project_wrapped_poly_2d(&wp.poly, &self.camera, viewport_pt, &mut wrapped_polys);
            let wp_pts: Vec<(DVec2, f64)> = wp
                .poly
                .vertices_3d
                .iter()
                .filter_map(|&p| self.camera.project_point(p, viewport_pt))
                .collect();
            for poly in &mut wrapped_polys[start..] {
                let tris = std::mem::take(&mut poly.tris);
                poly.contours = if poly.front_facing {
                    clip_wrapped_to_contours(&tris, &wp_pts, &self.meshes, &self.camera, viewport_pt)
                } else {
                    dissolve_tris_to_contours(&tris)
                };
            }
        }

        let wrapped_rasters: Vec<ProjectedRaster2D> = self
            .wrapped_rasters
            .iter()
            .filter_map(|wr| project_wrapped_raster_2d_with_max_px(wr, &self.camera, viewport_pt, self.tuning.raster_max_px))
            .collect();

        let mut labels = Vec::new();
        let mut hidden_markers = Vec::new();
        for c in &self.curves {
            for mk in &c.markers {
                if let MarkerKind::ScreenAsset { ref asset, width_pt, height_pt, color } = mk.kind {
                    if let Some((pos, tan)) = eval_polyline_point_tangent(&c.points, mk.position) {
                        project_screen_marker(
                            pos, Some(tan), asset, width_pt, height_pt, color,
                            &self.camera, viewport_pt, &occluders, true,
                            &mut labels, &mut hidden_markers,
                        );
                    }
                }
            }
        }
        for m3 in &self.markers_3d {
            project_screen_marker(
                m3.position, None, &m3.asset, m3.width_pt, m3.height_pt, m3.color,
                &self.camera, viewport_pt, &occluders, m3.depth_test,
                &mut labels, &mut hidden_markers,
            );
        }
        for lbl in &self.labels {
            project_label_3d(lbl, &self.camera, viewport_pt, &mut labels);
        }

        RenderedScene2D {
            viewport_pt,
            meshes,
            curves,
            wrapped_polys,
            wrapped_rasters,
            labels,
            hidden_markers,
            overlays_2d: self.overlays_2d.clone(),
            tuning: self.tuning.clone(),
        }
    }
}
