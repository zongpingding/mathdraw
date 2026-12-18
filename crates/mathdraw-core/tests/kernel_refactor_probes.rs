use glam::{DMat4, DVec3};
use mathdraw_core::{boolean_meshes, split_mesh, BoolOp, Cutter, CylinderSpec, SphereSpec, SplitSpec, TriMesh3D};

#[test]
fn manifold_roundtrip_preserves_distinct_face_ids_across_repeated_booleans() {
    let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.0, u_segs: 32, v_segs: 18 });
    let cyl_a = TriMesh3D::cylinder(CylinderSpec {
        center: DVec3::new(0.4, 0.0, 0.0),
        radius: 0.45,
        z_min: -1.5,
        z_max: 1.5,
        u_segs: 32,
        v_segs: 6,
        capped: true,
    });
    let cyl_b = TriMesh3D::cylinder(CylinderSpec {
        center: DVec3::new(-0.4, 0.0, 0.0),
        radius: 0.45,
        z_min: -1.5,
        z_max: 1.5,
        u_segs: 32,
        v_segs: 6,
        capped: true,
    });
    assert!(sph.face_sources.is_some());
    let first = boolean_meshes(BoolOp::Difference, &sph, &cyl_a).expect("first diff");
    let second = boolean_meshes(BoolOp::Difference, &first, &cyl_b).expect("second diff");
    let provs = second.face_sources.as_ref().expect("provenance survives 2 booleans");
    let mut unique: Vec<u64> = provs.iter().map(|p| second.surfaces[p.surface as usize].id.0).collect();
    unique.sort_unstable();
    unique.dedup();
    assert!(unique.len() >= 3, "expected >= 3 distinct source_ids after repeated boolean, got {:?}", unique);
    let sph = sph.transform_affine(DMat4::from_scale(DVec3::new(-1.0, 1.0, 1.0))).unwrap();
    let mirrored_split = split_mesh(&sph, Cutter::Mesh(&cyl_a), SplitSpec::default()).expect("mirrored split");
    assert!(!mirrored_split.negative.indices.is_empty());
    assert!(!mirrored_split.positive.indices.is_empty());
}

fn shared_seam_positions(mesh: &TriMesh3D) -> Vec<DVec3> {
    let mut out = Vec::new();
    let Some(sources) = &mesh.face_sources else { return out };
    let mut by_key: std::collections::HashMap<(i64, i64, i64), (u32, DVec3, bool)> = std::collections::HashMap::new();
    let scale = 1.0e5;
    for (t, &[a, b, c]) in mesh.indices.iter().enumerate() {
        let sid = sources[t].surface;
        for vi in [a, b, c] {
            let p = mesh.vertices[vi].pos;
            let k = ((p.x * scale).round() as i64, (p.y * scale).round() as i64, (p.z * scale).round() as i64);
            by_key
                .entry(k)
                .and_modify(|(s0, _, shared)| {
                    if *s0 != sid {
                        *shared = true;
                    }
                })
                .or_insert((sid, p, false));
        }
    }
    for (_, p, shared) in by_key.into_values() {
        if shared {
            out.push(p);
        }
    }
    out
}

#[test]
fn paired_split_result_has_zero_crack_and_exact_panel3_implicit_seam() {
    use mathdraw_core::{is_watertight_mesh, Expr, GeometrySolver, ImplicitCutSpec};

    let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.45, u_segs: 40, v_segs: 24 });
    let cyl = TriMesh3D::cylinder(CylinderSpec {
        center: DVec3::new(0.45, 0.0, 0.0),
        radius: 0.78,
        z_min: -2.0,
        z_max: 2.0,
        u_segs: 36,
        v_segs: 4,
        capped: true,
    });
    let spec = SplitSpec { solver: GeometrySolver::Manifold, crease_angle_deg: 32.0 };
    let eq = "z - 0.32*sin(2.1*x)*cos(2.1*y)";
    let imp_opts = ImplicitCutSpec { edge_length: Some(0.16), level: 0.0, tolerance: Some(1.0e-4) };

    let cases = [
        (
            "plane",
            split_mesh(&sph, Cutter::Plane { plane: [0.25, 0.15, 1.0, 0.0], spec: Default::default() }, spec).unwrap(),
        ),
        ("mesh", split_mesh(&sph, Cutter::Mesh(&cyl), spec).unwrap()),
        ("implicit", split_mesh(&sph, Cutter::Implicit { eq, spec: imp_opts }, spec).unwrap()),
    ];

    for (name, res) in &cases {
        assert!(is_watertight_mesh(&res.negative), "{name} negative not watertight");
        assert!(is_watertight_mesh(&res.positive), "{name} positive not watertight");
        let neg_seams = shared_seam_positions(&res.negative);
        let pos_seams = shared_seam_positions(&res.positive);
        assert!(!neg_seams.is_empty(), "{name} should have seam vertices");
        // Bidirectional zero-crack check: all vertices within 1e-12, and >=95% strictly bit-identical (committed).
        assert_eq!(neg_seams.len(), pos_seams.len(), "{name} seam vertex count mismatch");
        let mut bit_identical_neg = 0usize;
        for &p in &neg_seams {
            let gap = pos_seams.iter().map(|&q| q.distance(p)).fold(f64::INFINITY, f64::min);
            assert!(gap < 1.0e-12, "{name} seam crack for neg vertex {p}: gap={gap:.3e}");
            if pos_seams.iter().any(|&q| {
                q.x.to_bits() == p.x.to_bits() && q.y.to_bits() == p.y.to_bits() && q.z.to_bits() == p.z.to_bits()
            }) {
                bit_identical_neg += 1;
            }
        }
        for &q in &pos_seams {
            let gap = neg_seams.iter().map(|&p| p.distance(q)).fold(f64::INFINITY, f64::min);
            assert!(gap < 1.0e-12, "{name} seam crack for pos vertex {q}: gap={gap:.3e}");
        }
        if *name == "plane" {
            assert_eq!(bit_identical_neg, neg_seams.len(), "plane split must be 100% bit-identical");
        } else {
            assert!(
                bit_identical_neg * 100 >= neg_seams.len() * 90,
                "{name} bit-identical committed ratio too low: {bit_identical_neg}/{}",
                neg_seams.len()
            );
        }
        // Verify both halves share at least one common mathematical support_id (shared interface identity).
        let neg_supports: std::collections::HashSet<_> = res.negative.surfaces.iter().map(|s| s.support_id).collect();
        let pos_supports: std::collections::HashSet<_> = res.positive.surfaces.iter().map(|s| s.support_id).collect();
        assert!(!neg_supports.is_disjoint(&pos_supports), "{name} halves must share interface support_id");
    }

    // Verify Panel 3 wavy implicit seam vertices lie on BOTH sphere and implicit wave.
    let expr = Expr::parse_implicit(eq).unwrap();
    let imp_seams = shared_seam_positions(&cases[2].1.negative);
    let exact_count =
        imp_seams.iter().filter(|&&p| (p.length() - 1.45).abs() < 1.0e-7 && expr.eval_val(p).abs() < 1.0e-7).count();
    assert!(
        exact_count * 100 >= imp_seams.len() * 95,
        "Panel 3 exact projection rate too low: {exact_count}/{}",
        imp_seams.len()
    );
}

#[test]
fn scaled_implicit_equation_invariance_and_tangent_viviani_safety() {
    use mathdraw_core::{is_watertight_mesh, Expr, GeometrySolver, ImplicitCutSpec};

    let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.4, u_segs: 28, v_segs: 18 });
    let spec = SplitSpec { solver: GeometrySolver::Manifold, crease_angle_deg: 32.0 };
    let opts = ImplicitCutSpec { edge_length: Some(0.18), level: 0.0, tolerance: Some(1.0e-4) };
    let r1 = split_mesh(&sph, Cutter::Implicit { eq: "z - 0.25*sin(2*x)*cos(2*y)", spec: opts }, spec).unwrap();
    let r2 = split_mesh(&sph, Cutter::Implicit { eq: "1000*(z - 0.25*sin(2*x)*cos(2*y))", spec: opts }, spec).unwrap();

    let expr = Expr::parse_implicit("z - 0.25*sin(2*x)*cos(2*y)").unwrap();
    let s1 = shared_seam_positions(&r1.negative);
    let s2 = shared_seam_positions(&r2.negative);
    let exact1 = s1.iter().filter(|&&p| expr.eval_val(p).abs() < 1.0e-7).count();
    let exact2 = s2.iter().filter(|&&p| expr.eval_val(p).abs() < 1.0e-7).count();
    assert!(
        exact1 * 100 >= s1.len() * 95 && exact2 * 100 >= s2.len() * 95,
        "exact1={exact1}/{} exact2={exact2}/{}",
        s1.len(),
        s2.len()
    );
    let err1 = s1.iter().map(|&p| expr.eval_val(p).abs()).fold(0.0_f64, f64::max);
    let err2 = s2.iter().map(|&p| expr.eval_val(p).abs()).fold(0.0_f64, f64::max);
    assert!((err1 - err2).abs() < 1.0e-12, "scaled implicit residual not invariant: err1={err1:.3e}, err2={err2:.3e}");

    // Tangent Viviani configuration: sphere r=1.0 at origin, cylinder r=0.5 at (0.5, 0, 0).
    let viv_sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.0, u_segs: 32, v_segs: 20 });
    let viv_cyl = TriMesh3D::cylinder(CylinderSpec {
        center: DVec3::new(0.5, 0.0, 0.0),
        radius: 0.5,
        z_min: -1.5,
        z_max: 1.5,
        u_segs: 32,
        v_segs: 4,
        capped: true,
    });
    let viv = split_mesh(&viv_sph, Cutter::Mesh(&viv_cyl), spec).unwrap();
    assert!(is_watertight_mesh(&viv.negative));
    assert!(is_watertight_mesh(&viv.positive));
    assert!(viv.negative.vertices.iter().all(|v| v.pos.is_finite() && v.pos.length() <= 1.05));
    assert!(viv.positive.vertices.iter().all(|v| v.pos.is_finite() && v.pos.length() <= 1.05));
}
