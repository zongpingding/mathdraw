use glam::{DVec2 as V, DVec3 as P};
use mathdraw_core::*;
const VP: (f64, f64) = (200., 200.);
fn cylinder() -> TriMesh3D {
    TriMesh3D::cylinder(CylinderSpec {
        center: P::ZERO,
        radius: 1.,
        z_min: -1.,
        z_max: 1.,
        u_segs: 64,
        v_segs: 8,
        capped: true,
    })
}
fn curve(a: f64, b: f64) -> Curve3D {
    Curve3D {
        points: vec![P::X + a * P::Z, P::X + b * P::Z],
        visible_stroke: StrokeStyle::solid(ColorRgba::rgb(1., 0., 0.), 1.),
        hidden_stroke: None,
        engineering_lines: false,
        vertex_colors: None,
        markers: Vec::new(),
    }
}
#[test]
fn closed_cut_is_invariant_to_scale_and_plane_representation() {
    let mesh = cylinder();
    for s in [1e-6, 1e-3, 1., 1e3, 1e6] {
        let m = mesh.transform_affine(glam::DMat4::from_scale(P::splat(s))).unwrap();
        for k in [1., 1e-10, 1e10] {
            let split =
                split_mesh(&m, Cutter::Plane { plane: [0., 0., k, 0.], spec: Default::default() }, Default::default())
                    .unwrap();
            assert!(is_watertight_mesh(&split.negative) && is_watertight_mesh(&split.positive), "{s} {k}");
            assert!(split.negative.vertices.iter().all(|v| v.pos.z <= 1e-10 * s));
        }
    }
}
#[test]
fn tangent_caps_and_nearly_coincident_oblique_edges() {
    let m = cylinder();
    for z in [-1., 1.] {
        let cut =
            split_mesh(&m, Cutter::Plane { plane: [0., 0., 1., -z], spec: Default::default() }, Default::default())
                .unwrap();
        let (full, empty) = if z > 0. { (cut.negative, cut.positive) } else { (cut.positive, cut.negative) };
        assert_eq!(full.indices, m.indices);
        assert!(empty.indices.is_empty());
    }
    let cut = split_mesh(&m, Cutter::Plane { plane: [0.45, 0., 1., 0.], spec: Default::default() }, Default::default())
        .unwrap();
    assert!(is_watertight_mesh(&cut.negative) && is_watertight_mesh(&cut.positive));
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
        m.primary_chart().unwrap(),
        UVRect { u_min: 0., u_max: 0.5, v_min: 0.3, v_max: 0.8 },
        Default::default(),
        &Polygon2D::simple(vec![V::ZERO, V::X, V::ONE, V::Y]),
        ColorRgba::rgb(1., 0., 0.),
    )
    .unwrap();
    for pair in [
        split_mesh(
            &m,
            Cutter::Plane { plane: p, spec: Default::default() },
            SplitSpec { solver: GeometrySolver::LightCut, ..Default::default() },
        )
        .unwrap(),
        split_mesh(
            &m,
            Cutter::Plane { plane: p, spec: Default::default() },
            SplitSpec { solver: GeometrySolver::Manifold, ..Default::default() },
        )
        .unwrap(),
    ] {
        let lower = pair.negative;
        let host = lower.primary_chart().unwrap().clone();
        let colors = lower.vertex_colors.unwrap();
        assert_eq!(colors.len(), lower.vertices.len());
        assert!(colors.iter().any(|c| c[0] > 0.99));
        let uv = unwrap_items(
            &host,
            &[
                UVItem::Curve(curve(0.2, 0.8)),
                UVItem::Curve(curve(-0.8, 0.8)),
                UVItem::Decal(Decal::from(sticker.clone()).into()),
            ],
            VP,
            None,
        )
        .unwrap();
        assert!(uv.wrapped_polys.is_empty());
        assert_eq!(uv.curves.len(), 1);
        assert!((uv.curves[0].segments[0].points[1].y - 100.).abs() < 1e-8);
    }
}
#[test]
fn skew_bilinear_inverse_and_singular_transform() {
    let mesh = TriMesh3D::from_param_grid(ParamSurfaceGrid {
        u_count: 2,
        v_count: 2,
        u_range: (1., 0.),
        v_range: (0., 1.),
        points: vec![[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [2., 1., 0.4]],
        normals: vec![],
        u_periodic: false,
        v_periodic: false,
    });
    let host = mesh.primary_chart().unwrap();
    for uv in [V::new(0.25, 0.25), V::new(0.6, 0.2), V::X, V::Y] {
        assert!(host.inverse_uv(host.eval_uv(uv.x, uv.y).unwrap().0).unwrap().distance(uv) < 1e-9);
    }
    assert!(mesh.transform_affine(glam::DMat4::from_scale(P::new(1., 1., 0.))).is_err());
}
#[test]
fn bounded_ssi_preserves_residual_and_excludes_external_anchor() {
    let cfg = SsiSpec { bbox_min: -P::ONE, bbox_max: P::ONE, grid_res: 20, tol: 1e-9, ..Default::default() };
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
    let walls = build_polyhedron(&both, &[vec![0, 1, 2], vec![3, 4, 5]], Default::default()).unwrap();
    assert_eq!(intersect_curve_surface(&[-P::Z, P::Z], &walls).len(), 2);
}
#[test]
fn near_far_visibility_and_perspective_gradient() {
    let c = CameraSpec::perspective_with_clip(P::ZERO, -P::Z, 90., 1., 10.);
    for z in [1., 10.] {
        assert!(c.clip_segment_near_far(-z * P::Z, P::X - z * P::Z).is_some());
    }
    let face = |z| {
        build_polyhedron(
            &[P::new(-4., -4., z), P::new(4., -4., z), P::new(0., 4., z)],
            &[vec![0, 1, 2]],
            Default::default(),
        )
        .unwrap()
    };
    let line = [P::new(-1., 0., -2.), P::new(1., 0., -8.)];
    let visible = clip_curve_hlr(&line, &[&face(-0.5)], &c, VP);
    assert!(visible.polylines[0].visible);
    let rgb = [ColorRgba::rgb(1., 0., 0.), ColorRgba::rgb(0., 0., 1.)];
    let parts = clip_curve_hlr_colored(&line, Some(&rgb), &[&face(-5.)], &c, VP);
    let col = parts.polylines[0].colors.as_ref().unwrap().last().unwrap();
    assert!((col.r - 0.5).abs() < 1e-5 && (col.b - 0.5).abs() < 1e-5);
}

#[test]
fn rotation_poles_are_closed_and_sides_are_smooth() {
    for n in [8, 24, 48, 96] {
        for (bottom, top) in [(1., 0.), (0., 1.), (1., 0.2)] {
            let spec = ConeSpec {
                center: P::ZERO,
                r_bottom: bottom,
                r_top: top,
                height: 2.,
                u_segs: n,
                v_segs: 2,
                capped: true,
                apex_eps_ratio: 0.,
            };
            let c = build_cone(spec);
            assert!(is_watertight_mesh(&c));
            let camera = CameraSpec::orthographic(P::X * 6. + P::Z, P::Z, 4.);
            for angle in [5., 32.] {
                let (v, h) = extract_crease_edges_hlr_with_tuning(&c, &[], &camera, VP, angle, &TuningSpec::default());
                assert!(!v.is_empty() || !h.is_empty(), "capped cone must emit rim crease edges");
                assert!(v.iter().chain(&h).all(|b| (b.p0.y - b.p3.y).abs() < 1e-6));
            }
            assert!(is_watertight_mesh(&build_cone(ConeSpec { apex_eps_ratio: 1e-4, ..spec })));
            assert!(!is_watertight_mesh(&build_cone(ConeSpec { capped: false, ..spec })));
        }
    }
}

#[test]
fn exact_apex_and_negative_sweep_preserve_orientation() {
    for scale in [1e-6, 1., 1e6] {
        let cone = build_cone(ConeSpec {
            center: P::ZERO,
            r_bottom: scale,
            r_top: 0.,
            height: scale * 2.,
            u_segs: 24,
            v_segs: 2,
            capped: true,
            apex_eps_ratio: 0.,
        });
        assert_eq!(cone.vertices.iter().filter(|v| v.pos == P::Z * scale * 2.).count(), 25);
        assert!(is_watertight_mesh(&cone));
        let wall = build_revolve(&[(scale, 0.), (0., 2. * scale)], (1., -2.), 24).unwrap();
        assert_eq!(wall.indices.len(), 24);
        assert!(!is_watertight_mesh(&wall));
        for tri in &wall.indices {
            let [a, b, c] = tri.map(|i| wall.vertices[i]);
            assert!((b.pos - a.pos).cross(c.pos - a.pos).dot(a.normal) > 0.);
        }
    }
    assert!(build_revolve(&[(1., 0.), (0., 1.), (1., 2.)], (0., 6.), 24).is_err());
    assert!(build_revolve(&[(0., 0.), (0., 1.)], (0., 6.), 24).is_err());
}
#[test]
fn exact_cone_survives_solid_operations_but_touching_poles_are_not_manifold() {
    let c = build_cone(ConeSpec {
        center: P::ZERO,
        r_bottom: 1.,
        r_top: 0.,
        height: 2.,
        u_segs: 24,
        v_segs: 2,
        capped: true,
        apex_eps_ratio: 0.,
    });
    let cut = split_mesh(
        &c,
        Cutter::Plane { plane: [0., 0., 1., -0.7], spec: Default::default() },
        SplitSpec { solver: GeometrySolver::Manifold, ..Default::default() },
    )
    .unwrap();
    assert!(is_watertight_mesh(&cut.negative) && is_watertight_mesh(&cut.positive));
    let shared = boolean_meshes(BoolOp::Intersect, &c, &c.translate(P::X * 0.25).unwrap()).unwrap();
    assert!(is_watertight_mesh(&shared));
    let up = glam::DMat4::IDENTITY;
    let down = glam::DMat4::from_translation(P::Z * 4.) * glam::DMat4::from_scale(P::new(1., 1., -1.));
    let pair = build_instanced_mesh(&c, &[up, down].map(|m| (m.to_cols_array(), None))).unwrap();
    // F01: independent instances touching at a point stay topologically separate.
    assert!(is_watertight_mesh(&pair));
    // Merging the two touching apexes into one shared topological vertex creates a non-manifold pinch.
    let mut pinched = pair.clone();
    let apex = P::new(0., 0., 2.);
    let mut tids: Vec<u32> = (0..pinched.vertices.len()).map(|i| pinched.topo_of(i).unwrap()).collect();
    let first_apex = (0..pinched.vertices.len()).find(|&i| pinched.vertices[i].pos.distance(apex) < 1e-6).unwrap();
    let apex_tid = tids[first_apex];
    for i in 0..pinched.vertices.len() {
        if pinched.vertices[i].pos.distance(apex) < 1e-6 {
            tids[i] = apex_tid;
        }
    }
    pinched.topology = TopologyMap::Indexed(tids);
    assert!(!is_watertight_mesh(&pinched));
}

fn radial_count(m: &TriMesh3D, angle: f64) -> usize {
    let cam = CameraSpec::orthographic(6. * P::X + P::Z, P::Z, 4.);
    let (v, h) = extract_crease_edges_hlr_with_tuning(m, &[], &cam, VP, angle, &Default::default());
    v.iter().chain(&h).filter(|b| (b.p0.y - b.p3.y).abs() > 1e-6).count()
}

fn ring(n: usize) -> Vec<P> {
    (0..=n)
        .map(|i| {
            let angle = std::f64::consts::TAU * i as f64 / n as f64;
            P::new(angle.cos(), angle.sin(), 0.)
        })
        .collect()
}

#[test]
fn same_open_cone_from_four_constructors() {
    let mut problems = vec![];
    for n in [8, 24, 48, 96] {
        let circle = ring(n);
        let top = vec![P::Z * 2.; n + 1];
        let loft = build_loft(&[circle.clone(), top], n, 1, true, false).unwrap();
        let profile = Profile2D::Open { points: vec![[-1., -2.], [0., 0.]] };
        let sweep = sweep_profile(&circle, &profile, Default::default());
        let revolve = build_revolve(&[(1., 0.), (0., 2.)], (0., std::f64::consts::TAU), n).unwrap();
        let cone = build_cone(ConeSpec {
            center: P::ZERO,
            r_bottom: 1.,
            r_top: 0.,
            height: 2.,
            u_segs: n,
            v_segs: 1,
            capped: false,
            apex_eps_ratio: 0.,
        });
        for (name, m) in [("sweep", sweep), ("loft", loft), ("cone", cone), ("revolve", revolve)] {
            let poles = m.vertices.iter().filter(|v| v.pos.distance(P::Z * 2.) < 1e-9).collect::<Vec<_>>();
            let bad = poles.iter().filter(|v| (v.normal.z - 1. / 5f64.sqrt()).abs() > 1e-7).count();
            let counts = [5., 32.].map(|angle| radial_count(&m, angle));
            if counts != [0, 0] || poles.len() < n || bad > 0 || m.indices.len() != n {
                problems.push((name, n, counts, m.indices.len(), bad));
            }
        }
    }
    assert!(problems.is_empty(), "name, sectors, radial segments [5,32], faces, bad normals: {problems:?}");
}

#[test]
fn constant_section_extrusion_is_a_prism_and_keeps_corners() {
    let profile = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)];
    let m = ProfileRegion { outer: profile.map(|(x, y)| [x, y]).to_vec(), holes: vec![] }
        .mesh(Some(ExtrudeSpec { height: 2., ..Default::default() }))
        .unwrap();
    assert!(m.vertices.iter().all(|v| v.pos.truncate().length_squared() == 2.));
    assert!(is_watertight_mesh(&m));
    assert!(radial_count(&m, 32.) >= 4);
}

#[test]
fn loft_pole_forms_and_sharp_profiles() {
    let circle = ring(24);
    let top = vec![P::Z * 2.];
    let m = build_loft(&[circle.clone(), top.clone()], 24, 4, true, true).unwrap();
    assert_eq!(radial_count(&m, 5.), 0);
    assert_eq!(m.indices.len(), 24 * 7);
    let h = m.primary_chart().unwrap();
    for u in [0., 0.25, 0.5, 0.75] {
        let (p, n) = h.eval_uv(u, 1.).unwrap();
        assert!(p.distance(P::Z * 2.) < 1e-10);
        assert!((n.z - 1. / 5f64.sqrt()).abs() < 1e-7);
    }
    let square = vec![P::X, P::Y, -P::X, -P::Y];
    let pyramid = build_loft(&[square.clone(), top.clone()], 8, 1, true, false).unwrap();
    assert!(radial_count(&pyramid, 32.) >= 4);
    assert!(build_loft(&[circle, top, square], 24, 1, true, false).is_err());
}
