use crate::geometry::mesh::{MeshVertex, TriMesh3D};
use crate::geometry::tolerance::WorldTolerance;
use crate::geometry::topology::TopologyMap;
use crate::primitives::expr::{NumericFunction, NumericWorkspace, ScalarFunction};
use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const MAX_FIELD3_SAMPLES: usize = 16_777_216;
pub const MAX_FIELD3_BYTES: usize = MAX_FIELD3_SAMPLES * 8;
pub const MAX_FIELD3_TRIS: usize = 4_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Field3Spec {
    pub nx: usize,
    pub ny: usize,
    pub nz: usize,
    pub min: [f64; 3],
    pub max: [f64; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FieldBoundaryMode {
    /// Extract only the interior isosurface `f(p) = level`.
    /// Open when the isosurface intersects the box boundary; naturally watertight if `f > level` on all 6 faces.
    Open,
    /// Extract the closed sublevel set `{p in Box : f(p) <= level}` by capping all 6 box faces with
    /// shared-diagonal 2D marching triangles so the output is watertight for boolean operations.
    CapBox,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field3Error {
    pub code: &'static str,
    pub message: String,
}

impl Field3Error {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl fmt::Display for Field3Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for Field3Error {}

type VKey = (usize, usize);

pub fn validate_field3_spec(spec: Field3Spec, level: f64) -> Result<usize, Field3Error> {
    if spec.nx < 2 || spec.ny < 2 || spec.nz < 2 {
        return Err(Field3Error::new("INVALID_FIELD", "field3 requires at least 2x2x2 grid samples"));
    }
    if !level.is_finite()
        || !spec.min.iter().all(|v| v.is_finite())
        || !spec.max.iter().all(|v| v.is_finite())
        || spec.max[0] <= spec.min[0]
        || spec.max[1] <= spec.min[1]
        || spec.max[2] <= spec.min[2]
    {
        return Err(Field3Error::new("INVALID_FIELD", "invalid field3 bounds or level"));
    }
    let count = spec
        .nx
        .checked_mul(spec.ny)
        .and_then(|v| v.checked_mul(spec.nz))
        .ok_or_else(|| Field3Error::new("FIELD_BUDGET_EXCEEDED", "field3 sample count overflow"))?;
    if count > MAX_FIELD3_SAMPLES {
        return Err(Field3Error::new(
            "FIELD_BUDGET_EXCEEDED",
            format!("field3 sample count {count} exceeds limit {MAX_FIELD3_SAMPLES} (128 MiB)"),
        ));
    }
    Ok(count)
}

#[inline]
pub(crate) fn grid_point(spec: Field3Spec, ix: usize, iy: usize, iz: usize) -> DVec3 {
    let tx = ix as f64 / (spec.nx - 1) as f64;
    let ty = iy as f64 / (spec.ny - 1) as f64;
    let tz = iz as f64 / (spec.nz - 1) as f64;
    DVec3::new(
        spec.min[0] + (spec.max[0] - spec.min[0]) * tx,
        spec.min[1] + (spec.max[1] - spec.min[1]) * ty,
        spec.min[2] + (spec.max[2] - spec.min[2]) * tz,
    )
}

#[inline]
fn grid_point_linear(spec: Field3Spec, idx: usize) -> DVec3 {
    let ix = idx % spec.nx;
    let rem = idx / spec.nx;
    let iy = rem % spec.ny;
    let iz = rem / spec.ny;
    grid_point(spec, ix, iy, iz)
}

#[inline]
fn edge_key(vals: &[f64], a: usize, b: usize) -> VKey {
    if vals[a] == 0.0 {
        (a, a)
    } else if vals[b] == 0.0 {
        (b, b)
    } else {
        (a.min(b), a.max(b))
    }
}

#[inline]
fn key_position(spec: Field3Spec, vals: &[f64], key: VKey) -> DVec3 {
    let (a, b) = key;
    if a == b {
        return grid_point_linear(spec, a);
    }
    let va = vals[a];
    let vb = vals[b];
    let denom = va - vb;
    let t = if denom.abs() > 0.0 { (va / denom).clamp(0.0, 1.0) } else { 0.5 };
    grid_point_linear(spec, a).lerp(grid_point_linear(spec, b), t)
}

type Triangle = [VKey; 3];

// A count pass is only necessary when the worst case could exceed the limit.
// Use the same emission and degeneracy tests as the output pass. Count locally
// in small batches so dense inputs do not contend on every triangle.
struct Triangles<'a> {
    budget: Option<&'a AtomicUsize>,
    count: usize,
    pending: usize,
    data: Vec<Triangle>,
}

impl<'a> Triangles<'a> {
    fn new(budget: Option<&'a AtomicUsize>, capacity: usize) -> Self {
        Self { budget, count: 0, pending: 0, data: Vec::with_capacity(capacity) }
    }

    #[inline]
    fn push(&mut self, tri: Triangle) {
        if self.budget.is_some() {
            self.pending += 1;
        } else {
            self.data.push(tri);
        }
    }

    #[inline]
    fn check_batch(&mut self) -> Result<(), Field3Error> {
        if self.pending >= 256 {
            self.check_budget()?;
        }
        Ok(())
    }

    fn check_budget(&mut self) -> Result<(), Field3Error> {
        if let Some(remaining) = self.budget {
            let n = std::mem::take(&mut self.pending);
            remaining
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_sub(n))
                .map_err(|_| Field3Error::new("MESH_BUDGET_EXCEEDED", "isosurface triangle count exceeds limit"))?;
            self.count += n;
        }
        Ok(())
    }
}

fn push_oriented_tri(spec: Field3Spec, vals: &[f64], a: VKey, b: VKey, c: VKey, outward: DVec3, out: &mut Triangles) {
    if a == b || b == c || c == a {
        return;
    }
    let pa = key_position(spec, vals, a);
    let pb = key_position(spec, vals, b);
    let pc = key_position(spec, vals, c);
    let n = (pb - pa).cross(pc - pa);
    if n.length_squared() <= WorldTolerance::FIELD3_DEGEN_CROSS_SQ_MIN {
        return;
    }
    out.push(if n.dot(outward) >= 0.0 { [a, b, c] } else { [a, c, b] });
}

fn emit_tetra(spec: Field3Spec, vals: &[f64], corners: [usize; 4], out: &mut Triangles) {
    let mut ids = corners;
    ids.sort_unstable_by_key(|&i| vals[i] >= 0.0);
    let neg = ids.iter().take_while(|&&i| vals[i] < 0.0).count();
    if neg == 0 || neg == 4 {
        return;
    }
    let [a, b, c, d] = ids;
    let outward = grid_point_linear(spec, d) - grid_point_linear(spec, a);
    let ad = edge_key(vals, a, d);
    if neg == 2 {
        let ac = edge_key(vals, a, c);
        let bc = edge_key(vals, b, c);
        let bd = edge_key(vals, b, d);
        push_oriented_tri(spec, vals, ac, ad, bd, outward, out);
        push_oriented_tri(spec, vals, ac, bd, bc, outward, out);
        return;
    }
    let (x, y) = if neg == 1 {
        (edge_key(vals, a, b), edge_key(vals, a, c))
    } else {
        (edge_key(vals, b, d), edge_key(vals, c, d))
    };
    push_oriented_tri(spec, vals, ad, x, y, outward, out);
}

fn emit_cap_tri(spec: Field3Spec, vals: &[f64], tri: [usize; 3], out_n: DVec3, out: &mut Triangles) {
    let mut ids = tri;
    ids.sort_unstable_by_key(|&i| vals[i] >= 0.0);
    let neg = ids.iter().take_while(|&&i| vals[i] < 0.0).count();
    if neg == 0 {
        return;
    }
    let [a, b, c] = ids;
    if neg == 3 {
        push_oriented_tri(spec, vals, (a, a), (b, b), (c, c), out_n, out);
    } else if neg == 1 {
        let ab = edge_key(vals, a, b);
        let ac = edge_key(vals, a, c);
        push_oriented_tri(spec, vals, (a, a), ab, ac, out_n, out);
    } else {
        let ac = edge_key(vals, a, c);
        let bc = edge_key(vals, b, c);
        push_oriented_tri(spec, vals, (a, a), (b, b), bc, out_n, out);
        push_oriented_tri(spec, vals, (a, a), bc, ac, out_n, out);
    }
}

fn emit_voxel_tets(spec: Field3Spec, vals: &[f64], s: usize, sx: usize, sy: usize, sz: usize, tris: &mut Triangles) {
    let e = s + sx + sy + sz;
    for (a, b) in [(sx, sy), (sy, sx), (sx, sz), (sz, sx), (sy, sz), (sz, sy)] {
        emit_tetra(spec, vals, [s, s + a, s + a + b, e], tris);
    }
}

fn extract_z_slice_range(
    spec: Field3Spec,
    vals: &[f64],
    z_start: usize,
    z_end: usize,
    tris: &mut Triangles,
) -> Result<(), Field3Error> {
    let (sx, sy, sz) = (1, spec.nx, spec.nx * spec.ny);
    for iz in z_start..z_end {
        for iy in 0..(spec.ny - 1) {
            let row_base = iy * sy + iz * sz;
            for ix in 0..(spec.nx - 1) {
                tris.check_batch()?;
                emit_voxel_tets(spec, vals, row_base + ix, sx, sy, sz, tris);
            }
        }
    }
    tris.check_budget()
}

fn extract_box_caps(spec: Field3Spec, vals: &[f64], tris: &mut Triangles) -> Result<(), Field3Error> {
    let (nx, ny, nz) = (spec.nx, spec.ny, spec.nz);
    let (sx, sy, sz) = (1usize, nx, nx * ny);
    // Z faces (iz = 0 -> -Z, iz = nz-1 -> +Z), diagonal (0,0)-(1,1)
    for (iz, out_n) in [(0, -DVec3::Z), (nz - 1, DVec3::Z)] {
        for iy in 0..(ny - 1) {
            for ix in 0..(nx - 1) {
                tris.check_batch()?;
                let s = ix + iy * sy + iz * sz;
                emit_cap_tri(spec, vals, [s, s + sx, s + sx + sy], out_n, tris);
                emit_cap_tri(spec, vals, [s, s + sx + sy, s + sy], out_n, tris);
            }
        }
    }
    // Y faces (iy = 0 -> -Y, iy = ny-1 -> +Y), diagonal (0,0)-(1,1)
    for (iy, out_n) in [(0, -DVec3::Y), (ny - 1, DVec3::Y)] {
        for iz in 0..(nz - 1) {
            for ix in 0..(nx - 1) {
                tris.check_batch()?;
                let s = ix + iy * sy + iz * sz;
                emit_cap_tri(spec, vals, [s, s + sx, s + sx + sz], out_n, tris);
                emit_cap_tri(spec, vals, [s, s + sx + sz, s + sz], out_n, tris);
            }
        }
    }
    // X faces (ix = 0 -> -X, ix = nx-1 -> +X), diagonal (0,0)-(1,1)
    for (ix, out_n) in [(0, -DVec3::X), (nx - 1, DVec3::X)] {
        for iz in 0..(nz - 1) {
            for iy in 0..(ny - 1) {
                tris.check_batch()?;
                let s = ix + iy * sy + iz * sz;
                emit_cap_tri(spec, vals, [s, s + sy, s + sy + sz], out_n, tris);
                emit_cap_tri(spec, vals, [s, s + sy + sz, s + sz], out_n, tris);
            }
        }
    }
    tris.check_budget()
}

fn finite_diff_gradient(spec: Field3Spec, vals: &[f64], idx: usize) -> DVec3 {
    let (nx, ny, nz) = (spec.nx, spec.ny, spec.nz);
    let ix = idx % nx;
    let rem = idx / nx;
    let iy = rem % ny;
    let iz = rem / ny;
    let dx = (spec.max[0] - spec.min[0]) / (nx - 1) as f64;
    let dy = (spec.max[1] - spec.min[1]) / (ny - 1) as f64;
    let dz = (spec.max[2] - spec.min[2]) / (nz - 1) as f64;
    let gx = {
        let lo = ix.saturating_sub(1);
        let hi = (ix + 1).min(nx - 1);
        (vals[hi + nx * (iy + ny * iz)] - vals[lo + nx * (iy + ny * iz)]) / ((hi - lo) as f64 * dx)
    };
    let gy = {
        let lo = iy.saturating_sub(1);
        let hi = (iy + 1).min(ny - 1);
        (vals[ix + nx * (hi + ny * iz)] - vals[ix + nx * (lo + ny * iz)]) / ((hi - lo) as f64 * dy)
    };
    let gz = {
        let lo = iz.saturating_sub(1);
        let hi = (iz + 1).min(nz - 1);
        (vals[ix + nx * (iy + ny * hi)] - vals[ix + nx * (iy + ny * lo)]) / ((hi - lo) as f64 * dz)
    };
    DVec3::new(gx, gy, gz)
}

fn assemble_mesh_from_tris(
    spec: Field3Spec,
    vals: &[f64],
    parts: Vec<Vec<Triangle>>,
    implicit: Option<(&NumericFunction, f64, u8)>,
) -> Result<TriMesh3D, Field3Error> {
    let total = parts.iter().map(Vec::len).sum::<usize>();
    if total == 0 {
        return Err(Field3Error::new("EMPTY_ISOSURFACE", "scalar field does not cross the requested level"));
    }
    debug_assert!(total <= MAX_FIELD3_TRIS);
    let step = DVec3::new(
        (spec.max[0] - spec.min[0]) / (spec.nx - 1) as f64,
        (spec.max[1] - spec.min[1]) / (spec.ny - 1) as f64,
        (spec.max[2] - spec.min[2]) / (spec.nz - 1) as f64,
    )
    .length();
    let mut ws = implicit.map(|(f, _, _)| NumericWorkspace::for_function(f));
    let mut map: HashMap<VKey, usize> = HashMap::with_capacity(total);
    let mut vertices: Vec<MeshVertex> = Vec::with_capacity(total);
    let mut linear_pos: Vec<DVec3> = Vec::with_capacity(total);
    let mut indices: Vec<[usize; 3]> = Vec::with_capacity(total);
    for [ka, kb, kc] in parts.into_iter().flatten() {
        let tri = [ka, kb, kc].map(|key| {
            *map.entry(key).or_insert_with(|| {
                let lin = key_position(spec, vals, key);
                let (pos, normal) = resolve_vertex(spec, vals, key, lin, implicit, ws.as_mut(), step);
                let id = vertices.len();
                linear_pos.push(lin);
                vertices.push(MeshVertex { pos, normal, uv: DVec2::ZERO });
                id
            })
        });
        indices.push(tri);
    }
    if let (Some((func, _, steps)), Some(ws)) = (implicit, ws.as_mut()) {
        if steps > 0 {
            revert_flipped_projections(&mut vertices, &linear_pos, &indices, func, ws);
        }
    }
    patch_zero_normals(&mut vertices, &indices);
    Ok(TriMesh3D {
        vertices,
        indices,
        edges: None,
        grid_edges: None,
        topology: TopologyMap::Identity,
        surfaces: Vec::new(),
        face_sources: None,
        vertex_colors: None,
    })
}

fn decode_index(spec: Field3Spec, idx: usize) -> (usize, usize, usize) {
    let xy = spec.nx * spec.ny;
    let iz = idx / xy;
    let rem = idx % xy;
    (rem % spec.nx, rem / spec.nx, iz)
}

fn boundary_free_axes(spec: Field3Spec, (a, b): VKey) -> [bool; 3] {
    let (ax, ay, az) = decode_index(spec, a);
    let (bx, by, bz) = decode_index(spec, b);
    let pinned = |i: usize, j: usize, n: usize| (i == 0 && j == 0) || (i + 1 == n && j + 1 == n);
    [!pinned(ax, bx, spec.nx), !pinned(ay, by, spec.ny), !pinned(az, bz, spec.nz)]
}

fn in_bounds(spec: Field3Spec, p: DVec3) -> bool {
    p.x >= spec.min[0]
        && p.x <= spec.max[0]
        && p.y >= spec.min[1]
        && p.y <= spec.max[1]
        && p.z >= spec.min[2]
        && p.z <= spec.max[2]
}

fn damped_in_bounds(spec: Field3Spec, pos: DVec3, mut delta: DVec3) -> Option<DVec3> {
    for _ in 0..3 {
        let next = pos - delta;
        if in_bounds(spec, next) {
            return Some(next);
        }
        delta *= 0.5;
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn project_implicit_vertex(
    spec: Field3Spec,
    mut pos: DVec3,
    free: [bool; 3],
    func: &NumericFunction,
    level: f64,
    steps: u8,
    ws: &mut NumericWorkspace,
    max_step: f64,
) -> (DVec3, DVec3) {
    let mut grad = DVec3::ZERO;
    let mut g = [0.0_f64; 3];
    let can_move = free[0] || free[1] || free[2];
    for _ in 0..if can_move { steps.min(4) } else { 0 } {
        let Ok(v) = func.eval_value_and_grad_with(&[pos.x, pos.y, pos.z], ws, &mut g) else {
            break;
        };
        let gv = DVec3::new(g[0], g[1], g[2]);
        grad = gv;
        let gp = DVec3::new(
            if free[0] { gv.x } else { 0.0 },
            if free[1] { gv.y } else { 0.0 },
            if free[2] { gv.z } else { 0.0 },
        );
        let g2 = gp.length_squared();
        if g2 <= WorldTolerance::FIELD3_GRAD_LEN_SQ_MIN {
            break;
        }
        let delta = gp * ((v - level) / g2);
        if !delta.is_finite() || delta.length() > max_step {
            break;
        }
        let Some(next) = damped_in_bounds(spec, pos, delta) else {
            break;
        };
        pos = next;
    }
    if func.eval_value_and_grad_with(&[pos.x, pos.y, pos.z], ws, &mut g).is_ok() {
        grad = DVec3::new(g[0], g[1], g[2]);
    }
    (pos, grad.normalize_or_zero())
}

fn mark_flipped_vertices(
    vertices: &[MeshVertex],
    linear_pos: &[DVec3],
    indices: &[[usize; 3]],
    reverted: &[bool],
) -> Vec<usize> {
    let mut bad = vec![false; vertices.len()];
    for &[a, b, c] in indices {
        let n_lin = (linear_pos[b] - linear_pos[a]).cross(linear_pos[c] - linear_pos[a]);
        let lin2 = n_lin.length_squared();
        if lin2 <= 0.0 {
            continue;
        }
        let n_cur = (vertices[b].pos - vertices[a].pos).cross(vertices[c].pos - vertices[a].pos);
        if n_cur.length_squared() <= WorldTolerance::FIELD3_PROJ_AREA_SQ_RATIO_MIN * lin2 || n_cur.dot(n_lin) <= 0.0 {
            for id in [a, b, c] {
                bad[id] |= !reverted[id] && vertices[id].pos != linear_pos[id];
            }
        }
    }
    bad.into_iter().enumerate().filter_map(|(id, is_bad)| is_bad.then_some(id)).collect()
}

fn revert_flipped_projections(
    vertices: &mut [MeshVertex],
    linear_pos: &[DVec3],
    indices: &[[usize; 3]],
    func: &NumericFunction,
    ws: &mut NumericWorkspace,
) {
    let mut reverted = vec![false; vertices.len()];
    let mut g = [0.0_f64; 3];
    for _ in 0..2 {
        let to_revert = mark_flipped_vertices(vertices, linear_pos, indices, &reverted);
        if to_revert.is_empty() {
            break;
        }
        for id in to_revert {
            let p = linear_pos[id];
            vertices[id].pos = p;
            if func.eval_value_and_grad_with(&[p.x, p.y, p.z], ws, &mut g).is_ok() {
                vertices[id].normal = DVec3::new(g[0], g[1], g[2]).normalize_or_zero();
            }
            reverted[id] = true;
        }
    }
}

fn resolve_vertex(
    spec: Field3Spec,
    vals: &[f64],
    key: VKey,
    pos: DVec3,
    implicit: Option<(&NumericFunction, f64, u8)>,
    ws: Option<&mut NumericWorkspace>,
    max_step: f64,
) -> (DVec3, DVec3) {
    if let (Some((func, level, steps)), Some(ws)) = (implicit, ws) {
        let free = boundary_free_axes(spec, key);
        return project_implicit_vertex(spec, pos, free, func, level, steps, ws, max_step);
    }
    let (a, b) = key;
    let normal = if a == b {
        finite_diff_gradient(spec, vals, a).normalize_or_zero()
    } else {
        let va = vals[a];
        let vb = vals[b];
        let t = if (va - vb).abs() > 0.0 { (va / (va - vb)).clamp(0.0, 1.0) } else { 0.5 };
        finite_diff_gradient(spec, vals, a).lerp(finite_diff_gradient(spec, vals, b), t).normalize_or_zero()
    };
    (pos, normal)
}

fn patch_zero_normals(vertices: &mut [MeshVertex], indices: &[[usize; 3]]) {
    let mut accum = vec![DVec3::ZERO; vertices.len()];
    for &[a, b, c] in indices {
        let n = (vertices[b].pos - vertices[a].pos).cross(vertices[c].pos - vertices[a].pos);
        accum[a] += n;
        accum[b] += n;
        accum[c] += n;
    }
    for (v, n) in vertices.iter_mut().zip(accum) {
        if v.normal.length_squared() < WorldTolerance::FIELD3_NORMAL_LEN_SQ_MIN {
            let fallback = n.normalize_or_zero();
            v.normal = if fallback.length_squared() > 0.0 { fallback } else { DVec3::Z };
        }
    }
}

struct Extraction<'a> {
    spec: Field3Spec,
    vals: &'a [f64],
    boundary: FieldBoundaryMode,
    workers: usize,
}

impl Extraction<'_> {
    fn run<'a>(
        &self,
        budget: Option<&'a AtomicUsize>,
        capacities: &[usize],
    ) -> Result<Vec<Triangles<'a>>, Field3Error> {
        let end = self.spec.nz - 1;
        let chunk = end.div_ceil(self.workers);
        let slice = |i: usize| -> Result<Triangles<'a>, Field3Error> {
            let mut tris = Triangles::new(budget, capacities[i]);
            let start = i * chunk;
            extract_z_slice_range(self.spec, self.vals, start, (start + chunk).min(end), &mut tris)?;
            Ok(tris)
        };
        let mut parts = if self.workers == 1 {
            vec![slice(0)?]
        } else {
            std::thread::scope(|scope| {
                let handles: Vec<_> = (0..end.div_ceil(chunk)).map(|i| scope.spawn(move || slice(i))).collect();
                handles
                    .into_iter()
                    .map(|h| h.join().expect("field3 worker panicked"))
                    .collect::<Result<Vec<_>, Field3Error>>()
            })?
        };
        if self.boundary == FieldBoundaryMode::CapBox {
            let mut caps = Triangles::new(budget, capacities[parts.len()]);
            extract_box_caps(self.spec, self.vals, &mut caps)?;
            parts.push(caps);
        }
        Ok(parts)
    }

    fn extract(&self, limit: usize) -> Result<Vec<Vec<Triangle>>, Field3Error> {
        let [x, y, z] = [self.spec.nx - 1, self.spec.ny - 1, self.spec.nz - 1];
        // Six tetrahedra per voxel, two triangles per tetrahedron. Each pair
        // of opposite box faces contributes at most eight triangles per cell.
        let caps = if self.boundary == FieldBoundaryMode::CapBox { 8 * (x * y + y * z + x * z) } else { 0 };
        let mut capacities = vec![0; self.workers + 1];
        if 12 * x * y * z + caps > limit {
            let remaining = AtomicUsize::new(limit);
            let counts = self.run(Some(&remaining), &capacities)?;
            for (capacity, part) in capacities.iter_mut().zip(counts) {
                *capacity = part.count;
            }
        }
        Ok(self.run(None, &capacities)?.into_iter().map(|part| part.data).collect())
    }
}

fn extract_all_tris_par(
    spec: Field3Spec,
    vals: &[f64],
    boundary: FieldBoundaryMode,
    max_threads: usize,
) -> Result<Vec<Vec<Triangle>>, Field3Error> {
    let workers = if spec.nz < 5 { 1 } else { max_threads.clamp(1, 32).min(spec.nz - 1) };
    Extraction { spec, vals, boundary, workers }.extract(MAX_FIELD3_TRIS)
}

fn compute_scaled_residuals(vals: &mut [f64], level: f64) {
    let scale = vals.iter().fold(level.abs(), |acc, &v| acc.max(v.abs()));
    if scale == 0.0 {
        return;
    }
    let s_level = level / scale;
    for v in vals.iter_mut() {
        let sv = *v / scale;
        let diff = sv - s_level;
        let local_tol = 8.0 * f64::EPSILON * sv.abs().max(s_level.abs());
        *v = if diff.abs() <= local_tol { 0.0 } else { diff };
    }
}

pub fn mesh_from_field3_par(
    spec: Field3Spec,
    level: f64,
    boundary: FieldBoundaryMode,
    values_le: &[u8],
    max_threads: usize,
) -> Result<TriMesh3D, Field3Error> {
    let count = validate_field3_spec(spec, level)?;
    let expected = count * 8;
    if values_le.len() != expected {
        return Err(Field3Error::new(
            "INVALID_FIELD",
            format!("field3 buffer length mismatch: expected {expected}, got {}", values_le.len()),
        ));
    }
    let mut vals: Vec<f64> = Vec::with_capacity(count);
    for &chunk in values_le.as_chunks::<8>().0 {
        let v = f64::from_le_bytes(chunk);
        if !v.is_finite() {
            return Err(Field3Error::new("NON_FINITE_GEOMETRY", "field3 contains non-finite scalar sample"));
        }
        vals.push(v);
    }
    compute_scaled_residuals(&mut vals, level);
    let raw_tris = extract_all_tris_par(spec, &vals, boundary, max_threads)?;
    assemble_mesh_from_tris(spec, &vals, raw_tris, None)
}

pub fn mesh_from_field3(
    spec: Field3Spec,
    level: f64,
    boundary: FieldBoundaryMode,
    values_le: &[u8],
) -> Result<TriMesh3D, Field3Error> {
    mesh_from_field3_par(spec, level, boundary, values_le, 1)
}

pub fn mesh_from_implicit_par(
    eq: &str,
    spec: Field3Spec,
    level: f64,
    boundary: FieldBoundaryMode,
    project_steps: u8,
    max_threads: usize,
) -> Result<TriMesh3D, Field3Error> {
    let count = validate_field3_spec(spec, level)?;
    let expr = ScalarFunction::parse_implicit_xyz(eq).map_err(|e| Field3Error::new("INVALID_EXPR", e))?;
    let func = expr.compile().map_err(|e| Field3Error::new("INVALID_EXPR", e.to_string()))?;
    let mut vals = sample_implicit_grid_par(&func, spec, count, max_threads)?;
    compute_scaled_residuals(&mut vals, level);
    let raw_tris = extract_all_tris_par(spec, &vals, boundary, max_threads)?;
    let imp = if boundary == FieldBoundaryMode::CapBox { None } else { Some((&func, level, project_steps)) };
    assemble_mesh_from_tris(spec, &vals, raw_tris, imp)
}

fn sample_implicit_grid_par(
    func: &NumericFunction,
    spec: Field3Spec,
    count: usize,
    max_threads: usize,
) -> Result<Vec<f64>, Field3Error> {
    let workers = max_threads.max(1).min(spec.nz).min(32);
    if workers <= 1 || spec.nz < 4 {
        return sample_implicit_slices(func, spec, 0, spec.nz);
    }
    let chunk = spec.nz.div_ceil(workers);
    let parts: Vec<Result<Vec<f64>, Field3Error>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..workers)
            .filter_map(|w| {
                let z0 = w * chunk;
                let z1 = (z0 + chunk).min(spec.nz);
                (z0 < z1).then(|| s.spawn(move || sample_implicit_slices(func, spec, z0, z1)))
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("implicit sampler panicked")).collect()
    });
    let mut vals = Vec::with_capacity(count);
    for p in parts {
        vals.extend(p?);
    }
    Ok(vals)
}

fn sample_implicit_plane(
    func: &NumericFunction,
    ws: &mut NumericWorkspace,
    spec: Field3Spec,
    iz: usize,
    out: &mut Vec<f64>,
) -> Result<(), Field3Error> {
    for iy in 0..spec.ny {
        for ix in 0..spec.nx {
            let p = grid_point(spec, ix, iy, iz);
            let v =
                func.eval_with(&[p.x, p.y, p.z], ws).map_err(|e| Field3Error::new("INVALID_EXPR", e.to_string()))?;
            if !v.is_finite() {
                return Err(Field3Error::new("NON_FINITE_GEOMETRY", "implicit expression evaluated non-finite"));
            }
            out.push(v);
        }
    }
    Ok(())
}

fn sample_implicit_slices(
    func: &NumericFunction,
    spec: Field3Spec,
    z0: usize,
    z1: usize,
) -> Result<Vec<f64>, Field3Error> {
    let mut ws = NumericWorkspace::for_function(func);
    let mut out = Vec::with_capacity(spec.nx * spec.ny * (z1 - z0));
    for iz in z0..z1 {
        sample_implicit_plane(func, &mut ws, spec, iz, &mut out)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::boolean::{boolean_meshes_checked, is_watertight_mesh, BoolOp, BoolSpec};

    fn pack_field(spec: Field3Spec, f: impl Fn(DVec3) -> f64) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(spec.nx * spec.ny * spec.nz * 8);
        for iz in 0..spec.nz {
            for iy in 0..spec.ny {
                for ix in 0..spec.nx {
                    bytes.extend_from_slice(&f(grid_point(spec, ix, iy, iz)).to_le_bytes());
                }
            }
        }
        bytes
    }

    #[test]
    fn field3_sphere_torus_watertight_and_par_deterministic() {
        let spec = Field3Spec { nx: 20, ny: 20, nz: 20, min: [-1.2, -1.2, -1.2], max: [1.2, 1.2, 1.2] };
        let sphere_bytes = pack_field(spec, |p| p.length() - 0.75);
        let seq = mesh_from_field3_par(spec, 0.0, FieldBoundaryMode::Open, &sphere_bytes, 1).expect("seq");
        let par = mesh_from_field3_par(spec, 0.0, FieldBoundaryMode::Open, &sphere_bytes, 4).expect("par");
        assert!(is_watertight_mesh(&seq));
        assert_eq!(seq.indices, par.indices);
        assert_eq!(seq.vertices.len(), par.vertices.len());
        for (a, b) in seq.vertices.iter().zip(&par.vertices) {
            assert_eq!(a.pos.to_array().map(f64::to_bits), b.pos.to_array().map(f64::to_bits));
            assert_eq!(a.normal.to_array().map(f64::to_bits), b.normal.to_array().map(f64::to_bits));
        }
        let torus = mesh_from_implicit_par(
            "(sqrt(x^2 + y^2) - 0.65)^2 + z^2 - 0.22^2",
            spec,
            0.0,
            FieldBoundaryMode::Open,
            2,
            4,
        )
        .expect("torus implicit");
        assert!(is_watertight_mesh(&torus));
    }

    #[test]
    fn cap_box_produces_watertight_boolean_ready_solid() {
        let spec = Field3Spec { nx: 16, ny: 16, nz: 16, min: [-0.6, -0.6, -0.6], max: [0.6, 0.6, 0.6] };
        // Sphere of radius 0.75 protrudes past all 6 faces of [-0.6, 0.6]^3.
        let bytes = pack_field(spec, |p| p.length() - 0.75);
        let open = mesh_from_field3_par(spec, 0.0, FieldBoundaryMode::Open, &bytes, 2).expect("open");
        assert!(!is_watertight_mesh(&open));
        let capped = mesh_from_field3_par(spec, 0.0, FieldBoundaryMode::CapBox, &bytes, 2).expect("capped");
        assert!(is_watertight_mesh(&capped));
        let sphere_b = TriMesh3D::sphere(crate::SphereSpec {
            center: DVec3::new(0.4, 0.0, 0.0),
            radius: 0.4,
            u_segs: 16,
            v_segs: 10,
        });
        let diff = boolean_meshes_checked(BoolSpec::default(), BoolOp::Difference, &capped, &sphere_b)
            .expect("capped field3 mesh must pass manifold boolean");
        assert!(is_watertight_mesh(&diff));
    }

    #[test]
    fn field3_budget_counts_only_emitted_triangles_across_workers_and_caps() {
        let spec = Field3Spec { nx: 5, ny: 5, nz: 7, min: [-1.; 3], max: [1.; 3] };
        for boundary in [FieldBoundaryMode::Open, FieldBoundaryMode::CapBox] {
            let vals: Vec<_> = (0..175).map(|i| grid_point_linear(spec, i).x).collect();
            let expected = Extraction { spec, vals: &vals, boundary, workers: 1 }.extract(MAX_FIELD3_TRIS).unwrap();
            let total = expected.iter().map(Vec::len).sum::<usize>();
            assert!(total > 0);
            for workers in [1, 4] {
                let job = Extraction { spec, vals: &vals, boundary, workers };
                assert_eq!(job.extract(total - 1).unwrap_err().code, "MESH_BUDGET_EXCEEDED");
                assert!(job.extract(total).unwrap().iter().flatten().eq(expected.iter().flatten()));
            }
        }
    }

    #[test]
    fn field3_stops_dense_count_pass_before_allocating_triangles() {
        let remaining = AtomicUsize::new(300);
        let mut out = Triangles::new(Some(&remaining), 0);
        let spec = Field3Spec { nx: 17, ny: 17, nz: 2, min: [-1.; 3], max: [1.; 3] };
        let vals: Vec<_> = (0..578).map(|i| if i % 2 == 0 { -1. } else { 1. }).collect();
        let err = extract_z_slice_range(spec, &vals, 0, 1, &mut out).unwrap_err();
        assert_eq!(err.code, "MESH_BUDGET_EXCEEDED");
        assert_eq!(out.data.capacity(), 0);
        assert!(out.count <= 300);
    }

    #[test]
    fn field3_rejects_oversized_budget_before_allocation() {
        let huge = Field3Spec { nx: 512, ny: 512, nz: 512, min: [-1.0; 3], max: [1.0; 3] };
        let err = validate_field3_spec(huge, 0.0).unwrap_err();
        assert_eq!(err.code, "FIELD_BUDGET_EXCEEDED");
    }

    #[test]
    fn field3_extreme_dynamic_range_and_outliers_do_not_overflow_or_erase_crossings() {
        let spec = Field3Spec { nx: 2, ny: 2, nz: 2, min: [0.0; 3], max: [1.0; 3] };
        let data = [-1.0e308_f64, 1.5e308_f64].repeat(4).into_iter().flat_map(f64::to_le_bytes).collect::<Vec<_>>();
        let mesh = mesh_from_field3(spec, 1.0e308, FieldBoundaryMode::Open, &data).expect("no overflow");
        assert_eq!(mesh.indices.len(), 8);
        for v in &mesh.vertices {
            assert!((v.pos.x - 0.8).abs() < 1.0e-12, "expected x=0.8, got {}", v.pos.x);
        }

        let s3 = Field3Spec { nx: 5, ny: 5, nz: 5, min: [-1.5; 3], max: [1.5; 3] };
        let corner = grid_point(s3, 0, 0, 0);
        let bytes = pack_field(s3, |p| if p == corner { 1.0e200 } else { p.length() - 0.8 });
        let sphere = mesh_from_field3(s3, 0.0, FieldBoundaryMode::Open, &bytes).expect("outlier safe");
        assert!(!sphere.indices.is_empty());
    }

    #[test]
    fn implicit_projection_stays_strictly_inside_clipping_box_with_low_residual() {
        let spec = Field3Spec { nx: 6, ny: 6, nz: 6, min: [0.0; 3], max: [1.0; 3] };
        let m0 = mesh_from_implicit_par("x^2+y^2+z^2-1.2", spec, 0.0, FieldBoundaryMode::Open, 0, 1).unwrap();
        let m4 = mesh_from_implicit_par("x^2+y^2+z^2-1.2", spec, 0.0, FieldBoundaryMode::Open, 4, 1).unwrap();
        assert_eq!(m0.indices.len(), m4.indices.len());
        let max_res =
            |m: &TriMesh3D| m.vertices.iter().map(|v| (v.pos.length_squared() - 1.2).abs()).fold(0.0_f64, f64::max);
        for v in &m4.vertices {
            assert!(in_bounds(spec, v.pos), "vertex escaped box: {:?}", v.pos);
        }
        assert!(max_res(&m4) < max_res(&m0) * 0.25, "expected residual drop: {} vs {}", max_res(&m4), max_res(&m0));
    }
}
