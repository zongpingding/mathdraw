use std::sync::Arc;

use glam::{DMat4, DVec2, DVec3, DVec4};
use mathdraw_core::mesh::{MeshVertex, SphereSpec, TriMesh3D};
use mathdraw_core::operations::boolean::{boolean_meshes_with, is_watertight_mesh, BoolOp, BoolSpec};
use mathdraw_core::surface::{AffinePlacement, SurfaceInstance};
use mathdraw_core::Expr;

/// K03: AffinePlacement::from_mat4 must reject projective (non-affine) matrices
/// whose bottom row is not [0, 0, 0, 1].
#[test]
fn k03_rejects_projective_matrix() {
    let proj = DMat4::from_cols(
        DVec4::new(1.0, 0.0, 0.0, 0.0),
        DVec4::new(0.0, 1.0, 0.0, 0.0),
        DVec4::new(0.0, 0.0, 1.0, 0.25),
        DVec4::new(0.0, 0.0, 0.0, 1.0),
    );
    assert!(AffinePlacement::from_mat4(proj).is_none(), "projective matrix must be rejected by AffinePlacement");
}

/// K03: AffinePlacement::from_mat4 must accept valid uniform small scale (e.g., 1e-5, det=1e-15).
#[test]
fn k03_accepts_uniform_small_scale() {
    let mat = DMat4::from_scale(DVec3::splat(1e-5));
    let placement = AffinePlacement::from_mat4(mat);
    assert!(placement.is_some(), "valid uniform scale 1e-5 must be accepted");
}

/// K01: is_watertight_mesh must require consistent orientation (every undirected edge
/// traversed once as (u, v) and once as (v, u), never twice in the same direction).
#[test]
fn k01_watertight_rejects_inconsistent_orientation() {
    let p =
        [DVec3::new(0.0, 0.0, 0.0), DVec3::new(1.0, 0.0, 0.0), DVec3::new(0.0, 1.0, 0.0), DVec3::new(0.0, 0.0, 1.0)];
    let mut mesh = TriMesh3D::new();
    for pos in p {
        mesh.vertices.push(MeshVertex { pos, normal: DVec3::Z, uv: DVec2::ZERO });
    }
    // Tetrahedron with face 0 reversed so edges around face 0 have conflicting winding.
    mesh.indices = vec![[0, 1, 2], [0, 1, 3], [1, 2, 3], [2, 0, 3]];
    assert!(
        !is_watertight_mesh(&mesh),
        "closed mesh with conflicting triangle orientations must not be reported as watertight"
    );
}

/// K04: Boolean difference (outer sphere minus inner sphere) produces an inner cavity
/// whose face normals are opposite to the inner sphere's outward gradient; FaceSource.flipped
/// must record `true` for those cavity faces.
#[test]
fn k04_boolean_cavity_sets_face_source_flipped() {
    let outer = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 2.0, u_segs: 24, v_segs: 12 });
    let inner = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.0, u_segs: 24, v_segs: 12 });
    let shell = boolean_meshes_with(BoolSpec::default(), BoolOp::Difference, &outer, &inner).unwrap();
    let sources = shell.face_sources.as_ref().expect("boolean output must carry face_sources");
    assert!(
        sources.iter().any(|fs| fs.flipped),
        "inner cavity faces from Difference must set FaceSource.flipped = true"
    );
}

/// K06: Implicit equation scaled by 1e-15 defines the exact same geometric surface
/// and must still evaluate normalized signed distance and unit gradient.
#[test]
fn k06_scaled_implicit_surface_evaluates_normalized() {
    let expr = Arc::new(Expr::parse_implicit("(x^2 + y^2 + z^2 - 1) * 0.000000000000001").unwrap());
    let surf = SurfaceInstance::implicit(expr, "(x^2 + y^2 + z^2 - 1) * 1e-15".into(), 0.0);
    let ev = surf.eval_implicit_world(DVec3::new(1.0, 0.0, 0.0));
    assert!(ev.is_some(), "scaled implicit equation with grad ~ 2e-15 must still normalize");
}

/// C03: Expression parser must support scientific notation (e.g. 1e-5, 2.5E+3).
#[test]
fn c03_parses_scientific_notation() {
    let expr = Expr::parse_implicit("1e-5 * x^2 + 2.5E+1 * y - 1").expect("scientific notation must parse");
    let v = expr.eval_jet(DVec3::new(1000.0, 1.0, 0.0)).val;
    assert!((v - 34.0).abs() < 1e-9, "unexpected value {v}");
}

/// C02: Negative base with variable exponent (e.g. (-2)^(x*x)) has no real-valued
/// derivative on R and must not fabricate a finite derivative via ln(abs(base)).
#[test]
fn c02_negative_base_variable_exponent_is_not_differentiable() {
    let expr = Expr::parse_implicit("(-2)^(x*x)").unwrap();
    let j = expr.eval_jet(DVec3::new(1.0, 0.0, 0.0));
    assert!(!j.grad.x.is_finite(), "(-2)^(x*x) at x=1 must not fabricate a finite real derivative, got {}", j.grad.x);
}
