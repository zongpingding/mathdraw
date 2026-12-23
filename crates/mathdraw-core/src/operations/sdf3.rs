use crate::geometry::mesh::TriMesh3D;
use crate::geometry::tolerance::WorldTolerance;
use crate::operations::boolean::is_watertight_mesh;
use crate::primitives::field3::{grid_point, validate_field3_spec, Field3Spec};
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::fmt;

pub const MAX_SDF_QUERY_POINTS: usize = 2_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SdfSignMode {
    /// Default: Fast Hierarchical Generalized Winding Number (w(p) >= 0.5 => inside).
    /// Exact on embedded closed manifolds, well-defined on self-intersecting meshes, and
    /// degrades smoothly on open meshes.
    WindingNumber,
    /// Opt-in fast angle-weighted pseudonormal sign.
    /// Contract: `is_watertight_mesh` checks local topological closedness only and does not
    /// verify absence of global self-intersections. Rejects open meshes with `OPEN_MESH_SDF`.
    Pseudonormal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdfError {
    pub code: &'static str,
    pub message: String,
}

impl SdfError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl fmt::Display for SdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for SdfError {}

#[derive(Clone, Copy)]
struct TriData {
    a: DVec3,
    b: DVec3,
    c: DVec3,
    centroid: DVec3,
    bbox_min: DVec3,
    bbox_max: DVec3,
    area_vec: DVec3,
    area: f64,
    tri_idx: usize,
}

#[derive(Clone, Copy)]
struct SdfBvhNode {
    bbox_min: DVec3,
    bbox_max: DVec3,
    weighted_centroid: DVec3,
    vector_area: DVec3,
    radius: f64,
    left: usize,
    right: usize,
    start: usize,
    count: usize,
}

#[derive(Clone, Copy)]
enum ClosestFeature {
    Face,
    Edge(u8),
    Vertex(u8),
}

struct PseudonormalData {
    face_normals: Vec<DVec3>,
    edge_normals: HashMap<(u32, u32), DVec3>,
    vert_normals: Vec<DVec3>,
    tri_topos: Vec<[u32; 3]>,
}

pub struct MeshSdfAccel {
    tris: Vec<TriData>,
    nodes: Vec<SdfBvhNode>,
    surface_eps: f64,
    pseudonormals: Option<PseudonormalData>,
}

impl MeshSdfAccel {
    pub fn build(mesh: &TriMesh3D, mode: SdfSignMode) -> Result<Self, SdfError> {
        if mesh.indices.is_empty() || mesh.vertices.is_empty() {
            return Err(SdfError::new("EMPTY_MESH", "cannot compute 3D SDF on an empty mesh"));
        }
        let pseudonormals = if mode == SdfSignMode::Pseudonormal {
            if !is_watertight_mesh(mesh) {
                return Err(SdfError::new(
                    "OPEN_MESH_SDF",
                    "Pseudonormal SDF requires a closed watertight mesh; use SdfSignMode::WindingNumber for open meshes",
                ));
            }
            Some(build_pseudonormals(mesh))
        } else {
            None
        };
        let mut tris = Vec::with_capacity(mesh.indices.len());
        let mut g_min = DVec3::splat(f64::INFINITY);
        let mut g_max = DVec3::splat(f64::NEG_INFINITY);
        for (ti, &[ia, ib, ic]) in mesh.indices.iter().enumerate() {
            let a = mesh.vertices[ia].pos;
            let b = mesh.vertices[ib].pos;
            let c = mesh.vertices[ic].pos;
            if !(a.is_finite() && b.is_finite() && c.is_finite()) {
                return Err(SdfError::new("NON_FINITE_GEOMETRY", "mesh contains non-finite vertices"));
            }
            let bmin = a.min(b).min(c);
            let bmax = a.max(b).max(c);
            g_min = g_min.min(bmin);
            g_max = g_max.max(bmax);
            let area_vec = 0.5 * (b - a).cross(c - a);
            tris.push(TriData {
                a,
                b,
                c,
                centroid: (a + b + c) / 3.0,
                bbox_min: bmin,
                bbox_max: bmax,
                area_vec,
                area: area_vec.length(),
                tri_idx: ti,
            });
        }
        let diag = (g_max - g_min).length();
        let surface_eps = (diag * WorldTolerance::SDF3_SURFACE_REL_EPS).max(WorldTolerance::SDF3_SURFACE_MIN_EPS);
        let mut nodes = Vec::with_capacity(tris.len() * 2);
        let tri_count = tris.len();
        build_bvh_node(&mut tris, &mut nodes, 0, tri_count);
        Ok(Self { tris, nodes, surface_eps, pseudonormals })
    }

    /// The query must use the same sign convention as the acceleration structure,
    /// including when the point lies within the surface tolerance.
    pub fn eval_point(&self, p: DVec3, mode: SdfSignMode) -> Result<f64, SdfError> {
        let normals = match (mode, self.pseudonormals.as_ref()) {
            (SdfSignMode::WindingNumber, None) => None,
            (SdfSignMode::Pseudonormal, Some(data)) => Some(data),
            _ => return Err(SdfError::new("SDF_MODE_MISMATCH", "SDF query mode differs from build mode")),
        };
        if !p.is_finite() {
            return Err(SdfError::new("NON_FINITE_GEOMETRY", "SDF query point is non-finite"));
        }
        let mut best_sq = f64::INFINITY;
        let mut best_pt = DVec3::ZERO;
        let mut best_tri = 0usize;
        let mut best_feat = ClosestFeature::Face;
        self.closest_walk(0, p, &mut best_sq, &mut best_pt, &mut best_tri, &mut best_feat);
        let dist = best_sq.sqrt();
        if dist <= self.surface_eps {
            return Ok(0.0);
        }
        let inside = match normals {
            None => self.winding_number(0, p) >= 0.5,
            Some(pn) => (p - best_pt).dot(pn.normal_for(best_tri, best_feat)) < 0.0,
        };
        Ok(if inside { -dist } else { dist })
    }

    fn closest_walk(
        &self,
        node_idx: usize,
        p: DVec3,
        best_sq: &mut f64,
        best_pt: &mut DVec3,
        best_tri: &mut usize,
        best_feat: &mut ClosestFeature,
    ) {
        let node = self.nodes[node_idx];
        if aabb_dist_sq(p, node.bbox_min, node.bbox_max) >= *best_sq {
            return;
        }
        if node.count > 0 {
            for t in &self.tris[node.start..(node.start + node.count)] {
                let (d2, cp, feat) = closest_point_triangle(p, t.a, t.b, t.c);
                if d2 < *best_sq {
                    *best_sq = d2;
                    *best_pt = cp;
                    *best_tri = t.tri_idx;
                    *best_feat = feat;
                }
            }
            return;
        }
        let dl = aabb_dist_sq(p, self.nodes[node.left].bbox_min, self.nodes[node.left].bbox_max);
        let dr = aabb_dist_sq(p, self.nodes[node.right].bbox_min, self.nodes[node.right].bbox_max);
        let (first, second, d_second) =
            if dl <= dr { (node.left, node.right, dr) } else { (node.right, node.left, dl) };
        self.closest_walk(first, p, best_sq, best_pt, best_tri, best_feat);
        if d_second < *best_sq {
            self.closest_walk(second, p, best_sq, best_pt, best_tri, best_feat);
        }
    }

    fn winding_number(&self, node_idx: usize, p: DVec3) -> f64 {
        let node = self.nodes[node_idx];
        if node.count > 0 {
            let mut sum = 0.0;
            for t in &self.tris[node.start..(node.start + node.count)] {
                sum += triangle_solid_angle(p, t.a, t.b, t.c);
            }
            return sum / (4.0 * PI);
        }
        let diff = node.weighted_centroid - p;
        let dist_sq = diff.length_squared();
        let dist = dist_sq.sqrt();
        if dist > 2.0 * node.radius && dist > WorldTolerance::SDF3_DIPOLE_DIST_MIN {
            return node.vector_area.dot(diff) / (4.0 * PI * dist_sq * dist);
        }
        self.winding_number(node.left, p) + self.winding_number(node.right, p)
    }
}

impl PseudonormalData {
    fn normal_for(&self, tri_idx: usize, feat: ClosestFeature) -> DVec3 {
        let topo = self.tri_topos[tri_idx];
        match feat {
            ClosestFeature::Face => self.face_normals[tri_idx],
            ClosestFeature::Vertex(k) => self.vert_normals[topo[k as usize] as usize],
            ClosestFeature::Edge(e) => {
                let (u, v) = match e {
                    0 => (topo[0], topo[1]),
                    1 => (topo[1], topo[2]),
                    _ => (topo[2], topo[0]),
                };
                self.edge_normals.get(&(u.min(v), u.max(v))).copied().unwrap_or(self.face_normals[tri_idx])
            }
        }
    }
}

fn build_pseudonormals(mesh: &TriMesh3D) -> PseudonormalData {
    let topo_count = mesh.topology.topo_count(mesh.vertices.len());
    let mut face_normals = Vec::with_capacity(mesh.indices.len());
    let mut edge_normals: HashMap<(u32, u32), DVec3> = HashMap::with_capacity(mesh.indices.len() * 2);
    let mut vert_normals = vec![DVec3::ZERO; topo_count];
    let mut tri_topos = Vec::with_capacity(mesh.indices.len());
    for &[ia, ib, ic] in &mesh.indices {
        let a = mesh.vertices[ia].pos;
        let b = mesh.vertices[ib].pos;
        let c = mesh.vertices[ic].pos;
        let fnrm = (b - a).cross(c - a).normalize_or_zero();
        face_normals.push(fnrm);
        let ta = mesh.topology.topo_of(ia).unwrap_or(0);
        let tb = mesh.topology.topo_of(ib).unwrap_or(0);
        let tc = mesh.topology.topo_of(ic).unwrap_or(0);
        tri_topos.push([ta, tb, tc]);
        for (u, v) in [(ta, tb), (tb, tc), (tc, ta)] {
            *edge_normals.entry((u.min(v), u.max(v))).or_insert(DVec3::ZERO) += fnrm;
        }
        let ang_a = corner_angle(b - a, c - a);
        let ang_b = corner_angle(c - b, a - b);
        let ang_c = corner_angle(a - c, b - c);
        vert_normals[ta as usize] += fnrm * ang_a;
        vert_normals[tb as usize] += fnrm * ang_b;
        vert_normals[tc as usize] += fnrm * ang_c;
    }
    for n in edge_normals.values_mut() {
        *n = n.normalize_or_zero();
    }
    for n in &mut vert_normals {
        *n = n.normalize_or_zero();
    }
    PseudonormalData { face_normals, edge_normals, vert_normals, tri_topos }
}

#[inline]
fn corner_angle(u: DVec3, v: DVec3) -> f64 {
    let lu = u.length();
    let lv = v.length();
    if lu <= WorldTolerance::SDF3_CORNER_EDGE_MIN || lv <= WorldTolerance::SDF3_CORNER_EDGE_MIN {
        return 0.0;
    }
    (u.dot(v) / (lu * lv)).clamp(-1.0, 1.0).acos()
}

fn build_bvh_node(tris: &mut [TriData], nodes: &mut Vec<SdfBvhNode>, start: usize, end: usize) -> usize {
    let idx = nodes.len();
    let mut bmin = DVec3::splat(f64::INFINITY);
    let mut bmax = DVec3::splat(f64::NEG_INFINITY);
    let mut area_sum = 0.0;
    let mut wc = DVec3::ZERO;
    let mut va = DVec3::ZERO;
    for t in &tris[start..end] {
        bmin = bmin.min(t.bbox_min);
        bmax = bmax.max(t.bbox_max);
        area_sum += t.area;
        wc += t.centroid * t.area;
        va += t.area_vec;
    }
    let weighted_centroid =
        if area_sum > WorldTolerance::SDF3_AREA_SUM_MIN { wc / area_sum } else { 0.5 * (bmin + bmax) };
    let mut radius_sq = 0.0_f64;
    for t in &tris[start..end] {
        for v in [t.a, t.b, t.c] {
            radius_sq = radius_sq.max(v.distance_squared(weighted_centroid));
        }
    }
    let count = end - start;
    nodes.push(SdfBvhNode {
        bbox_min: bmin,
        bbox_max: bmax,
        weighted_centroid,
        vector_area: va,
        radius: radius_sq.sqrt(),
        left: 0,
        right: 0,
        start,
        count,
    });
    if count <= 4 {
        return idx;
    }
    let ext = bmax - bmin;
    let axis = if ext.x >= ext.y && ext.x >= ext.z {
        0
    } else if ext.y >= ext.z {
        1
    } else {
        2
    };
    let mid = start + count / 2;
    tris[start..end].select_nth_unstable_by(mid - start, |x, y| {
        x.centroid.to_array()[axis].total_cmp(&y.centroid.to_array()[axis])
    });
    let left = build_bvh_node(tris, nodes, start, mid);
    let right = build_bvh_node(tris, nodes, mid, end);
    nodes[idx].left = left;
    nodes[idx].right = right;
    nodes[idx].count = 0;
    idx
}

#[inline]
fn aabb_dist_sq(p: DVec3, bmin: DVec3, bmax: DVec3) -> f64 {
    let clamped = p.clamp(bmin, bmax);
    p.distance_squared(clamped)
}

#[inline]
fn triangle_solid_angle(p: DVec3, a: DVec3, b: DVec3, c: DVec3) -> f64 {
    let va = a - p;
    let vb = b - p;
    let vc = c - p;
    let la = va.length();
    let lb = vb.length();
    let lc = vc.length();
    let num = va.dot(vb.cross(vc));
    let den = la * lb * lc + va.dot(vb) * lc + vb.dot(vc) * la + vc.dot(va) * lb;
    2.0 * num.atan2(den)
}

/// Exact closest point on triangle `(a, b, c)` to `p` (Ericson, Real-Time Collision Detection sec. 5.1.5).
fn closest_point_triangle(p: DVec3, a: DVec3, b: DVec3, c: DVec3) -> (f64, DVec3, ClosestFeature) {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (p.distance_squared(a), a, ClosestFeature::Vertex(0));
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (p.distance_squared(b), b, ClosestFeature::Vertex(1));
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        let q = a + ab * v;
        return (p.distance_squared(q), q, ClosestFeature::Edge(0));
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (p.distance_squared(c), c, ClosestFeature::Vertex(2));
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        let q = a + ac * w;
        return (p.distance_squared(q), q, ClosestFeature::Edge(2));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        let q = b + (c - b) * w;
        return (p.distance_squared(q), q, ClosestFeature::Edge(1));
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    let q = a + ab * v + ac * w;
    (p.distance_squared(q), q, ClosestFeature::Face)
}

pub fn mesh_signed_distance3_points_par(
    mesh: &TriMesh3D,
    points: &[[f64; 3]],
    mode: SdfSignMode,
    max_threads: usize,
) -> Result<Vec<f64>, SdfError> {
    if points.len() > MAX_SDF_QUERY_POINTS {
        return Err(SdfError::new(
            "SDF_QUERY_LIMIT_EXCEEDED",
            format!("SDF query point count {} exceeds limit {MAX_SDF_QUERY_POINTS}", points.len()),
        ));
    }
    if points.is_empty() {
        return Ok(Vec::new());
    }
    let accel = MeshSdfAccel::build(mesh, mode)?;
    let workers = max_threads.max(1).min(points.len().div_ceil(1024)).min(32);
    if workers <= 1 {
        return points.iter().map(|&pt| accel.eval_point(DVec3::from_array(pt), mode)).collect();
    }
    let chunk = points.len().div_ceil(workers);
    let parts: Vec<Result<Vec<f64>, SdfError>> = std::thread::scope(|s| {
        let handles: Vec<_> = points
            .chunks(chunk)
            .map(|slice| {
                let acc = &accel;
                s.spawn(move || slice.iter().map(|&pt| acc.eval_point(DVec3::from_array(pt), mode)).collect())
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("sdf3 worker panicked")).collect()
    });
    let mut out = Vec::with_capacity(points.len());
    for part in parts {
        out.extend(part?);
    }
    Ok(out)
}

pub fn mesh_signed_distance3_grid_par(
    mesh: &TriMesh3D,
    spec: Field3Spec,
    mode: SdfSignMode,
    max_threads: usize,
) -> Result<Vec<f64>, SdfError> {
    let count = validate_field3_spec(spec, 0.0).map_err(|e| SdfError::new(e.code, e.message))?;
    let accel = MeshSdfAccel::build(mesh, mode)?;
    let workers = max_threads.max(1).min(spec.nz).min(32);
    if workers <= 1 || spec.nz < 4 {
        return eval_sdf_z_slices(&accel, spec, mode, 0, spec.nz);
    }
    let chunk = spec.nz.div_ceil(workers);
    let parts: Vec<Result<Vec<f64>, SdfError>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..workers)
            .filter_map(|w| {
                let z0 = w * chunk;
                let z1 = (z0 + chunk).min(spec.nz);
                let acc = &accel;
                (z0 < z1).then(|| s.spawn(move || eval_sdf_z_slices(acc, spec, mode, z0, z1)))
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("sdf3 grid worker panicked")).collect()
    });
    let mut out = Vec::with_capacity(count);
    for part in parts {
        out.extend(part?);
    }
    Ok(out)
}

fn eval_sdf_z_slices(
    accel: &MeshSdfAccel,
    spec: Field3Spec,
    mode: SdfSignMode,
    z0: usize,
    z1: usize,
) -> Result<Vec<f64>, SdfError> {
    let mut out = Vec::with_capacity(spec.nx * spec.ny * (z1 - z0));
    for iz in z0..z1 {
        for iy in 0..spec.ny {
            for ix in 0..spec.nx {
                out.push(accel.eval_point(grid_point(spec, ix, iy, iz), mode)?);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::field3::{mesh_from_field3_par, FieldBoundaryMode};
    use crate::SphereSpec;

    #[test]
    fn sdf3_rejects_mode_mismatch_before_surface_shortcut() {
        use SdfSignMode::{Pseudonormal, WindingNumber};
        let sphere = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.0, u_segs: 12, v_segs: 8 });
        for (build, query) in [(WindingNumber, Pseudonormal), (Pseudonormal, WindingNumber)] {
            let accel = MeshSdfAccel::build(&sphere, build).unwrap();
            for p in [sphere.vertices[0].pos, DVec3::ZERO, DVec3::X * 2.0] {
                assert_eq!(accel.eval_point(p, query).unwrap_err().code, "SDF_MODE_MISMATCH");
                assert!(accel.eval_point(p, build).is_ok());
            }
        }
    }

    #[test]
    fn sdf3_sphere_winding_and_pseudonormal_agree_and_surface_clamps_to_positive_zero() {
        let sphere = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.0, u_segs: 32, v_segs: 20 });
        let on_vert = sphere.vertices[0].pos.to_array();
        let [ia, ib, ic] = sphere.indices[0];
        let on_edge = (0.5 * (sphere.vertices[ia].pos + sphere.vertices[ib].pos)).to_array();
        let on_face = ((sphere.vertices[ia].pos + sphere.vertices[ib].pos + sphere.vertices[ic].pos) / 3.0).to_array();
        let pts = [[0.0, 0.0, 0.0], [2.5, 0.0, 0.0], [0.0, 0.4, 0.0], on_vert, on_edge, on_face];
        let wn = mesh_signed_distance3_points_par(&sphere, &pts, SdfSignMode::WindingNumber, 2).expect("wn");
        let pn = mesh_signed_distance3_points_par(&sphere, &pts, SdfSignMode::Pseudonormal, 2).expect("pn");
        assert!((wn[0] + 1.0).abs() < 0.03);
        assert!((wn[1] - 1.5).abs() < 0.03);
        assert!(wn[2] < -0.5);
        for i in 0..3 {
            assert!((wn[i] - pn[i]).abs() < 1e-9);
        }
        for i in 3..6 {
            assert_eq!(wn[i], 0.0);
            assert!(wn[i].is_sign_positive());
            assert_eq!(pn[i], 0.0);
            assert!(pn[i].is_sign_positive());
        }
    }

    #[test]
    fn sdf3_self_intersecting_watertight_and_open_mesh_contracts() {
        // Two overlapping closed spheres merged into one mesh (watertight locally, self-intersecting globally).
        let s1 =
            TriMesh3D::sphere(SphereSpec { center: DVec3::new(-0.4, 0.0, 0.0), radius: 0.7, u_segs: 16, v_segs: 10 });
        let s2 =
            TriMesh3D::sphere(SphereSpec { center: DVec3::new(0.4, 0.0, 0.0), radius: 0.7, u_segs: 16, v_segs: 10 });
        let mut combined = s1.clone();
        let base = combined.vertices.len();
        combined.vertices.extend(s2.vertices);
        combined.indices.extend(s2.indices.iter().map(|&[a, b, c]| [a + base, b + base, c + base]));
        combined.topology = crate::TopologyMap::Identity;
        // Origin lies strictly inside BOTH spheres (winding number = 2 >= 0.5 => negative).
        let d = mesh_signed_distance3_points_par(
            &combined,
            &[[0.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
            SdfSignMode::WindingNumber,
            2,
        )
        .expect("self-intersecting winding");
        assert!(d[0] < 0.0, "overlap interior must remain negative under WindingNumber");
        assert!(d[1] > 1.0, "exterior must remain positive");

        // Open mesh (drop one triangle) must fail Pseudonormal with OPEN_MESH_SDF, succeed with WindingNumber.
        let mut open = s1;
        open.indices.pop();
        open.topology = crate::TopologyMap::Identity;
        let err =
            mesh_signed_distance3_points_par(&open, &[[0.0, 0.0, 0.0]], SdfSignMode::Pseudonormal, 1).unwrap_err();
        assert_eq!(err.code, "OPEN_MESH_SDF");
        let ok = mesh_signed_distance3_points_par(&open, &[[0.0, 0.0, 0.0]], SdfSignMode::WindingNumber, 1)
            .expect("open wn");
        assert!(ok[0] < 0.0);
    }

    #[test]
    fn sdf3_grid_roundtrips_into_field3_cross_genus_morph() {
        let sphere = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 0.75, u_segs: 20, v_segs: 12 });
        let spec = Field3Spec { nx: 16, ny: 16, nz: 16, min: [-1.1, -1.1, -1.1], max: [1.1, 1.1, 1.1] };
        let seq = mesh_signed_distance3_grid_par(&sphere, spec, SdfSignMode::WindingNumber, 1).expect("seq grid");
        let par = mesh_signed_distance3_grid_par(&sphere, spec, SdfSignMode::WindingNumber, 4).expect("par grid");
        assert_eq!(seq.len(), par.len());
        for (a, b) in seq.iter().zip(&par) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
        let mut bytes = Vec::with_capacity(seq.len() * 8);
        for v in seq {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let rebuilt = mesh_from_field3_par(spec, 0.0, FieldBoundaryMode::Open, &bytes, 2).expect("rebuilt");
        assert!(is_watertight_mesh(&rebuilt));
    }
}
