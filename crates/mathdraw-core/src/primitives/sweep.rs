use crate::tolerance::{angular, WorldTolerance};
use std::f64::consts::PI;

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::geometry::topology::TopologyMap;
use crate::mesh::{detect_planar_grid, MeshVertex, TriMesh3D};
use crate::surface::{ChartDomain, FaceSource, GridSurface, SurfaceInstance};
use crate::types::{PeriodicRange, RingAxis};
use std::sync::Arc;

/// 2D cross-section profile for RMF sweeping.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Profile2D {
    Closed { points: Vec<[f64; 2]> },
    Open { points: Vec<[f64; 2]> },
}

impl Profile2D {
    pub fn circle(radius: f64, segs: usize) -> Self {
        let n = segs.max(6);
        let points = (0..n)
            .map(|i| {
                let a = (i as f64 / n as f64) * 2.0 * PI;
                [radius * a.cos(), radius * a.sin()]
            })
            .collect();
        Self::Closed { points }
    }

    pub fn arc(radius: f64, start_rad: f64, end_rad: f64, segs: usize) -> Self {
        let n = segs.max(2);
        let points = (0..=n)
            .map(|i| {
                let a = start_rad + (i as f64 / n as f64) * (end_rad - start_rad);
                [radius * a.cos(), radius * a.sin()]
            })
            .collect();
        Self::Open { points }
    }
}

fn default_closure_eps() -> f64 {
    WorldTolerance::SWEEP_CLOSURE_EPS
}

fn default_sweep_cap() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct SweepSpec {
    #[serde(default = "default_sweep_cap")]
    pub sweep_cap: bool,
    #[serde(default)]
    pub closed_spine: Option<bool>,
    #[serde(default = "default_closure_eps")]
    pub closure_eps: f64,
}

impl Default for SweepSpec {
    fn default() -> Self {
        Self { sweep_cap: true, closed_spine: None, closure_eps: WorldTolerance::SWEEP_CLOSURE_EPS }
    }
}

/// Orthonormal Rotation-Minimizing Frame (RMF) at a spine sample.
#[derive(Clone, Copy, Debug)]
struct RmfFrame {
    pos: DVec3,
    tangent: DVec3,
    normal: DVec3,
    binormal: DVec3,
}

fn compute_tangents(spine: &[DVec3]) -> Vec<DVec3> {
    let n = spine.len();
    let mut tangents = Vec::with_capacity(n);
    for i in 0..n {
        let dir = if i == 0 {
            spine[1] - spine[0]
        } else if i + 1 == n {
            spine[n - 1] - spine[n - 2]
        } else {
            spine[i + 1] - spine[i - 1]
        };
        tangents.push(dir.normalize_or_zero());
    }
    tangents
}

/// Propagates a twist-free frame along `spine` via Double Reflection (Wang et al., 2008).
fn compute_rmf_frames(spine: &[DVec3], tangents: &[DVec3]) -> Vec<RmfFrame> {
    let t0 = tangents[0];
    let helper = if t0.z.abs() < 0.9 { DVec3::Z } else { DVec3::X };
    let n0 = t0.cross(helper).normalize_or_zero();
    let b0 = t0.cross(n0).normalize_or_zero();

    let mut frames = Vec::with_capacity(spine.len());
    frames.push(RmfFrame { pos: spine[0], tangent: t0, normal: n0, binormal: b0 });

    for i in 0..(spine.len() - 1) {
        let prev = frames[i];
        let v1 = spine[i + 1] - spine[i];
        let c1 = v1.length_squared().max(WorldTolerance::RMF_CHORD_LEN_SQ_MIN);
        let r_l = prev.normal - (2.0 / c1) * v1.dot(prev.normal) * v1;
        let t_l = prev.tangent - (2.0 / c1) * v1.dot(prev.tangent) * v1;

        let t_next = tangents[i + 1];
        let v2 = t_next - t_l;
        let c2 = v2.length_squared().max(angular::RMF_REFLECTION_LEN_SQ_MIN);
        let n_next = (r_l - (2.0 / c2) * v2.dot(r_l) * v2).normalize_or_zero();
        let b_next = t_next.cross(n_next).normalize_or_zero();

        frames.push(RmfFrame { pos: spine[i + 1], tangent: t_next, normal: n_next, binormal: b_next });
    }
    frames
}

fn profile_2d_normals(pts: &[DVec2], closed: bool) -> Vec<DVec2> {
    let m = pts.len();
    let mut normals = Vec::with_capacity(m);
    for j in 0..m {
        let tangent = if closed {
            pts[(j + 1) % m] - pts[(j + m - 1) % m]
        } else if j == 0 {
            pts[1] - pts[0]
        } else if j + 1 == m {
            pts[m - 1] - pts[m - 2]
        } else {
            pts[j + 1] - pts[j - 1]
        };
        // Outward normal for CCW 2D profile is (ty, -tx).
        normals.push(DVec2::new(tangent.y, -tangent.x).normalize_or_zero());
    }
    normals
}

fn append_sweep_cap(
    mesh: &mut TriMesh3D,
    topo: &mut Vec<u32>,
    ring_base: usize,
    frame: RmfFrame,
    prof_pts: &[DVec2],
    is_end: bool,
) {
    if prof_pts.len() < 3 {
        return;
    }
    let mut flat = Vec::with_capacity(prof_pts.len() * 2);
    for p in prof_pts {
        flat.push(p.x);
        flat.push(p.y);
    }
    let Ok(tri_idx) = earcutr::earcut(&flat, &[], 2) else {
        return;
    };

    let cap_normal = if is_end { frame.tangent } else { -frame.tangent };
    let base = mesh.vertices.len();
    for (j, p) in prof_pts.iter().enumerate() {
        let pos = mesh.vertices[ring_base + j].pos;
        mesh.vertices.push(MeshVertex { pos, normal: cap_normal, uv: *p });
        topo.push(topo[ring_base + j]);
    }

    for c in tri_idx.as_chunks::<3>().0 {
        let (i0, i1, i2) = (base + c[0], base + c[1], base + c[2]);
        let n = (mesh.vertices[i1].pos - mesh.vertices[i0].pos).cross(mesh.vertices[i2].pos - mesh.vertices[i0].pos);
        if n.dot(cap_normal) >= 0.0 {
            mesh.indices.push([i0, i1, i2]);
        } else {
            mesh.indices.push([i0, i2, i1]);
        }
    }
}

fn distribute_closure_twist(frames: &mut [RmfFrame]) {
    let n = frames.len();
    if n < 3 {
        return;
    }
    let n0 = frames[0].normal;
    let b0 = frames[0].binormal;
    let n_end = frames[n - 1].normal;
    let twist = n_end.dot(b0).atan2(n_end.dot(n0));
    if twist.abs() < angular::TWIST_ZERO_RAD {
        return;
    }
    for (i, f) in frames.iter_mut().enumerate() {
        let frac = i as f64 / (n - 1) as f64;
        let ang = -twist * frac;
        let (ca, sa) = (ang.cos(), ang.sin());
        let new_n = (f.normal * ca + f.binormal * sa).normalize_or_zero();
        let new_b = f.tangent.cross(new_n).normalize_or_zero();
        f.normal = new_n;
        f.binormal = new_b;
    }
}

struct SweepGridData {
    u_count: usize,
    v_count: usize,
    points: Vec<[f64; 3]>,
    normals: Vec<[f64; 3]>,
    ring_axis: Option<RingAxis>,
    u_periodic: Option<PeriodicRange>,
    v_periodic: Option<PeriodicRange>,
}

fn build_sweep_grid(
    frames: &[RmfFrame],
    prof_pts: &[DVec2],
    prof_norms: &[DVec2],
    closed_profile: bool,
    closed_spine: bool,
) -> SweepGridData {
    let u_count = if closed_profile { prof_pts.len() + 1 } else { prof_pts.len() };
    let v_count = frames.len();
    let mut points = Vec::with_capacity(u_count * v_count);
    let mut normals = Vec::with_capacity(u_count * v_count);

    for frame in frames {
        for j in 0..u_count {
            let idx = j % prof_pts.len();
            let p = prof_pts[idx];
            let n2 = prof_norms[idx];
            let pos = frame.pos + frame.normal * p.x + frame.binormal * p.y;
            let n = (frame.normal * n2.x + frame.binormal * n2.y).normalize_or_zero();
            points.push(pos.to_array());
            normals.push(n.to_array());
        }
    }

    SweepGridData {
        u_count,
        v_count,
        points,
        normals,
        ring_axis: None,
        u_periodic: closed_profile.then_some(PeriodicRange { min: 0.0, max: 1.0 }),
        v_periodic: closed_spine.then_some(PeriodicRange { min: 0.0, max: 1.0 }),
    }
}

// A straight profile carried around a circle can meet the rotation axis.
// Snap roundoff-equivalent endpoint positions in the mesh and the UV grid.
fn collapse_sweep_poles(
    mesh: &mut TriMesh3D,
    topo: &mut [u32],
    grid: &mut SweepGridData,
    frames: &[RmfFrame],
    m: usize,
) {
    let path: Vec<_> = frames.iter().map(|f| f.pos).collect();
    if !crate::geometry::rotation::circular(&path) {
        return;
    }
    let scale = path[0].distance(path[path.len() / 2]);
    let eps = scale * WorldTolerance::SWEEP_POLE_REL_EPS;
    for j in [0, m - 1] {
        let pos = mesh.vertices[j].pos;
        if mesh.vertices.iter().skip(j).step_by(m).any(|p| p.pos.distance(pos) > eps) {
            continue;
        }
        for p in grid.points.iter_mut().skip(j).step_by(m) {
            *p = pos.to_array();
        }
        let pole_tid = topo[j];
        for (idx, vertex) in mesh.vertices.iter_mut().enumerate().skip(j).step_by(m) {
            vertex.pos = pos;
            topo[idx] = pole_tid;
        }
        grid.ring_axis = Some(RingAxis::V);
    }
}

fn build_sweep_surface(
    frames: &[RmfFrame],
    prof_pts: &[DVec2],
    closed_profile: bool,
    closed_spine: bool,
    cap: bool,
) -> TriMesh3D {
    let m = prof_pts.len();
    let prof_norms = profile_2d_normals(prof_pts, closed_profile);
    let mut mesh = TriMesh3D::new();

    let ring_count = if closed_spine { frames.len() - 1 } else { frames.len() };
    for i in 0..ring_count {
        let frame = frames[i];
        let v_coord = i as f64 / (frames.len() - 1).max(1) as f64;
        for (j, p) in prof_pts.iter().enumerate() {
            let u_coord = j as f64 / (if closed_profile { m } else { m - 1 }).max(1) as f64;
            let pos = frame.pos + frame.normal * p.x + frame.binormal * p.y;
            let n2 = prof_norms[j];
            let normal = (frame.normal * n2.x + frame.binormal * n2.y).normalize_or_zero();
            mesh.vertices.push(MeshVertex { pos, normal, uv: DVec2::new(u_coord, v_coord) });
        }
    }

    let mut topo: Vec<u32> = (0..mesh.vertices.len() as u32).collect();
    let mut grid = build_sweep_grid(frames, prof_pts, &prof_norms, closed_profile, closed_spine);
    if closed_spine && !closed_profile {
        collapse_sweep_poles(&mut mesh, &mut topo, &mut grid, frames, m);
    }
    let seg_count = if closed_profile { m } else { m - 1 };
    let span_count = if closed_spine { ring_count } else { ring_count - 1 };
    for i in 0..span_count {
        let row0 = i * m;
        let row1 = ((i + 1) % ring_count) * m;
        for j in 0..seg_count {
            let j_next = (j + 1) % m;
            let (a, b, c, d) = (row0 + j, row0 + j_next, row1 + j, row1 + j_next);
            crate::mesh::append_cell(&mesh.vertices, &mut mesh.indices, [a, b, c, d]);
        }
    }

    let is_planar = detect_planar_grid(&grid.points, &grid.normals);
    let wall_surf = SurfaceInstance::sampled_grid(
        Arc::new(GridSurface::new(
            grid.u_count,
            grid.v_count,
            (0.0, 1.0),
            (0.0, 1.0),
            grid.points,
            grid.normals,
            is_planar,
        )),
        ChartDomain {
            ring_axis: grid.ring_axis,
            u_periodic: grid.u_periodic,
            v_periodic: grid.v_periodic,
            clip_planes: Vec::new(),
            has_nonplanar_cut: false,
        },
    );
    let mut surfaces = vec![wall_surf];
    let mut face_sources = vec![FaceSource { surface: 0, flipped: false }; mesh.indices.len()];

    let mut masks = crate::mesh::grid_masks(&mesh.indices, m);
    if closed_profile && cap && !closed_spine {
        append_sweep_cap(&mut mesh, &mut topo, 0, frames[0], prof_pts, false);
        let n0 = -frames[0].tangent;
        let c0 = surfaces.len() as u32;
        surfaces.push(SurfaceInstance::plane(n0, -n0.dot(frames[0].pos)));
        face_sources.resize(mesh.indices.len(), FaceSource { surface: c0, flipped: false });

        let last = frames[frames.len() - 1];
        append_sweep_cap(&mut mesh, &mut topo, (ring_count - 1) * m, last, prof_pts, true);
        let n1 = last.tangent;
        let c1 = surfaces.len() as u32;
        surfaces.push(SurfaceInstance::plane(n1, -n1.dot(last.pos)));
        face_sources.resize(mesh.indices.len(), FaceSource { surface: c1, flipped: false });
    }

    masks.resize(mesh.indices.len(), 0);
    mesh.grid_edges = Some(masks);
    mesh.surfaces = surfaces;
    mesh.face_sources = Some(face_sources);
    mesh.topology = TopologyMap::Indexed(topo);
    mesh
}

fn spine_tangents(spine: &[DVec3], supplied: &[DVec3], closed: bool) -> Vec<DVec3> {
    let mut directions = compute_tangents(spine);
    if closed {
        directions[0] = (spine[1] - spine[spine.len() - 2]).try_normalize().unwrap_or(directions[0]);
    }
    for (d, t) in directions.iter_mut().zip(supplied) {
        if let Some(unit) = t.try_normalize() {
            // A decreasing parameter range reverses the direction of travel.
            *d = if unit.dot(*d) < 0. { -unit } else { unit };
        }
    }
    if closed {
        let last = directions.len() - 1;
        directions[last] = directions[0];
    }
    directions
}

/// Sweeps a closed or open 2D profile along a 3D spine using a twist-free RMF.
pub fn sweep_profile(spine: &[DVec3], profile: &Profile2D, opts: SweepSpec) -> TriMesh3D {
    sweep_profile_with_tangents(spine, &[], profile, opts)
}

/// Uses one derivative per input point, falling back to chords for missing or degenerate samples.
pub fn sweep_profile_with_tangents(
    spine: &[DVec3],
    tangents: &[DVec3],
    profile: &Profile2D,
    opts: SweepSpec,
) -> TriMesh3D {
    let tangents = if tangents.len() == spine.len() { tangents } else { &[] };
    if spine.len() < 2 {
        return TriMesh3D::new();
    }
    let (raw_pts, closed_profile) = match profile {
        Profile2D::Closed { points } => (points.as_slice(), true),
        Profile2D::Open { points } => (points.as_slice(), false),
    };
    if raw_pts.len() < 2 {
        return TriMesh3D::new();
    }

    let prof_pts: Vec<DVec2> = raw_pts.iter().map(|p| DVec2::from_array(*p)).collect();
    let eps = opts.closure_eps.max(WorldTolerance::SWEEP_CLOSURE_MIN);
    let auto_closed = spine.len() >= 4 && spine[0].distance(*spine.last().unwrap()) < eps;
    let closed_spine = match opts.closed_spine {
        Some(true) => spine.len() >= 3,
        Some(false) => false,
        None => auto_closed,
    };
    let mut closed_buf;
    let effective_spine = if closed_spine && !auto_closed {
        closed_buf = spine.to_vec();
        closed_buf.push(spine[0]);
        closed_buf.as_slice()
    } else {
        spine
    };
    let directions = spine_tangents(effective_spine, tangents, closed_spine);
    let mut frames = compute_rmf_frames(effective_spine, &directions);
    if closed_spine && frames.len() >= 2 {
        distribute_closure_twist(&mut frames);
        let first = frames[0];
        if let Some(last) = frames.last_mut() {
            last.pos = first.pos;
            last.tangent = first.tangent;
            last.normal = first.normal;
            last.binormal = first.binormal;
        }
    }
    build_sweep_surface(&frames, &prof_pts, closed_profile, closed_spine, opts.sweep_cap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analytic_sweep_uses_endpoint_derivatives_and_handles_reverse_travel() {
        let pts = [DVec3::ZERO, DVec3::new(1., 1., 0.), DVec3::new(2., 4., 0.)];
        let ts = [-DVec3::X, DVec3::ZERO, DVec3::new(1., 4., 0.)];
        let dirs = spine_tangents(&pts, &ts, false);
        assert_eq!(dirs[0], DVec3::X);
        assert!(dirs[1].is_normalized());
        let tube = sweep_profile_with_tangents(&pts, &ts, &Profile2D::circle(0.1, 8), SweepSpec::default());
        assert!(tube.vertices[..8].iter().all(|v| v.pos.x.abs() < 1e-12));
    }

    #[test]
    fn sweep_closed_and_open_profiles_produce_valid_meshes() {
        let spine: Vec<DVec3> = (0..=20)
            .map(|i| {
                let t = (i as f64 / 20.0) * 2.0 * PI;
                DVec3::new(t.cos(), t.sin(), 0.25 * t)
            })
            .collect();
        let pipe = sweep_profile(&spine, &Profile2D::circle(0.2, 12), SweepSpec::default());
        let ribbon = sweep_profile(
            &spine,
            &Profile2D::arc(0.2, -PI / 3.0, PI / 3.0, 8),
            SweepSpec { sweep_cap: false, ..SweepSpec::default() },
        );
        assert!(pipe.indices.len() > 400);
        assert!(ribbon.indices.len() > 200);
        assert!(ribbon.primary_chart().is_ok());
    }
}
