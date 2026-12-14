pub(crate) mod clip;
pub(crate) mod decal;
pub(crate) mod order;
mod stroke;
use std::collections::HashSet;

use glam::{DVec2, DVec3};

use crate::camera::CameraSpec;
use crate::clip_contour::{build_smooth_clip_and_skirt, ClipContour2D};
use crate::hlr::CurveSegment2D;
use crate::markers::{
    build_curve_cone_mesh_from_base, eval_cone_marker_pose, eval_polyline_point_tangent, project_visible_marker,
    trim_polyline_for_cone_markers, CurveMarker, Marker3D, MarkerKind,
};
use crate::mesh::{MeshVertex, TriMesh3D};
use crate::newell::tarjan_scc;
use crate::path2d::Overlay2DLayer;
use crate::raster_proj::{project_label_3d, Label3D, ProjectedRaster2D};
use crate::silhouette::{
    extract_crease_edges_hlr_with_tuning_cached, extract_smooth_silhouettes_hlr_with_tuning_cached, CubicBezier2D,
};
use crate::types::{ColorRgba, MaterialSpec, ShadingMode, StrokeStyle, TuningSpec};
use crate::{Decal, LineVisibility, Opacity, RenderOptions};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;

#[derive(Clone, Copy, Debug)]
pub struct LightingSpec {
    pub dir: DVec3,
    pub ambient: f32,
    pub diffuse: f32,
}

impl Default for LightingSpec {
    fn default() -> Self {
        Self { dir: DVec3::new(1.0, 1.0, 2.0).normalize(), ambient: 0.32, diffuse: 0.68 }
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
pub enum Ink {
    Polys(std::ops::Range<usize>),
    Raster(usize),
    Curve(usize),
    Group(Vec<Paint>),
}

#[derive(Clone, Debug)]
pub struct Paint {
    /// Ordered slots are back sheets, front sheets, then the foreground.
    pub before: usize,
    pub opacity: f32,
    pub ink: Ink,
}

#[derive(Clone, Debug)]
pub struct Scene3D {
    pub meshes: Vec<SceneMesh>,
    pub curves: Vec<Curve3D>,
    pub decals: Vec<std::sync::Arc<Decal>>,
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
    /// Affine screen-space depth, increasing towards the eye.
    pub depth_key: DVec3,
    /// Original parameter cell retained across projected face splits.
    pub(crate) source_face: u32,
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
    pub host_id: Option<u64>,
    pub(crate) source_mesh: usize,
    pub material: MaterialSpec,
    pub back_tris: Vec<ProjectedTri2D>,
    pub front_tris: Vec<ProjectedTri2D>,
    pub back_clip_contours: Vec<ClipContour2D>,
    pub front_clip_contours: Vec<ClipContour2D>,
    pub back_mesh_edges: Vec<ProjectedEdge2D>,
    pub front_mesh_edges: Vec<ProjectedEdge2D>,
    pub smooth_silhouettes: Vec<CubicBezier2D>,
    pub hidden_smooth_silhouettes: Vec<CubicBezier2D>,
    pub silhouette_stroke: Option<StrokeStyle>,
    pub hidden_silhouette_stroke: Option<StrokeStyle>,
    pub avg_depth: f64,
}

#[derive(Clone, Debug)]
pub struct ProjectedCurve2D {
    /// Even-odd clip for visible ink at arrowhead joins. Empty leaves the viewport unchanged.
    pub visible_clip: Vec<ClipContour2D>,
    pub segments: Vec<CurveSegment2D>,
    pub visible_stroke: StrokeStyle,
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
    pub paint: Vec<Paint>,
    pub wrapped_polys: Vec<ProjectedPoly2D>,
    pub wrapped_rasters: Vec<ProjectedRaster2D>,
    pub labels: Vec<ProjectedPoly2D>,

    pub overlays_2d: Vec<Overlay2DLayer>,
    pub tuning: TuningSpec,
}

impl RenderedScene2D {
    pub fn paint_at(&self, slot: usize) -> &[Paint] {
        let start = self.paint.partition_point(|p| p.before < slot);
        let end = self.paint.partition_point(|p| p.before <= slot);
        &self.paint[start..end]
    }
    pub fn empty(viewport_pt: (f64, f64)) -> Self {
        Self {
            viewport_pt,
            meshes: vec![],
            curves: vec![],
            paint: vec![],
            wrapped_polys: vec![],
            wrapped_rasters: vec![],
            labels: vec![],

            overlays_2d: vec![],
            tuning: Default::default(),
        }
    }
}

type QuantPos = (i64, i64, i64);
type EdgeKey = (QuantPos, QuantPos);
struct MeshProjectionAcc {
    grid: Option<crate::tolerance::PositionGrid>,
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
        let grid = sm
            .material
            .mesh_edge
            .is_some()
            .then(|| crate::tolerance::PositionGrid::new(sm.mesh.vertices.iter().map(|v| v.pos)));
        Self {
            grid,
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

    fn record_edge(&mut self, a: MeshVertex, b: MeshVertex, edge: ProjectedEdge2D, front: bool) {
        let Some(grid) = &self.grid else { return };
        let key = canonical_edge(grid.key(a.pos), grid.key(b.pos));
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

fn canonical_edge(qa: QuantPos, qb: QuantPos) -> EdgeKey {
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
    let n = if v.normal.length_squared() > 0.25 { v.normal } else { geo_normal };
    let view_dir = camera.view_dir_from(v.pos);
    shade_color(base_col, n, view_dir, lighting, material.specular, material.shininess, material.cel_bands)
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
    let shade_normal = if avg_normal.length_squared() > 0.25 { avg_normal } else { geo_normal };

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

    if acc.grid.is_none() {
        return;
    }
    let edges =
        [(v0, v1, s0, s1, 0.5 * (z0 + z1)), (v1, v2, s1, s2, 0.5 * (z1 + z2)), (v2, v0, s2, s0, 0.5 * (z2 + z0))];
    for (pa, pb, sa, sb, ez) in edges {
        acc.record_edge(pa, pb, ProjectedEdge2D { a: sa, b: sb, depth: ez }, front_facing);
    }
}

fn project_mesh_2d(
    source_mesh: usize,
    sm: &SceneMesh,
    occluders: &[&(parry3d_f64::shape::TriMesh, f64)],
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
            (vec![], vec![])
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
        vis.extend(c_vis);
        hid.extend(c_hid);
        let vis_out = if sm.silhouette_stroke.is_some() { vis } else { Vec::new() };
        let hid_out = if sm.hidden_silhouette_stroke.is_some() { hid } else { Vec::new() };
        (vis_out, hid_out)
    } else {
        (Vec::new(), Vec::new())
    };
    let avg_depth = if acc.depth_cnt > 0 { acc.depth_sum / acc.depth_cnt as f64 } else { 0.0 };

    ProjectedMesh2D {
        source_mesh,
        host_id: sm.mesh.host.as_ref().map(|h| h.host_id),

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

type WrappedTriDepth = ([DVec2; 3], [f64; 3]);

fn ccw_tri_2d(p0: DVec2, p1: DVec2, p2: DVec2) -> Option<[[f64; 2]; 3]> {
    let area2 = (p1.x - p0.x) * (p2.y - p0.y) - (p1.y - p0.y) * (p2.x - p0.x);
    if area2.abs() < 1e-10 {
        return None;
    }
    if area2 > 0.0 {
        Some([[p0.x, p0.y], [p1.x, p1.y], [p2.x, p2.y]])
    } else {
        Some([[p0.x, p0.y], [p2.x, p2.y], [p1.x, p1.y]])
    }
}

fn tri_bbox_2d(p: &[DVec2; 3]) -> (DVec2, DVec2) {
    let mn = p[0].min(p[1]).min(p[2]);
    let mx = p[0].max(p[1]).max(p[2]);
    (mn, mx)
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
    let shapes =
        i_overlay::float::overlay::FloatOverlay::with_subj(&subj_refs).overlay(OverlayRule::Union, FillRule::NonZero);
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

impl Scene3D {
    fn project_all_labels_and_markers(
        &self,
        panel: &mut RenderedScene2D,
        ctx: &crate::VisibilityContext,
        cover: &order::Cover,
    ) {
        let viewport_pt = panel.viewport_pt;
        let mut marker = |pos, tan, asset: &crate::Asset2D, width, height, color, depth: bool| {
            let visible = !depth || ctx.point_visible(pos);
            let mut normal = vec![];
            let mut hidden = vec![];
            project_visible_marker(
                pos,
                tan,
                asset,
                width,
                height,
                color,
                &self.camera,
                viewport_pt,
                visible,
                &mut normal,
                &mut hidden,
            );
            if !depth {
                panel.labels.extend(normal);
                return;
            }
            if visible {
                panel.vectors(cover.end, 1., normal);
                return;
            }
            let Some((p, z)) = self.camera.project_point(pos, viewport_pt) else {
                return;
            };
            let (slot, t) = cover.at(p, z);
            if t > 0. && slot < cover.end {
                panel.vectors(slot, 1., hidden);
            }
        };
        for c in &self.curves {
            for mk in &c.markers {
                let MarkerKind::ScreenAsset { ref asset, width_pt, height_pt, color } = mk.kind else { continue };
                if let Some((pos, tan)) = eval_polyline_point_tangent(&c.points, mk.position) {
                    marker(pos, Some(tan), asset, width_pt, height_pt, color, true);
                }
            }
        }
        for m3 in &self.markers_3d {
            marker(m3.position, None, &m3.asset, m3.width_pt, m3.height_pt, m3.color, m3.depth_test);
        }
        for lbl in &self.labels {
            project_label_3d(lbl, &self.camera, viewport_pt, &mut panel.labels);
        }
    }

    pub(crate) fn project_meshes(
        &self,
        options: RenderOptions,
        all: &[&SceneMesh],
        vp: (f64, f64),
    ) -> Vec<ProjectedMesh2D> {
        let needs_sil = all.iter().any(|m| m.silhouette_stroke.is_some() || m.hidden_silhouette_stroke.is_some());
        let bvhs: Vec<_> =
            all.iter().map(|s| needs_sil.then(|| crate::silhouette::build_mesh_bvh(&s.mesh)).flatten()).collect();
        let meshes = all
            .iter()
            .enumerate()
            .map(|(i, sm)| {
                let refs: Vec<_> = bvhs
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| {
                        *j == i || Opacity::of(all[*j].material.base_color.a).blocks(options.outline_visibility)
                    })
                    .filter_map(|(_, b)| b.as_ref())
                    .collect();
                project_mesh_2d(i, sm, &refs, &self.camera, self.lighting, vp, &self.tuning)
            })
            .collect();
        order::order(meshes, all, &self.camera)
    }

    pub fn render_2d(&self, viewport_pt: (f64, f64)) -> RenderedScene2D {
        self.render_with(viewport_pt, RenderOptions::default())
    }
    pub(crate) fn heads(&self) -> Vec<SceneMesh> {
        let mut cone_meshes = Vec::new();
        for c in &self.curves {
            for mk in &c.markers {
                let MarkerKind::Cone3D { radius, length, color, align } = mk.kind else { continue };
                if let Some((base_pos, dir, eff_len)) = eval_cone_marker_pose(&c.points, mk.position, length, align) {
                    cone_meshes.push(build_curve_cone_mesh_from_base(base_pos, dir, radius, eff_len, color));
                }
            }
        }
        cone_meshes
    }
    pub fn render_with(&self, viewport_pt: (f64, f64), options: RenderOptions) -> RenderedScene2D {
        let cone_meshes = self.heads();
        let clipped: Vec<_> =
            self.meshes.iter().chain(&cone_meshes).map(|sm| clip::clipped(sm, &self.camera)).collect();
        let all_meshes: Vec<_> = clipped.iter().map(|sm| sm.as_ref()).collect();
        let occluders: Vec<_> =
            all_meshes.iter().filter(|sm| sm.material.base_color.a > 0.).map(|sm| &sm.mesh).collect();
        let mut meshes = self.project_meshes(options, &all_meshes, viewport_pt);
        let vis_ctx = crate::VisibilityContext::for_scene(self, &occluders, viewport_pt);
        let mut panel = RenderedScene2D::empty(viewport_pt);
        let translucent = meshes.iter().any(|m| Opacity::of(m.material.base_color.a) == Opacity::Translucent);
        let cover = order::Cover::new(
            &meshes,
            &all_meshes,
            &self.camera,
            !self.decals.is_empty()
                || (translucent && (!self.curves.is_empty() || self.markers_3d.iter().any(|m| m.depth_test))),
        );
        decal::render(&mut panel, &self.decals, &cover, &self.camera, self.tuning.raster_max_px);
        stroke::render(&mut panel, &self.curves, &meshes, &vis_ctx, &cover, options.curve_visibility, translucent);
        meshes.iter_mut().for_each(order::finish);
        self.project_all_labels_and_markers(&mut panel, &vis_ctx, &cover);
        panel.meshes = meshes;
        panel.overlays_2d = self.overlays_2d.clone();
        panel.tuning = self.tuning;
        panel.paint.sort_by_key(|p| p.before);
        panel
    }
}

#[cfg(test)]
mod scene_ordering_tests {
    use super::*;
    use crate::solids::build_polyhedron;
    use crate::TransparencyMode;

    #[test]
    fn planar_translucent_wall_sorts_in_front_of_opaque_cube() {
        let cam = CameraSpec::orthographic(DVec3::new(10.0, -10.0, 10.0), DVec3::new(2.0, 3.5, 0.8), 4.0);
        let mut scene = Scene3D {
            meshes: Vec::new(),
            curves: Vec::new(),
            decals: vec![],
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
                DVec3::new(3.0, 0.0, 0.0),
                DVec3::new(4.0, 0.0, 0.0),
                DVec3::new(4.0, 1.4, 0.0),
                DVec3::new(3.0, 1.4, 0.0),
                DVec3::new(3.0, 0.0, 1.0),
                DVec3::new(4.0, 0.0, 1.0),
                DVec3::new(4.0, 1.4, 1.0),
                DVec3::new(3.0, 1.4, 1.0),
            ],
            &[
                vec![0, 3, 2, 1],
                vec![4, 5, 6, 7],
                vec![0, 1, 5, 4],
                vec![1, 2, 6, 5],
                vec![2, 3, 7, 6],
                vec![3, 0, 4, 7],
            ],
        )
        .unwrap();
        let wall_mat = MaterialSpec {
            base_color: ColorRgba::new(0.6, 0.36, 0.12, 0.55),
            specular: 0.05,
            shininess: 16.0,
            crease_angle_deg: 30.0,
            cel_bands: None,
            mesh_edge: None,
            transparency: TransparencyMode::PerSheetGroup,
            shading: ShadingMode::Gouraud,
        };
        let cube_mat = MaterialSpec {
            base_color: ColorRgba::new(0.95, 0.95, 0.95, 1.0),
            specular: 0.05,
            shininess: 16.0,
            crease_angle_deg: 30.0,
            cel_bands: None,
            mesh_edge: None,
            transparency: TransparencyMode::PerSheetGroup,
            shading: ShadingMode::Gouraud,
        };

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
