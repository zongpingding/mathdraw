//! Resolve self-hits of curves on complete bilinear parameter cells.
use crate::tolerance::{angular, WorldTolerance};
use crate::{surface::SurfaceGeometry, TriMesh3D};
use glam::{DMat3, DVec3};
use parry3d_f64::shape::TriMesh;

pub(super) struct GridRange {
    start: usize,
    end: usize,
    stride: usize,
}

pub(super) fn ranges(meshes: &[&TriMesh3D]) -> Vec<GridRange> {
    let mut first = 0;
    let mut grids = Vec::new();
    for mesh in meshes {
        let start = first;
        first += mesh.indices.len();
        let [surface] = mesh.surfaces.as_slice() else { continue };
        let SurfaceGeometry::SampledGrid(grid) = surface.geometry.as_ref() else { continue };
        if grid.is_planar || grid.points.len() != mesh.vertices.len() || mesh.grid_edges.is_none() {
            continue;
        }
        if !mesh
            .vertices
            .iter()
            .zip(&grid.points)
            .all(|(v, p)| v.pos == surface.placement.to_world_point(DVec3::from_array(*p)))
        {
            continue;
        }
        grids.push(GridRange { start, end: first, stride: grid.u_count });
    }
    grids
}

// Require both original triangles of an intact cell. A clipped or trimmed
// triangle cannot authorize discarding an occluder outside its own domain.
pub(super) fn self_hit(grids: &[GridRange], mesh: &TriMesh, id: usize, point: DVec3, view: DVec3, bias: f64) -> bool {
    let Some(grid) = grids.get(grids.partition_point(|g| g.end <= id)).filter(|g| id >= g.start) else {
        return false;
    };
    let mut ids = mesh.indices()[id];
    ids.sort_unstable();
    let [a, mid, d] = ids;
    let b = a + 1;
    let c = a + grid.stride as u32;
    if d != c + 1 || (mid != b && mid != c) {
        return false;
    }
    let (partner, expected) = if mid == b { (id + 1, c) } else { (id.saturating_sub(1), b) };
    if !(grid.start..grid.end).contains(&partner) {
        return false;
    }
    let mut other = mesh.indices()[partner];
    other.sort_unstable();
    if other != [a, expected, d] {
        return false;
    }
    let corners = [a, b, c, d].map(|i| DVec3::from_array(mesh.vertices()[i as usize].coords.into()));
    only_origin(corners, point, view, bias)
}

// In the cell basis the patch has coordinates (u,v,uv). For a ray starting
// on that patch, t=0 is one root. Test the other root before ignoring a hit.
fn only_origin([a, b, c, d]: [DVec3; 4], point: DVec3, view: DVec3, bias: f64) -> bool {
    let (u, v, w) = (b - a, c - a, a - b - c + d);
    let basis = DMat3::from_cols(u, v, w);
    let size = u.length().max(v.length()).max(w.length());
    if basis.determinant().abs() <= angular::JACOBIAN_REL_DET_EPS * size.powi(3) {
        return false;
    }
    let inverse = basis.inverse();
    let p = inverse * (point - a);
    let inside = |x: DVec3| (0.0..=1.).contains(&x.x) && (0.0..=1.).contains(&x.y);
    if !inside(p) || (p.x * p.y - p.z).abs() * w.length() > WorldTolerance::GRID_INVERSE_REL_EPS * size {
        return false;
    }
    let r = inverse * view;
    let linear = r.z - p.x * r.y - p.y * r.x;
    if r.x * r.y == 0. {
        return linear != 0.;
    }
    let t = linear / (r.x * r.y);
    t < bias || !inside(p + r * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{mesh::ParamSurfaceGrid, CameraSpec, TuningSpec, VisibilityContext};

    #[test]
    fn saddle_ruling_has_no_false_gap_and_keeps_real_blockers() {
        let mut points = Vec::new();
        for j in -14..=14 {
            for i in -14..=14 {
                let (x, y) = (i as f64 / 14., j as f64 / 14.);
                points.push([x, y, x * y]);
            }
        }
        let surface = TriMesh3D::from_param_grid(ParamSurfaceGrid {
            u_count: 29,
            v_count: 29,
            u_range: (-1., 1.),
            v_range: (-1., 1.),
            points,
            normals: Vec::new(),
            u_periodic: false,
            v_periodic: false,
        });
        let eye = DVec3::new(4.2, -3.8, 2.8);
        let camera = CameraSpec::perspective(eye, DVec3::new(0., 0., -0.06), 34.);
        let context =
            |meshes: &[&TriMesh3D]| VisibilityContext::build(meshes, camera, (340., 270.), TuningSpec::default());
        let visibility = context(&[&surface]);
        let ruling = |x| DVec3::new(x, 0.42, x * 0.42);
        for x in [-0.2246, -0.2025, -0.1805, -0.1674, -0.1565] {
            assert!(visibility.point_visible(ruling(x)), "self-hit at {x}");
        }
        assert!(!visibility.point_visible(ruling(-0.6)));
        let blocker = TriMesh3D::sphere(crate::SphereSpec {
            center: ruling(-0.1805).lerp(eye, 0.25),
            radius: 0.2,
            u_segs: 12,
            v_segs: 8,
        });
        assert!(!context(&[&surface, &blocker]).point_visible(ruling(-0.1805)));
    }

    #[test]
    fn another_intersection_in_the_same_bilinear_cell_blocks_the_ray() {
        let cell = [DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::ONE];
        let p = DVec3::new(0.25, 0.25, 0.0625);
        let other = DVec3::new(0.75, 0.75, 0.5625);
        assert!(!only_origin(cell, p, (other - p).normalize(), 0.01));
        assert!(only_origin(cell, p, (p - other).normalize(), 0.01));
        assert!(!only_origin(cell, p - DVec3::Z, DVec3::Z, 0.01));
    }
}
