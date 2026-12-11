use std::collections::{HashMap, HashSet};

use glam::{DVec2, DVec3};

use crate::camera::CameraSpec;
use crate::hlr::{clip_curve_hlr, CurveSegment2D};
use crate::mesh::{MeshVertex, TriMesh3D};
use crate::silhouette::{extract_smooth_silhouettes, CubicBezier2D};
use crate::types::{ColorRgba, MaterialSpec, ShadingMode, StrokeStyle};
use crate::wrap::WrappedPolygon3D;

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
}

#[derive(Clone, Debug)]
pub struct SceneMesh {
    pub mesh: TriMesh3D,
    pub material: MaterialSpec,
    pub silhouette_stroke: Option<StrokeStyle>,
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
    pub lighting: LightingSpec,
    pub camera: CameraSpec,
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
    pub silhouette_stroke: Option<StrokeStyle>,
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
    pub color: ColorRgba,
    pub front_facing: bool,
}

#[derive(Clone, Debug)]
pub struct RenderedScene2D {
    pub viewport_pt: (f64, f64),
    pub meshes: Vec<ProjectedMesh2D>,
    pub curves: Vec<ProjectedCurve2D>,
    pub wrapped_polys: Vec<ProjectedPoly2D>,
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

fn shade_color(
    base: ColorRgba,
    normal: DVec3,
    view_dir: DVec3,
    light: LightingSpec,
    specular: f32,
) -> ColorRgba {
    let mut n = normal.normalize_or_zero();
    let is_back = n.dot(view_dir) < 0.0;
    if is_back {
        n = -n;
    }
    let l = light.dir.normalize_or_zero();
    let ndotl = n.dot(l).max(0.0) as f32;
    let half_vec = (l + view_dir).normalize_or_zero();
    let spec = if specular > 0.0 {
        (n.dot(half_vec).max(0.0).powf(24.0) as f32) * specular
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
    shade_color(material.base_color, n, view_dir, lighting, material.specular)
}

fn is_silhouette_or_crease(adj: &[EdgeAdjEntry], creases_only: bool) -> bool {
    if adj.len() == 1 {
        return true;
    }
    let has_front = adj.iter().any(|x| x.0);
    let has_back = adj.iter().any(|x| !x.0);
    let is_crease = adj[0].1.dot(adj[1].1) < 0.65;
    if creases_only {
        is_crease && has_front
    } else {
        (has_front && has_back) || (is_crease && has_front)
    }
}

fn extract_silhouette_edges(
    edge_adj: &HashMap<EdgeKey, Vec<EdgeAdjEntry>>,
    creases_only: bool,
) -> Vec<ProjectedEdge2D> {
    let mut out = Vec::new();
    for adj in edge_adj.values() {
        if is_silhouette_or_crease(adj, creases_only) {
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

    let color = shade_color(
        sm.material.base_color,
        shade_normal,
        view_dir,
        lighting,
        sm.material.specular,
    );
    let vertex_colors = [
        shade_vertex(v0, geo_normal, &sm.material, camera, lighting),
        shade_vertex(v1, geo_normal, &sm.material, camera, lighting),
        shade_vertex(v2, geo_normal, &sm.material, camera, lighting),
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
    camera: &CameraSpec,
    lighting: LightingSpec,
    viewport_pt: (f64, f64),
) -> ProjectedMesh2D {
    let mut acc = MeshProjectionAcc::new();
    for &tri_idx in &sm.mesh.indices {
        process_mesh_triangle(sm, tri_idx, camera, lighting, viewport_pt, &mut acc);
    }

    // Painter's order: far-to-near depth sort.
    acc.back_tris.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    acc.front_tris.sort_by(|a, b| b.depth.total_cmp(&a.depth));

    let use_smooth = sm.material.shading == ShadingMode::Gouraud;
    let silhouette_edges = if sm.silhouette_stroke.is_some() {
        extract_silhouette_edges(&acc.edge_adj, use_smooth)
    } else {
        Vec::new()
    };
    let smooth_silhouettes = if sm.silhouette_stroke.is_some() && use_smooth {
        extract_smooth_silhouettes(&sm.mesh, camera, viewport_pt)
    } else {
        Vec::new()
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
        silhouette_stroke: sm.silhouette_stroke.clone(),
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
                color,
                front_facing: false,
            });
        }
    }
    if !front_tris.is_empty() {
        out.push(ProjectedPoly2D {
            tris: front_tris,
            color: poly.fill_visible,
            front_facing: true,
        });
    }
}

impl Scene3D {
    pub fn render_2d(&self, viewport_pt: (f64, f64)) -> RenderedScene2D {
        let mut meshes: Vec<ProjectedMesh2D> = self
            .meshes
            .iter()
            .map(|sm| project_mesh_2d(sm, &self.camera, self.lighting, viewport_pt))
            .collect();
        meshes.sort_by(|a, b| b.avg_depth.total_cmp(&a.avg_depth));

        let occluders: Vec<&TriMesh3D> = self.meshes.iter().map(|m| &m.mesh).collect();
        let curves = self
            .curves
            .iter()
            .map(|c| ProjectedCurve2D {
                segments: clip_curve_hlr(&c.points, &occluders, &self.camera, viewport_pt)
                    .polylines,
                visible_stroke: c.visible_stroke.clone(),
                hidden_stroke: c.hidden_stroke.clone(),
            })
            .collect();

        let mut wrapped_polys = Vec::new();
        for wp in &self.wrapped_polys {
            project_wrapped_poly_2d(&wp.poly, &self.camera, viewport_pt, &mut wrapped_polys);
        }

        RenderedScene2D {
            viewport_pt,
            meshes,
            curves,
            wrapped_polys,
        }
    }
}
