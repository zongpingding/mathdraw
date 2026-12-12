use glam::{DVec2 as V, DVec3 as P};
use mathdraw_core::*;
const VP: (f64, f64) = (200., 200.);
fn cylinder() -> TriMesh3D {
    TriMesh3D::cylinder(
        CylinderSpec { center: P::ZERO, radius: 1., z_min: -1., z_max: 1., u_segs: 64, v_segs: 8, capped: true },
        1,
    )
}
fn curve(a: f64, b: f64) -> Curve3D {
    Curve3D {
        points: vec![P::X + a * P::Z, P::X + b * P::Z],
        visible_stroke: StrokeStyle::solid(ColorRgba::rgb(1., 0., 0.), 1.),
        hidden_stroke: None,
        vertex_colors: None,
        markers: Vec::new(),
    }
}
#[test]
fn closed_cut_is_invariant_to_scale_and_plane_representation() {
    let mesh = cylinder();
    for s in [1e-6, 1e-3, 1., 1e3, 1e6] {
        let m = mesh.transform_affine(glam::DMat4::from_scale(P::splat(s)));
        for k in [1., 1e-10, 1e10] {
            let split = cut_by_plane(&m, [0., 0., k, 0.], Default::default());
            assert!(is_watertight_mesh(&split.lower) && is_watertight_mesh(&split.upper), "{s} {k}");
            assert!(split.lower.vertices.iter().all(|v| v.pos.z <= 1e-10 * s));
        }
    }
}
#[test]
fn tangent_caps_and_nearly_coincident_oblique_edges() {
    let m = cylinder();
    for z in [-1., 1.] {
        let cut = cut_by_plane(&m, [0., 0., 1., -z], Default::default());
        let (full, empty) = if z > 0. { (cut.lower, cut.upper) } else { (cut.upper, cut.lower) };
        assert_eq!(full.indices, m.indices);
        assert!(empty.indices.is_empty());
    }
    let cut = cut_by_plane(&m, [0.45, 0., 1., 0.], Default::default());
    assert!(is_watertight_mesh(&cut.lower) && is_watertight_mesh(&cut.upper));
    let mut doubled = m.clone();
    doubled.indices.extend_from_slice(&m.indices);
    assert!(!is_watertight_mesh(&doubled));
}
#[test]
fn both_solvers_keep_colors_and_clip_uv_geometry() {
    let mesh = cylinder();
    let m = mesh.with_vertex_colors(vec![[1., 0., 0.]; mesh.vertices.len()]);
    let p = [0., 0., 1., 0.];
    let sticker = wrap_onto_host(
        m.host.as_ref().unwrap(),
        UVRect { u_min: 0., u_max: 0.5, v_min: 0.3, v_max: 0.8 },
        Default::default(),
        &Polygon2D::simple(vec![V::ZERO, V::X, V::ONE, V::Y]),
        ColorRgba::rgb(1., 0., 0.),
        None,
    );
    for pair in [cut_by_plane(&m, p, Default::default()), split_by_plane_manifold(&m, p).unwrap()] {
        let lower = pair.lower;
        let host = lower.host.unwrap();
        let colors = lower.vertex_colors.unwrap();
        assert_eq!(colors.len(), lower.vertices.len());
        assert!(colors.iter().any(|c| c[0] > 0.99));
        let uv = unwrap_uv_scene(&host, &[curve(0.2, 0.8), curve(-0.8, 0.8)], std::slice::from_ref(&sticker), VP);
        assert!(uv.wrapped_polys.is_empty());
        assert_eq!(uv.curves.len(), 1);
        assert!((uv.curves[0].segments[0].points[1].y - 100.).abs() < 1e-8);
    }
}
#[test]
fn skew_bilinear_inverse_and_singular_transform() {
    let mesh = TriMesh3D::from_param_grid(
        ParamSurfaceGrid {
            u_count: 2,
            v_count: 2,
            u_range: (1., 0.),
            v_range: (0., 1.),
            points: vec![[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [2., 1., 0.4]],
            normals: vec![],
            u_periodic: false,
            v_periodic: false,
        },
        5,
    );
    let host = mesh.host.as_ref().unwrap();
    for uv in [V::new(0.25, 0.25), V::new(0.6, 0.2), V::X, V::Y] {
        assert!(host.inverse_uv(host.eval_uv(uv.x, uv.y).0).distance(uv) < 1e-9);
    }
    assert!(mesh.transform_affine(glam::DMat4::from_scale(P::new(1., 1., 0.))).host.is_none());
}
#[test]
fn bounded_ssi_preserves_residual_and_excludes_external_anchor() {
    let cfg = SsiConfig { bbox_min: -P::ONE, bbox_max: P::ONE, grid_res: 20, tol: 1e-9, ..Default::default() };
    let lines = intersect_implicit_surfaces("(x-1.01)*y==0", "z==0", &[1.01 * P::X], cfg).unwrap();
    assert!(!lines.is_empty());
    assert!(lines.iter().flatten().all(|p| p.abs().max_element() <= 1.));
    let arcs = intersect_implicit_surfaces("x^2+y^2==1.21", "z==0", &[], cfg).unwrap();
    assert_eq!(arcs.len(), 4);
    for arc in arcs {
        assert!(arc.iter().all(|p| (p.length_squared() - 1.21).abs() <= cfg.tol));
        for p in [arc.first().unwrap(), arc.last().unwrap()] {
            assert!((p.abs().max_element() - 1.).abs() < 1e-10);
        }
    }
}
#[test]
fn obj_concavity_and_close_intersections() {
    let m = parse_obj_bytes(
        b"v 0 0 0\nv 3 0 0\nv 3 3 0\nv 2 3 0\nv 2 1 0\nv 1 1 0\nv 1 3 0\nv 0 3 0\nf 1 2 3 4 5 6 7 8",
        Default::default(),
    )
    .unwrap();
    let area: f64 = m
        .indices
        .iter()
        .map(|t| t.map(|i| m.vertices[i].pos))
        .map(|[a, b, c]| (b - a).cross(c - a).length() / 2.)
        .sum();
    assert!((area - 7.).abs() < 1e-10);
    let gap = 1e-5;
    let pts = [P::new(-1., -1., 0.), P::new(1., -1., 0.), P::Y];
    let both: Vec<_> = pts.into_iter().chain(pts.map(|p| p + P::Z * gap)).collect();
    let walls = build_polyhedron(&both, &[vec![0, 1, 2], vec![3, 4, 5]]).unwrap();
    assert_eq!(intersect_curve_surface(&[-P::Z, P::Z], &walls).len(), 2);
}
#[test]
fn near_far_visibility_and_perspective_gradient() {
    let c = CameraSpec::perspective_with_clip(P::ZERO, -P::Z, 90., 1., 10.);
    for z in [1., 10.] {
        assert!(c.clip_segment_near_far(-z * P::Z, P::X - z * P::Z).is_some());
    }
    let face =
        |z| build_polyhedron(&[P::new(-4., -4., z), P::new(4., -4., z), P::new(0., 4., z)], &[vec![0, 1, 2]]).unwrap();
    let line = [P::new(-1., 0., -2.), P::new(1., 0., -8.)];
    let visible = clip_curve_hlr(&line, &[&face(-0.5)], &c, VP);
    assert!(visible.polylines[0].visible);
    let rgb = [ColorRgba::rgb(1., 0., 0.), ColorRgba::rgb(0., 0., 1.)];
    let parts = clip_curve_hlr_colored(&line, Some(&rgb), &[&face(-5.)], &c, VP);
    let col = parts.polylines[0].colors.as_ref().unwrap().last().unwrap();
    assert!((col.r - 0.5).abs() < 1e-5 && (col.b - 0.5).abs() < 1e-5);
}
