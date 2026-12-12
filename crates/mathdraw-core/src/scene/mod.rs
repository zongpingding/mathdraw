use std::collections::{HashMap, HashSet};

use glam::{DVec2, DVec3};

use crate::camera::CameraSpec;
use crate::clip_contour::{build_smooth_clip_and_skirt, ClipContour2D};
use crate::hlr::CurveSegment2D;
use crate::markers::{build_curve_cone_mesh_from_base, eval_cone_marker_pose, eval_polyline_point_tangent, project_screen_marker, trim_polyline_for_cone_markers, CurveMarker, Marker3D, MarkerKind};
use crate::mesh::{MeshVertex, TriMesh3D};
use crate::path2d::Overlay2DLayer;
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use crate::newell::{tarjan_scc};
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
    pub back_clip_contours: Vec<ClipContour2D>,
    pub front_clip_contours: Vec<ClipContour2D>,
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

    #[allow(clippy::too_many_arguments)]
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

    let (back_clip_contours, front_clip_contours) = if use_smooth {
        let bc = build_smooth_clip_and_skirt(&mut acc.back_tris);
        let fc = build_smooth_clip_and_skirt(&mut acc.front_tris);
        (bc, fc)
    } else {
        (Vec::new(), Vec::new())
    };

    ProjectedMesh2D {
        material: sm.material.clone(),
        back_tris: acc.back_tris,
        front_tris: acc.front_tris,
        back_clip_contours,
        front_clip_contours,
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

type WrappedTriDepth = ([DVec2; 3], [f64; 3]);

fn project_wrapped_poly_2d(
    poly: &WrappedPolygon3D,
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    out: &mut Vec<ProjectedPoly2D>,
) -> Vec<WrappedTriDepth> {
    let mut front_tris = Vec::new();
    let mut front_depths = Vec::new();
    let mut back_tris = Vec::new();

    for &[i0, i1, i2] in &poly.triangles {
        let (p0, p1, p2) = (
            poly.vertices_3d[i0],
            poly.vertices_3d[i1],
            poly.vertices_3d[i2],
        );
        let (Some((s0, z0)), Some((s1, z1)), Some((s2, z2))) = (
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
            front_depths.push(([s0, s1, s2], [z0, z1, z2]));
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
    front_depths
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

fn probe_occludes_wrapped(
    q: DVec2,
    zt: f64,
    wp_front_tris: &[WrappedTriDepth],
) -> bool {
    wp_front_tris.iter().any(|&(wt_s, wt_z)| {
        eval_tri_depth_at(&wt_s, wt_z, q).is_some_and(|zw| zt < zw - 1e-3)
    })
}

#[allow(clippy::too_many_arguments)]
fn occluder_tri_2d(
    p: [DVec3; 3],
    wp_pts: &[(DVec2, f64)],
    wp_front_tris: &[WrappedTriDepth],
    wp_bounds: (DVec2, DVec2),
    allow_interior_probe: bool,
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
    let (wp_min, wp_max) = wp_bounds;
    if tmax.x < wp_min.x || tmin.x > wp_max.x || tmax.y < wp_min.y || tmin.y > wp_max.y {
        return None;
    }
    let tri_z = [z0, z1, z2];
    let mut occludes = wp_pts
        .iter()
        .any(|&(q, zw)| eval_tri_depth_at(&tri_s, tri_z, q).is_some_and(|zt| zt < zw - 1e-3));
    if !occludes && allow_interior_probe {
        let tri_centroid = (s0 + s1 + s2) / 3.0;
        let tri_centroid_z = (z0 + z1 + z2) / 3.0;
        let probes = [(s0, z0), (s1, z1), (s2, z2), (tri_centroid, tri_centroid_z)];
        occludes = probes.iter().any(|&(q, zt)| {
            q.x >= wp_min.x && q.x <= wp_max.x && q.y >= wp_min.y && q.y <= wp_max.y
                && probe_occludes_wrapped(q, zt, wp_front_tris)
        });
    }
    if !occludes {
        return None;
    }
    ccw_tri_2d(s0, s1, s2)
}

#[allow(clippy::too_many_arguments)]
fn collect_true_occluder_tris(
    wp_pts: &[(DVec2, f64)],
    wp_front_tris: &[WrappedTriDepth],
    wp_bounds: (DVec2, DVec2),
    wp_host_id: Option<u64>,
    scene_meshes: &[SceneMesh],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> Vec<Vec<[f64; 2]>> {
    let mut clips = Vec::new();
    for sm in scene_meshes {
        let is_host = wp_host_id.is_some()
            && sm.mesh.host.as_ref().map(|h| h.host_id) == wp_host_id;
        for &[i0, i1, i2] in &sm.mesh.indices {
            let p = [
                sm.mesh.vertices[i0].pos,
                sm.mesh.vertices[i1].pos,
                sm.mesh.vertices[i2].pos,
            ];
            if let Some(c) = occluder_tri_2d(
                p, wp_pts, wp_front_tris, wp_bounds, !is_host, camera, viewport_pt,
            ) {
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
    let mut flat_tris: Vec<[[f64; 2]; 3]> = Vec::with_capacity(tris.len());
    for t in tris {
        if let Some(tri) = ccw_tri_2d(t[0], t[1], t[2]) {
            flat_tris.push([tri[0], tri[1], tri[2]]);
        }
    }
    if flat_tris.is_empty() {
        return Vec::new();
    }
    let subj_refs: Vec<&[[f64; 2]]> = flat_tris.iter().map(|t| t.as_slice()).collect();
    let shapes = i_overlay::float::overlay::FloatOverlay::with_subj(&subj_refs)
        .overlay(OverlayRule::Union, FillRule::NonZero);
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

#[allow(clippy::too_many_arguments)]
fn clip_wrapped_to_contours(
    front_tris: &[[DVec2; 3]],
    wp_pts: &[(DVec2, f64)],
    wp_front_tris: &[WrappedTriDepth],
    wp_host_id: Option<u64>,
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
        collect_true_occluder_tris(wp_pts, wp_front_tris, (wp_min, wp_max), wp_host_id, scene_meshes, camera, viewport_pt)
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

/// Detects if a 3D mesh is planar within `1e-4` and returns `(point_on_plane, normal_toward_camera)`.
fn detect_mesh_plane(mesh: &TriMesh3D, camera: &CameraSpec) -> Option<(DVec3, DVec3)> {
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
    if best_area2 < 1e-16 {
        return None;
    }
    let mut n = best_n.normalize();
    let mut max_dev = 0.0_f64;
    for v in &mesh.vertices {
        let d = (v.pos - p0).dot(n).abs();
        if d > max_dev {
            max_dev = d;
            if max_dev > 1e-4 {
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
    if dot_cam.abs() < 1e-6 {
        return None;
    }
    if dot_cam < 0.0 {
        n = -n;
    }
    Some((p0, n))
}

/// Tests whether all vertices of `other` lie strictly on one side of the camera-facing plane `(p0, n)`.
/// Returns `Some(true)` if `other` is behind the plane, `Some(false)` if in front, `None` if straddling.
fn classify_mesh_vs_plane(other: &TriMesh3D, p0: DVec3, n: DVec3) -> Option<bool> {
    let eps = 1e-4;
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

fn compute_projected_mesh_bboxes(meshes: &[ProjectedMesh2D]) -> Vec<(DVec2, DVec2, f64, f64)> {
    meshes
        .iter()
        .map(|m| {
            let mut min_p = DVec2::splat(f64::INFINITY);
            let mut max_p = DVec2::splat(f64::NEG_INFINITY);
            let mut z_min = f64::INFINITY;
            let mut z_max = f64::NEG_INFINITY;
            for t in m.front_tris.iter().chain(m.back_tris.iter()) {
                for &p in &t.p {
                    min_p = min_p.min(p);
                    max_p = max_p.max(p);
                }
                z_min = z_min.min(t.depth);
                z_max = z_max.max(t.depth);
            }
            (min_p, max_p, z_min, z_max)
        })
        .collect()
}

fn order_meshes_newell(
    meshes: Vec<ProjectedMesh2D>,
    raw_meshes: &[&SceneMesh],
    camera: &CameraSpec,
) -> Vec<ProjectedMesh2D> {
    let n = meshes.len();
    if n <= 1 {
        return meshes;
    }
    let planes: Vec<Option<(DVec3, DVec3)>> = raw_meshes
        .iter()
        .map(|sm| detect_mesh_plane(&sm.mesh, camera))
        .collect();
    let bboxes = compute_projected_mesh_bboxes(&meshes);

    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let eps2d = 1e-4;
    for i in 0..n {
        let (ai_min, ai_max, zi_min, zi_max) = bboxes[i];
        if !ai_min.x.is_finite() {
            continue;
        }
        for j in (i + 1)..n {
            let (aj_min, aj_max, zj_min, zj_max) = bboxes[j];
            if !aj_min.x.is_finite() {
                continue;
            }
            // Skip pairs whose 2D screen projections do not overlap.
            if ai_max.x <= aj_min.x + eps2d
                || aj_max.x <= ai_min.x + eps2d
                || ai_max.y <= aj_min.y + eps2d
                || aj_max.y <= ai_min.y + eps2d
            {
                continue;
            }
            // 1. Exact 3D plane separation when either mesh is planar (e.g. box walls, floor, cutting planes).
            let mut decided = false;
            if let Some((pj, nj)) = planes[j] {
                if let Some(i_behind_j) = classify_mesh_vs_plane(&raw_meshes[i].mesh, pj, nj) {
                    if i_behind_j {
                        adj[i].push(j);
                    } else {
                        adj[j].push(i);
                    }
                    decided = true;
                }
            }
            if !decided {
                if let Some((pi, ni)) = planes[i] {
                    if let Some(j_behind_i) = classify_mesh_vs_plane(&raw_meshes[j].mesh, pi, ni) {
                        if j_behind_i {
                            adj[j].push(i);
                        } else {
                            adj[i].push(j);
                        }
                        decided = true;
                    }
                }
            }
            // 2. Non-overlapping camera depth intervals.
            if !decided {
                if zi_min >= zj_max - 1e-5 {
                    adj[i].push(j);
                    decided = true;
                } else if zj_min >= zi_max - 1e-5 {
                    adj[j].push(i);
                    decided = true;
                }
            }
            // 3. Centroid depth fallback for overlapping non-planar meshes.
            if !decided {
                if meshes[i].avg_depth > meshes[j].avg_depth + 1e-6 {
                    adj[i].push(j);
                } else if meshes[j].avg_depth > meshes[i].avg_depth + 1e-6 {
                    adj[j].push(i);
                }
            }
        }
    }

    let sccs = tarjan_scc(n, &adj);
    let mut order = Vec::with_capacity(n);
    for mut comp in sccs.into_iter().rev() {
        if comp.len() > 1 {
            comp.sort_by(|&a, &b| meshes[b].avg_depth.total_cmp(&meshes[a].avg_depth));
        }
        order.extend(comp);
    }
    let mut slots: Vec<Option<ProjectedMesh2D>> = meshes.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| slots[i].take()).collect()
}

impl Scene3D {
    fn project_all_wrapped_polys(&self, viewport_pt: (f64, f64)) -> Vec<ProjectedPoly2D> {
        let mut wrapped_polys = Vec::new();
        for wp in &self.wrapped_polys {
            let start = wrapped_polys.len();
            let wp_front_tris =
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
                    clip_wrapped_to_contours(
                        &tris, &wp_pts, &wp_front_tris, wp.poly.host_id, &self.meshes, &self.camera, viewport_pt,
                    )
                } else {
                    dissolve_tris_to_contours(&tris)
                };
            }
        }
        wrapped_polys
    }

    fn project_all_labels_and_markers(
        &self,
        viewport_pt: (f64, f64),
        occluders: &[&TriMesh3D],
    ) -> (Vec<ProjectedPoly2D>, Vec<ProjectedPoly2D>) {
        let mut labels = Vec::new();
        let mut hidden_markers = Vec::new();
        for c in &self.curves {
            for mk in &c.markers {
                if let MarkerKind::ScreenAsset { ref asset, width_pt, height_pt, color } = mk.kind {
                    if let Some((pos, tan)) = eval_polyline_point_tangent(&c.points, mk.position) {
                        project_screen_marker(
                            pos, Some(tan), asset, width_pt, height_pt, color,
                            &self.camera, viewport_pt, occluders, true,
                            &mut labels, &mut hidden_markers,
                        );
                    }
                }
            }
        }
        for m3 in &self.markers_3d {
            project_screen_marker(
                m3.position, None, &m3.asset, m3.width_pt, m3.height_pt, m3.color,
                &self.camera, viewport_pt, occluders, m3.depth_test,
                &mut labels, &mut hidden_markers,
            );
        }
        for lbl in &self.labels {
            project_label_3d(lbl, &self.camera, viewport_pt, &mut labels);
        }
        (labels, hidden_markers)
    }

    pub fn render_2d(&self, viewport_pt: (f64, f64)) -> RenderedScene2D {
        let mut cone_meshes = Vec::new();
        for c in &self.curves {
            for mk in &c.markers {
                if let MarkerKind::Cone3D { radius, length, color, align } = mk.kind {
                    if let Some((base_pos, dir, eff_len)) =
                        eval_cone_marker_pose(&c.points, mk.position, length, align)
                    {
                        cone_meshes.push(build_curve_cone_mesh_from_base(
                            base_pos, dir, radius, eff_len, color,
                        ));
                    }
                }
            }
        }
        let all_meshes: Vec<&SceneMesh> = self.meshes.iter().chain(cone_meshes.iter()).collect();
        let occluders: Vec<&TriMesh3D> = all_meshes.iter().map(|m| &m.mesh).collect();
        let opaque_occluders: Vec<&TriMesh3D> = all_meshes
            .iter()
            .filter(|m| m.material.base_color.a >= 0.999)
            .map(|m| &m.mesh)
            .collect();
        let meshes: Vec<ProjectedMesh2D> = all_meshes
            .iter()
            .map(|sm| {
                if sm.hidden_silhouette_stroke.is_some() {
                    project_mesh_2d(sm, &occluders, &self.camera, self.lighting, viewport_pt, &self.tuning)
                } else if sm.material.base_color.a >= 0.999 {
                    project_mesh_2d(sm, &opaque_occluders, &self.camera, self.lighting, viewport_pt, &self.tuning)
                } else {
                    let mut self_occ = opaque_occluders.clone();
                    self_occ.push(&sm.mesh);
                    project_mesh_2d(sm, &self_occ, &self.camera, self.lighting, viewport_pt, &self.tuning)
                }
            })
            .collect();
        let meshes = order_meshes_newell(meshes, &all_meshes, &self.camera);

        let vis_ctx = crate::context::VisibilityContext::build(
            &occluders,
            &[],
            self.camera,
            viewport_pt,
            self.tuning,
        );
        let curves = self
            .curves
            .iter()
            .map(|c| {
                let (pts, cols) = trim_polyline_for_cone_markers(
                    &c.points,
                    c.vertex_colors.as_deref(),
                    &c.markers,
                );
                ProjectedCurve2D {
                    segments: crate::hlr::clip_curve_hlr_with_ctx(
                        &pts,
                        cols.as_deref(),
                        vis_ctx.all_bvh.as_ref(),
                        &vis_ctx.all_grid,
                        &self.camera,
                        viewport_pt,
                        &self.tuning,
                    )
                    .polylines,
                    visible_stroke: c.visible_stroke.clone(),
                    hidden_stroke: c.hidden_stroke.clone(),
                }
            })
            .collect();

        let wrapped_polys = self.project_all_wrapped_polys(viewport_pt);
        let wrapped_rasters: Vec<ProjectedRaster2D> = self
            .wrapped_rasters
            .iter()
            .filter_map(|wr| project_wrapped_raster_2d_with_max_px(wr, &self.camera, viewport_pt, self.tuning.raster_max_px))
            .collect();
        let (labels, hidden_markers) = self.project_all_labels_and_markers(viewport_pt, &occluders);

        RenderedScene2D {
            viewport_pt,
            meshes,
            curves,
            wrapped_polys,
            wrapped_rasters,
            labels,
            hidden_markers,
            overlays_2d: self.overlays_2d.clone(),
            tuning: self.tuning,
        }
    }
}

#[cfg(test)]
mod scene_ordering_tests {
    use super::*;
    use crate::solids::build_polyhedron;
    use crate::TransparencyMode;

    #[test]
    fn planar_translucent_wall_sorts_in_front_of_opaque_cube() {
        let cam = CameraSpec::orthographic(
            DVec3::new(10.0, -10.0, 10.0),
            DVec3::new(2.0, 3.5, 0.8),
            4.0,
        );
        let mut scene = Scene3D {
            meshes: Vec::new(),
            curves: Vec::new(),
            wrapped_polys: Vec::new(),
            wrapped_rasters: Vec::new(),
            labels: Vec::new(),
            markers_3d: Vec::new(),
            overlays_2d: Vec::new(),
            lighting: LightingSpec::default(),
            camera: cam,
            tuning: TuningSpec::default(),
        };
        // Large translucent front wall at x = 4.1 spanning y in [0, 7.2] (centroid y = 3.6, deep!)
        let wall = build_polyhedron(
            &[
                DVec3::new(4.1, 0.0, 0.0),
                DVec3::new(4.1, 7.2, 0.0),
                DVec3::new(4.1, 7.2, 2.0),
                DVec3::new(4.1, 0.0, 2.0),
            ],
            &[vec![0, 1, 2, 3]],
        )
        .unwrap();
        // Small opaque cube at x in [3.0, 4.0], y in [0.0, 1.4] (strictly behind x = 4.1, closer centroid!)
        let cube = build_polyhedron(
            &[
                DVec3::new(3.0, 0.0, 0.0), DVec3::new(4.0, 0.0, 0.0),
                DVec3::new(4.0, 1.4, 0.0), DVec3::new(3.0, 1.4, 0.0),
                DVec3::new(3.0, 0.0, 1.0), DVec3::new(4.0, 0.0, 1.0),
                DVec3::new(4.0, 1.4, 1.0), DVec3::new(3.0, 1.4, 1.0),
            ],
            &[
                vec![0, 3, 2, 1], vec![4, 5, 6, 7],
                vec![0, 1, 5, 4], vec![1, 2, 6, 5],
                vec![2, 3, 7, 6], vec![3, 0, 4, 7],
            ],
        )
        .unwrap();
        let wall_mat = MaterialSpec { base_color: ColorRgba::new(0.6, 0.36, 0.12, 0.55), specular: 0.05, shininess: 16.0, crease_angle_deg: 30.0, cel_bands: None, mesh_edge: None, transparency: TransparencyMode::PerSheetGroup, shading: ShadingMode::Gouraud };
        let cube_mat = MaterialSpec { base_color: ColorRgba::new(0.95, 0.95, 0.95, 1.0), specular: 0.05, shininess: 16.0, crease_angle_deg: 30.0, cel_bands: None, mesh_edge: None, transparency: TransparencyMode::PerSheetGroup, shading: ShadingMode::Gouraud };

        scene.meshes.push(SceneMesh {
            mesh: wall,
            material: wall_mat,
            silhouette_stroke: None,
            hidden_silhouette_stroke: None,
        });
        scene.meshes.push(SceneMesh {
            mesh: cube,
            material: cube_mat,
            silhouette_stroke: Some(StrokeStyle::solid(ColorRgba::new(0.1, 0.1, 0.1, 1.0), 0.7)),
            hidden_silhouette_stroke: None,
        });

        let rendered = scene.render_2d((300.0, 240.0));
        assert_eq!(rendered.meshes.len(), 2);
        // Opaque cube (alpha == 1.0) MUST be drawn before the translucent front wall (alpha < 1.0).
        assert!(rendered.meshes[0].material.base_color.a >= 0.999);
        assert!(rendered.meshes[1].material.base_color.a < 0.999);
        // Opaque cube's visible silhouettes MUST NOT be occluded by the translucent front wall.
        assert!(
            !rendered.meshes[0].smooth_silhouettes.is_empty(),
            "opaque cube behind translucent wall must retain visible silhouettes"
        );
    }
}
