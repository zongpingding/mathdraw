use glam::DVec3;
use mathdraw_core::{
    boolean_meshes_checked, is_watertight_mesh, split_mesh, BoolOp, BoolSpec, Cutter, CylinderSpec, GeometrySolver,
    ImplicitCutSpec, PlaneCutSpec, SphereSpec, SplitSpec, TriMesh3D,
};

#[test]
fn f08_validation_and_structured_error_codes() {
    let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.0, u_segs: 24, v_segs: 14 });
    let spec = SplitSpec { solver: GeometrySolver::Manifold, crease_angle_deg: 32.0 };

    // Zero/non-finite plane normal must fail with INVALID_PLANE.
    let err_zero = split_mesh(&sph, Cutter::Plane { plane: [0.0, 0.0, 0.0, 0.0], spec: PlaneCutSpec::default() }, spec)
        .unwrap_err();
    assert_eq!(err_zero.code, "INVALID_PLANE");

    let err_nan =
        split_mesh(&sph, Cutter::Plane { plane: [f64::NAN, 0.0, 1.0, 0.0], spec: PlaneCutSpec::default() }, spec)
            .unwrap_err();
    assert_eq!(err_nan.code, "INVALID_PLANE");

    // Non-positive or non-finite implicit cut spec must fail with INVALID_IMPLICIT_SPLIT.
    let err_edge = split_mesh(
        &sph,
        Cutter::Implicit { eq: "z", spec: ImplicitCutSpec { edge_length: Some(-0.1), level: 0.0, tolerance: None } },
        spec,
    )
    .unwrap_err();
    assert_eq!(err_edge.code, "INVALID_IMPLICIT_SPLIT");

    let err_tol = split_mesh(
        &sph,
        Cutter::Implicit {
            eq: "z",
            spec: ImplicitCutSpec { edge_length: None, level: f64::INFINITY, tolerance: None },
        },
        spec,
    )
    .unwrap_err();
    assert_eq!(err_tol.code, "INVALID_IMPLICIT_SPLIT");

    // Structured boolean check rejects non-watertight open mesh with SOLVER_INCOMPATIBLE.
    let open_cyl = TriMesh3D::cylinder(CylinderSpec {
        center: DVec3::ZERO,
        radius: 0.8,
        z_min: -1.0,
        z_max: 1.0,
        u_segs: 16,
        v_segs: 2,
        capped: false,
    });
    let bool_err = boolean_meshes_checked(BoolSpec::default(), BoolOp::Union, &sph, &open_cyl).unwrap_err();
    assert_eq!(bool_err.code, "SOLVER_INCOMPATIBLE");
}

#[test]
fn f02_shared_plane_support_and_flipped_orientation() {
    let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.2, u_segs: 28, v_segs: 18 });
    let spec = SplitSpec { solver: GeometrySolver::Manifold, crease_angle_deg: 32.0 };
    let res =
        split_mesh(&sph, Cutter::Plane { plane: [0.3, -0.2, 1.0, 0.1], spec: PlaneCutSpec::default() }, spec).unwrap();

    assert!(is_watertight_mesh(&res.negative));
    assert!(is_watertight_mesh(&res.positive));

    // Find plane surfaces in both halves: they must share the exact same support_id.
    let neg_planes: Vec<_> =
        res.negative.surfaces.iter().filter(|s| matches!(s.kind(), mathdraw_core::SurfaceKind::Planar)).collect();
    let pos_planes: Vec<_> =
        res.positive.surfaces.iter().filter(|s| matches!(s.kind(), mathdraw_core::SurfaceKind::Planar)).collect();
    assert_eq!(neg_planes.len(), 1);
    assert_eq!(pos_planes.len(), 1);
    assert_eq!(
        neg_planes[0].support_id, pos_planes[0].support_id,
        "plane split halves must share a single mathematical plane support_id"
    );

    // Opposite cap faces must have opposite flipped flags on the shared support.
    let neg_cap_flipped = res
        .negative
        .face_sources
        .as_ref()
        .unwrap()
        .iter()
        .find(|fs| res.negative.surfaces[fs.surface as usize].support_id == neg_planes[0].support_id)
        .unwrap()
        .flipped;
    let pos_cap_flipped = res
        .positive
        .face_sources
        .as_ref()
        .unwrap()
        .iter()
        .find(|fs| res.positive.surfaces[fs.surface as usize].support_id == pos_planes[0].support_id)
        .unwrap()
        .flipped;
    assert_ne!(neg_cap_flipped, pos_cap_flipped, "shared plane support must record opposite orientations");
}

#[test]
fn f07_lightcut_capped_uncapped_projection_and_hollow_cylinder_hole_cap() {
    let cyl = TriMesh3D::cylinder(CylinderSpec {
        center: DVec3::ZERO,
        radius: 1.0,
        z_min: -1.5,
        z_max: 1.5,
        u_segs: 32,
        v_segs: 4,
        capped: true,
    });
    let plane = [0.4, 0.2, 1.0, 0.0];
    let n = DVec3::new(plane[0], plane[1], plane[2]).normalize();

    // LightCut with cut_cap = true.
    let capped = split_mesh(
        &cyl,
        Cutter::Plane { plane, spec: PlaneCutSpec { cut_cap: true, ..Default::default() } },
        SplitSpec { solver: GeometrySolver::LightCut, crease_angle_deg: 32.0 },
    )
    .unwrap();
    assert!(is_watertight_mesh(&capped.negative));
    assert!(is_watertight_mesh(&capped.positive));
    let mut on_plane_cyl = 0usize;
    for v in &capped.negative.vertices {
        let p = v.pos;
        if p.dot(n).abs() < 1.0e-7 && (p.x.hypot(p.y) - 1.0).abs() < 1.0e-7 {
            on_plane_cyl += 1;
            assert!(
                capped.positive.vertices.iter().any(|qv| {
                    let q = qv.pos;
                    q.x.to_bits() == p.x.to_bits() && q.y.to_bits() == p.y.to_bits() && q.z.to_bits() == p.z.to_bits()
                }),
                "LightCut capped seam vertex missing bit-identical partner: {p}"
            );
        }
    }
    assert!(on_plane_cyl >= 20, "expected >= 20 exact projected LightCut seam vertices, got {on_plane_cyl}");

    // LightCut with cut_cap = false: open result, yet curved seam vertices still projected accurately.
    let uncapped = split_mesh(
        &cyl,
        Cutter::Plane { plane, spec: PlaneCutSpec { cut_cap: false, ..Default::default() } },
        SplitSpec { solver: GeometrySolver::LightCut, crease_angle_deg: 32.0 },
    )
    .unwrap();
    assert!(!is_watertight_mesh(&uncapped.negative), "uncapped LightCut must remain open");
    assert!(!is_watertight_mesh(&uncapped.positive), "uncapped LightCut must remain open");
    let uncapped_exact = uncapped
        .negative
        .vertices
        .iter()
        .filter(|v| v.pos.dot(n).abs() < 1.0e-7 && (v.pos.x.hypot(v.pos.y) - 1.0).abs() < 1.0e-7)
        .count();
    assert!(
        uncapped_exact >= 20,
        "LightCut cut_cap=false must still project curved intersection vertices, got {uncapped_exact}"
    );

    // Hollow cylinder (boolean difference -> LightCut cap with inner hole).
    let inner = TriMesh3D::cylinder(CylinderSpec {
        center: DVec3::ZERO,
        radius: 0.45,
        z_min: -2.0,
        z_max: 2.0,
        u_segs: 24,
        v_segs: 2,
        capped: true,
    });
    let hollow = boolean_meshes_checked(BoolSpec::default(), BoolOp::Difference, &cyl, &inner).unwrap();
    let hollow_cut = split_mesh(
        &hollow,
        Cutter::Plane { plane: [0.0, 0.0, 1.0, 0.0], spec: PlaneCutSpec { cut_cap: true, ..Default::default() } },
        SplitSpec { solver: GeometrySolver::LightCut, crease_angle_deg: 32.0 },
    )
    .unwrap();
    assert!(is_watertight_mesh(&hollow_cut.negative), "capped hollow cylinder negative half must be watertight");
    assert!(is_watertight_mesh(&hollow_cut.positive), "capped hollow cylinder positive half must be watertight");
}

#[test]
fn f09_locked_edges_stay_linear_and_verified_intersections_fit_smoothly() {
    use mathdraw_core::{extract_crease_edges_hlr, CameraSpec, EdgeReconstruction};

    let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.2, u_segs: 28, v_segs: 18 });
    let mut cut = split_mesh(
        &sph,
        Cutter::Plane { plane: [0.3, 0.2, 1.0, 0.0], spec: PlaneCutSpec { cut_cap: true, ..Default::default() } },
        SplitSpec { solver: GeometrySolver::LightCut, crease_angle_deg: 32.0 },
    )
    .unwrap()
    .negative;

    let cam = CameraSpec::orthographic(DVec3::new(3.5, 2.5, 2.2), DVec3::ZERO, 4.0);
    let (vis_verified, _) = extract_crease_edges_hlr(&cut, &[&cut], &cam, (400.0, 400.0));
    let curved_verified = vis_verified
        .iter()
        .filter(|b| {
            let chord = b.p3 - b.p0;
            let len = chord.length();
            if len < 1e-6 {
                return false;
            }
            let d1 = ((b.p1 - b.p0).perp_dot(chord) / len).abs();
            let d2 = ((b.p2 - b.p0).perp_dot(chord) / len).abs();
            d1.max(d2) > 0.05
        })
        .count();
    assert!(curved_verified > 0, "verified LightCut intersection must produce smooth curved Beziers");

    // Explicitly mark every edge in EdgeTable as Locked: none may enter smooth Bezier fitting!
    if let Some(table) = cut.edges.as_mut() {
        for rec in table.records.values_mut() {
            rec.reconstruction = EdgeReconstruction::Locked("injected_lock");
        }
    }
    let (vis_locked, _) = extract_crease_edges_hlr(&cut, &[&cut], &cam, (400.0, 400.0));
    let curved_locked = vis_locked
        .iter()
        .filter(|b| {
            let chord = b.p3 - b.p0;
            let len = chord.length();
            if len < 1e-6 {
                return false;
            }
            let d1 = ((b.p1 - b.p0).perp_dot(chord) / len).abs();
            let d2 = ((b.p2 - b.p0).perp_dot(chord) / len).abs();
            d1.max(d2) > 0.05
        })
        .count();
    assert_eq!(curved_locked, 0, "Locked/Discrete edges must stay strictly linear and never enter Bezier fitting");
}
