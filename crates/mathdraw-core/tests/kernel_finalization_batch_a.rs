use glam::{DMat4, DVec3};
use mathdraw_core::*;

fn sphere(r: f64, u: usize, v: usize) -> TriMesh3D {
    TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: r, u_segs: u, v_segs: v })
}

fn unit_box(size: f64) -> TriMesh3D {
    let h = 0.5 * size;
    ProfileRegion { outer: vec![[-h, -h], [h, -h], [h, h], [-h, h]], holes: vec![] }
        .mesh_extrude(ExtrudeSpec { height: size, v_segs: 1, capped: true })
        .unwrap()
        .translate(DVec3::new(0.0, 0.0, -h))
        .unwrap()
}

#[test]
fn f01_topology_validation_and_coincident_shell_separation() {
    let sphere = sphere(1.0, 16, 12);
    assert!(sphere.validate().is_ok());
    assert!(is_watertight_mesh(&sphere));

    // Two coincident independent instances must stay topologically separate.
    let id = DMat4::IDENTITY.to_cols_array();
    let doubled_inst = build_instanced_mesh(&sphere, &[(id, None), (id, None)]).unwrap();
    assert!(doubled_inst.validate().is_ok());
    assert!(is_watertight_mesh(&doubled_inst));

    // Out-of-bounds vertex index must fail validate and safely return false in is_watertight_mesh.
    let mut bad_idx = sphere.clone();
    bad_idx.indices[0][2] = bad_idx.vertices.len() + 5;
    assert!(matches!(bad_idx.validate(), Err(MeshValidationError::VertexIndexOutOfBounds { .. })));
    assert!(!is_watertight_mesh(&bad_idx));

    // Non-finite vertex position must fail validate.
    let mut bad_nan = sphere.clone();
    bad_nan.vertices[0].pos.x = f64::NAN;
    assert!(matches!(bad_nan.validate(), Err(MeshValidationError::NonFiniteVertex(0))));
    assert!(!is_watertight_mesh(&bad_nan));

    // Same topo_id assigned to two far-apart vertices must fail validate.
    let mut bad_topo = sphere.clone();
    let mut ids: Vec<u32> = (0..bad_topo.vertices.len()).map(|i| bad_topo.topo_of(i).unwrap()).collect();
    let far = (0..bad_topo.vertices.len())
        .find(|&i| bad_topo.vertices[i].pos.distance(bad_topo.vertices[0].pos) > 1.0)
        .unwrap();
    ids[far] = ids[0];
    bad_topo.topology = TopologyMap::Indexed(ids);
    assert!(matches!(bad_topo.validate(), Err(MeshValidationError::TopologyPositionMismatch { .. })));
    assert!(!is_watertight_mesh(&bad_topo));

    // Attribute length mismatch must fail validate.
    let mut bad_len = sphere.clone();
    bad_len.vertex_colors = Some(vec![[1.0, 0.0, 0.0]]);
    assert!(matches!(bad_len.validate(), Err(MeshValidationError::AttributeLengthMismatch { .. })));
    assert!(!is_watertight_mesh(&bad_len));
}

#[test]
fn f03_fallible_affine_transform_chain_and_atomicity() {
    let sphere = sphere(1.0, 16, 12);

    // Extreme uniform scales must succeed.
    assert!(sphere.transform_affine(DMat4::from_scale(DVec3::splat(1e-5))).is_ok());
    assert!(sphere.transform_affine(DMat4::from_scale(DVec3::splat(1e5))).is_ok());

    // Ill-conditioned anisotropic scale, projective bottom row, NaN, and zero scale must fail.
    let ill = DMat4::from_scale(DVec3::new(1.0, 1.0, 1e-15));
    assert!(sphere.transform_affine(ill).is_err());
    let mut proj = DMat4::IDENTITY;
    proj.x_axis.w = 0.25;
    assert!(matches!(sphere.transform_affine(proj), Err(TransformError::NonAffineBottomRow)));
    assert!(matches!(
        sphere.transform_affine(DMat4::from_scale(DVec3::new(f64::NAN, 1.0, 1.0))),
        Err(TransformError::NonFinite)
    ));
    assert!(sphere.transform_affine(DMat4::from_scale(DVec3::new(1.0, 0.0, 1.0))).is_err());

    // Two individually valid transforms whose composition is ill-conditioned must fail on the second step.
    let s_step = DMat4::from_scale(DVec3::new(1.0, 1.0, 1e-8));
    let once = sphere.transform_affine(s_step).expect("single 1e-8 scale passes");
    assert!(once.transform_affine(s_step).is_err(), "composed 1e-16 scale must fail");

    // build_instanced_mesh fails atomically with the failing instance index.
    let ok_mat = DMat4::IDENTITY.to_cols_array();
    let bad_mat = ill.to_cols_array();
    let err = build_instanced_mesh(&sphere, &[(ok_mat, None), (bad_mat, None)]).unwrap_err();
    assert!(matches!(err, TransformError::InstanceFailed { index: 1, .. }));

    // Mirror + shear preserves implicit zero-level-set and watertightness.
    let mut shear_mirror = DMat4::from_scale(DVec3::new(-1.0, 1.0, 1.0));
    shear_mirror.y_axis.x = 0.35;
    let mirrored = sphere.transform_affine(shear_mirror).unwrap();
    assert!(is_watertight_mesh(&mirrored));
    let surf = mirrored.primary_chart().unwrap();
    for v in &mirrored.vertices {
        let ev = surf.eval_implicit_world(v.pos).unwrap();
        assert!(ev.f_world.abs() < 1e-6, "implicit residual after mirror+shear: {}", ev.f_world);
    }
}

#[test]
fn f04_hollow_sphere_all_faces_oriented_and_color_seam_preserved() {
    let outer = sphere(2.0, 20, 14);
    let inner = sphere(0.9, 16, 12);
    let outer_sid = outer.surfaces[0].support_id;
    let inner_sid = inner.surfaces[0].support_id;
    let hollow = boolean_meshes(BoolOp::Difference, &outer, &inner).unwrap();
    assert!(hollow.validate().is_ok());
    assert!(is_watertight_mesh(&hollow));

    let provs = hollow.face_sources.as_ref().expect("hollow sphere must have face_sources");
    assert_eq!(provs.len(), hollow.indices.len());
    let mut outer_cnt = 0usize;
    let mut inner_cnt = 0usize;
    for fs in provs {
        let sid = hollow.surfaces[fs.surface as usize].support_id;
        if sid == outer_sid {
            assert!(!fs.flipped, "every outer sphere face must have flipped=false");
            outer_cnt += 1;
        } else if sid == inner_sid {
            assert!(fs.flipped, "every inner cavity face must have flipped=true");
            inner_cnt += 1;
        } else {
            panic!("unexpected surface id in hollow sphere difference");
        }
    }
    assert!(outer_cnt > 0 && inner_cnt > 0);

    // Color seam preservation: cube with red top (+z) and blue bottom (-z) sharing seam vertices via TopologyMap.
    let cube = unit_box(2.0);
    let colors: Vec<[f32; 3]> =
        cube.vertices.iter().map(|v| if v.normal.z > 0.5 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] }).collect();
    let colored_cube = cube.with_vertex_colors(colors);
    let cut = split_mesh(
        &colored_cube,
        Cutter::Plane { plane: [1.0, 0.0, 0.0, 0.0], spec: Default::default() },
        SplitSpec { solver: GeometrySolver::Manifold, ..Default::default() },
    )
    .unwrap();
    let neg_cols = cut.negative.vertex_colors.as_ref().expect("colors preserved through Manifold");
    let has_red = neg_cols.iter().any(|c| c[0] > 0.9 && c[2] < 0.1);
    let has_blue = neg_cols.iter().any(|c| c[2] > 0.9 && c[0] < 0.1);
    assert!(
        neg_cols.iter().enumerate().any(|(i, r)| r[0] > 0.9
            && neg_cols
                .iter()
                .enumerate()
                .any(|(j, b)| { b[2] > 0.9 && cut.negative.topo_of(i) == cut.negative.topo_of(j) })),
        "the same topology point needs distinct red and blue corners"
    );
    assert!(has_red && has_blue, "both sides of a color seam must survive Manifold boolean");
}

#[test]
fn f05_retained_domain_chart_errors_and_planar_cut_success() {
    // 1. Chartless mesh -> NoSurfaceChart
    let mut no_chart = unit_box(1.0);
    no_chart.surfaces.clear();
    no_chart.face_sources = None;
    assert_eq!(no_chart.primary_chart().unwrap_err(), ChartError::NoSurfaceChart);

    // 2. Sphere - Cylinder -> two active charts -> AmbiguousSurfaceChart
    let sphere = sphere(1.5, 20, 14);
    let cyl = TriMesh3D::cylinder(CylinderSpec {
        center: DVec3::ZERO,
        radius: 0.6,
        z_min: -2.0,
        z_max: 2.0,
        u_segs: 20,
        v_segs: 2,
        capped: true,
    });
    let drilled = boolean_meshes(BoolOp::Difference, &sphere, &cyl).unwrap();
    assert!(matches!(drilled.primary_chart(), Err(ChartError::AmbiguousSurfaceChart)));

    // 3. Sphere cut by non-planar implicit surface -> unique chart with UnresolvedTrimDomain
    let split_imp = split_mesh(
        &sphere,
        Cutter::Implicit {
            eq: "z - 0.15*sin(2*x)",
            spec: ImplicitCutSpec { level: 0.0, edge_length: Some(0.25), tolerance: None },
        },
        Default::default(),
    )
    .unwrap();
    assert!(matches!(split_imp.negative.primary_chart(), Err(ChartError::UnresolvedTrimDomain)));

    // 4. Planar-cut sphere -> valid PlanarClipped chart succeeds
    let split_pl = split_mesh(
        &sphere,
        Cutter::Plane { plane: [0.0, 0.0, 1.0, 0.0], spec: Default::default() },
        Default::default(),
    )
    .unwrap();
    let chart = split_pl.negative.primary_chart().expect("planar-cut sphere must retain a valid chart");
    assert!(matches!(chart.retained_domain(), RetainedDomain::PlanarHalfSpaces));
}
