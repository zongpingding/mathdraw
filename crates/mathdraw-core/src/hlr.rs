use glam::{DVec2, DVec3};
use parry3d_f64::na::{Point3, Vector3};
use parry3d_f64::query::{Ray, RayCast};
use parry3d_f64::shape::TriMesh as ParryTriMesh;

use crate::camera::CameraSpec;
use crate::mesh::TriMesh3D;

#[derive(Clone, Debug)]
pub struct CurveSegment2D {
    pub points: Vec<DVec2>,
    pub visible: bool,
}

#[derive(Clone, Debug)]
pub struct HlrCurveResult {
    pub polylines: Vec<CurveSegment2D>,
}

/// 2D 屏幕空间 Tile 网格，加速 1D 曲线与遮挡网格投影边的交点收集
struct EdgeTileGrid {
    cols: usize,
    rows: usize,
    w: f64,
    h: f64,
    edges: Vec<(DVec2, DVec2)>,
    tiles: Vec<Vec<usize>>,
}

impl EdgeTileGrid {
    fn new(w: f64, h: f64, cols: usize, rows: usize) -> Self {
        Self {
            cols,
            rows,
            w: w.max(1.0),
            h: h.max(1.0),
            edges: Vec::new(),
            tiles: vec![Vec::new(); cols * rows],
        }
    }

    fn cell_range(&self, a: DVec2, b: DVec2) -> (usize, usize, usize, usize) {
        let min_x = a.x.min(b.x);
        let max_x = a.x.max(b.x);
        let min_y = a.y.min(b.y);
        let max_y = a.y.max(b.y);

        let c0 = ((min_x / self.w) * self.cols as f64).floor() as isize;
        let c1 = ((max_x / self.w) * self.cols as f64).floor() as isize;
        let r0 = ((min_y / self.h) * self.rows as f64).floor() as isize;
        let r1 = ((max_y / self.h) * self.rows as f64).floor() as isize;

        let c0 = c0.clamp(0, self.cols as isize - 1) as usize;
        let c1 = c1.clamp(0, self.cols as isize - 1) as usize;
        let r0 = r0.clamp(0, self.rows as isize - 1) as usize;
        let r1 = r1.clamp(0, self.rows as isize - 1) as usize;
        (c0, c1, r0, r1)
    }

    fn insert(&mut self, a: DVec2, b: DVec2) {
        let idx = self.edges.len();
        self.edges.push((a, b));
        let (c0, c1, r0, r1) = self.cell_range(a, b);
        for r in r0..=r1 {
            for c in c0..=c1 {
                self.tiles[r * self.cols + c].push(idx);
            }
        }
    }

    fn collect_intersections(&self, a: DVec2, b: DVec2, out_ts: &mut Vec<f64>) {
        let (c0, c1, r0, r1) = self.cell_range(a, b);
        for r in r0..=r1 {
            for c in c0..=c1 {
                for &edge_idx in &self.tiles[r * self.cols + c] {
                    let (p, q) = self.edges[edge_idx];
                    if let Some(t) = seg_intersect_2d(a, b, p, q) {
                        if t > 1e-4 && t < 1.0 - 1e-4 {
                            out_ts.push(t);
                        }
                    }
                }
            }
        }
    }
}

fn seg_intersect_2d(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> Option<f64> {
    let r = b - a;
    let s = d - c;
    let denom = r.x * s.y - r.y * s.x;
    if denom.abs() < 1e-10 {
        return None;
    }
    let qp = c - a;
    let t = (qp.x * s.y - qp.y * s.x) / denom;
    let u = (qp.x * r.y - qp.y * r.x) / denom;
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
        Some(t)
    } else {
        None
    }
}

fn build_occluder_bvh(occluders: &[&TriMesh3D]) -> Option<(ParryTriMesh, f64)> {
    let mut pts = Vec::new();
    let mut tris = Vec::new();
    let mut min_p = DVec3::splat(f64::INFINITY);
    let mut max_p = DVec3::splat(f64::NEG_INFINITY);

    for mesh in occluders {
        let base = pts.len() as u32;
        for v in &mesh.vertices {
            pts.push(Point3::new(v.pos.x, v.pos.y, v.pos.z));
            min_p = min_p.min(v.pos);
            max_p = max_p.max(v.pos);
        }
        for &[i0, i1, i2] in &mesh.indices {
            tris.push([base + i0 as u32, base + i1 as u32, base + i2 as u32]);
        }
    }
    if tris.is_empty() {
        return None;
    }
    let scale = (max_p - min_p).length().max(1.0);
    let bvh = ParryTriMesh::new(pts, tris);
    Some((bvh, scale))
}

/// 1D 空间曲线精确消隐（严格按架构文档 4.3.1 实现）：
/// 1) 完备打断集合 = 2D 投影边交点（Tile 网格加速） ∪ 3D 曲线-三角面片穿透点（parry3d BVH，过滤共面抖动）
/// 2) 贴面防抖：子段 3D 中点沿视线向相机微移 ε_ray 后发射 1 条 parry3d 射线判定 visible/hidden
/// 3) 链式合并相邻同可见性子段，保持 PDF 虚线周期连续
pub fn clip_curve_hlr(
    curve_pts: &[DVec3],
    occluders: &[&TriMesh3D],
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> HlrCurveResult {
    if curve_pts.len() < 2 {
        return HlrCurveResult {
            polylines: Vec::new(),
        };
    }

    let bvh_opt = build_occluder_bvh(occluders);
    let mut grid = EdgeTileGrid::new(viewport_pt.0, viewport_pt.1, 24, 24);

    // 将遮挡网格的所有可见投影边插入 2D Tile 网格（M0a 全边覆盖求稳）
    for mesh in occluders {
        for &[i0, i1, i2] in &mesh.indices {
            let p0 = camera.project_point(mesh.vertices[i0].pos, viewport_pt);
            let p1 = camera.project_point(mesh.vertices[i1].pos, viewport_pt);
            let p2 = camera.project_point(mesh.vertices[i2].pos, viewport_pt);
            if let (Some((a, _)), Some((b, _)), Some((c, _))) = (p0, p1, p2) {
                grid.insert(a, b);
                grid.insert(b, c);
                grid.insert(c, a);
            }
        }
    }

    let mut raw_pieces: Vec<(DVec2, DVec2, bool)> = Vec::new();
    let plane_eps = 1e-4;

    for seg in curve_pts.windows(2) {
        let p0 = seg[0];
        let p1 = seg[1];
        let (Some((s0, _)), Some((s1, _))) = (
            camera.project_point(p0, viewport_pt),
            camera.project_point(p1, viewport_pt),
        ) else {
            continue;
        };

        let mut split_ts = vec![0.0_f64, 1.0_f64];

        // 1) 2D 投影边交点
        grid.collect_intersections(s0, s1, &mut split_ts);

        // 2) 3D 曲线-三角面片穿透点（parry3d BVH，要求线段两端真正跨越三角形平面 ±plane_eps）
        let seg_vec = p1 - p0;
        let seg_len = seg_vec.length();
        if let Some((ref bvh, _)) = bvh_opt {
            if seg_len > 1e-9 {
                let dir = seg_vec / seg_len;
                let mut t_cursor = 0.0;
                for _ in 0..8 {
                    let origin = p0 + dir * (t_cursor * seg_len);
                    let remaining = (1.0 - t_cursor) * seg_len;
                    if remaining <= 1e-6 {
                        break;
                    }
                    let ray = Ray::new(
                        Point3::new(origin.x, origin.y, origin.z),
                        Vector3::new(dir.x, dir.y, dir.z),
                    );
                    if let Some(hit) = bvh.cast_local_ray_and_get_normal(&ray, remaining, false) {
                        let t_hit = t_cursor + hit.time_of_impact / seg_len;
                        let hit_pt = p0 + seg_vec * t_hit;
                        let n = DVec3::new(hit.normal.x, hit.normal.y, hit.normal.z);
                        let d0 = (p0 - hit_pt).dot(n);
                        let d1 = (p1 - hit_pt).dot(n);
                        if (d0 < -plane_eps && d1 > plane_eps)
                            || (d0 > plane_eps && d1 < -plane_eps)
                        {
                            if t_hit > 1e-4 && t_hit < 1.0 - 1e-4 {
                                split_ts.push(t_hit);
                            }
                        }
                        t_cursor = t_hit + 1e-4;
                    } else {
                        break;
                    }
                }
            }
        }

        split_ts.sort_by(|a, b| a.total_cmp(b));
        split_ts.dedup_by(|a, b| (*a - *b).abs() < 1e-3);

        for pair in split_ts.windows(2) {
            let ta = pair[0];
            let tb = pair[1];
            if tb - ta < 1e-4 {
                continue;
            }
            let tm = 0.5 * (ta + tb);
            let mid_3d = p0.lerp(p1, tm);

            let visible = if let Some((ref bvh, scale)) = bvh_opt {
                let to_cam = camera.eye - mid_3d;
                let dist_to_cam = to_cam.length();
                if dist_to_cam < 1e-6 {
                    true
                } else {
                    let view_dir = to_cam / dist_to_cam;
                    // 贴面防抖偏置：同时覆盖解析曲线与有限细分圆柱弦高误差（u_segs=64 弦高约 0.0012）
                    let ray_eps = (0.0025 * scale).max(0.012);
                    let start = mid_3d + view_dir * ray_eps;
                    let max_toi = (dist_to_cam - ray_eps - 1e-4).max(0.0);
                    let ray = Ray::new(
                        Point3::new(start.x, start.y, start.z),
                        Vector3::new(view_dir.x, view_dir.y, view_dir.z),
                    );
                    bvh.cast_local_ray(&ray, max_toi, false).is_none()
                }
            } else {
                true
            };

            let qa = s0.lerp(s1, ta);
            let qb = s0.lerp(s1, tb);
            raw_pieces.push((qa, qb, visible));
        }
    }

    // 链式合并相邻且可见性一致的线段
    let mut polylines: Vec<CurveSegment2D> = Vec::new();
    for (a, b, vis) in raw_pieces {
        if let Some(last) = polylines.last_mut() {
            if last.visible == vis {
                if let Some(&tail) = last.points.last() {
                    if tail.distance(a) < 0.25 {
                        last.points.push(b);
                        continue;
                    }
                }
            }
        }
        polylines.push(CurveSegment2D {
            points: vec![a, b],
            visible: vis,
        });
    }

    HlrCurveResult { polylines }
}
