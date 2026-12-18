use glam::DVec3;
use mathdraw_core::expr::{EvalError, Expr, Number, NumericWorkspace, ScalarFunction};
use mathdraw_core::operations::ssi::{
    gauss_newton_project, intersect_implicit_exprs, validate_ssi_singularity_candidates, SsiSpec,
};
use mathdraw_core::surface::{GridSurface, SurfaceInstance};
use std::sync::Arc;

#[test]
fn f11_arbitrary_bindings_duplicate_rejection_and_domain_safety() {
    let expr = Expr::parse("u^2 + v*t", Some(&["u", "v", "t"])).unwrap();
    let sf = ScalarFunction::new(vec!["u".into(), "v".into(), "t".into()], expr.clone()).unwrap();
    let nf = sf.compile().unwrap();
    let (val, grad) = nf.eval_grad(&[2.0, 3.0, 4.0]).unwrap();
    assert!((val - 16.0).abs() < 1e-12);
    assert!((grad[0] - 4.0).abs() < 1e-12);
    assert!((grad[1] - 4.0).abs() < 1e-12);
    assert!((grad[2] - 3.0).abs() < 1e-12);

    // Reordered bindings must match by variable name.
    let sf_reordered = ScalarFunction::new(vec!["t".into(), "u".into(), "v".into()], expr).unwrap();
    let nf_reordered = sf_reordered.compile().unwrap();
    let (val2, grad2) = nf_reordered.eval_grad(&[4.0, 2.0, 3.0]).unwrap();
    assert!((val2 - 16.0).abs() < 1e-12);
    assert!((grad2[0] - 3.0).abs() < 1e-12);
    assert!((grad2[1] - 4.0).abs() < 1e-12);
    assert!((grad2[2] - 4.0).abs() < 1e-12);

    // Duplicate binding rejected.
    let dup = ScalarFunction::new(vec!["x".into(), "x".into()], Expr::Var("x".into()));
    assert_eq!(dup, Err(EvalError::DuplicateBinding("x".into())));

    // Arity mismatch rejected.
    assert!(nf.eval(&[2.0, 3.0]).is_err());

    // Negative base with variable exponent: (-2)^(x*x) must be rejected at x=0 and x=1.
    let neg_pow = Expr::parse("(-2)^(x*x)", Some(&["x"])).unwrap();
    let nf_neg = ScalarFunction::new(vec!["x".into()], neg_pow).unwrap().compile().unwrap();
    assert!(matches!(nf_neg.eval(&[0.0]), Err(EvalError::DomainError(_))));
    assert!(matches!(nf_neg.eval(&[1.0]), Err(EvalError::DomainError(_))));
    assert!(matches!(nf_neg.eval_grad(&[0.0]), Err(EvalError::DomainError(_))));

    // Boundary domain cases: 0^0, 0^-1, sqrt(0), ln(0), 1/0.
    let zero_pow_zero =
        ScalarFunction::new(vec!["x".into()], Expr::parse("x^0", Some(&["x"])).unwrap()).unwrap().compile().unwrap();
    assert_eq!(zero_pow_zero.eval(&[0.0]).unwrap(), 1.0);

    let zero_neg_pow =
        ScalarFunction::new(vec!["x".into()], Expr::parse("x^(-1)", Some(&["x"])).unwrap()).unwrap().compile().unwrap();
    assert!(matches!(zero_neg_pow.eval(&[0.0]), Err(EvalError::DomainError(_))));

    let sqrt_x = ScalarFunction::new(vec!["x".into()], Expr::parse("sqrt(x)", Some(&["x"])).unwrap())
        .unwrap()
        .compile()
        .unwrap();
    assert_eq!(sqrt_x.eval(&[0.0]).unwrap(), 0.0);
    assert!(matches!(sqrt_x.eval_grad(&[0.0]), Err(EvalError::DerivativeUndefined(_))));

    let ln_x =
        ScalarFunction::new(vec!["x".into()], Expr::parse("ln(x)", Some(&["x"])).unwrap()).unwrap().compile().unwrap();
    assert!(matches!(ln_x.eval(&[0.0]), Err(EvalError::DomainError(_))));

    // Pre-warmed workspace hot loop.
    let mut ws = NumericWorkspace::for_function(&nf);
    let mut acc = 0.0;
    for i in 0..10_000 {
        let u = (i as f64) * 1e-4;
        acc += nf.eval_with(&[u, 1.5, 2.5], &mut ws).unwrap();
    }
    assert!(acc.is_finite() && acc > 0.0);
}

#[test]
fn f12_approx_roundtrip_and_overflowing_integer_rejection() {
    let approx_one = Expr::Number(Number::Approx(1.0));
    let canon = approx_one.canonical().unwrap();
    assert!(canon.contains('.') || canon.contains('e') || canon.contains('E'), "got {canon}");
    let reparsed = Expr::parse(&canon, None).unwrap();
    assert_eq!(reparsed, Expr::Number(Number::Approx(1.0)));

    let exact_one = Expr::parse("1", None).unwrap();
    assert_eq!(exact_one, Expr::Number(Number::Integer(1)));

    // Overflowing integer literal must error rather than silently demote to Approx.
    let overflow = Expr::parse("999999999999999999999999999999999999", None);
    assert!(overflow.is_err(), "overflowing integer literal should be rejected");
}

#[test]
fn f06_scaled_regular_intersection_rejects_false_singularity_and_scales_invariantly() {
    let f = Expr::parse_implicit("1e-15 * x").unwrap();
    let g = Expr::parse_implicit("1e-15 * y").unwrap();

    // Regular transverse intersection at origin (and off-surface (1,1,0)) must be rejected as singularities.
    assert!(validate_ssi_singularity_candidates(vec![[0.0, 0.0, 0.0]], &f, &g, 1e-6).is_err());
    assert!(validate_ssi_singularity_candidates(vec![[1.0, 1.0, 0.0]], &f, &g, 1e-6).is_err());

    // Gauss-Newton projection from offset point must land on z-axis despite 1e-15 scaling.
    let proj = gauss_newton_project(&f, &g, DVec3::new(0.1, -0.2, 0.5), 8, 1e-8).expect("should project");
    assert!(proj.x.abs() < 1e-10 && proj.y.abs() < 1e-10 && (proj.z - 0.5).abs() < 1e-10);

    // True degenerate singularity x*y == 0, z == 0 at origin must be accepted.
    let deg_f = Expr::parse_implicit("x * y").unwrap();
    let deg_g = Expr::parse_implicit("z").unwrap();
    let accepted = validate_ssi_singularity_candidates(vec![[0.0, 0.0, 0.0]], &deg_f, &deg_g, 1e-6)
        .expect("degenerate origin should be accepted");
    assert_eq!(accepted.len(), 1);

    // Independent scaling across 1e-15, 1, 1e15 must produce consistent SSI branches on sphere-plane.
    let spec = SsiSpec { grid_res: 18, ..SsiSpec::default() };
    for (s1, s2) in [("1e-15", "1e15"), ("1", "1"), ("1e15", "1e-15")] {
        let e1 = Expr::parse_implicit(&format!("({s1}) * (x^2 + y^2 + z^2 - 1)")).unwrap();
        let e2 = Expr::parse_implicit(&format!("({s2}) * (z - 0.25)")).unwrap();
        let branches = intersect_implicit_exprs(&e1, &e2, &[], spec).expect("scaled SSI should succeed");
        assert!(!branches.is_empty(), "missing branches for scale ({s1}, {s2})");
        let r_expected = (1.0_f64 - 0.25 * 0.25).sqrt();
        for br in &branches {
            for &p in br {
                assert!((p.z - 0.25).abs() < 1e-6, "z drift at scale ({s1}, {s2}): {p}");
                assert!(((p.x * p.x + p.y * p.y).sqrt() - r_expected).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn f06_implicit_level_sign_flip_and_bilinear_grid_partials() {
    // Non-zero level and negative scaling: zero-set preserved, normal flips sign.
    let expr_pos = Arc::new(Expr::parse_implicit("x^2 + y^2 + z^2").unwrap());
    let expr_neg = Arc::new(Expr::parse_implicit("-1e-12 * (x^2 + y^2 + z^2)").unwrap());
    let s_pos = SurfaceInstance::implicit(expr_pos, "r2".into(), 4.0);
    let s_neg = SurfaceInstance::implicit(expr_neg, "-1e-12*r2".into(), -4e-12);
    let p = DVec3::new(2.0, 0.0, 0.0);
    let ev_pos = s_pos.eval_implicit_world(p).unwrap();
    let ev_neg = s_neg.eval_implicit_world(p).unwrap();
    assert!(ev_pos.f_world.abs() < 1e-12);
    assert!(ev_neg.f_world.abs() < 1e-12);
    assert!((ev_pos.grad_world + ev_neg.grad_world).length() < 1e-12);

    // Bilinear GridSurface exact partial derivatives on P(u, v) = (u, v, u*v) over [1, 3] x [-2, 2].
    let u_vals = [1.0, 3.0];
    let v_vals = [-2.0, 2.0];
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    for &v in &v_vals {
        for &u in &u_vals {
            positions.push([u, v, u * v]);
            normals.push([0.0, 0.0, 1.0]); // deliberately dummy shading normal to prove partials ignore it
        }
    }
    let grid = GridSurface::new(2, 2, (1.0, 3.0), (-2.0, 2.0), positions, normals, false);
    let (pos, dp_du, dp_dv) = grid.eval_bilinear_partials(2.0, 0.5).unwrap();
    assert!((pos - DVec3::new(2.0, 0.5, 1.0)).length() < 1e-12);
    assert!((dp_du - DVec3::new(1.0, 0.0, 0.5)).length() < 1e-12);
    assert!((dp_dv - DVec3::new(0.0, 1.0, 2.0)).length() < 1e-12);
}
