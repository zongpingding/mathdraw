use std::f64::consts::PI;

use glam::{DMat4, DVec3};
use mathdraw_core::{
    boolean_meshes_with, build_cone, build_instanced_mesh, build_loft, build_polyhedron, build_revolve_with,
    is_watertight_mesh, split_mesh, sweep_profile, unwrap_items, wrap_asset_onto_host, Asset2D, BoolOp, BoolSpec,
    ColorRgba, ConeSpec, Cutter, CylinderSpec, ExtrudeSpec, GeometrySolver, Profile2D, ProfileRegion, RevolveSpec,
    SphereSpec, SplitSpec, SweepSpec, TriMesh3D, UVItem, UVRect, VectorShape2D, WrapSpec, WrapStyle,
};

fn signed_volume(mesh: &TriMesh3D) -> f64 {
    let mut total = 0.0;
    for &[i0, i1, i2] in &mesh.indices {
        let a = mesh.vertices[i0].pos;
        let b = mesh.vertices[i1].pos;
        let c = mesh.vertices[i2].pos;
        total += a.dot(b.cross(c)) / 6.0;
    }
    total
}

fn assert_finite_mesh(label: &str, mesh: &TriMesh3D) {
    assert!(!mesh.vertices.is_empty(), "{label}: empty vertices");
    assert!(!mesh.indices.is_empty(), "{label}: empty indices");
    for v in &mesh.vertices {
        assert!(v.pos.is_finite(), "{label}: non-finite pos");
        assert!(v.normal.is_finite(), "{label}: non-finite normal");
        assert!(v.uv.is_finite(), "{label}: non-finite uv");
    }
}

fn assert_grid_edges_valid(label: &str, mesh: &TriMesh3D) {
    let Some(edges) = &mesh.grid_edges else { return };
    assert_eq!(edges.len(), mesh.indices.len(), "{label}: grid_edges length mismatch");
    assert!(edges.iter().all(|&m| m <= 0b111), "{label}: invalid grid_edges bitmask");
}

fn closed_generators() -> Vec<(&'static str, TriMesh3D)> {
    let cyl = TriMesh3D::cylinder(CylinderSpec {
        center: DVec3::ZERO,
        radius: 0.7,
        z_min: -0.8,
        z_max: 0.8,
        u_segs: 24,
        v_segs: 4,
        capped: true,
    });
    let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 0.8, u_segs: 24, v_segs: 12 });
    let cone = build_cone(ConeSpec {
        center: DVec3::new(0.0, 0.0, -0.6),
        r_bottom: 0.7,
        r_top: 0.0,
        height: 1.4,
        u_segs: 24,
        v_segs: 6,
        capped: true,
        apex_eps_ratio: 0.0,
    });
    let poly = build_polyhedron(
        &[
            DVec3::new(0.0, 0.0, 0.8),
            DVec3::new(1.0, 0.0, -0.5),
            DVec3::new(-0.5, 0.8660254, -0.5),
            DVec3::new(-0.5, -0.8660254, -0.5),
        ],
        &[vec![0, 1, 2], vec![0, 2, 3], vec![0, 3, 1], vec![1, 3, 2]],
        Default::default(),
    )
    .expect("polyhedron");
    let rev = build_revolve_with(
        &[(0.0, -0.6), (0.6, -0.2), (0.5, 0.4), (0.0, 0.8)],
        (0.0, 2.0 * PI),
        24,
        RevolveSpec { clamp_full_turn: true, closed_v: false },
    )
    .expect("revolve");
    let region = ProfileRegion {
        outer: vec![[-0.6, -0.6], [0.6, -0.6], [0.6, 0.6], [-0.6, 0.6]],
        holes: vec![vec![[-0.2, -0.2], [0.2, -0.2], [0.2, 0.2], [-0.2, 0.2]]],
    }
    .mesh(Some(ExtrudeSpec { height: 1.0, v_segs: 2, capped: true }))
    .expect("extrude")
    .translate(DVec3::new(0.0, 0.0, -0.5))
    .unwrap();
    let spine: Vec<DVec3> = (0..=12).map(|i| DVec3::new(0.0, 0.0, -0.6 + 0.1 * i as f64)).collect();
    let circle: Vec<[f64; 2]> = (0..16)
        .map(|i| {
            let a = 2.0 * PI * i as f64 / 16.0;
            [0.35 * a.cos(), 0.35 * a.sin()]
        })
        .collect();
    let sw = sweep_profile(&spine, &Profile2D::Closed { points: circle }, SweepSpec::default());
    let ring = |z: f64, r: f64| -> Vec<DVec3> {
        (0..16)
            .map(|i| {
                let a = 2.0 * PI * i as f64 / 16.0;
                DVec3::new(r * a.cos(), r * a.sin(), z)
            })
            .collect()
    };
    let loft = build_loft(
        &[vec![DVec3::new(0.0, 0.0, -0.7)], ring(0.0, 0.65), vec![DVec3::new(0.0, 0.0, 0.7)]],
        16,
        2,
        true,
        false,
    )
    .expect("loft");
    vec![
        ("cylinder", cyl),
        ("sphere", sph),
        ("cone", cone),
        ("polyhedron", poly),
        ("revolve", rev),
        ("extrude", region),
        ("sweep", sw),
        ("loft", loft),
    ]
}

#[test]
fn closed_generators_satisfy_finite_volume_watertight_and_ops_invariants() {
    let probe =
        TriMesh3D::sphere(SphereSpec { center: DVec3::new(0.35, 0.15, 0.1), radius: 0.45, u_segs: 16, v_segs: 8 });
    let cut_plane = [0.0, 0.0, 1.0, 0.0];
    let rot = DMat4::from_rotation_x(0.4) * DMat4::from_translation(DVec3::new(0.2, -0.1, 0.0));
    for (label, mesh) in closed_generators() {
        assert_finite_mesh(label, &mesh);
        assert_grid_edges_valid(label, &mesh);
        assert!(signed_volume(&mesh) > 0.0, "{label}: non-positive signed volume");
        assert!(is_watertight_mesh(&mesh), "{label}: expected watertight closed mesh");

        let transformed = mesh.transform_affine(rot).unwrap();
        assert_grid_edges_valid(label, &transformed);
        let instanced = build_instanced_mesh(&mesh, &[(rot.to_cols_array(), None)]).unwrap();
        assert_grid_edges_valid(label, &instanced);

        let cut_light = split_mesh(
            &mesh,
            Cutter::Plane { plane: cut_plane, spec: Default::default() },
            SplitSpec { solver: GeometrySolver::LightCut, ..Default::default() },
        )
        .unwrap();
        assert_finite_mesh(label, &cut_light.negative);
        assert_finite_mesh(label, &cut_light.positive);
        let cut_mani = split_mesh(
            &mesh,
            Cutter::Plane { plane: cut_plane, spec: Default::default() },
            SplitSpec { solver: GeometrySolver::Manifold, ..Default::default() },
        );
        assert!(cut_mani.is_ok(), "{label}: Manifold cut failed: {cut_mani:?}");

        let diff = boolean_meshes_with(BoolSpec::default(), BoolOp::Difference, &mesh, &probe);
        assert!(diff.is_ok(), "{label}: boolean difference failed: {diff:?}");
    }
}

#[test]
fn parametric_generators_round_trip_wrap_and_unwrap() {
    let shape = VectorShape2D {
        exterior: vec![[0.1, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]],
        holes: vec![],
        fill: Some(ColorRgba::rgb(0.8, 0.2, 0.2)),
        stroke: None,
    };
    let asset = Asset2D::Vector { width_pt: 10.0, height_pt: 10.0, shapes: vec![shape] };
    let cases = [
        (
            "cylinder",
            TriMesh3D::cylinder(CylinderSpec {
                center: DVec3::ZERO,
                radius: 1.0,
                z_min: -1.0,
                z_max: 1.0,
                u_segs: 24,
                v_segs: 4,
                capped: true,
            }),
            UVRect { u_min: -0.5, u_max: 0.5, v_min: -0.4, v_max: 0.4 },
        ),
        (
            "sphere",
            TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.0, u_segs: 24, v_segs: 12 }),
            UVRect { u_min: -0.5, u_max: 0.5, v_min: 1.0, v_max: 2.0 },
        ),
        (
            "cone",
            build_cone(ConeSpec {
                center: DVec3::ZERO,
                r_bottom: 1.0,
                r_top: 0.0,
                height: 1.5,
                u_segs: 24,
                v_segs: 6,
                capped: true,
                apex_eps_ratio: 0.0,
            }),
            UVRect { u_min: -0.5, u_max: 0.5, v_min: 0.2, v_max: 0.8 },
        ),
    ];
    for (label, mesh, rect) in cases {
        let host = mesh.primary_chart().expect(label);
        let decal = wrap_asset_onto_host(host, rect, WrapSpec::default(), &asset, WrapStyle::default()).unwrap();
        let panel = unwrap_items(host, &[UVItem::Decal(decal.into())], (120.0, 90.0), None);
        assert!(panel.is_ok(), "{label}: unwrap failed: {panel:?}");
    }
}
