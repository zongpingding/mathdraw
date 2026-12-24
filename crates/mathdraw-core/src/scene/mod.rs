use crate::tolerance::ScreenTolerancePt;
pub(crate) mod clip;
pub(crate) mod decal;
mod mesh;
pub(crate) mod order;
mod profile;
mod stroke;

use mesh::{classify_mesh_vs_plane, detect_mesh_plane, project_mesh_2d};

use glam::{DVec2, DVec3};

use crate::camera::CameraSpec;
use crate::clip_contour::{build_smooth_clip_and_skirt, ClipContour2D};
use crate::hlr::CurveSegment2D;
use crate::markers::{
    build_curve_cone_mesh_from_base, eval_cone_marker_pose, eval_polyline_point_tangent, project_screen_marker,
    CurveMarker, Marker3D, MarkerKind, ScreenMarkerSpec,
};
use crate::mesh::TriMesh3D;
use crate::newell::tarjan_scc;
use crate::path2d::{Overlay2DLayer, OverlayNode};
use crate::raster_proj::{project_label_3d, Label3D, ProjectedRaster2D};
use crate::silhouette::SilhouettePaths;
use crate::types::{ColorRgba, MaterialSpec, ShadingMode, StrokeStyle, TuningSpec};
use crate::{Decal, LineVisibility, Opacity, RenderSpec};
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
    pub engineering_lines: bool,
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
    /// Each ordered mesh has adjacent back and front slots, followed by a final foreground slot.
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

impl ProjectedTri2D {
    pub fn is_skirt(&self) -> bool {
        self.source_face == u32::MAX
    }

    /// Builds a 2D overlay triangle directly from screen-space coordinates and vertex colors.
    pub fn from_display(p: [DVec2; 3], vertex_colors: [ColorRgba; 3]) -> Self {
        Self {
            p,
            depth: 0.0,
            depth_key: DVec3::ZERO,
            source_face: 0,
            color: vertex_colors[0],
            vertex_colors,
            front_facing: true,
        }
    }
}

/// Groups projected facets for compositing. Each group has disjoint interiors,
/// and facets with overlapping interiors retain their original paint order.
pub fn facet_layers(tris: &[ProjectedTri2D]) -> Vec<Vec<ProjectedTri2D>> {
    order::facet_layers(tris)
}

#[derive(Clone, Debug)]
pub struct ProjectedEdge2D {
    pub source_face: u32,
    pub a: DVec2,
    pub b: DVec2,
    pub depth: f64,
}

#[derive(Clone, Debug)]
pub struct ProjectedMesh2D {
    pub surface_ids: Vec<crate::surface::SurfaceId>,
    pub(crate) source_mesh: usize,
    pub material: MaterialSpec,
    pub back_tris: Vec<ProjectedTri2D>,
    pub front_tris: Vec<ProjectedTri2D>,
    pub back_clip_contours: Vec<ClipContour2D>,
    pub front_clip_contours: Vec<ClipContour2D>,
    pub back_mesh_edges: Vec<ProjectedEdge2D>,
    pub front_mesh_edges: Vec<ProjectedEdge2D>,
    pub smooth_silhouettes: SilhouettePaths,
    pub hidden_smooth_silhouettes: SilhouettePaths,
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
    pub background: Option<ColorRgba>,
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
            background: None,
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

type WrappedTriDepth = ([DVec2; 3], [f64; 3]);

fn ccw_tri_2d(p0: DVec2, p1: DVec2, p2: DVec2) -> Option<[[f64; 2]; 3]> {
    let area2 = (p1.x - p0.x) * (p2.y - p0.y) - (p1.y - p0.y) * (p2.x - p0.x);
    if area2.abs() < ScreenTolerancePt::WRAPPED_DOUBLE_AREA_MIN_PT2 {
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

impl Scene3D {
    fn project_all_labels_and_markers(
        &self,
        panel: &mut RenderedScene2D,
        ctx: &crate::VisibilityContext,
        cover: &order::Cover,
    ) {
        let viewport_pt = panel.viewport_pt;
        let mut marker = |spec: ScreenMarkerSpec<'_>, depth: bool| {
            let mut normal = vec![];
            let mut hidden = vec![];
            project_screen_marker(&spec, ctx, depth, &mut normal, &mut hidden);
            if !depth {
                panel.labels.extend(normal);
                return;
            }
            if hidden.is_empty() {
                panel.vectors(cover.end, 1., normal);
                return;
            }
            let Some((p, z)) = ctx.camera.project_point(spec.pos, ctx.viewport_pt) else {
                return;
            };
            let (slot, t) = cover.at(p, z);
            if t > 0. && slot < cover.end {
                panel.vectors(slot, 1., hidden);
            }
        };
        for c in &self.curves {
            for mk in &c.markers {
                let MarkerKind::ScreenAsset { tip, ref asset, width_pt, height_pt, color } = mk.kind else { continue };
                let Some((pos, tan)) = eval_polyline_point_tangent(&c.points, mk.position) else { continue };
                marker(
                    ScreenMarkerSpec {
                        tip,
                        pos,
                        tangent: Some(if tip && mk.position == 0. { -tan } else { tan }),
                        asset,
                        width_pt,
                        height_pt,
                        color_override: color,
                    },
                    true,
                );
            }
        }
        for m3 in &self.markers_3d {
            marker(
                ScreenMarkerSpec {
                    tip: false,
                    pos: m3.position,
                    tangent: None,
                    asset: &m3.asset,
                    width_pt: m3.width_pt,
                    height_pt: m3.height_pt,
                    color_override: m3.color,
                },
                m3.depth_test,
            );
        }
        let stamped_assets: Vec<_> =
            self.labels.iter().filter_map(|l| project_label_3d(l, &self.camera, viewport_pt)).collect();
        if !stamped_assets.is_empty() {
            panel
                .overlays_2d
                .push(Overlay2DLayer::from_nodes(stamped_assets.into_iter().map(OverlayNode::Stamp).collect()));
        }
    }

    pub(crate) fn project_meshes(
        &self,
        options: RenderSpec,
        all: &[&SceneMesh],
        vp: (f64, f64),
    ) -> Vec<ProjectedMesh2D> {
        self.project_meshes_profiled(options, all, vp, &mut None)
    }

    fn project_meshes_profiled(
        &self,
        options: RenderSpec,
        all: &[&SceneMesh],
        vp: (f64, f64),
        prof: &mut Option<profile::VisibilityProfile>,
    ) -> Vec<ProjectedMesh2D> {
        let mut lap = profiler();
        let needs_sil = all.iter().any(|m| m.silhouette_stroke.is_some() || m.hidden_silhouette_stroke.is_some());
        let bvhs: Vec<_> = all
            .iter()
            .map(|s| needs_sil.then(|| crate::VisibilityContext::build(&[&s.mesh], self.camera, vp, self.tuning)))
            .collect();
        lap("outline_index");
        let meshes: Vec<ProjectedMesh2D> = all
            .iter()
            .enumerate()
            .map(|(i, sm)| {
                let refs: Vec<_> = bvhs
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| {
                        *j == i || Opacity::of(all[*j].material.base_color.a).blocks(options.outline_visibility)
                    })
                    .filter_map(|(j, b)| b.as_ref().map(|ctx| (ctx, i == j)))
                    .collect();
                let mut projected = project_mesh_2d(i, sm, &refs, &self.camera, self.lighting, vp, &self.tuning);
                if let Some(fog) = options.fog.filter(|f| f.valid()) {
                    mesh::apply_fog(&mut projected, fog, self.camera.is_orthographic());
                }
                projected
            })
            .collect();
        lap("projection_outlines");
        if let Some(pr) = prof.as_mut() {
            pr.raw_projected_tris = meshes.iter().map(|m| m.front_tris.len() + m.back_tris.len()).sum();
        }
        let result = order::order(meshes, all, &self.camera, prof);
        lap("order");
        result
    }

    pub fn render_2d(&self, viewport_pt: (f64, f64)) -> Result<RenderedScene2D, crate::surface::TransformError> {
        self.render_with(viewport_pt, RenderSpec::default())
    }
    pub(crate) fn heads(&self) -> Result<Vec<SceneMesh>, crate::surface::TransformError> {
        for obj in &self.meshes {
            obj.mesh.validate().map_err(crate::surface::TransformError::InvalidMesh)?;
        }
        let mut cone_meshes = Vec::new();
        for c in &self.curves {
            for mk in &c.markers {
                let MarkerKind::Cone3D { radius, length, color, align } = mk.kind else { continue };
                let (base_pos, dir, eff_len) = eval_cone_marker_pose(&c.points, mk.position, length, align)
                    .ok_or(crate::surface::TransformError::SingularOrIllConditioned)?;
                cone_meshes.push(build_curve_cone_mesh_from_base(base_pos, dir, radius, eff_len, color)?);
            }
        }
        Ok(cone_meshes)
    }
    pub fn render_with(
        &self,
        viewport_pt: (f64, f64),
        options: RenderSpec,
    ) -> Result<RenderedScene2D, crate::surface::TransformError> {
        let cone_meshes = self.heads()?;
        let clipped: Vec<_> =
            self.meshes.iter().chain(&cone_meshes).map(|sm| clip::clipped(sm, &self.camera)).collect();
        let all_meshes: Vec<_> = clipped.iter().map(|sm| sm.as_ref()).collect();
        let occluders: Vec<_> =
            all_meshes.iter().filter(|sm| sm.material.base_color.a > 0.).map(|sm| &sm.mesh).collect();
        let mut vis_prof = profile::VisibilityProfile::from_env();
        let mut meshes = self.project_meshes_profiled(options, &all_meshes, viewport_pt, &mut vis_prof);
        let mut lap = profiler();
        let vis_ctx = crate::VisibilityContext::for_scene(self, &occluders, viewport_pt);
        lap("curve_index");
        let mut panel = RenderedScene2D::empty(viewport_pt);
        let translucent = meshes.iter().any(|m| Opacity::of(m.material.base_color.a) == Opacity::Translucent);
        let cover = order::Cover::new(
            &meshes,
            &all_meshes,
            self,
            !self.decals.is_empty()
                || (!cone_meshes.is_empty() && self.curves.iter().any(|c| c.engineering_lines))
                || (translucent && (!self.curves.is_empty() || self.markers_3d.iter().any(|m| m.depth_test))),
        );
        lap("cover");
        decal::render(&mut panel, &self.decals, &cover, &self.camera, self.tuning.raster_max_px);
        lap("decal");
        stroke::render(&mut panel, &self.curves, &meshes, &vis_ctx, &cover, options.curve_visibility, translucent)?;
        lap("hlr");
        let fin_t = profile::start_timer(&vis_prof);
        meshes.iter_mut().for_each(order::finish);
        if let Some(pr) = vis_prof.as_mut() {
            pr.finish_us = fin_t.map_or(0, |t| t.elapsed().as_micros());
            pr.clip_contours = meshes.iter().map(|m| m.front_clip_contours.len() + m.back_clip_contours.len()).sum();
            pr.skirts = pr.clip_contours;
        }
        self.project_all_labels_and_markers(&mut panel, &vis_ctx, &cover);
        lap("finish");
        if let Some(pr) = vis_prof.as_ref() {
            let vertices: usize = all_meshes.iter().map(|s| s.mesh.vertices.len()).sum();
            let faces: usize = all_meshes.iter().map(|s| s.mesh.indices.len()).sum();
            let projected: usize = meshes.iter().map(|s| s.front_tris.len() + s.back_tris.len()).sum();
            let runs: usize = panel.curves.iter().map(|c| c.segments.len()).sum();
            eprintln!("profile vertices={vertices} faces={faces} projected={projected} runs={runs}");
            pr.emit(projected);
        }
        panel.background = options.background;
        panel.meshes = meshes;
        panel.overlays_2d.extend_from_slice(&self.overlays_2d);
        panel.tuning = self.tuning;
        panel.paint.sort_by_key(|p| p.before);
        Ok(panel)
    }
}

fn profiler() -> impl FnMut(&str) {
    let mut start = std::env::var_os("MATHDRAW_PROFILE").map(|_| std::time::Instant::now());
    move |stage| {
        if let Some(t) = &mut start {
            eprintln!("profile {stage}_us={}", t.elapsed().as_micros());
            *t = std::time::Instant::now();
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
            back_color: None,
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
            back_color: None,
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

        let rendered = scene.render_2d((300.0, 240.0)).unwrap();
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

    #[test]
    fn interlocking_shells_decompose_into_front_back_sheets_without_triangle_explosion() {
        let cam = CameraSpec::orthographic(DVec3::new(0.0, 0.0, 12.0), DVec3::ZERO, 4.0);
        let make_box = |r: f64| {
            build_polyhedron(
                &[
                    DVec3::new(-r, -r, -r),
                    DVec3::new(r, -r, -r),
                    DVec3::new(r, r, -r),
                    DVec3::new(-r, r, -r),
                    DVec3::new(-r, -r, r),
                    DVec3::new(r, -r, r),
                    DVec3::new(r, r, r),
                    DVec3::new(-r, r, r),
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
            .unwrap()
        };
        let outer = make_box(2.0);
        let inner = make_box(0.8);
        let outer_mat = MaterialSpec {
            base_color: ColorRgba::new(0.2, 0.5, 0.9, 0.5),
            back_color: None,
            specular: 0.1,
            shininess: 16.0,
            crease_angle_deg: 30.0,
            cel_bands: None,
            mesh_edge: None,
            transparency: TransparencyMode::PerSheetGroup,
            shading: ShadingMode::Faceted,
        };
        let inner_mat = MaterialSpec { base_color: ColorRgba::new(0.9, 0.2, 0.2, 1.0), ..outer_mat.clone() };
        let scene = Scene3D {
            meshes: vec![
                SceneMesh { mesh: outer, material: outer_mat, silhouette_stroke: None, hidden_silhouette_stroke: None },
                SceneMesh { mesh: inner, material: inner_mat, silhouette_stroke: None, hidden_silhouette_stroke: None },
            ],
            curves: Vec::new(),
            decals: Vec::new(),
            labels: Vec::new(),
            markers_3d: Vec::new(),
            overlays_2d: Vec::new(),
            lighting: LightingSpec::default(),
            camera: cam,
            tuning: TuningSpec::default(),
        };
        let rendered = scene.render_2d((240.0, 240.0)).unwrap();
        assert_eq!(
            rendered.meshes.len(),
            4,
            "nested boxes should split into outer_back, inner_back, inner_front, outer_front"
        );
        assert!(rendered.meshes[0].material.base_color.a < 0.999 && rendered.meshes[0].front_tris.is_empty());
        assert!(rendered.meshes[1].material.base_color.a >= 0.999 && rendered.meshes[1].front_tris.is_empty());
        assert!(rendered.meshes[2].material.base_color.a >= 0.999 && rendered.meshes[2].back_tris.is_empty());
        assert!(rendered.meshes[3].material.base_color.a < 0.999 && rendered.meshes[3].back_tris.is_empty());
        let total_tris: usize = rendered.meshes.iter().map(|m| m.front_tris.len() + m.back_tris.len()).sum();
        assert!(total_tris <= 24, "front/back sheet split must avoid 2D retriangulation, got {total_tris}");
    }

    #[test]
    fn face_order_preserves_whole_object_group_and_falls_back_on_crossing() {
        let cam = CameraSpec::orthographic(DVec3::new(0.0, 0.0, 10.0), DVec3::ZERO, 6.0);
        let quad = |pts: [DVec3; 4]| {
            let mut m = TriMesh3D::new();
            m.vertices =
                pts.into_iter().map(|pos| crate::mesh::MeshVertex { pos, normal: DVec3::Z, uv: DVec2::ZERO }).collect();
            m.indices = vec![[0, 1, 2], [0, 2, 3]];
            m
        };
        // Two genuinely crossing translucent quads must fall back to 2D splitting.
        let q1 = quad([
            DVec3::new(-1.5, -1.0, -1.0),
            DVec3::new(1.5, -1.0, 1.0),
            DVec3::new(1.5, 1.0, 1.0),
            DVec3::new(-1.5, 1.0, -1.0),
        ]);
        let q2 = quad([
            DVec3::new(-1.5, -1.0, 1.0),
            DVec3::new(1.5, -1.0, -1.0),
            DVec3::new(1.5, 1.0, -1.0),
            DVec3::new(-1.5, 1.0, 1.0),
        ]);
        let mat = MaterialSpec {
            base_color: ColorRgba::new(0.2, 0.6, 0.9, 0.6),
            back_color: None,
            specular: 0.1,
            shininess: 16.0,
            crease_angle_deg: 30.0,
            cel_bands: None,
            mesh_edge: None,
            transparency: TransparencyMode::PerSheetGroup,
            shading: ShadingMode::Faceted,
        };
        let scene = Scene3D {
            meshes: vec![
                SceneMesh { mesh: q1, material: mat.clone(), silhouette_stroke: None, hidden_silhouette_stroke: None },
                SceneMesh { mesh: q2, material: mat, silhouette_stroke: None, hidden_silhouette_stroke: None },
            ],
            curves: Vec::new(),
            decals: Vec::new(),
            labels: Vec::new(),
            markers_3d: Vec::new(),
            overlays_2d: Vec::new(),
            lighting: LightingSpec::default(),
            camera: cam,
            tuning: TuningSpec::default(),
        };
        let rendered = scene.render_2d((240.0, 240.0)).unwrap();
        let total_tris: usize = rendered.meshes.iter().map(|m| m.front_tris.len() + m.back_tris.len()).sum();
        assert!(total_tris > 4, "crossing quads must fall back to 2D splitting, got {total_tris}");
    }
}
