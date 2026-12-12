use std::f64::consts::PI;

use glam::{DMat4, DVec2, DVec3};

use crate::mesh::{MeshVertex, ParamSurfaceGrid, TriMesh3D};
use crate::types::{HostKind, ParametricHost, PeriodicRange};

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

fn push_disk_cap(
    verts: &mut Vec<MeshVertex>,
    indices: &mut Vec<[usize; 3]>,
    center: DVec3,
    radius: f64,
    u_segs: usize,
    normal_z: f64,
) {
    if radius <= 1e-9 {
        return;
    }
    let n = DVec3::new(0.0, 0.0, normal_z);
    let c_idx = verts.len();
    verts.push(MeshVertex { pos: center, normal: n, uv: DVec2::ZERO });
    let ring_start = verts.len();
    for iu in 0..u_segs {
        let u = -PI + 2.0 * PI * (iu as f64) / (u_segs as f64);
        let (su, cu) = u.sin_cos();
        verts.push(MeshVertex {
            pos: DVec3::new(center.x + radius * cu, center.y + radius * su, center.z),
            normal: n,
            uv: DVec2::new(cu, su),
        });
    }
    for iu in 0..u_segs {
        let i0 = ring_start + iu;
        let i1 = ring_start + (iu + 1) % u_segs;
        if normal_z > 0.0 {
            indices.push([c_idx, i0, i1]);
        } else {
            indices.push([c_idx, i1, i0]);
        }
    }
}

/// Builds a cone or frustum with exact analytical slant normals (no apex normal degeneracy).
pub fn build_cone(
    center: DVec3,
    r_bottom: f64,
    r_top: f64,
    height: f64,
    u_segs: usize,
    v_segs: usize,
    capped: bool,
) -> TriMesh3D {
    build_cone_with_apex_eps(center, r_bottom, r_top, height, u_segs, v_segs, capped, 1e-4)
}

/// Builds a cone or frustum with a configurable micro-radius apex closure ratio.
#[allow(clippy::too_many_arguments)]
pub fn build_cone_with_apex_eps(
    center: DVec3,
    r_bottom: f64,
    r_top: f64,
    height: f64,
    u_segs: usize,
    v_segs: usize,
    capped: bool,
    apex_eps_ratio: f64,
) -> TriMesh3D {
    let us = u_segs.max(8);
    let vs = v_segs.max(2);
    let h = height.max(1e-6);
    let rb = r_bottom.max(0.0);
    let rt = r_top.max(0.0);
    let eps_r = apex_eps_ratio.clamp(1e-7, 1e-1);
    let rt_eff = if rt <= 1e-9 { (rb * eps_r).max(1e-5) } else { rt };
    let dr = rb - rt;
    let slant = (dr * dr + h * h).sqrt().max(1e-12);
    let nr = h / slant;
    let nz = dr / slant;

    let mut verts = Vec::with_capacity((vs + 1) * (us + 1));
    let mut grid_pts = Vec::with_capacity((vs + 1) * (us + 1));
    let mut grid_nrm = Vec::with_capacity((vs + 1) * (us + 1));

    for iv in 0..=vs {
        let tv = (iv as f64) / (vs as f64);
        let r = rb + (rt_eff - rb) * tv;
        let z = center.z + h * tv;
        for iu in 0..=us {
            let u = -PI + 2.0 * PI * (iu as f64) / (us as f64);
            let (su, cu) = u.sin_cos();
            let p = DVec3::new(center.x + r * cu, center.y + r * su, z);
            let n = DVec3::new(nr * cu, nr * su, nz).normalize_or_zero();
            verts.push(MeshVertex { pos: p, normal: n, uv: DVec2::new(u, h * tv) });
            grid_pts.push(p.to_array());
            grid_nrm.push(n.to_array());
        }
    }

    let stride = us + 1;
    let mut indices = Vec::with_capacity(us * vs * 2);
    for iv in 0..vs {
        for iu in 0..us {
            let a = iv * stride + iu;
            let b = a + 1;
            let c = (iv + 1) * stride + iu;
            let d = c + 1;
            indices.push([a, b, d]);
            indices.push([a, d, c]);
        }
    }

    if capped {
        push_disk_cap(&mut verts, &mut indices, center, rb, us, -1.0);
        push_disk_cap(&mut verts, &mut indices, DVec3::new(center.x, center.y, center.z + h), rt, us, 1.0);
    }

    let host = ParametricHost {
        host_id: crate::types::fresh_host_id(),
        kind: HostKind::ParamGrid {
            index: Default::default(),
            u_count: us + 1,
            v_count: vs + 1,
            u_range: (-PI, PI),
            v_range: (0.0, h),
            points: grid_pts,
            normals: grid_nrm,
            is_planar: false,
        },
        u_periodic: Some(PeriodicRange { min: -PI, max: PI }),
        v_periodic: None,
        clip_planes: Vec::new(),
        transform: DMat4::IDENTITY.to_cols_array(),
    };

    TriMesh3D { vertices: verts, indices, vertex_colors: None, host: Some(host) }
}

fn resample_section(pts: &[DVec3], count: usize, closed: bool) -> Vec<DVec3> {
    if pts.len() < 2 || count < 2 {
        return pts.to_vec();
    }
    let mut ring: Vec<DVec3> = pts.to_vec();
    if closed && ring.first().unwrap().distance(*ring.last().unwrap()) > 1e-9 {
        ring.push(ring[0]);
    }
    let mut acc = vec![0.0; ring.len()];
    for i in 1..ring.len() {
        acc[i] = acc[i - 1] + ring[i].distance(ring[i - 1]);
    }
    let total = *acc.last().unwrap_or(&0.0);
    if total <= 1e-12 {
        return vec![ring[0]; count];
    }
    let mut out = Vec::with_capacity(count);
    let denom = (count - 1).max(1) as f64;
    for k in 0..count {
        let target = total * (k as f64) / denom;
        let idx = acc.partition_point(|&d| d < target).saturating_sub(1).min(ring.len() - 2);
        let seg_len = (acc[idx + 1] - acc[idx]).max(1e-12);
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

/// Builds a smooth lofted surface across 2+ 3D cross-section curves with ParametricHost.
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
    for (idx, sec) in sections.iter().enumerate() {
        if sec.len() < 2 {
            return Err(format!("loft section {} requires at least 2 points", idx));
        }
        if sec.iter().any(|pt| !pt.is_finite()) {
            return Err(format!("loft section {} contains non-finite coordinates", idx));
        }
    }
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
        for iu in 0..u_count {
            points.push(rows[iv][iu].to_array());
            let iu_prev = if closed_u && iu == 0 { u_count - 2 } else { iu.saturating_sub(1) };
            let iu_next = if closed_u && iu + 1 == u_count { 1 } else { (iu + 1).min(u_count - 1) };
            let iv_prev = iv.saturating_sub(1);
            let iv_next = (iv + 1).min(v_count - 1);
            let du = rows[iv][iu_next] - rows[iv][iu_prev];
            let dv = rows[iv_next][iu] - rows[iv_prev][iu];
            let n = du.cross(dv).normalize_or_zero();
            normals.push(if n.length_squared() > 1e-12 { n.to_array() } else { [0.0, 0.0, 1.0] });
        }
    }

    Ok(TriMesh3D::from_param_grid(
        ParamSurfaceGrid {
            u_count,
            v_count,
            u_range: (0.0, 1.0),
            v_range: (0.0, 1.0),
            points,
            normals,
            u_periodic: closed_u,
            v_periodic: false,
        },
        crate::types::fresh_host_id(),
    ))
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
    if unit.length_squared() > 1e-12 {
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
    let mut out_tris = Vec::new();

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
        for p in &fpts {
            out_verts.push(MeshVertex { pos: *p, normal: norm, uv: DVec2::ZERO });
        }
        out_tris.extend(triangulate_face(&fpts, base)?);
    }

    Ok(TriMesh3D { vertices: out_verts, indices: out_tris, vertex_colors: None, host: None })
}

/// Revolves a 2D (r, z) profile curve around the Z axis with default boundary closure options.
pub fn build_revolve(profile_rz: &[(f64, f64)], angle_range: (f64, f64), u_segs: usize) -> Result<TriMesh3D, String> {
    build_revolve_with_opts(profile_rz, angle_range, u_segs, crate::types::RevolveOptions::default())
}

/// Revolves a 2D (r, z) profile curve around the Z axis with explicit closure options.
pub fn build_revolve_with_opts(
    profile_rz: &[(f64, f64)],
    angle_range: (f64, f64),
    u_segs: usize,
    opts: crate::types::RevolveOptions,
) -> Result<TriMesh3D, String> {
    if profile_rz.len() < 2 {
        return Err("revolve requires at least 2 (r, z) profile points".to_string());
    }
    let us = u_segs.max(8);
    let u_count = us + 1;
    let raw_span = angle_range.1 - angle_range.0;
    let (eff_range, is_full) = if opts.clamp_full_turn && raw_span.abs() >= 2.0 * PI - 1e-4 {
        let sign = if raw_span >= 0.0 { 1.0 } else { -1.0 };
        ((angle_range.0, angle_range.0 + sign * 2.0 * PI), true)
    } else {
        (angle_range, (raw_span.abs() - 2.0 * PI).abs() < 1e-4)
    };
    let closed_v = opts.closed_v && profile_rz.len() >= 3;
    let mut prof: Vec<(f64, f64)> = profile_rz.to_vec();
    if closed_v {
        let first = prof[0];
        let last = *prof.last().unwrap();
        if (first.0 - last.0).hypot(first.1 - last.1) > 1e-9 {
            prof.push(first);
        }
    }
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
        let len = (dr * dr + dz * dz).sqrt().max(1e-12);
        let nr = dz / len;
        let nz = -dr / len;
        for iu in 0..u_count {
            let u = eff_range.0 + (eff_range.1 - eff_range.0) * (iu as f64) / (us as f64);
            let (su, cu) = u.sin_cos();
            points.push([r * cu, r * su, z]);
            normals.push([nr * cu, nr * su, nz]);
        }
    }

    Ok(TriMesh3D::from_param_grid(
        ParamSurfaceGrid {
            u_count,
            v_count,
            u_range: eff_range,
            v_range: (0.0, 1.0),
            points,
            normals,
            u_periodic: is_full,
            v_periodic: closed_v,
        },
        crate::types::fresh_host_id(),
    ))
}

/// Extrudes a 2D (x, y) profile along +Z with optional earcutr-triangulated end caps.
pub fn build_extrude(profile_xy: &[(f64, f64)], height: f64, v_segs: usize, capped: bool) -> Result<TriMesh3D, String> {
    if profile_xy.len() < 3 {
        return Err("extrude requires at least 3 profile vertices".to_string());
    }
    let vs = v_segs.max(1);
    let h = height.max(1e-6);
    let n = profile_xy.len();
    let mut verts = Vec::new();
    let mut tris = Vec::new();

    for i in 0..n {
        let (x0, y0) = profile_xy[i];
        let (x1, y1) = profile_xy[(i + 1) % n];
        let dx = x1 - x0;
        let dy = y1 - y0;
        let fnrm = DVec3::new(dy, -dx, 0.0).normalize_or_zero();
        let base = verts.len();
        for iv in 0..=vs {
            let z = h * (iv as f64) / (vs as f64);
            verts.push(MeshVertex {
                pos: DVec3::new(x0, y0, z),
                normal: fnrm,
                uv: DVec2::new(i as f64 / n as f64, z / h),
            });
            verts.push(MeshVertex {
                pos: DVec3::new(x1, y1, z),
                normal: fnrm,
                uv: DVec2::new((i + 1) as f64 / n as f64, z / h),
            });
        }
        for iv in 0..vs {
            let a = base + iv * 2;
            let b = a + 1;
            let c = a + 2;
            let d = a + 3;
            tris.push([a, b, d]);
            tris.push([a, d, c]);
        }
    }

    if capped {
        let mut flat = Vec::with_capacity(n * 2);
        for &(x, y) in profile_xy {
            flat.push(x);
            flat.push(y);
        }
        if let Ok(ear_idx) = earcutr::earcut(&flat, &[], 2) {
            let bot_base = verts.len();
            for &(x, y) in profile_xy {
                verts.push(MeshVertex { pos: DVec3::new(x, y, 0.0), normal: DVec3::NEG_Z, uv: DVec2::new(x, y) });
            }
            for tri in ear_idx.as_chunks::<3>().0 {
                tris.push([bot_base + tri[0], bot_base + tri[2], bot_base + tri[1]]);
            }
            let top_base = verts.len();
            for &(x, y) in profile_xy {
                verts.push(MeshVertex { pos: DVec3::new(x, y, h), normal: DVec3::Z, uv: DVec2::new(x, y) });
            }
            for tri in ear_idx.as_chunks::<3>().0 {
                tris.push([top_base + tri[0], top_base + tri[1], top_base + tri[2]]);
            }
        }
    }

    Ok(TriMesh3D { vertices: verts, indices: tris, vertex_colors: None, host: None })
}

/// Merges multiple transformed instances of a prototype mesh into a single batched TriMesh3D.
pub fn build_instanced_mesh(proto: &TriMesh3D, instances: &[([f64; 16], Option<[f32; 3]>)]) -> TriMesh3D {
    let mut verts = Vec::with_capacity(proto.vertices.len() * instances.len());
    let mut tris = Vec::with_capacity(proto.indices.len() * instances.len());
    let has_colors = proto.vertex_colors.is_some() || instances.iter().any(|(_, c)| c.is_some());
    let mut vcolors = if has_colors { Vec::with_capacity(proto.vertices.len() * instances.len()) } else { Vec::new() };

    for (mat_arr, inst_color) in instances {
        let mat = DMat4::from_cols_array(mat_arr);
        let normal = glam::DMat3::from_mat4(mat).inverse().transpose();
        let mirrored = mat.determinant() < 0.;
        let offset = verts.len();
        verts.extend(proto.vertices.iter().map(|v| MeshVertex {
            pos: mat.transform_point3(v.pos),
            normal: (normal * v.normal).normalize_or_zero(),
            uv: v.uv,
        }));
        for &[a, b, c] in &proto.indices {
            let (b, c) = if mirrored { (c, b) } else { (b, c) };
            tris.push([a + offset, b + offset, c + offset]);
        }
        if has_colors {
            if let Some(rgb) = inst_color {
                vcolors.extend(std::iter::repeat_n(*rgb, proto.vertices.len()));
            } else if let Some(ref pvc) = proto.vertex_colors {
                vcolors.extend_from_slice(pvc);
            } else {
                vcolors.extend(std::iter::repeat_n([0.75, 0.78, 0.84], proto.vertices.len()));
            }
        }
    }

    TriMesh3D {
        vertices: verts,
        indices: tris,
        vertex_colors: if has_colors { Some(vcolors) } else { None },
        host: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cone_has_finite_analytical_apex_normals_and_host() {
        let c = build_cone(DVec3::ZERO, 1.0, 0.0, 2.0, 24, 4, true);
        assert!(c.host.is_some());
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
        let opts = crate::types::RevolveOptions { clamp_full_turn: true, closed_v: true };
        let mesh = build_revolve_with_opts(&prof, (0.0, TAU * 1.5), 24, opts).unwrap();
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
        assert!(loft.host.is_some());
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
        assert!(rev.host.is_some());

        let ext = build_extrude(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)], 1.2, 2, true).unwrap();
        assert!(!ext.indices.is_empty());
    }
}
