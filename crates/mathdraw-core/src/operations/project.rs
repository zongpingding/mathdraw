use crate::tolerance::angular;
use glam::{DVec2, DVec3};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::overlay::FloatOverlay;

use crate::mesh::{MeshVertex, TriMesh3D};

fn plane_frame(plane: [f64; 4]) -> Result<(DVec3, DVec3, DVec3, DVec3), String> {
    let plane = crate::geometry::clip::normalized_plane(plane).ok_or("INVALID_PLANE")?;
    let n = DVec3::new(plane[0], plane[1], plane[2]);
    let len = n.length();
    if len < angular::DIRECTION_LEN_MIN {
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
    if d_len < angular::DIRECTION_LEN_MIN {
        return Err("DEGENERATE_PROJECTION: projection direction vector is zero".to_string());
    }
    let d_hat = d_vec / d_len;
    let denom = n_hat.dot(d_hat);
    if denom.abs() < angular::PARALLEL_DOT_EPS {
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

    Ok(TriMesh3D {
        grid_edges: None,
        vertices,
        indices,
        vertex_colors: None,
        surfaces: Vec::new(),
        face_sources: None,
        topology: crate::geometry::topology::TopologyMap::Identity,
        edges: None,
    })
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
        use crate::*;
        let host = crate::surface::SurfaceInstance::cylinder(DVec3::ZERO, 1., (-2., 2.));
        let host = host.with_clip_plane([0., 0., -1., 0.]);
        let points = vec![DVec3::X - DVec3::Z, DVec3::X, DVec3::X + DVec3::Z, DVec3::Y, DVec3::Y - DVec3::Z];
        let line = Curve3D {
            points,
            visible_stroke: StrokeStyle::solid(ColorRgba::rgb(1., 0., 0.), 1.),
            hidden_stroke: None,
            engineering_lines: false,
            vertex_colors: None,
            markers: vec![],
        };
        let p = unwrap_items(&host, &[UVItem::Curve(line)], (200., 200.), None).unwrap();
        assert_eq!(p.curves[0].segments.len(), 2);
    }
}
