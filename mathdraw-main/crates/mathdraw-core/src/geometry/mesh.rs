use crate::geometry::edge::EdgeTable;
use crate::geometry::topology::{validate_mesh, MeshValidationError, TopologyMap};
use crate::surface::{
    AffinePlacement, ChartDomain, ChartError, FaceSource, GridSurface, RetainedDomain, SurfaceId, SurfaceInstance,
    SurfaceKind, TransformError,
};
use crate::tolerance::{angular, parametric, scalar, WorldTolerance};
use std::f64::consts::PI;
use std::sync::Arc;

use glam::{DMat4, DQuat, DVec2, DVec3};
use parry3d_f64::bounding_volume::Aabb;
use parry3d_f64::math::Point;
use parry3d_f64::query::visitors::BoundingVolumeIntersectionsVisitor;
use parry3d_f64::shape::TriMesh as ParryTriMesh;

use crate::types::PeriodicRange;

#[derive(Clone, Copy, Debug)]
pub struct MeshVertex {
    pub pos: DVec3,
    pub normal: DVec3,
    pub uv: DVec2,
}

#[derive(Clone, Debug)]
pub struct TriMesh3D {
    /// Per-face source edges (bits AB, BC, CA); absent for unstructured geometry.
    pub grid_edges: Option<Vec<u8>>,
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<[usize; 3]>,
    pub vertex_colors: Option<Vec<[f32; 3]>>,
    /// Distinct mathematical surface instances referenced by `face_sources`.
    pub surfaces: Vec<Arc<SurfaceInstance>>,
    /// Optional per-face provenance aligned with `indices`, indexing `surfaces`.
    pub face_sources: Option<Vec<FaceSource>>,
    /// Explicit mapping from attribute vertices to dense topological vertex IDs.
    pub topology: TopologyMap,
    /// Optional sparse table of explicit geometric edge semantics.
    pub edges: Option<EdgeTable>,
}

#[derive(Clone, Copy, Debug)]
pub struct CylinderSpec {
    pub center: DVec3,
    pub radius: f64,
    pub z_min: f64,
    pub z_max: f64,
    pub u_segs: usize,
    pub v_segs: usize,
    pub capped: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct SphereSpec {
    pub center: DVec3,
    pub radius: f64,
    pub u_segs: usize,
    pub v_segs: usize,
}

/// Grid specification for a general parametric surface S(u, v) -> (x, y, z).
#[derive(Clone, Debug)]
pub struct ParamSurfaceGrid {
    pub u_count: usize,
    pub v_count: usize,
    pub u_range: (f64, f64),
    pub v_range: (f64, f64),
    pub points: Vec<[f64; 3]>,
    pub normals: Vec<[f64; 3]>,
    pub u_periodic: bool,
    pub v_periodic: bool,
}

pub(crate) fn append_cap(
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<[usize; 3]>,
    spec: CylinderSpec,
    u_segs: usize,
    z_local: f64,
    is_top: bool,
) {
    let normal = if is_top { DVec3::Z } else { -DVec3::Z };
    let center_idx = vertices.len();
    vertices.push(MeshVertex {
        pos: DVec3::new(spec.center.x, spec.center.y, spec.center.z + z_local),
        normal,
        uv: DVec2::new(0.0, z_local),
    });

    let ring_start = vertices.len();
    for iu in 0..u_segs {
        let u = -PI + (iu as f64 / u_segs as f64) * (2.0 * PI);
        let (su, cu) = u.sin_cos();
        vertices.push(MeshVertex {
            pos: DVec3::new(
                spec.center.x + spec.radius * cu,
                spec.center.y + spec.radius * su,
                spec.center.z + z_local,
            ),
            normal,
            uv: DVec2::new(u, z_local),
        });
    }

    for iu in 0..u_segs {
        let next = (iu + 1) % u_segs;
        let tri = if is_top {
            [center_idx, ring_start + iu, ring_start + next]
        } else {
            [center_idx, ring_start + next, ring_start + iu]
        };
        indices.push(tri);
    }
}

fn append_sphere_grid(
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<[usize; 3]>,
    spec: SphereSpec,
    u_segs: usize,
    v_segs: usize,
) {
    for iv in 0..=v_segs {
        let phi = (iv as f64 / v_segs as f64) * PI;
        let (sp, cp) = phi.sin_cos();
        for iu in 0..=u_segs {
            let theta = -PI + (iu as f64 / u_segs as f64) * (2.0 * PI);
            let (st, ct) = theta.sin_cos();
            let n = DVec3::new(sp * ct, sp * st, cp);
            vertices.push(MeshVertex { pos: spec.center + n * spec.radius, normal: n, uv: DVec2::new(theta, phi) });
        }
    }

    let stride = u_segs + 1;
    for iv in 0..v_segs {
        for iu in 0..u_segs {
            let a = iv * stride + iu;
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            if iv > 0 {
                indices.push([a, c, b]);
            }
            if iv + 1 < v_segs {
                indices.push([b, c, d]);
            }
        }
    }
}

/// Detects whether all grid points lie on a single plane and share a constant normal.
pub fn detect_planar_grid(points: &[[f64; 3]], normals: &[[f64; 3]]) -> bool {
    if points.len() < 3 || normals.len() != points.len() {
        return false;
    }
    let p0 = DVec3::from_array(points[0]);
    let n0 = DVec3::from_array(normals[0]).normalize_or_zero();
    if n0.length_squared() < 0.5 {
        return false;
    }
    for (p, n) in points.iter().zip(normals.iter()) {
        let pv = DVec3::from_array(*p);
        let nv = DVec3::from_array(*n).normalize_or_zero();
        if (pv - p0).dot(n0).abs() > WorldTolerance::PLANE_COPLANAR_EPS {
            return false;
        }
        if nv.dot(n0) < angular::PLANAR_NORMAL_COS_MIN {
            return false;
        }
    }
    true
}

fn grid_neighbors(i: usize, n: usize, periodic: bool) -> (usize, usize) {
    if periodic && n > 3 && (i == 0 || i == n - 1) {
        (n - 2, 1)
    } else {
        (i.saturating_sub(1), (i + 1).min(n - 1))
    }
}

fn compute_grid_normals(grid: &ParamSurfaceGrid) -> Vec<[f64; 3]> {
    let (u_count, v_count, points) = (grid.u_count, grid.v_count, &grid.points);
    let mut normals = Vec::with_capacity(points.len());
    for iv in 0..v_count {
        let (iv0, iv1) = grid_neighbors(iv, v_count, grid.v_periodic);
        for iu in 0..u_count {
            let (iu0, iu1) = grid_neighbors(iu, u_count, grid.u_periodic);
            let du = DVec3::from_array(points[iv * u_count + iu1]) - DVec3::from_array(points[iv * u_count + iu0]);
            let dv = DVec3::from_array(points[iv1 * u_count + iu]) - DVec3::from_array(points[iv0 * u_count + iu]);
            let n = du.cross(dv).normalize_or_zero();
            let fallback = if n.length_squared() < angular::DIRECTION_LEN_SQ_MIN { DVec3::Z } else { n };
            normals.push(fallback.to_array());
        }
    }
    normals
}

fn has_area(a: DVec3, b: DVec3, c: DVec3) -> bool {
    let (u, v) = (b - a, c - a);
    let scale = u.length_squared().max(v.length_squared());
    u.cross(v).length_squared() > (scale * f64::EPSILON).powi(2)
}

pub(crate) fn append_cell(vertices: &[MeshVertex], indices: &mut Vec<[usize; 3]>, [a, b, c, d]: [usize; 4]) {
    for [i, j, k] in [[a, b, d], [a, d, c]] {
        if has_area(vertices[i].pos, vertices[j].pos, vertices[k].pos) {
            indices.push([i, j, k]);
        }
    }
}

pub(crate) fn triangulate_param_grid(u_count: usize, v_count: usize, vertices: &[MeshVertex]) -> Vec<[usize; 3]> {
    let mut indices = Vec::with_capacity((u_count - 1) * (v_count - 1) * 2);
    for iv in 0..(v_count - 1) {
        for iu in 0..(u_count - 1) {
            let a = iv * u_count + iu;
            let b = a + 1;
            let c = a + u_count;
            let d = c + 1;
            append_cell(vertices, &mut indices, [a, b, c, d]);
        }
    }
    indices
}

pub(crate) fn grid_masks(indices: &[[usize; 3]], stride: usize) -> Vec<u8> {
    indices
        .iter()
        .map(|&[a, b, c]| {
            let axis = |i: usize, j: usize| u8::from(i / stride == j / stride || i % stride == j % stride);
            axis(a, b) | (axis(b, c) << 1) | (axis(c, a) << 2)
        })
        .collect()
}

pub(crate) fn reverse_mask(mask: u8) -> u8 {
    mask.reverse_bits() >> 5
}

fn collapse_pole_row(
    vertices: &mut [MeshVertex],
    topo: &mut [u32],
    u_count: usize,
    iv: usize,
    eps_sq: f64,
    next: &mut u32,
) {
    let p0 = vertices[iv * u_count].pos;
    if !(1..u_count).all(|iu| vertices[iv * u_count + iu].pos.distance_squared(p0) <= eps_sq) {
        return;
    }
    let tid = *next;
    *next += 1;
    for iu in 0..u_count {
        vertices[iv * u_count + iu].pos = p0;
        topo[iv * u_count + iu] = tid;
    }
}

fn collapse_pole_col(
    vertices: &mut [MeshVertex],
    topo: &mut [u32],
    u_count: usize,
    v_count: usize,
    iu: usize,
    eps_sq: f64,
    next: &mut u32,
) {
    let p0 = vertices[iu].pos;
    if !(1..v_count).all(|iv| vertices[iv * u_count + iu].pos.distance_squared(p0) <= eps_sq) {
        return;
    }
    let tid = *next;
    *next += 1;
    for iv in 0..v_count {
        vertices[iv * u_count + iu].pos = p0;
        topo[iv * u_count + iu] = tid;
    }
}

fn build_param_grid_topology(
    vertices: &mut [MeshVertex],
    u_count: usize,
    v_count: usize,
    u_periodic: bool,
    v_periodic: bool,
) -> TopologyMap {
    if !u_periodic && !v_periodic {
        return TopologyMap::Identity;
    }
    let scale = vertices.iter().fold((DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY)), |(mn, mx), v| {
        (mn.min(v.pos), mx.max(v.pos))
    });
    let eps = WorldTolerance::from_scale(
        (scale.1 - scale.0).length().max(WorldTolerance::SCALE_FLOOR),
        &crate::TuningSpec::default(),
    )
    .weld_eps;
    let eps_sq = eps * eps;
    let u_closed = u_periodic
        && (0..v_count)
            .all(|iv| vertices[iv * u_count].pos.distance_squared(vertices[iv * u_count + u_count - 1].pos) <= eps_sq);
    let v_closed = v_periodic
        && (0..u_count)
            .all(|iu| vertices[iu].pos.distance_squared(vertices[(v_count - 1) * u_count + iu].pos) <= eps_sq);
    if !u_closed && !v_closed {
        return TopologyMap::Identity;
    }
    let mut topo = vec![u32::MAX; vertices.len()];
    let mut next_id = 0u32;
    if u_closed && !v_closed {
        collapse_pole_row(vertices, &mut topo, u_count, 0, eps_sq, &mut next_id);
        collapse_pole_row(vertices, &mut topo, u_count, v_count - 1, eps_sq, &mut next_id);
    }
    if v_closed && !u_closed {
        collapse_pole_col(vertices, &mut topo, u_count, v_count, 0, eps_sq, &mut next_id);
        collapse_pole_col(vertices, &mut topo, u_count, v_count, u_count - 1, eps_sq, &mut next_id);
    }
    for iv in 0..v_count {
        let rv = if v_closed && iv + 1 == v_count { 0 } else { iv };
        for iu in 0..u_count {
            let idx = iv * u_count + iu;
            if topo[idx] != u32::MAX {
                continue;
            }
            let ru = if u_closed && iu + 1 == u_count { 0 } else { iu };
            let canon = rv * u_count + ru;
            if topo[canon] == u32::MAX {
                topo[canon] = next_id;
                next_id += 1;
            }
            topo[idx] = topo[canon];
            vertices[idx].pos = vertices[canon].pos;
        }
    }
    TopologyMap::Indexed(topo)
}

impl TriMesh3D {
    pub fn new() -> Self {
        Self {
            grid_edges: None,
            vertices: Vec::new(),
            indices: Vec::new(),
            vertex_colors: None,
            surfaces: Vec::new(),
            face_sources: None,
            topology: TopologyMap::Identity,
            edges: None,
        }
    }

    /// Returns the topological vertex ID for attribute vertex `vertex`.
    #[inline]
    pub fn topo_of(&self, vertex: usize) -> Option<u32> {
        self.vertices.get(vertex)?;
        self.topology.topo_of(vertex).filter(|&v| (v as usize) < self.vertices.len())
    }

    #[inline]
    pub(crate) fn topology_id(&self, vertex: usize) -> u32 {
        self.topology.topo_of(vertex).expect("validated attribute vertex must have a topology ID")
    }

    /// Validates structural, attribute, and topological invariants of this mesh.
    pub fn validate(&self) -> Result<usize, MeshValidationError> {
        validate_mesh(self)
    }

    /// Resolves the mathematical surface instance backing face `tri_idx`.
    pub fn face_surface(&self, tri_idx: usize) -> Option<&Arc<SurfaceInstance>> {
        let fs = self.face_sources.as_ref()?.get(tri_idx)?;
        self.surfaces.get(fs.surface as usize)
    }

    pub fn face_surface_id(&self, tri_idx: usize) -> Option<SurfaceId> {
        self.face_surface(tri_idx).map(|s| s.id)
    }

    pub fn face_kind(&self, tri_idx: usize) -> SurfaceKind {
        self.face_surface(tri_idx).map_or(SurfaceKind::Discrete, |s| s.kind())
    }

    /// Returns the unique chart-capable surface instance referenced by active faces,
    /// without rejecting unresolved non-planar trim domains.
    pub fn primary_chart_raw(&self) -> Result<&Arc<SurfaceInstance>, ChartError> {
        let mut chosen: Option<(usize, &Arc<SurfaceInstance>)> = None;
        if let Some(provs) = self.face_sources.as_ref() {
            if provs.len() != self.indices.len() {
                return Err(ChartError::InvalidMesh("face_sources length mismatch"));
            }
            let mut seen = vec![false; self.surfaces.len()];
            for fs in provs {
                let idx = fs.surface as usize;
                if idx >= self.surfaces.len() {
                    return Err(ChartError::InvalidMesh("face_sources surface index out of bounds"));
                }
                if seen[idx] {
                    continue;
                }
                seen[idx] = true;
                let surf = &self.surfaces[idx];
                if !surf.has_chart() {
                    continue;
                }
                if chosen.is_some() {
                    return Err(ChartError::AmbiguousSurfaceChart);
                }
                chosen = Some((idx, surf));
            }
        } else {
            for (idx, surf) in self.surfaces.iter().enumerate() {
                if !surf.has_chart() {
                    continue;
                }
                if chosen.is_some() {
                    return Err(ChartError::AmbiguousSurfaceChart);
                }
                chosen = Some((idx, surf));
            }
        }
        chosen.map(|(_, s)| s).ok_or(ChartError::NoSurfaceChart)
    }

    /// Returns the unique chart-capable surface instance with a verified retained domain.
    pub fn primary_chart(&self) -> Result<&Arc<SurfaceInstance>, ChartError> {
        let surf = self.primary_chart_raw()?;
        if surf.retained_domain() == RetainedDomain::UnresolvedTrim {
            return Err(ChartError::UnresolvedTrimDomain);
        }
        Ok(surf)
    }

    pub fn surface_ids(&self) -> Vec<SurfaceId> {
        self.surfaces.iter().map(|s| s.id).collect()
    }

    pub fn add_surface(&mut self, surf: Arc<SurfaceInstance>) -> u32 {
        let idx = self.surfaces.len() as u32;
        self.surfaces.push(surf);
        idx
    }

    pub fn estimated_surface_bytes(&self) -> usize {
        let mut seen_surf = std::collections::HashSet::new();
        let mut seen_geom = std::collections::HashSet::new();
        let mut surf_bytes = 0usize;
        for s in &self.surfaces {
            if !seen_surf.insert(Arc::as_ptr(s) as usize) {
                continue;
            }
            let clip_bytes = s.chart.as_ref().map_or(0, |c| c.clip_planes.len() * std::mem::size_of::<[f64; 4]>());
            surf_bytes += std::mem::size_of::<SurfaceInstance>() + clip_bytes;
            if seen_geom.insert(Arc::as_ptr(&s.geometry) as usize) {
                surf_bytes += s.geometry.estimated_bytes();
            }
        }
        surf_bytes + self.estimated_own_metadata_bytes()
    }

    /// Own non-shared metadata bytes (face sources, topology map, edge table).
    pub fn estimated_own_metadata_bytes(&self) -> usize {
        let fs_bytes = self.face_sources.as_ref().map_or(0, |v| v.len() * std::mem::size_of::<FaceSource>());
        let topo_bytes = self.topology.estimated_bytes();
        let edge_bytes = self.edges.as_ref().map_or(0, EdgeTable::estimated_bytes);
        fs_bytes + topo_bytes + edge_bytes
    }

    /// Deduplicated `(allocation_key, estimated_bytes)` entries for shared `Arc` surface & geometry allocations.
    /// Keys are valid while `self` (and its `Arc`s) remain alive in the cache.
    pub fn shared_surface_allocs(&self) -> Vec<(usize, usize)> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for s in &self.surfaces {
            let s_key = Arc::as_ptr(s) as usize;
            if seen.insert(s_key) {
                let clip_bytes = s.chart.as_ref().map_or(0, |c| c.clip_planes.len() * std::mem::size_of::<[f64; 4]>());
                out.push((s_key, std::mem::size_of::<SurfaceInstance>() + clip_bytes));
            }
            let g_key = Arc::as_ptr(&s.geometry) as usize;
            if seen.insert(g_key) {
                out.push((g_key, s.geometry.estimated_bytes()));
            }
        }
        out
    }

    /// Generates a parametric cylinder with analytic lateral Frustum and planar cap sources.
    pub fn cylinder(spec: CylinderSpec) -> Self {
        crate::geometry::rotation::frustum(spec, spec.radius)
    }

    /// Generates a parametric sphere with exact outward unit normals and analytic Sphere source.
    pub fn sphere(spec: SphereSpec) -> Self {
        let u_segs = spec.u_segs.max(12);
        let v_segs = spec.v_segs.max(8);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        append_sphere_grid(&mut vertices, &mut indices, spec, u_segs, v_segs);
        let surf = SurfaceInstance::sphere(spec.center, spec.radius);
        let face_sources = vec![FaceSource { surface: 0, flipped: false }; indices.len()];
        let stride = u_segs + 1;
        let mut topo = vec![0u32; vertices.len()];
        let north_id = 0u32;
        let mut next_id = 1u32;
        for iv in 1..v_segs {
            let row_start = next_id;
            for iu in 0..u_segs {
                topo[iv * stride + iu] = next_id;
                next_id += 1;
            }
            topo[iv * stride + u_segs] = row_start;
        }
        let south_id = next_id;
        for iu in 0..=u_segs {
            topo[iu] = north_id;
            topo[v_segs * stride + iu] = south_id;
        }
        Self {
            grid_edges: Some(grid_masks(&indices, stride)),
            vertices,
            indices,
            vertex_colors: None,
            surfaces: vec![surf],
            face_sources: Some(face_sources),
            topology: TopologyMap::Indexed(topo),
            edges: None,
        }
    }

    /// Builds a parametric surface mesh from a (u_count x v_count) grid with shared GridSurface.
    pub fn from_param_grid(grid: ParamSurfaceGrid) -> Self {
        if grid.u_count < 2
            || grid.v_count < 2
            || grid.u_count.checked_mul(grid.v_count) != Some(grid.points.len())
            || !grid.points.iter().flatten().all(|x| x.is_finite())
        {
            return Self::new();
        }
        let normals = if grid.normals.len() == grid.points.len() { grid.normals } else { compute_grid_normals(&grid) };
        let is_planar = detect_planar_grid(&grid.points, &normals);

        let mut vertices = Vec::with_capacity(grid.points.len());
        for iv in 0..grid.v_count {
            let tv = iv as f64 / (grid.v_count - 1) as f64;
            let v = grid.v_range.0 + tv * (grid.v_range.1 - grid.v_range.0);
            for iu in 0..grid.u_count {
                let tu = iu as f64 / (grid.u_count - 1) as f64;
                let u = grid.u_range.0 + tu * (grid.u_range.1 - grid.u_range.0);
                let idx = iv * grid.u_count + iu;
                vertices.push(MeshVertex {
                    pos: DVec3::from_array(grid.points[idx]),
                    normal: DVec3::from_array(normals[idx]).normalize_or_zero(),
                    uv: DVec2::new(u, v),
                });
            }
        }

        let indices = triangulate_param_grid(grid.u_count, grid.v_count, &vertices);

        // Repair degenerate zero-length analytical normals (e.g. polar apex r == 0)
        // by averaging non-degenerate incident face normals.
        let mut pole_accum: Vec<DVec3> = vec![DVec3::ZERO; vertices.len()];
        let mut has_zero = false;
        for v in &vertices {
            if v.normal.length_squared() < angular::DIRECTION_LEN_SQ_MIN {
                has_zero = true;
                break;
            }
        }
        if has_zero {
            for &[i0, i1, i2] in &indices {
                let fnrm = (vertices[i1].pos - vertices[i0].pos)
                    .cross(vertices[i2].pos - vertices[i0].pos)
                    .normalize_or_zero();
                if fnrm.length_squared() > 0.25 {
                    pole_accum[i0] += fnrm;
                    pole_accum[i1] += fnrm;
                    pole_accum[i2] += fnrm;
                }
            }
            for (v, acc) in vertices.iter_mut().zip(pole_accum) {
                if v.normal.length_squared() < angular::DIRECTION_LEN_SQ_MIN
                    && acc.length_squared() > angular::DIRECTION_LEN_SQ_MIN
                {
                    v.normal = acc.normalize();
                }
            }
        }

        let grid_surf = Arc::new(GridSurface::new(
            grid.u_count,
            grid.v_count,
            grid.u_range,
            grid.v_range,
            grid.points,
            normals,
            is_planar,
        ));
        let chart = ChartDomain {
            ring_axis: None,
            u_periodic: grid.u_periodic.then_some(PeriodicRange { min: grid.u_range.0, max: grid.u_range.1 }),
            v_periodic: grid.v_periodic.then_some(PeriodicRange { min: grid.v_range.0, max: grid.v_range.1 }),
            clip_planes: Vec::new(),
            has_nonplanar_cut: false,
        };
        let surf = SurfaceInstance::sampled_grid(grid_surf, chart);
        let face_sources = vec![FaceSource { surface: 0, flipped: false }; indices.len()];

        let topology =
            build_param_grid_topology(&mut vertices, grid.u_count, grid.v_count, grid.u_periodic, grid.v_periodic);
        Self {
            grid_edges: Some(grid_masks(&indices, grid.u_count)),
            vertices,
            indices,
            vertex_colors: None,
            surfaces: vec![surf],
            face_sources: Some(face_sources),
            topology,
            edges: None,
        }
    }

    /// Applies a validated 4x4 affine transform, transforming normals by inverse-transpose
    /// and flipping triangle winding when determinant is negative.
    pub fn transform_affine(&self, mat: DMat4) -> Result<Self, TransformError> {
        let placement = AffinePlacement::from_mat4(mat)?;
        self.validate().map_err(TransformError::InvalidMesh)?;
        let mirrored = placement.is_mirrored();

        let mut support_map = std::collections::HashMap::new();
        let mut surfaces = Vec::with_capacity(self.surfaces.len());
        for s in &self.surfaces {
            let sup = *support_map.entry(s.support_id).or_insert_with(crate::surface::fresh_surface_id);
            surfaces.push(s.with_transform_with_support(placement.mat, sup)?);
        }

        if surfaces.is_empty() {
            surfaces.push(SurfaceInstance::discrete().with_transform(placement.mat)?);
        }
        let vertices = self
            .vertices
            .iter()
            .map(|v| MeshVertex {
                pos: placement.to_world_point(v.pos),
                normal: placement.to_world_normal(v.normal),
                uv: v.uv,
            })
            .collect::<Vec<_>>();
        if vertices.iter().any(|v| !v.pos.is_finite() || !v.normal.is_finite() || !v.uv.is_finite()) {
            return Err(TransformError::NonFinite);
        }

        let indices =
            if mirrored { self.indices.iter().map(|&[a, b, c]| [a, c, b]).collect() } else { self.indices.clone() };
        let edges = self.edges.as_ref().and_then(|e| e.remap(0, &support_map));

        Ok(Self {
            vertices,
            indices,
            grid_edges: self.grid_edges.as_ref().map(|masks| {
                if mirrored {
                    masks.iter().copied().map(reverse_mask).collect()
                } else {
                    masks.clone()
                }
            }),
            vertex_colors: self.vertex_colors.clone(),
            surfaces,
            face_sources: self.face_sources.clone(),
            topology: self.topology.clone(),
            edges,
        })
    }

    pub fn translate(&self, delta: DVec3) -> Result<Self, TransformError> {
        self.transform_affine(DMat4::from_translation(delta))
    }

    pub fn rotate_quat(&self, q: DQuat) -> Result<Self, TransformError> {
        if !q.is_finite() {
            return Err(TransformError::NonFinite);
        }
        if !q.length_squared().is_finite() || q.length_squared() == 0. {
            return Err(TransformError::SingularOrIllConditioned);
        }
        self.transform_affine(DMat4::from_quat(q.normalize()))
    }

    pub fn scale(&self, factor: DVec3) -> Result<Self, TransformError> {
        self.transform_affine(DMat4::from_scale(factor))
    }

    /// Computes the world-space axis-aligned bounding box (min, max) of this mesh.
    pub fn bounding_box(&self) -> ([f64; 3], [f64; 3]) {
        if self.vertices.is_empty() {
            return ([0.0; 3], [0.0; 3]);
        }
        let mut mn = DVec3::splat(f64::INFINITY);
        let mut mx = DVec3::splat(f64::NEG_INFINITY);
        for v in &self.vertices {
            mn = mn.min(v.pos);
            mx = mx.max(v.pos);
        }
        (mn.to_array(), mx.to_array())
    }

    /// Updates topological vertex positions (and optional per-topological-vertex or per-corner RGB colors)
    /// while reusing existing triangulation, topology mapping, and edge tables without rebuilding topology.
    pub fn with_updated_vertices(
        &self,
        topo_positions: &[DVec3],
        colors: Option<&[[f32; 3]]>,
    ) -> Result<Self, (&'static str, String)> {
        let topo_count = self.topology.topo_count(self.vertices.len());
        if topo_positions.len() != topo_count {
            return Err((
                "VERTEX_COUNT_MISMATCH",
                format!("expected {topo_count} topological vertices, got {}", topo_positions.len()),
            ));
        }
        if topo_positions.iter().any(|p| !p.is_finite()) {
            return Err(("NON_FINITE_GEOMETRY", "non-finite vertex position in mesh update".to_string()));
        }
        let vertex_colors = resolve_updated_colors(self, topo_count, colors)?;
        let mut vertices = self.vertices.clone();
        for (idx, v) in vertices.iter_mut().enumerate() {
            let tid = self.topology.topo_of(idx).unwrap_or(0) as usize;
            v.pos = topo_positions[tid];
            v.normal = DVec3::ZERO;
        }
        recompute_mesh_normals(&mut vertices, &self.indices, &self.vertices);
        Ok(Self {
            grid_edges: self.grid_edges.clone(),
            vertices,
            indices: self.indices.clone(),
            vertex_colors,
            surfaces: Vec::new(),
            face_sources: None,
            topology: self.topology.clone(),
            edges: self.edges.clone(),
        })
    }

    /// Assigns per-vertex RGB colors by mapping scalar values through a perceptual colormap.
    pub fn with_scalar_colormap(&self, scalars: &[f64], palette: crate::solids::Colormap) -> Self {
        self.with_scalar_colormap_range(scalars, None, palette)
    }

    /// Assigns per-vertex RGB colors with an optional fixed scalar range `(v_min, v_max)`.
    pub fn with_scalar_colormap_range(
        &self,
        scalars: &[f64],
        range: Option<(f64, f64)>,
        palette: crate::solids::Colormap,
    ) -> Self {
        let mut out = self.clone();
        if scalars.len() != self.vertices.len() || scalars.is_empty() {
            return out;
        }
        let (s_min, s_max) = if let Some((lo, hi)) = range {
            (lo, hi)
        } else {
            let mut mn = f64::INFINITY;
            let mut mx = f64::NEG_INFINITY;
            for &s in scalars {
                if s.is_finite() {
                    mn = mn.min(s);
                    mx = mx.max(s);
                }
            }
            (mn, mx)
        };
        let span = (s_max - s_min).max(scalar::COLORMAP_RANGE_MIN);
        let vcs: Vec<[f32; 3]> =
            scalars.iter().map(|&s| crate::solids::eval_colormap(palette, (s - s_min) / span)).collect();
        out.vertex_colors = Some(vcs);
        out
    }

    /// Assigns explicit per-vertex RGB colors [0..1] for native PDF Type 4 Gouraud shading.
    pub fn with_vertex_colors(&self, colors: Vec<[f32; 3]>) -> Self {
        let mut out = self.clone();
        if colors.len() == self.vertices.len() {
            out.vertex_colors = Some(colors);
        }
        out
    }
}

impl Default for TriMesh3D {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn intersect_seg_tri(a: DVec3, d: DVec3, v0: DVec3, v1: DVec3, v2: DVec3) -> Option<f64> {
    let e1 = v1 - v0;
    let e2 = v2 - v0;
    let h = d.cross(e2);
    let det = e1.dot(h);
    if det.abs() <= f64::EPSILON * 32. * e1.length() * h.length() {
        return None;
    }
    let inv_det = 1.0 / det;
    let s = a - v0;
    let u = inv_det * s.dot(h);
    if u < -parametric::BARY_EPS || u > 1.0 + parametric::BARY_EPS {
        return None;
    }
    let q = s.cross(e1);
    let v = inv_det * d.dot(q);
    if v < -parametric::BARY_EPS || u + v > 1.0 + parametric::BARY_EPS {
        return None;
    }
    let t = inv_det * e2.dot(q);
    (-parametric::BARY_EPS..=1.0 + parametric::BARY_EPS).contains(&t).then(|| t.clamp(0.0, 1.0))
}

/// Computes exact 3D intersection points between a 3D polyline curve and a triangle mesh
/// using a parry3d-f64 BVH, returning hits deduplicated and ordered along the curve.
pub fn intersect_curve_surface(curve: &[DVec3], mesh: &TriMesh3D) -> Vec<DVec3> {
    if curve.len() < 2 || mesh.vertices.is_empty() || mesh.indices.is_empty() {
        return Vec::new();
    }
    let pts: Vec<Point<f64>> = mesh.vertices.iter().map(|v| Point::new(v.pos.x, v.pos.y, v.pos.z)).collect();
    let tris: Vec<[u32; 3]> = mesh.indices.iter().map(|&[a, b, c]| [a as u32, b as u32, c as u32]).collect();
    let bvh = ParryTriMesh::new(pts, tris);

    let mut hits: Vec<DVec3> = Vec::new();
    for seg in curve.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let d = b - a;
        if d.length_squared() == 0. {
            continue;
        }
        let eps = DVec3::splat(64. * f64::EPSILON * (a.length() + b.length() + d.length()));
        let mn = a.min(b) - eps;
        let mx = a.max(b) + eps;
        let query_aabb = Aabb::new(Point::new(mn.x, mn.y, mn.z), Point::new(mx.x, mx.y, mx.z));
        let mut cands = Vec::new();
        let mut visitor = BoundingVolumeIntersectionsVisitor::new(&query_aabb, |idx: &u32| {
            cands.push(*idx as usize);
            true
        });
        bvh.qbvh().traverse_depth_first(&mut visitor);

        let mut seg_hits: Vec<(f64, DVec3)> = Vec::new();
        for idx in cands {
            let [i0, i1, i2] = mesh.indices[idx];
            if let Some(t) =
                intersect_seg_tri(a, d, mesh.vertices[i0].pos, mesh.vertices[i1].pos, mesh.vertices[i2].pos)
            {
                seg_hits.push((t, a + d * t));
            }
        }
        seg_hits.sort_by(|x, y| x.0.total_cmp(&y.0));
        for (_, hit) in seg_hits {
            if hits
                .last()
                .is_none_or(|&prev| prev.distance(hit) > 64. * f64::EPSILON * (a.length() + b.length() + d.length()))
            {
                hits.push(hit);
            }
        }
    }
    hits
}

fn resolve_updated_colors(
    mesh: &TriMesh3D,
    topo_count: usize,
    colors: Option<&[[f32; 3]]>,
) -> Result<Option<Vec<[f32; 3]>>, (&'static str, String)> {
    let Some(cols) = colors else {
        return Ok(mesh.vertex_colors.clone());
    };
    if cols.iter().any(|c| !c[0].is_finite() || !c[1].is_finite() || !c[2].is_finite()) {
        return Err(("NON_FINITE_GEOMETRY", "non-finite vertex color in mesh update".to_string()));
    }
    if cols.len() == mesh.vertices.len() {
        return Ok(Some(cols.to_vec()));
    }
    if cols.len() == topo_count {
        let expanded = (0..mesh.vertices.len()).map(|i| cols[mesh.topology.topo_of(i).unwrap_or(0) as usize]).collect();
        return Ok(Some(expanded));
    }
    Err((
        "VERTEX_COLOR_LENGTH_MISMATCH",
        format!("expected {topo_count} (topo) or {} (corner) vertex colors, got {}", mesh.vertices.len(), cols.len()),
    ))
}

fn recompute_mesh_normals(vertices: &mut [MeshVertex], indices: &[[usize; 3]], fallback: &[MeshVertex]) {
    for &[i0, i1, i2] in indices {
        let n = (vertices[i1].pos - vertices[i0].pos).cross(vertices[i2].pos - vertices[i0].pos);
        if n.is_finite() {
            vertices[i0].normal += n;
            vertices[i1].normal += n;
            vertices[i2].normal += n;
        }
    }
    for (v, orig) in vertices.iter_mut().zip(fallback.iter()) {
        if v.normal.length_squared() >= angular::DIRECTION_LEN_SQ_MIN {
            v.normal = v.normal.normalize();
        } else {
            v.normal = orig.normal;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intersect_curve_surface_hits_sphere_twice() {
        let sphere = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.0, u_segs: 48, v_segs: 32 });
        let line = vec![DVec3::new(-2.0, 0.0, 0.0), DVec3::new(2.0, 0.0, 0.0)];
        let hits = intersect_curve_surface(&line, &sphere);
        assert_eq!(hits.len(), 2);
        assert!((hits[0].x + 1.0).abs() < 0.02);
        assert!((hits[1].x - 1.0).abs() < 0.02);
    }

    #[test]
    fn planar_grid_enables_planar_fast_path() {
        let grid = ParamSurfaceGrid {
            u_count: 2,
            v_count: 2,
            u_range: (0.0, 2.0),
            v_range: (0.0, 1.0),
            points: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 1.0, 0.0], [2.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            u_periodic: false,
            v_periodic: false,
        };
        let mesh = TriMesh3D::from_param_grid(grid);
        assert!(mesh.primary_chart().unwrap().is_planar());
    }

    #[test]
    fn with_updated_vertices_preserves_polyhedron_order_and_recomputes_normals() {
        let verts = vec![
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(1.0, 1.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(0.0, 0.0, 1.0),
            DVec3::new(1.0, 0.0, 1.0),
            DVec3::new(1.0, 1.0, 1.0),
            DVec3::new(0.0, 1.0, 1.0),
        ];
        let faces = vec![
            vec![0, 3, 2, 1],
            vec![4, 5, 6, 7],
            vec![0, 1, 5, 4],
            vec![2, 3, 7, 6],
            vec![0, 4, 7, 3],
            vec![1, 2, 6, 5],
        ];
        let base = crate::build_polyhedron(&verts, &faces).expect("cube");
        let shifted: Vec<DVec3> = verts.iter().map(|&p| DVec3::new(p.x * 2.0, p.y * 3.0, p.z + 1.0)).collect();
        let topo_cols: Vec<[f32; 3]> = (0..8).map(|i| [i as f32 / 8.0, 0.5, 1.0]).collect();
        let updated = base.with_updated_vertices(&shifted, Some(&topo_cols)).expect("update topo");
        let rebuilt = crate::build_polyhedron(&shifted, &faces).expect("rebuilt");
        assert_eq!(updated.vertices.len(), rebuilt.vertices.len());
        assert_eq!(updated.indices, rebuilt.indices);
        for (a, b) in updated.vertices.iter().zip(rebuilt.vertices.iter()) {
            assert!((a.pos - b.pos).length() < 1e-12);
            assert!((a.normal - b.normal).length() < 1e-12);
        }
        assert_eq!(updated.vertex_colors.as_ref().unwrap().len(), 24);
        let corner_cols = vec![[0.2, 0.4, 0.6]; 24];
        let updated_corner = base.with_updated_vertices(&shifted, Some(&corner_cols)).expect("update corner");
        assert_eq!(updated_corner.vertex_colors.as_ref().unwrap().len(), 24);
        assert_eq!(base.with_updated_vertices(&shifted[..7], None).unwrap_err().0, "VERTEX_COUNT_MISMATCH");
        assert_eq!(
            base.with_updated_vertices(&shifted, Some(&topo_cols[..3])).unwrap_err().0,
            "VERTEX_COLOR_LENGTH_MISMATCH"
        );
    }
}
