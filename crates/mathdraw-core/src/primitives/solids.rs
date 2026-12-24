use crate::tolerance::{angular, WorldTolerance};
use std::f64::consts::PI;

use glam::{DMat4, DVec2, DVec3};

use crate::geometry::edge::{EdgeConstraint, EdgeKey, EdgeReconstruction, EdgeRecord, EdgeRole, EdgeTable};
use crate::geometry::rotation;
use crate::geometry::topology::TopologyMap;
use crate::mesh::{MeshVertex, ParamSurfaceGrid, TriMesh3D};
use crate::surface::{FaceSource, SurfaceInstance, TransformError};

/// Built-in perceptual colormaps for scalar-field per-vertex shading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Colormap {
    Viridis,
    Plasma,
    CoolWarm,
    Turbo,
}

/// Evaluates a perceptual colormap at normalized parameter t in [0, 1].
pub fn eval_colormap(palette: Colormap, t: f64) -> [f32; 3] {
    let stops: &[[f32; 3]] = match palette {
        Colormap::Viridis => &[
            [0.267, 0.005, 0.329],
            [0.230, 0.322, 0.546],
            [0.128, 0.567, 0.551],
            [0.369, 0.789, 0.383],
            [0.993, 0.906, 0.144],
        ],
        Colormap::Plasma => &[
            [0.050, 0.030, 0.528],
            [0.494, 0.012, 0.658],
            [0.798, 0.280, 0.470],
            [0.973, 0.586, 0.254],
            [0.940, 0.975, 0.131],
        ],
        Colormap::CoolWarm => &[
            [0.230, 0.299, 0.754],
            [0.553, 0.690, 0.996],
            [0.865, 0.865, 0.865],
            [0.958, 0.605, 0.482],
            [0.706, 0.016, 0.150],
        ],
        Colormap::Turbo => &[
            [0.190, 0.072, 0.232],
            [0.160, 0.733, 0.925],
            [0.482, 0.955, 0.355],
            [0.985, 0.720, 0.130],
            [0.480, 0.016, 0.012],
        ],
    };
    let clamped = t.clamp(0.0, 1.0) as f32;
    let scaled = clamped * (stops.len() - 1) as f32;
    let i0 = (scaled.floor() as usize).min(stops.len() - 2);
    let f = scaled - i0 as f32;
    let a = stops[i0];
    let b = stops[i0 + 1];
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f]
}

/// Parameters for constructing a cone or frustum with optional apex closure ratio.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct ConeSpec {
    pub center: DVec3,
    pub r_bottom: f64,
    pub r_top: f64,
    pub height: f64,
    pub u_segs: usize,
    pub v_segs: usize,
    pub capped: bool,
    pub apex_eps_ratio: f64,
}

impl Default for ConeSpec {
    fn default() -> Self {
        Self {
            center: DVec3::ZERO,
            r_bottom: 1.,
            r_top: 0.,
            height: 2.,
            u_segs: 48,
            v_segs: 12,
            capped: true,
            apex_eps_ratio: 0.,
        }
    }
}
impl ConeSpec {
    pub fn is_valid(&self) -> bool {
        self.center.is_finite()
            && [self.height, self.r_bottom, self.r_top, self.apex_eps_ratio].iter().all(|x| x.is_finite())
            && self.height > 0.
            && self.r_bottom.min(self.r_top) >= 0.
            && self.r_bottom.max(self.r_top) > 0.
            && (0.0..=0.1).contains(&self.apex_eps_ratio)
    }
}

/// Builds a cone or frustum with analytical slant normals. Invalid dimensions yield an empty mesh.
pub fn build_cone(spec: ConeSpec) -> TriMesh3D {
    if !spec.is_valid() {
        return TriMesh3D::new();
    }
    let ConeSpec { center, r_bottom, r_top, height, u_segs, v_segs, capped, apex_eps_ratio } = spec;
    let effective = |r: f64| if r == 0. { r_bottom.max(r_top) * apex_eps_ratio } else { r };
    let spec =
        crate::CylinderSpec { center, radius: effective(r_bottom), z_min: 0., z_max: height, u_segs, v_segs, capped };
    rotation::frustum(spec, effective(r_top))
}

fn resample_section(pts: &[DVec3], count: usize, closed: bool) -> Vec<DVec3> {
    if pts.len() == 1 {
        return vec![pts[0]; count];
    }
    if pts.len() < 2 || count < 2 {
        return pts.to_vec();
    }
    let mut ring: Vec<DVec3> = pts.to_vec();
    if closed && ring.first().unwrap().distance(*ring.last().unwrap()) > WorldTolerance::PROFILE_CLOSURE_EPS {
        ring.push(ring[0]);
    }
    let mut acc = vec![0.0; ring.len()];
    for i in 1..ring.len() {
        acc[i] = acc[i - 1] + ring[i].distance(ring[i - 1]);
    }
    let total = *acc.last().unwrap_or(&0.0);
    if total <= WorldTolerance::ARC_LENGTH_MIN {
        return vec![ring[0]; count];
    }
    let mut out = Vec::with_capacity(count);
    let denom = (count - 1).max(1) as f64;
    for k in 0..count {
        let target = total * (k as f64) / denom;
        let idx = acc.partition_point(|&d| d < target).saturating_sub(1).min(ring.len() - 2);
        let seg_len = (acc[idx + 1] - acc[idx]).max(WorldTolerance::ARC_LENGTH_MIN);
        let f = ((target - acc[idx]) / seg_len).clamp(0.0, 1.0);
        out.push(ring[idx].lerp(ring[idx + 1], f));
    }
    out
}

fn catmull_rom(p0: DVec3, p1: DVec3, p2: DVec3, p3: DVec3, t: f64) -> DVec3 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

/// Builds a smooth lofted surface across 2+ 3D cross-section curves with a ChartDomain SurfaceInstance.
pub fn build_loft(
    sections: &[Vec<DVec3>],
    u_segs: usize,
    v_subdivs: usize,
    closed_u: bool,
    smooth_v: bool,
) -> Result<TriMesh3D, String> {
    if sections.len() < 2 {
        return Err("loft requires at least 2 cross-section curves".to_string());
    }
    let is_pole = |sec: &[DVec3]| sec.iter().all(|p| *p == sec[0]);
    for (idx, sec) in sections.iter().enumerate() {
        if sec.is_empty() || (is_pole(sec) && (!closed_u || (idx > 0 && idx + 1 < sections.len()))) {
            return Err(format!("loft section {idx} is invalid: only closed end sections may collapse"));
        }
        if sec.iter().any(|pt| !pt.is_finite()) {
            return Err(format!("loft section {} contains non-finite coordinates", idx));
        }
    }
    let poles = [is_pole(&sections[0]), is_pole(sections.last().unwrap())];
    if sections.len() == 2 && poles == [true, true] {
        return Err("loft requires a non-collapsed section".into());
    }
    let circular =
        closed_u && poles.contains(&true) && sections.iter().filter(|s| !is_pole(s)).all(|s| rotation::circular(s));
    let u_count = u_segs.max(8) + 1;
    let resampled: Vec<Vec<DVec3>> = sections.iter().map(|s| resample_section(s, u_count, closed_u)).collect();

    let steps = v_subdivs.max(1);
    let n_sec = resampled.len();
    let interpolator = if smooth_v && n_sec >= 3 { catmull_rom } else { |_, b: DVec3, c, _, t| b.lerp(c, t) };
    let mut rows: Vec<Vec<DVec3>> = Vec::new();
    for s in 0..(n_sec - 1) {
        let p0_row = &resampled[s.saturating_sub(1)];
        let p1_row = &resampled[s];
        let p2_row = &resampled[s + 1];
        let p3_row = &resampled[(s + 2).min(n_sec - 1)];
        let end_k = if s == n_sec - 2 { steps } else { steps - 1 };
        for k in 0..=end_k {
            let t = (k as f64) / (steps as f64);
            let mut row = Vec::with_capacity(u_count);
            for iu in 0..u_count {
                let pt = interpolator(p0_row[iu], p1_row[iu], p2_row[iu], p3_row[iu], t);
                row.push(pt);
            }
            rows.push(row);
        }
    }

    let v_count = rows.len();
    let mut points = Vec::with_capacity(u_count * v_count);
    let mut normals = Vec::with_capacity(u_count * v_count);
    for iv in 0..v_count {
        // At a collapsed endpoint, use the limiting tangent from the adjoining ring.
        let ring = if iv == 0 && poles[0] {
            1
        } else if iv + 1 == v_count && poles[1] {
            iv - 1
        } else {
            iv
        };
        for iu in 0..u_count {
            points.push(rows[iv][iu].to_array());
            let iu_prev = if closed_u && iu == 0 { u_count - 2 } else { iu.saturating_sub(1) };
            let iu_next = if closed_u && iu + 1 == u_count { 1 } else { (iu + 1).min(u_count - 1) };
            let iv_prev = iv.saturating_sub(1);
            let iv_next = (iv + 1).min(v_count - 1);
            let du = rows[ring][iu_next] - rows[ring][iu_prev];
            let dv = rows[iv_next][iu] - rows[iv_prev][iu];
            let n = du.cross(dv).normalize_or_zero();
            normals.push(if n.length_squared() > angular::DIRECTION_LEN_SQ_MIN {
                n.to_array()
            } else {
                [0.0, 0.0, 1.0]
            });
        }
    }

    let mut mesh = TriMesh3D::from_param_grid(ParamSurfaceGrid {
        u_count,
        v_count,
        u_range: (0.0, 1.0),
        v_range: (0.0, 1.0),
        points,
        normals,
        u_periodic: closed_u,
        v_periodic: false,
    });
    if circular {
        if let Some(surf) = mesh.surfaces.first_mut() {
            if let Some(chart) = std::sync::Arc::make_mut(surf).chart.as_mut() {
                chart.ring_axis = Some(crate::types::RingAxis::U);
            }
        }
    }
    Ok(mesh)
}

fn newell_face_normal(pts: &[DVec3]) -> DVec3 {
    let mut n = DVec3::ZERO;
    for i in 0..pts.len() {
        let curr = pts[i];
        let next = pts[(i + 1) % pts.len()];
        n.x += (curr.y - next.y) * (curr.z + next.z);
        n.y += (curr.z - next.z) * (curr.x + next.x);
        n.z += (curr.x - next.x) * (curr.y + next.y);
    }
    let unit = n.normalize_or_zero();
    if unit.length_squared() > angular::DIRECTION_LEN_SQ_MIN {
        unit
    } else {
        DVec3::Z
    }
}

pub(crate) fn triangulate_face(pts: &[DVec3], base: usize) -> Result<Vec<[usize; 3]>, String> {
    let norm = newell_face_normal(pts);
    let helper = if norm.z.abs() < 0.9 { DVec3::Z } else { DVec3::X };
    let t1 = norm.cross(helper).normalize();
    let t2 = norm.cross(t1);
    let mut flat = Vec::with_capacity(pts.len() * 2);
    for &p in pts {
        let q = p - pts[0];
        flat.extend([q.dot(t1), q.dot(t2)]);
    }
    let ids = earcutr::earcut(&flat, &[], 2).map_err(|_| "invalid polygon")?;
    if ids.is_empty() {
        return Err("degenerate polygon".into());
    }
    Ok(ids
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[i, j, k]| {
            let forward = (pts[j] - pts[i]).cross(pts[k] - pts[i]).dot(norm) >= 0.;
            if forward {
                [base + i, base + j, base + k]
            } else {
                [base + i, base + k, base + j]
            }
        })
        .collect())
}

/// Builds a faceted polyhedron from explicit vertices and polygonal faces with crisp sharp creases.
pub fn build_polyhedron(vertices: &[DVec3], faces: &[Vec<usize>]) -> Result<TriMesh3D, String> {
    if vertices.len() < 3 || faces.is_empty() {
        return Err("polyhedron requires at least 3 vertices and 1 face".to_string());
    }
    let mut out_verts = Vec::new();
    let mut out_topo = Vec::new();
    let mut out_tris = Vec::new();
    let mut surfaces = Vec::new();
    let mut face_sources = Vec::new();

    for face in faces {
        if face.len() < 3 {
            continue;
        }
        let mut fpts = Vec::with_capacity(face.len());
        for &idx in face {
            let p = vertices.get(idx).ok_or_else(|| format!("polyhedron face index {} out of range", idx))?;
            fpts.push(*p);
        }
        let norm = newell_face_normal(&fpts);
        let base = out_verts.len();
        for (&idx, p) in face.iter().zip(fpts.iter()) {
            out_verts.push(MeshVertex { pos: *p, normal: norm, uv: DVec2::ZERO });
            out_topo.push(idx as u32);
        }
        let tris = triangulate_face(&fpts, base)?;
        let surf_idx = surfaces.len() as u32;
        surfaces.push(SurfaceInstance::plane(norm, -norm.dot(fpts[0])));
        face_sources.extend(std::iter::repeat_n(FaceSource { surface: surf_idx, flipped: false }, tris.len()));
        out_tris.extend(tris);
    }

    Ok(TriMesh3D {
        grid_edges: None,
        vertices: out_verts,
        indices: out_tris,
        vertex_colors: None,
        surfaces,
        face_sources: Some(face_sources),
        topology: TopologyMap::compact(out_topo),
        edges: None,
    })
}

/// Revolves a 2D (r, z) profile curve around the Z axis with default boundary closure options.
pub fn build_revolve(profile_rz: &[(f64, f64)], angle_range: (f64, f64), u_segs: usize) -> Result<TriMesh3D, String> {
    build_revolve_with(profile_rz, angle_range, u_segs, crate::types::RevolveSpec::default())
}

fn validate_capped_revolve_profile(ring: &[(f64, f64)]) -> Result<(Vec<usize>, f64), String> {
    if ring.len() < 3 {
        return Err("revolve end caps require at least 3 distinct profile vertices".into());
    }
    let mut lo = DVec2::splat(f64::INFINITY);
    let mut hi = -lo;
    let raw: Vec<[f64; 2]> = ring
        .iter()
        .map(|&(r, z)| {
            let p = DVec2::new(r, z);
            lo = lo.min(p);
            hi = hi.max(p);
            [r, z]
        })
        .collect();
    let eps = (hi - lo).length() * WorldTolerance::REL_POSITION_EPS;
    let _ = crate::primitives::region::validate_ring(&raw, false, eps)?;
    let n = ring.len();
    let mut axis_runs = 0usize;
    let mut on_axis_count = 0usize;
    for i in 0..n {
        let on_cur = ring[i].0 <= WorldTolerance::SCALE_FLOOR;
        let on_prev = ring[(i + n - 1) % n].0 <= WorldTolerance::SCALE_FLOOR;
        if on_cur {
            on_axis_count += 1;
            if !on_prev {
                axis_runs += 1;
            }
        }
    }
    if on_axis_count == n || axis_runs > 1 {
        return Err("non-manifold or degenerate axis contact in capped revolution profile".into());
    }
    let mut flat = Vec::with_capacity(n * 2);
    let mut area2 = 0.0_f64;
    for i in 0..n {
        let (r0, z0) = ring[i];
        let (r1, z1) = ring[(i + 1) % n];
        area2 += r0 * z1 - r1 * z0;
        flat.extend([r0, z0]);
    }
    if !area2.is_finite() || area2.abs() <= eps * eps {
        return Err("degenerate zero-area profile for capped revolution".into());
    }
    let ids = earcutr::earcut(&flat, &[], 2).map_err(|_| "could not triangulate revolution end cap")?;
    if ids.is_empty() {
        return Err("empty revolution end cap triangulation".into());
    }
    Ok((ids, area2))
}

fn unify_revolve_axis_topology(mesh: &mut TriMesh3D, prof: &[(f64, f64)], u_count: usize) {
    let has_axis = prof.iter().any(|&(r, _)| r <= WorldTolerance::SCALE_FLOOR);
    if !has_axis {
        return;
    }
    let mut topo_vec = match &mesh.topology {
        TopologyMap::Indexed(v) => v.clone(),
        TopologyMap::Identity => (0..mesh.vertices.len() as u32).collect(),
    };
    let last = prof.len() - 1;
    for (iv, &(r, _)) in prof.iter().enumerate() {
        if r <= WorldTolerance::SCALE_FLOOR {
            let src_row = if iv == last && prof[0].0 <= WorldTolerance::SCALE_FLOOR { 0 } else { iv };
            let pole_id = topo_vec[src_row * u_count];
            for iu in 0..u_count {
                topo_vec[iv * u_count + iu] = pole_id;
            }
        }
    }
    mesh.topology = TopologyMap::compact(topo_vec);
}

fn append_revolve_end_cap(
    mesh: &mut TriMesh3D,
    ring: &[(f64, f64)],
    cap_ids: &[usize],
    u_count: usize,
    iu: usize,
    angle: f64,
    dir_sign: f64,
) {
    let (su, cu) = angle.sin_cos();
    let normal = DVec3::new(-su, cu, 0.0) * dir_sign;
    let side_support = mesh.surfaces[0].support_id;
    let cap_surf_idx = mesh.surfaces.len() as u32;
    let cap_surf = SurfaceInstance::plane(normal, 0.0);
    let cap_support = cap_surf.support_id;
    mesh.surfaces.push(cap_surf);

    let m = ring.len();
    let mut topo_vec = match &mesh.topology {
        TopologyMap::Indexed(v) => v.clone(),
        TopologyMap::Identity => (0..mesh.vertices.len() as u32).collect(),
    };
    let mut ring_topo = Vec::with_capacity(m);
    let base = mesh.vertices.len();
    for (iv, &(r, z)) in ring.iter().enumerate() {
        let tid = mesh.topology_id(iv * u_count + iu);
        ring_topo.push(tid);
        topo_vec.push(tid);
        mesh.vertices.push(MeshVertex { pos: DVec3::new(r * cu, r * su, z), normal, uv: DVec2::new(r, z) });
    }
    for &[a, b, c] in cap_ids.as_chunks::<3>().0 {
        let (pa, pb, pc) = (mesh.vertices[base + a].pos, mesh.vertices[base + b].pos, mesh.vertices[base + c].pos);
        let mut face = [base + a, base + b, base + c];
        if (pb - pa).cross(pc - pa).dot(normal) < 0.0 {
            face.swap(1, 2);
        }
        mesh.indices.push(face);
    }
    mesh.topology = TopologyMap::Indexed(topo_vec);
    if let Some(fs) = mesh.face_sources.as_mut() {
        fs.resize(mesh.indices.len(), FaceSource { surface: cap_surf_idx, flipped: false });
    }
    if let Some(ge) = mesh.grid_edges.as_mut() {
        ge.resize(mesh.indices.len(), 0);
    }
    let table = mesh.edges.get_or_insert_with(EdgeTable::new);
    let supports = [side_support, cap_support];
    for iv in 0..m {
        let (r0, r1) = (ring[iv].0, ring[(iv + 1) % m].0);
        if r0 <= WorldTolerance::SCALE_FLOOR && r1 <= WorldTolerance::SCALE_FLOOR {
            continue;
        }
        table.insert(
            EdgeKey::new(ring_topo[iv], ring_topo[(iv + 1) % m]),
            EdgeRecord {
                role: EdgeRole::Intersection,
                constraint: EdgeConstraint::SurfacePair { supports, interface_id: None },
                reconstruction: EdgeReconstruction::Locked("revolve_end_cap"),
            },
        );
    }
}

fn sample_revolve_grid(
    prof: &[(f64, f64)],
    eff_range: (f64, f64),
    us: usize,
    closed_v: bool,
) -> (Vec<[f64; 3]>, Vec<[f64; 3]>) {
    let u_count = us + 1;
    let v_count = prof.len();
    let mut points = Vec::with_capacity(u_count * v_count);
    let mut normals = Vec::with_capacity(u_count * v_count);
    for iv in 0..v_count {
        let (r, z) = prof[iv];
        let i_prev = if iv == 0 {
            if closed_v {
                v_count - 2
            } else {
                0
            }
        } else {
            iv - 1
        };
        let i_next = if iv + 1 >= v_count {
            if closed_v {
                1
            } else {
                v_count - 1
            }
        } else {
            iv + 1
        };
        let dr = prof[i_next].0 - prof[i_prev].0;
        let dz = prof[i_next].1 - prof[i_prev].1;
        let len = (dr * dr + dz * dz).sqrt().max(WorldTolerance::PROFILE_TANGENT_LEN_MIN);
        let (nr, nz) = (dz / len, -dr / len);
        for iu in 0..u_count {
            let u = eff_range.0 + (eff_range.1 - eff_range.0) * (iu as f64) / (us as f64);
            let (su, cu) = u.sin_cos();
            points.push([r * cu, r * su, z]);
            normals.push([nr * cu, nr * su, nz]);
        }
    }
    (points, normals)
}

/// Revolves a 2D (r, z) profile curve around the Z axis with explicit closure options.
pub fn build_revolve_with(
    profile_rz: &[(f64, f64)],
    angle_range: (f64, f64),
    u_segs: usize,
    opts: crate::types::RevolveSpec,
) -> Result<TriMesh3D, String> {
    if profile_rz.len() < 2 {
        return Err("revolve requires at least 2 (r, z) profile points".to_string());
    }
    let us = u_segs.max(8);
    let u_count = us + 1;
    let raw_span = angle_range.1 - angle_range.0;
    let (eff_range, is_full) = if opts.clamp_full_turn && raw_span.abs() >= 2.0 * PI - angular::FULL_TURN_SNAP_RAD {
        let sign = if raw_span >= 0.0 { 1.0 } else { -1.0 };
        ((angle_range.0, angle_range.0 + sign * 2.0 * PI), true)
    } else {
        (angle_range, (raw_span.abs() - 2.0 * PI).abs() < angular::FULL_TURN_SNAP_RAD)
    };
    if !raw_span.is_finite()
        || raw_span.abs() < angular::REVOLVE_SPAN_MIN_RAD
        || profile_rz.iter().any(|&(r, z)| !r.is_finite() || !z.is_finite() || r < 0.)
    {
        return Err("invalid angle or revolution profile".into());
    }
    let want_caps = opts.cap_ends && !is_full;
    if want_caps && raw_span.abs() >= 2.0 * PI - angular::FULL_TURN_SNAP_RAD {
        return Err("cannot cap a multi-turn revolution; clamp to a full turn or keep span under 2*pi".into());
    }
    if want_caps && !opts.closed_v {
        return Err("revolve end caps require a closed profile (closed_v = true)".into());
    }
    let closed_v = opts.closed_v && profile_rz.len() >= 3;
    let mut prof: Vec<(f64, f64)> = profile_rz.to_vec();
    if closed_v {
        let first = prof[0];
        let last = *prof.last().unwrap();
        if (first.0 - last.0).hypot(first.1 - last.1) > WorldTolerance::PROFILE_CLOSURE_EPS {
            prof.push(first);
        }
    }
    prof.dedup();
    let cap_plan = if want_caps {
        if prof.len() < 4 {
            return Err("revolve end caps require at least 3 distinct profile vertices".into());
        }
        Some(validate_capped_revolve_profile(&prof[..prof.len() - 1])?)
    } else {
        if prof.len() < 2
            || prof.windows(2).any(|w| w[0].0 == 0. && w[1].0 == 0.)
            || prof[1..prof.len() - 1].iter().any(|p| p.0 == 0.)
        {
            return Err("degenerate or non-manifold revolution at the axis".into());
        }
        None
    };
    let v_count = prof.len();
    let (points, normals) = sample_revolve_grid(&prof, eff_range, us, closed_v);

    let mut mesh = TriMesh3D::from_param_grid(ParamSurfaceGrid {
        u_count,
        v_count,
        u_range: eff_range,
        v_range: (0.0, 1.0),
        points,
        normals,
        u_periodic: is_full,
        v_periodic: closed_v,
    });
    if let Some(surf) = mesh.surfaces.first_mut() {
        if let Some(chart) = std::sync::Arc::make_mut(surf).chart.as_mut() {
            chart.ring_axis = Some(crate::types::RingAxis::U);
        }
    }
    if raw_span < 0. {
        reverse_grid(&mut mesh);
    }
    if let Some((cap_ids, area2)) = cap_plan {
        let span_sign = if raw_span < 0.0 { -1.0 } else { 1.0 };
        let area_sign = if area2 < 0.0 { -1.0 } else { 1.0 };
        unify_revolve_axis_topology(&mut mesh, &prof, u_count);
        let ring = &prof[..prof.len() - 1];
        append_revolve_end_cap(&mut mesh, ring, &cap_ids, u_count, 0, eff_range.0, -span_sign * area_sign);
        append_revolve_end_cap(&mut mesh, ring, &cap_ids, u_count, us, eff_range.1, span_sign * area_sign);
    }
    Ok(mesh)
}

fn reverse_grid(mesh: &mut TriMesh3D) {
    if let Some(bits) = &mut mesh.grid_edges {
        bits.iter_mut().for_each(|b| *b = crate::mesh::reverse_mask(*b));
    }
    for tri in &mut mesh.indices {
        tri.swap(1, 2);
    }
}

/// Merges multiple validated transformed instances of a prototype mesh into a single batched TriMesh3D.
pub fn build_instanced_mesh(
    proto: &TriMesh3D,
    instances: &[([f64; 16], Option<[f32; 3]>)],
) -> Result<TriMesh3D, TransformError> {
    let total_verts = proto.vertices.len().checked_mul(instances.len()).ok_or(TransformError::TopologyOverflow)?;
    let total_tris = proto.indices.len().checked_mul(instances.len()).ok_or(TransformError::TopologyOverflow)?;
    let total_surfs = proto.surfaces.len().checked_mul(instances.len()).ok_or(TransformError::TopologyOverflow)?;
    let mut transformed = Vec::with_capacity(instances.len());
    for (index, (mat_arr, inst_color)) in instances.iter().enumerate() {
        let inst = proto
            .transform_affine(DMat4::from_cols_array(mat_arr))
            .map_err(|e| TransformError::InstanceFailed { index, reason: Box::new(e) })?;
        transformed.push((inst, *inst_color));
    }

    let mut verts = Vec::with_capacity(total_verts);
    let mut grid_edges = proto.grid_edges.as_ref().map(|_| Vec::with_capacity(total_tris));
    let mut surfaces = Vec::with_capacity(total_surfs);
    let mut face_sources = proto.face_sources.as_ref().map(|_| Vec::with_capacity(total_tris));
    let mut topo_ids = Vec::with_capacity(total_verts);
    let mut next_topo: u32 = 0;
    let mut edges = proto.edges.as_ref().map(|_| EdgeTable::new());
    let mut tris = Vec::with_capacity(total_tris);
    let has_colors = proto.vertex_colors.is_some() || instances.iter().any(|(_, c)| c.is_some());
    let mut vcolors = if has_colors { Vec::with_capacity(total_verts) } else { Vec::new() };

    for (inst, inst_color) in transformed {
        if let (Some(bits), Some(src)) = (&mut grid_edges, &inst.grid_edges) {
            bits.extend_from_slice(src);
        }
        if let (Some(dst), Some(src)) = (&mut face_sources, &inst.face_sources) {
            let surf_offset = u32::try_from(surfaces.len()).map_err(|_| TransformError::TopologyOverflow)?;
            surfaces.extend(inst.surfaces.iter().cloned());
            for fs in src {
                let sidx = fs.surface.checked_add(surf_offset).ok_or(TransformError::TopologyOverflow)?;
                dst.push(FaceSource { surface: sidx, flipped: fs.flipped });
            }
        }
        let inst_topo_count = u32::try_from(inst.topology.topo_count(inst.vertices.len()))
            .map_err(|_| TransformError::TopologyOverflow)?;
        for vi in 0..inst.vertices.len() {
            let tid = inst.topology_id(vi).checked_add(next_topo).ok_or(TransformError::TopologyOverflow)?;
            topo_ids.push(tid);
        }
        if let (Some(dst_e), Some(src_e)) = (&mut edges, &inst.edges) {
            let empty_map = std::collections::HashMap::new();
            let remapped = src_e.remap(next_topo, &empty_map).ok_or(TransformError::TopologyOverflow)?;
            dst_e.records.extend(remapped.records);
        }
        next_topo = next_topo.checked_add(inst_topo_count).ok_or(TransformError::TopologyOverflow)?;
        let offset = verts.len();
        verts.extend_from_slice(&inst.vertices);
        tris.extend(inst.indices.iter().map(|&[a, b, c]| [a + offset, b + offset, c + offset]));
        if has_colors {
            if let Some(rgb) = inst_color {
                vcolors.extend(std::iter::repeat_n(rgb, inst.vertices.len()));
            } else if let Some(ref pvc) = inst.vertex_colors {
                vcolors.extend_from_slice(pvc);
            } else {
                vcolors.extend(std::iter::repeat_n([0.75, 0.78, 0.84], inst.vertices.len()));
            }
        }
    }

    Ok(TriMesh3D {
        grid_edges,
        vertices: verts,
        indices: tris,
        vertex_colors: if has_colors { Some(vcolors) } else { None },
        surfaces,
        face_sources,
        topology: if topo_ids.is_empty() { TopologyMap::Identity } else { TopologyMap::Indexed(topo_ids) },
        edges,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cone_has_finite_analytical_apex_normals_and_host() {
        let c = build_cone(ConeSpec {
            center: DVec3::ZERO,
            r_bottom: 1.0,
            r_top: 0.0,
            height: 2.0,
            u_segs: 24,
            v_segs: 4,
            capped: true,
            apex_eps_ratio: 0.,
        });
        assert!(c.primary_chart().is_ok());
        assert!(!c.indices.is_empty());
        for v in &c.vertices {
            assert!(v.normal.is_finite());
            assert!(v.normal.length() > 0.9);
        }
    }

    #[test]
    fn revolve_closed_v_and_clamp_full_turn() {
        use std::f64::consts::TAU;
        let n = 16;
        let mut prof = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let a = TAU * (i as f64) / (n as f64);
            prof.push((2.0 + 0.5 * a.cos(), 0.5 * a.sin()));
        }
        let opts = crate::types::RevolveSpec { clamp_full_turn: true, closed_v: true, cap_ends: false };
        let mesh = build_revolve_with(&prof, (0.0, TAU * 1.5), 24, opts).unwrap();
        // With clamp_full_turn, u wraps cleanly and closed_v welds seam normals.
        let n0 = mesh.vertices[0].normal;
        let u_count = 25;
        let n_last_v = mesh.vertices[n * u_count].normal;
        let n_last_u = mesh.vertices[24].normal;
        assert!(n0.dot(n_last_v) > 0.99, "closed_v must produce matching v-seam normals");
        assert!(n0.dot(n_last_u) > 0.99, "clamp_full_turn must produce matching u-seam normals");
        let col_mesh =
            mesh.with_scalar_colormap_range(&vec![0.0; mesh.vertices.len()], Some((-1.0, 1.0)), Colormap::Viridis);
        assert_eq!(col_mesh.vertex_colors.as_ref().unwrap().len(), mesh.vertices.len());
    }

    #[test]
    fn loft_polyhedron_revolve_extrude_and_colormap_work() {
        let sec0 = vec![
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(-1.0, 0.0, 0.0),
            DVec3::new(0.0, -1.0, 0.0),
        ];
        let sec1 = vec![
            DVec3::new(0.6, 0.6, 1.5),
            DVec3::new(-0.6, 0.6, 1.5),
            DVec3::new(-0.6, -0.6, 1.5),
            DVec3::new(0.6, -0.6, 1.5),
        ];
        let loft = build_loft(&[sec0, sec1], 16, 4, true, false).unwrap();
        assert!(loft.primary_chart().is_ok());
        let (mn, mx) = loft.bounding_box();
        assert!((mx[2] - mn[2] - 1.5).abs() < 1e-6);

        let scalars: Vec<f64> = loft.vertices.iter().map(|v| v.pos.z).collect();
        let colored = loft.with_scalar_colormap(&scalars, Colormap::Viridis);
        assert_eq!(colored.vertex_colors.as_ref().unwrap().len(), loft.vertices.len());

        let poly = build_polyhedron(
            &[
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(1.0, 0.0, 0.0),
                DVec3::new(0.0, 1.0, 0.0),
                DVec3::new(0.0, 0.0, 1.0),
            ],
            &[vec![0, 2, 1], vec![0, 1, 3], vec![1, 2, 3], vec![2, 0, 3]],
        )
        .unwrap();
        assert_eq!(poly.indices.len(), 4);

        let rev = build_revolve(&[(0.5, 0.0), (1.0, 0.5), (0.6, 1.0)], (0.0, std::f64::consts::TAU), 16).unwrap();
        assert!(rev.primary_chart().is_ok());

        let ext = crate::ProfileRegion { outer: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]], holes: vec![] }
            .mesh_extrude(crate::ExtrudeSpec { height: 1.2, v_segs: 2, capped: true })
            .unwrap();
        assert!(!ext.indices.is_empty());
    }
}
