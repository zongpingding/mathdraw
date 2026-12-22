// The same indexed vertices serve both the hard-edged and smooth constructors.
use glam::DVec3;
use mathdraw_core::{build_polyhedron, parse_obj_bytes, MeshImportSpec, PolyhedronSpec, TriMesh3D};

fn spec(deg: f64) -> PolyhedronSpec {
    PolyhedronSpec { crease_angle_deg: Some(deg) }
}

fn corners(mesh: &TriMesh3D) -> Vec<(DVec3, DVec3)> {
    mesh.indices.iter().flatten().map(|&index| (mesh.vertices[index].pos, mesh.vertices[index].normal)).collect()
}

#[test]
fn crease_angle_only_blends_shared_corners_and_weights_by_area() {
    let p = [DVec3::ZERO, DVec3::X, 2.0 * DVec3::Y, DVec3::Z];
    let fs = [vec![0, 1, 2], vec![1, 0, 3]];
    let flat = build_polyhedron(&p, &fs, PolyhedronSpec::default()).unwrap();
    let sharp = build_polyhedron(&p, &fs, spec(45.0)).unwrap();
    let smooth = build_polyhedron(&p, &fs, spec(100.0)).unwrap();
    assert_eq!(corners(&flat), corners(&sharp));
    assert_eq!(smooth.validate().unwrap(), 4);
    assert_eq!(sharp.topology, smooth.topology);
    assert_eq!(sharp.indices, smooth.indices);
    let blended = (2.0 * DVec3::Z + DVec3::Y).normalize();
    for ((pt, hard), (pos, normal)) in corners(&flat).into_iter().zip(corners(&smooth)) {
        assert_eq!(pt, pos);
        if pt == p[0] || pt == p[1] {
            assert_eq!(normal, blended);
            assert_ne!(normal, hard);
        } else {
            assert_eq!(normal, hard);
        }
    }
}

#[test]
fn nonplanar_quad_keeps_the_same_triangulation_as_obj_and_hard_faces() {
    let p = [DVec3::ZERO, DVec3::X, DVec3::ONE, DVec3::Y];
    let fs = [vec![0, 1, 2, 3]];
    let flat = build_polyhedron(&p, &fs, PolyhedronSpec::default()).unwrap();
    let smooth = build_polyhedron(&p, &fs, spec(100.0)).unwrap();
    let obj = parse_obj_bytes(
        b"v 0 0 0\nv 1 0 0\nv 1 1 1\nv 0 1 0\nf 1 2 3 4\n",
        MeshImportSpec { crease_angle_deg: 100.0, recompute_normals: true, normalize_unit: false },
    )
    .unwrap();
    assert_eq!(corners(&obj), corners(&smooth));
    assert_eq!(obj.topology, smooth.topology);
    let hard = corners(&flat);
    assert!(hard.iter().all(|v| v.1 == hard[0].1));
    let corners = corners(&smooth);
    assert!(corners.iter().any(|v| v.1 != corners[0].1));
    assert!(hard.iter().zip(corners).all(|(a, b)| a.0 == b.0));
}

#[test]
fn smooth_faces_do_not_weld_equal_positions_with_different_indices() {
    let p = [DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::ZERO, DVec3::X, DVec3::Z];
    let fs = [vec![0, 1, 2], vec![4, 3, 5]];
    let smooth = build_polyhedron(&p, &fs, spec(180.0)).unwrap();
    assert_eq!(smooth.validate().unwrap(), 6);
    assert_eq!(corners(&smooth), corners(&build_polyhedron(&p, &fs, PolyhedronSpec::default()).unwrap()));
}

#[test]
fn smooth_faces_reject_invalid_angles_positions_and_indices() {
    let p = [DVec3::ZERO, DVec3::X, DVec3::Y];
    let fs = [vec![0, 1, 2]];
    for deg in [f64::NAN, f64::INFINITY, -1.0, 181.0] {
        assert!(build_polyhedron(&p, &fs, spec(deg)).is_err());
    }
    for faces in [vec![], vec![vec![0, 1]], vec![vec![0, 1, 7]], vec![vec![0, 1, 1]]] {
        assert!(build_polyhedron(&p, &faces, spec(100.)).is_err());
    }
    assert!(build_polyhedron(&[p[0], p[1], DVec3::NAN], &fs, spec(0.)).is_err());
    assert!(build_polyhedron(&p, &fs, spec(0.)).is_ok());
}
