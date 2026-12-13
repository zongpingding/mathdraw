use glam::{DVec2, DVec3};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::overlay::FloatOverlay;

use crate::hlr::CurveSegment2D;
use crate::mesh::{MeshVertex, TriMesh3D};
use crate::scene::{Curve3D, ProjectedCurve2D, ProjectedPoly2D, RenderedScene2D};
use crate::types::ParametricHost;
use crate::wrap::WrappedPolygon3D;

fn plane_frame(plane: [f64; 4]) -> Result<(DVec3, DVec3, DVec3, DVec3), String> {
    let plane = crate::geometry::clip::normalized_plane(plane).ok_or("INVALID_PLANE")?;
    let n = DVec3::new(plane[0], plane[1], plane[2]);
    let len = n.length();
    if len < 1e-12 {
        return Err("DEGENERATE_PROJECTION: target plane normal is zero".to_string());
    }
    let n_hat = n / len;
    let d_norm = plane[3] / len;
    let origin = -d_norm * n_hat;
    let ref_axis = if n_hat.z.abs() < 0.9 { DVec3::Z } else { DVec3::X };
    let u_axis = ref_axis.cross(n_hat).normalize();
    let v_axis = n_hat.cross(u_axis).normalize();
    Ok((origin, n_hat, u_axis, v_axis))
}

fn resolve_proj_dir(n_hat: DVec3, dir: Option<DVec3>) -> Result<(DVec3, f64), String> {
    let d_vec = match dir {
        Some(v) => v,
        None => n_hat,
    };
    let d_len = d_vec.length();
    if d_len < 1e-12 {
        return Err("DEGENERATE_PROJECTION: projection direction vector is zero".to_string());
    }
    let d_hat = d_vec / d_len;
    let denom = n_hat.dot(d_hat);
    if denom.abs() < 1e-9 {
        return Err("DEGENERATE_PROJECTION: projection direction is parallel to target plane".to_string());
    }
    Ok((d_hat, denom))
}

fn project_pt_along(p: DVec3, origin: DVec3, n_hat: DVec3, d_hat: DVec3, denom: f64) -> DVec3 {
    let t = -n_hat.dot(p - origin) / denom;
    p + t * d_hat
}

/// Projects a 3D polyline onto an arbitrary plane n.x + d = 0 orthogonally (dir = None)
/// or obliquely along dir (dir = Some(d)).
pub fn project_curve_onto_plane(points: &[DVec3], plane: [f64; 4], dir: Option<DVec3>) -> Result<Vec<DVec3>, String> {
    let (origin, n_hat, _, _) = plane_frame(plane)?;
    let (d_hat, denom) = resolve_proj_dir(n_hat, dir)?;
    Ok(points.iter().map(|&p| project_pt_along(p, origin, n_hat, d_hat, denom)).collect())
}

fn triangulate_shape_on_plane(
    shape: &[Vec<[f64; 2]>],
    origin: DVec3,
    n_hat: DVec3,
    u_axis: DVec3,
    v_axis: DVec3,
    out_verts: &mut Vec<MeshVertex>,
    out_tris: &mut Vec<[usize; 3]>,
) {
    if shape.is_empty() || shape[0].len() < 3 {
        return;
    }
    let mut flat = Vec::new();
    let mut holes = Vec::new();
    let base_v = out_verts.len();

    for (ring_idx, ring) in shape.iter().enumerate() {
        if ring.len() < 3 {
            continue;
        }
        if ring_idx > 0 {
            holes.push(flat.len() / 2);
        }
        for &[u, v] in ring {
            flat.push(u);
            flat.push(v);
            out_verts.push(MeshVertex { pos: origin + u * u_axis + v * v_axis, normal: n_hat, uv: DVec2::new(u, v) });
        }
    }

    if let Ok(idxs) = earcutr::earcut(&flat, &holes, 2) {
        for tri in idxs.as_chunks::<3>().0 {
            out_tris.push([base_v + tri[0], base_v + tri[1], base_v + tri[2]]);
        }
    }
}

/// Projects a 3D mesh orthogonally or obliquely onto an arbitrary plane n.x + d = 0,
/// computing an exact overlap-free 2D boolean union via i_overlay before re-triangulating.
/// Returns a valid empty TriMesh3D when the projection has zero area.
pub fn project_mesh_onto_plane(mesh: &TriMesh3D, plane: [f64; 4], dir: Option<DVec3>) -> Result<TriMesh3D, String> {
    let (origin, n_hat, u_axis, v_axis) = plane_frame(plane)?;
    let (d_hat, denom) = resolve_proj_dir(n_hat, dir)?;

    let mut subj_tris = Vec::with_capacity(mesh.indices.len());
    let eps = crate::WorldTolerance::for_mesh(mesh).degen_area_eps;
    for &[i0, i1, i2] in &mesh.indices {
        let p0 = project_pt_along(mesh.vertices[i0].pos, origin, n_hat, d_hat, denom);
        let p1 = project_pt_along(mesh.vertices[i1].pos, origin, n_hat, d_hat, denom);
        let p2 = project_pt_along(mesh.vertices[i2].pos, origin, n_hat, d_hat, denom);

        let a = [(p0 - origin).dot(u_axis), (p0 - origin).dot(v_axis)];
        let b = [(p1 - origin).dot(u_axis), (p1 - origin).dot(v_axis)];
        let c = [(p2 - origin).dot(u_axis), (p2 - origin).dot(v_axis)];
        let area2 = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area2.abs() <= eps {
            continue;
        }
        if area2 > 0.0 {
            subj_tris.push([a, b, c]);
        } else {
            subj_tris.push([a, c, b]);
        }
    }

    if subj_tris.is_empty() {
        return Ok(TriMesh3D::new());
    }

    let refs: Vec<_> = subj_tris.iter().map(|t| t.as_slice()).collect();
    let shapes = FloatOverlay::with_subj(&refs).overlay(OverlayRule::Union, FillRule::NonZero);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for shape in &shapes {
        triangulate_shape_on_plane(shape, origin, n_hat, u_axis, v_axis, &mut vertices, &mut indices);
    }

    Ok(TriMesh3D { vertices, indices, vertex_colors: None, host: None })
}

fn split_periodic_uv(pts: &[DVec2], u_min: f64, u_max: f64) -> Vec<Vec<DVec2>> {
    if pts.len() < 2 {
        return Vec::new();
    }
    let period = u_max - u_min;
    let half = 0.5 * period;
    let mut chains: Vec<Vec<DVec2>> = Vec::new();
    let mut cur = vec![pts[0]];

    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let du = b.x - a.x;
        if du.abs() <= half {
            cur.push(b);
            continue;
        }
        // Interpolate crossing at the periodic boundary u_min / u_max.
        let (seam_a, seam_b, adj_du) = if du > 0.0 { (u_min, u_max, du - period) } else { (u_max, u_min, du + period) };
        let t = if adj_du.abs() > 1e-12 { ((seam_a - a.x) / adj_du).clamp(0.0, 1.0) } else { 0.5 };
        let v_cross = a.y + t * (b.y - a.y);
        cur.push(DVec2::new(seam_a, v_cross));
        if cur.len() >= 2 {
            chains.push(cur);
        }
        cur = vec![DVec2::new(seam_b, v_cross), b];
    }
    if cur.len() >= 2 {
        chains.push(cur);
    }
    chains
}

/// Split at every excluded interval, including departures from a vertex on a plane.
fn clip_polyline_to_host_planes(host: &ParametricHost, pts: &[DVec3]) -> Vec<Vec<DVec3>> {
    if host.clip_planes.is_empty() {
        return vec![pts.to_vec()];
    }
    let mut chains: Vec<Vec<DVec3>> = Vec::new();
    let mut cur: Vec<DVec3> = Vec::new();
    for pair in pts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let Some((lo, hi)) = crate::geometry::clip::interval(a, b, &host.clip_planes) else {
            if !cur.is_empty() {
                chains.push(std::mem::take(&mut cur));
            }
            continue;
        };
        if cur.is_empty() {
            cur.push(a.lerp(b, lo));
        }
        cur.push(a.lerp(b, hi));
        if hi < 1. {
            chains.push(std::mem::take(&mut cur));
        }
    }
    if cur.len() >= 2 {
        chains.push(cur);
    }
    chains
}

fn unwrap_faces(host: &ParametricHost, wp: &WrappedPolygon3D, screen: impl Fn(DVec2) -> DVec2) -> Vec<[DVec2; 3]> {
    use crate::geometry::clip::{clip_weights, distance};
    let mut tris = Vec::new();
    let mut weights = Vec::with_capacity(6);
    for ids in &wp.triangles {
        let points = ids.map(|i| wp.vertices_3d[i]);
        let uv = ids.map(|i| wp.uv_vertices.get(i).copied().unwrap_or_else(|| host.inverse_uv(wp.vertices_3d[i])));
        weights.clear();
        weights.extend([DVec3::X, DVec3::Y, DVec3::Z]);
        for &plane in &host.clip_planes {
            clip_weights(&mut weights, DVec3::from_array(points.map(|p| distance(plane, p))));
        }
        let point = |w: DVec3| screen(uv[0] * w.x + uv[1] * w.y + uv[2] * w.z);
        for i in 2..weights.len() {
            tris.push([weights[0], weights[i - 1], weights[i]].map(point));
        }
    }
    tris
}

fn uv_chains(host: &ParametricHost, pts: &[DVec3]) -> Vec<Vec<DVec2>> {
    let mut uv = Vec::with_capacity(pts.len());
    for &p in pts {
        uv.push(host.inverse_uv_seeded(p, uv.last().copied()));
    }
    let ((u0, u1), (v0, v1)) = host.uv_bounds();
    let chains = if host.u_periodic.is_some() { split_periodic_uv(&uv, u0.min(u1), u0.max(u1)) } else { vec![uv] };
    if host.v_periodic.is_none() {
        return chains;
    }
    let flip = |p: DVec2| DVec2::new(p.y, p.x);
    let mut result = Vec::new();
    for chain in chains {
        let swapped: Vec<_> = chain.into_iter().map(flip).collect();
        for part in split_periodic_uv(&swapped, v0.min(v1), v0.max(v1)) {
            result.push(part.into_iter().map(flip).collect());
        }
    }
    result
}

/// Unwrap curves and decals into the host domain, splitting curves at periodic seams.
pub fn unwrap_uv_scene(
    host: &ParametricHost,
    curves_3d: &[Curve3D],
    wrapped_polys_3d: &[WrappedPolygon3D],
    viewport_pt: (f64, f64),
) -> RenderedScene2D {
    let (w, h) = viewport_pt;
    let pad = 16.0;
    let ((u_min, u_max), (v_min, v_max)) = host.uv_bounds();
    let span = |x: f64| if x.abs() < f64::EPSILON { 1. } else { x };
    let to_screen = |uv: DVec2| {
        let sx = pad + ((uv.x - u_min) / span(u_max - u_min)) * (w - 2.0 * pad);
        let sy = pad + ((uv.y - v_min) / span(v_max - v_min)) * (h - 2.0 * pad);
        DVec2::new(sx, sy)
    };

    let mut out_curves = Vec::new();
    for c in curves_3d {
        for valid_pts in clip_polyline_to_host_planes(host, &c.points) {
            for piece in uv_chains(host, &valid_pts) {
                out_curves.push(ProjectedCurve2D {
                    visible_clip: Vec::new(),
                    segments: vec![CurveSegment2D {
                        colors: None,
                        points: piece.into_iter().map(to_screen).collect(),
                        visible: true,
                    }],
                    visible_stroke: c.visible_stroke.clone(),
                    hidden_stroke: None,
                });
            }
        }
    }
    let mut out_polys = Vec::new();
    for wp in wrapped_polys_3d {
        let tris = unwrap_faces(host, wp, to_screen);
        if !tris.is_empty() {
            let contours = crate::scene::dissolve_tris_to_contours(&tris);
            out_polys.push(ProjectedPoly2D { tris: Vec::new(), contours, color: wp.fill_visible, front_facing: true });
        }
    }

    RenderedScene2D {
        viewport_pt,
        meshes: Vec::new(),
        wrapped_polys: out_polys,
        wrapped_rasters: Vec::new(),
        labels: Vec::new(),
        hidden_markers: Vec::new(),
        overlays_2d: Vec::new(),
        curves: out_curves,
        tuning: crate::types::TuningSpec::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::SphereSpec;

    #[test]
    fn oblique_parallel_projection_returns_degenerate_error() {
        let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.0, u_segs: 16, v_segs: 10 });
        let plane = [0.0, 0.0, 1.0, 2.0];
        let err =
            project_mesh_onto_plane(&sph, plane, Some(DVec3::X)).expect_err("parallel oblique projection must fail");
        assert!(err.contains("DEGENERATE_PROJECTION"));
    }

    #[test]
    fn sphere_projection_union_is_overlap_free_on_xy_plane() {
        let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.0, u_segs: 24, v_segs: 12 });
        let plane = [0.0, 0.0, 1.0, 2.0];
        let proj = project_mesh_onto_plane(&sph, plane, None).expect("ortho projection");
        assert!(!proj.indices.is_empty());
        for v in &proj.vertices {
            assert!((v.pos.z - (-2.0)).abs() < 1e-9);
        }
    }

    #[test]
    fn departure_exactly_on_clip_plane_does_not_bridge_gap() {
        let mut host = ParametricHost::cylinder(1, [0.; 3], 1., (-2., 2.));
        host.clip_planes.push([0., 0., -1., 0.]);
        let pts = [DVec3::X - DVec3::Z, DVec3::X, DVec3::X + DVec3::Z, DVec3::Y, DVec3::Y - DVec3::Z];
        let pieces = clip_polyline_to_host_planes(&host, &pts);
        assert_eq!(pieces, vec![pts[..2].to_vec(), pts[3..].to_vec()]);
    }

    #[test]
    fn periodic_uv_unwrap_splits_seam_cleanly() {
        let host = ParametricHost::cylinder(1, [0.0, 0.0, 0.0], 1.0, (-2.0, 2.0));
        let pts = vec![DVec2::new(2.9, 0.0), DVec2::new(-2.9, 1.0)];
        let chains = split_periodic_uv(&pts, -std::f64::consts::PI, std::f64::consts::PI);
        assert_eq!(chains.len(), 2);
        let _ = host;
    }
}
