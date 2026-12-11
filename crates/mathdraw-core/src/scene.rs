use std::collections::HashSet;

use glam::{DVec2, DVec3};

use crate::camera::CameraSpec;
use crate::hlr::{clip_curve_hlr, CurveSegment2D};
use crate::mesh::TriMesh3D;
use crate::types::{ColorRgba, MaterialSpec, StrokeStyle};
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

fn quantize_pos(p: DVec3) -> QuantPos {
    const SCALE: f64 = 1e4;
    (
        (p.x * SCALE).round() as i64,
        (p.y * SCALE).round() as i64,
        (p.z * SCALE).round() as i64,
    )
}

fn canonical_edge(a: DVec3, b: DVec3) -> (QuantPos, QuantPos) {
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
    // 背面略微压暗以增强前后壁层次感
    let back_atten = if is_back { 0.88 } else { 1.0 };
    let intensity = ((light.ambient + light.diffuse * ndotl) * back_atten).clamp(0.0, 1.15);

    ColorRgba {
        r: (base.r * intensity + spec).clamp(0.0, 1.0),
        g: (base.g * intensity + spec).clamp(0.0, 1.0),
        b: (base.b * intensity + spec).clamp(0.0, 1.0),
        a: base.a,
    }
}

impl Scene3D {
    pub fn render_2d(&self, viewport_pt: (f64, f64)) -> RenderedScene2D {
        let mut projected_meshes = Vec::with_capacity(self.meshes.len());

        for sm in &self.meshes {
            let mut back_tris = Vec::new();
            let mut front_tris = Vec::new();
            let mut back_edge_set: HashSet<(QuantPos, QuantPos)> = HashSet::new();
            let mut front_edge_set: HashSet<(QuantPos, QuantPos)> = HashSet::new();
            let mut back_mesh_edges = Vec::new();
            let mut front_mesh_edges = Vec::new();

            // 统计共享边的邻接面朝向与法向，提取轮廓边与硬折痕边（如圆柱切割封盖边缘）
            let mut edge_adj: std::collections::HashMap<
                (QuantPos, QuantPos),
                Vec<(bool, DVec3, DVec2, DVec2, f64)>,
            > = std::collections::HashMap::new();

            let mut depth_sum = 0.0;
            let mut depth_cnt = 0usize;

            for &[i0, i1, i2] in &sm.mesh.indices {
                let v0 = sm.mesh.vertices[i0];
                let v1 = sm.mesh.vertices[i1];
                let v2 = sm.mesh.vertices[i2];

                let (Some((s0, z0)), Some((s1, z1)), Some((s2, z2))) = (
                    self.camera.project_point(v0.pos, viewport_pt),
                    self.camera.project_point(v1.pos, viewport_pt),
                    self.camera.project_point(v2.pos, viewport_pt),
                ) else {
                    continue;
                };

                let centroid = (v0.pos + v1.pos + v2.pos) / 3.0;
                let geo_normal = (v1.pos - v0.pos).cross(v2.pos - v0.pos).normalize_or_zero();
                if geo_normal.length_squared() < 0.25 {
                    continue;
                }
                let view_dir = self.camera.view_dir_from(centroid);
                let front_facing = geo_normal.dot(view_dir) >= 0.0;

                // 用平均解析法向进行光照计算，视觉更平滑
                let shade_normal = (v0.normal + v1.normal + v2.normal).normalize_or_zero();
                let shaded = shade_color(
                    sm.material.base_color,
                    if shade_normal.length_squared() > 0.25 {
                        shade_normal
                    } else {
                        geo_normal
                    },
                    view_dir,
                    self.lighting,
                    sm.material.specular,
                );

                let depth = (z0 + z1 + z2) / 3.0;
                depth_sum += depth;
                depth_cnt += 1;

                let tri = ProjectedTri2D {
                    p: [s0, s1, s2],
                    depth,
                    color: shaded,
                    front_facing,
                };

                if front_facing {
                    front_tris.push(tri);
                } else {
                    back_tris.push(tri);
                }

                let tri_edges = [
                    (v0.pos, v1.pos, s0, s1, 0.5 * (z0 + z1)),
                    (v1.pos, v2.pos, s1, s2, 0.5 * (z1 + z2)),
                    (v2.pos, v0.pos, s2, s0, 0.5 * (z2 + z0)),
                ];

                for (pa, pb, sa, sb, ez) in tri_edges {
                    let key = canonical_edge(pa, pb);
                    if sm.material.mesh_edge.is_some() {
                        if front_facing {
                            if front_edge_set.insert(key) {
                                front_mesh_edges.push(ProjectedEdge2D {
                                    a: sa,
                                    b: sb,
                                    depth: ez,
                                });
                            }
                        } else if back_edge_set.insert(key) {
                            back_mesh_edges.push(ProjectedEdge2D {
                                a: sa,
                                b: sb,
                                depth: ez,
                            });
                        }
                    }

                    edge_adj
                        .entry(key)
                        .or_default()
                        .push((front_facing, geo_normal, sa, sb, ez));
                }
            }

            // 深度降序（画家算法：远 -> 近）
            back_tris.sort_by(|a, b| b.depth.total_cmp(&a.depth));
            front_tris.sort_by(|a, b| b.depth.total_cmp(&a.depth));

            let mut silhouette_edges = Vec::new();
            if sm.silhouette_stroke.is_some() {
                for adj in edge_adj.values() {
                    let is_sil = if adj.len() == 1 {
                        true // 开放边界边
                    } else {
                        let has_front = adj.iter().any(|x| x.0);
                        let has_back = adj.iter().any(|x| !x.0);
                        let is_crease = adj[0].1.dot(adj[1].1) < 0.65;
                        (has_front && has_back) || (is_crease && has_front)
                    };
                    if is_sil {
                        let (_, _, sa, sb, ez) = adj[0];
                        silhouette_edges.push(ProjectedEdge2D {
                            a: sa,
                            b: sb,
                            depth: ez,
                        });
                    }
                }
            }

            let avg_depth = if depth_cnt > 0 {
                depth_sum / depth_cnt as f64
            } else {
                0.0
            };

            projected_meshes.push(ProjectedMesh2D {
                material: sm.material.clone(),
                back_tris,
                front_tris,
                back_mesh_edges,
                front_mesh_edges,
                silhouette_edges,
                silhouette_stroke: sm.silhouette_stroke.clone(),
                avg_depth,
            });
        }

        // 网格按平均深度远 -> 近排列
        projected_meshes.sort_by(|a, b| b.avg_depth.total_cmp(&a.avg_depth));

        // 1D 空间曲线 HLR
        let occluder_refs: Vec<&TriMesh3D> = self.meshes.iter().map(|m| &m.mesh).collect();
        let mut projected_curves = Vec::with_capacity(self.curves.len());
        for curve in &self.curves {
            let hlr = clip_curve_hlr(&curve.points, &occluder_refs, &self.camera, viewport_pt);
            projected_curves.push(ProjectedCurve2D {
                segments: hlr.polylines,
                visible_stroke: curve.visible_stroke.clone(),
                hidden_stroke: curve.hidden_stroke.clone(),
            });
        }

        // 曲面映射 2D 多边形投影（区分正面与背面，便于前/后壁透视）
        let mut wrapped_polys = Vec::new();
        for wp in &self.wrapped_polys {
            let mut front_tris = Vec::new();
            let mut back_tris = Vec::new();
            for &[i0, i1, i2] in &wp.poly.triangles {
                let p0 = wp.poly.vertices_3d[i0];
                let p1 = wp.poly.vertices_3d[i1];
                let p2 = wp.poly.vertices_3d[i2];
                let (Some((s0, _)), Some((s1, _)), Some((s2, _))) = (
                    self.camera.project_point(p0, viewport_pt),
                    self.camera.project_point(p1, viewport_pt),
                    self.camera.project_point(p2, viewport_pt),
                ) else {
                    continue;
                };
                let n = (wp.poly.normals_3d[i0]
                    + wp.poly.normals_3d[i1]
                    + wp.poly.normals_3d[i2])
                    .normalize_or_zero();
                let center = (p0 + p1 + p2) / 3.0;
                let view_dir = self.camera.view_dir_from(center);
                if n.dot(view_dir) >= 0.0 {
                    front_tris.push([s0, s1, s2]);
                } else {
                    back_tris.push([s0, s1, s2]);
                }
            }
            if !back_tris.is_empty() {
                if let Some(hc) = wp.poly.fill_hidden {
                    wrapped_polys.push(ProjectedPoly2D {
                        tris: back_tris,
                        color: hc,
                        front_facing: false,
                    });
                }
            }
            if !front_tris.is_empty() {
                wrapped_polys.push(ProjectedPoly2D {
                    tris: front_tris,
                    color: wp.poly.fill_visible,
                    front_facing: true,
                });
            }
        }

        RenderedScene2D {
            viewport_pt,
            meshes: projected_meshes,
            curves: projected_curves,
            wrapped_polys,
        }
    }
}
