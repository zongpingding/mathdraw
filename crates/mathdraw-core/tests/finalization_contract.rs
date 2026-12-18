use glam::DVec3;
use mathdraw_core::{
    parse_obj_bytes, split_mesh, validate_ssi_singularity_candidates, Cutter, Expr, GeometrySolver, MeshImportSpec,
    PlaneCutSpec, SplitSpec,
};

#[test]
fn zero_gradient_positive_function_never_yields_a_root() {
    let z = Expr::parse_implicit("z").unwrap();
    for eq in ["x*x+1", "1e-15*(x*x+1)"] {
        let f = Expr::parse_implicit(eq).unwrap();
        let result = validate_ssi_singularity_candidates(vec![[0.0; 3]], &f, &z, 1e-10);
        assert!(result.is_err(), "false candidate for {eq}");
    }
    let xy = Expr::parse_implicit("x*y").unwrap();
    let ok = validate_ssi_singularity_candidates(vec![[0.0; 3]], &xy, &z, 1e-10);
    assert_eq!(ok.unwrap(), vec![[0.0; 3]]);
}

#[test]
fn normals_must_not_change_obj_connectivity() {
    let obj = b"v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 0\nv -1 0 0\nv 0 -1 0\n\
                vn 0 0 1\nf 1//1 2//1 3//1\nf 4//1 5//1 6//1\n";
    for recompute_normals in [false, true] {
        let opts = MeshImportSpec { recompute_normals, ..Default::default() };
        let m = parse_obj_bytes(obj, opts).unwrap();
        assert_eq!(m.validate().unwrap(), 6);
    }
}

#[test]
fn distinct_indices_do_not_make_a_collinear_triangle_valid() {
    let mut m = parse_obj_bytes(b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n", Default::default()).unwrap();
    let [a, b, c] = m.indices[0];
    m.vertices[a].pos = DVec3::ZERO;
    m.vertices[b].pos = DVec3::X;
    m.vertices[c].pos = DVec3::X * 2.0;
    assert!(m.validate().is_err());
}

#[test]
fn open_cut_cannot_silently_claim_to_be_capped() {
    let mesh = parse_obj_bytes(b"v -1 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n", Default::default()).unwrap();
    let cut = |cut_cap| {
        let c = Cutter::Plane { plane: [1.0, 0.0, 0.0, 0.0], spec: PlaneCutSpec { cut_cap, ..Default::default() } };
        split_mesh(&mesh, c, SplitSpec { solver: GeometrySolver::LightCut, ..Default::default() })
    };
    let open = cut(false).unwrap();
    assert!(!open.negative.indices.is_empty() && !open.positive.indices.is_empty());
    assert!(cut(true).is_err());
}

#[test]
fn lightcut_rejects_invalid_index_before_clipping() {
    let mut mesh = parse_obj_bytes(b"v -1 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n", Default::default()).unwrap();
    mesh.indices[0][2] = 3;
    let cutter = Cutter::Plane { plane: [1., 0., 0., 0.], spec: PlaneCutSpec::default() };
    assert!(split_mesh(&mesh, cutter, SplitSpec::default()).is_err());
}

#[test]
fn sparse_mapping_is_rejected_before_allocation() {
    let mut mesh = parse_obj_bytes(b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n", Default::default()).unwrap();
    mesh.topology = mathdraw_core::geometry::topology::TopologyMap::Indexed(vec![0, 2, 3]);
    assert!(mesh.validate().is_err());
}

#[test]
fn transforms_and_markers_reject_invalid_placements() {
    use mathdraw_core::{markers::build_curve_cone_mesh, ColorRgba};
    let m = parse_obj_bytes(b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n", Default::default()).unwrap();
    assert!(m.rotate_quat(glam::DQuat::from_xyzw(0., 0., 0., 0.)).is_err());
    assert!(m.translate(DVec3::NAN).is_err());
    assert_eq!(m.topo_of(3), None);
    let mut huge = m.clone();
    huge.vertices[0].pos.x = f64::MAX;
    assert!(huge.scale(DVec3::splat(2.)).is_err());
    assert!(build_curve_cone_mesh(DVec3::ZERO, DVec3::ZERO, 1., 1., ColorRgba::rgb(0., 0., 0.)).is_err());
}

#[test]
fn direct_wrap_refuses_unresolved_domains() {
    use mathdraw_core::{wrap_asset_onto_host, Asset2D, ChartError, SphereSpec, TriMesh3D, UVRect};
    let sphere = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1., u_segs: 16, v_segs: 8 });
    let host = sphere.primary_chart().unwrap().with_nonplanar_cut();
    let rect = UVRect { u_min: 0., u_max: 1., v_min: 0., v_max: 1. };
    let asset = Asset2D::Vector { width_pt: 1., height_pt: 1., shapes: vec![] };
    assert!(matches!(
        wrap_asset_onto_host(&host, rect, Default::default(), &asset, Default::default()),
        Err(ChartError::UnresolvedTrimDomain)
    ));
}
