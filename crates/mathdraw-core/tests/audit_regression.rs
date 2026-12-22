use glam::DVec3 as P;
use mathdraw_core::*;

#[test]
fn camera_near_far_and_hlr_projection_accuracy() {
    let vp = (200.0, 200.0);
    let c = CameraSpec::perspective_with_clip(P::ZERO, -P::Z, 90.0, 1.0, 10.0);

    // Far plane must reject points beyond far.
    assert!(c.project_point(-P::Z * 11.0, vp).is_none());

    // Segment crossing near plane must survive clipped rather than vanishing.
    let cross = [P::new(0.0, 0.0, -0.5), P::new(1.0, 0.0, -2.0)];
    let clipped = clip_curve_hlr(&cross, &[], &c, vp).polylines;
    assert!(!clipped.is_empty(), "near-crossing segment must not vanish");

    // Orthographic HLR must use parallel rays so an off-axis curve behind a wall is hidden.
    let o = CameraSpec::orthographic(P::Z * 10.0, P::ZERO, 5.0);
    let wall = build_polyhedron(
        &[P::new(3.5, -1.0, 5.0), P::new(4.5, -1.0, 5.0), P::new(4.5, 1.0, 5.0), P::new(3.5, 1.0, 5.0)],
        &[vec![0, 1, 2, 3]],
        Default::default(),
    )
    .unwrap();
    let edge = [P::new(4.0, -0.5, 0.0), P::new(4.0, 0.5, 0.0)];
    let res_o = clip_curve_hlr(&edge, &[&wall], &o, vp).polylines;
    assert!(!res_o.is_empty(), "orthographic curve behind wall must produce hidden segment");
    assert!(res_o.iter().all(|seg| !seg.visible), "orthographic curve behind wall must be hidden, got {:?}", res_o);

    // Perspective HLR must split at true projective screen x = 100.0 pt (not 81.25 pt).
    let p_wall = build_polyhedron(
        &[P::new(-4.0, -4.0, -5.0), P::new(4.0, -4.0, -5.0), P::new(0.0, 4.0, -5.0)],
        &[vec![0, 1, 2]],
        Default::default(),
    )
    .unwrap();
    let line = [P::new(-1.0, 0.0, -2.0), P::new(1.0, 0.0, -8.0)];
    let res_p = clip_curve_hlr(&line, &[&p_wall], &c, vp).polylines;
    let vis_end_x =
        res_p.iter().find(|s| s.visible).and_then(|s| s.points.last()).map(|p| p.x).expect("expected visible segment");
    assert!((vis_end_x - 100.0).abs() < 0.05, "expected perspective split near 100.0 pt, got {}", vis_end_x);
}

#[test]
fn mesh_uv_concave_lightcut_sweep_and_panics() {
    // 1. Planar UV roundtrip at (0.75, 0.75)
    let grid = ParamSurfaceGrid {
        u_count: 2,
        v_count: 2,
        u_range: (0.0, 1.0),
        v_range: (0.0, 1.0),
        points: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 4],
        u_periodic: false,
        v_periodic: false,
    };
    let m = TriMesh3D::from_param_grid(grid);
    let host = m.primary_chart().unwrap().clone();
    let uv = host.inverse_uv(host.eval_uv(0.75, 0.75).unwrap().0).unwrap();
    assert!((uv.x - 0.75).abs() < 1e-6 && (uv.y - 0.75).abs() < 1e-6, "got {:?}", uv);

    // 2. Concave U-shaped polygon must have area 7.0
    let pts = [(0.0, 0.0), (3.0, 0.0), (3.0, 3.0), (2.0, 3.0), (2.0, 1.0), (1.0, 1.0), (1.0, 3.0), (0.0, 3.0)];
    let vs: Vec<_> = pts.iter().map(|&(x, y)| P::new(x, y, 0.0)).collect();
    let u = build_polyhedron(&vs, &[(0..8).collect()], Default::default()).unwrap();
    let area: f64 = u.indices.iter().map(|&[a, b, c]| (vs[b] - vs[a]).cross(vs[c] - vs[a]).length() / 2.0).sum();
    assert!((area - 7.0).abs() < 1e-6, "expected area 7, got {}", area);

    // 3. LightCut at existing ring z=0 must remain watertight and preserve vertex_colors
    let cyl = TriMesh3D::cylinder(CylinderSpec {
        center: P::ZERO,
        radius: 1.0,
        z_min: -1.0,
        z_max: 1.0,
        u_segs: 16,
        v_segs: 2,
        capped: true,
    });
    let colored = cyl.with_vertex_colors(vec![[1.0, 0.0, 0.0]; cyl.vertices.len()]);
    let cut0 = split_mesh(
        &colored,
        Cutter::Plane { plane: [0.0, 0.0, 1.0, 0.0], spec: Default::default() },
        Default::default(),
    )
    .unwrap();
    assert!(is_watertight_mesh(&cut0.negative));
    assert!(is_watertight_mesh(&cut0.positive));
    assert!(cut0.negative.vertex_colors.is_some());
    assert!(cut0.positive.vertex_colors.is_some());

    // 4. Unwrap must ignore curves in clipped-away region
    let cut1 = split_mesh(
        &colored,
        Cutter::Plane { plane: [0.0, 0.0, 1.0, -0.1], spec: Default::default() },
        Default::default(),
    )
    .unwrap();
    let removed_curve = Curve3D {
        points: vec![P::X + 0.8 * P::Z, P::Y + 0.8 * P::Z],
        visible_stroke: StrokeStyle::solid(ColorRgba::rgb(1.0, 0.0, 0.0), 1.0),
        hidden_stroke: None,
        engineering_lines: false,
        vertex_colors: None,
        markers: vec![],
    };
    let unwrapped =
        unwrap_items(cut1.negative.primary_chart().unwrap(), &[UVItem::Curve(removed_curve)], (200.0, 200.0), None)
            .unwrap();
    assert_eq!(unwrapped.curves.len(), 0);

    // 5. Forced-closed sweep of 4 distinct square corners must keep all 4 rings & 0 seam gap
    let spine = [P::ZERO, P::X, P::X + P::Y, P::Y];
    let s = sweep_profile(
        &spine,
        &Profile2D::circle(0.05, 8),
        SweepSpec { closed_spine: Some(true), ..Default::default() },
    );
    assert_eq!(s.vertices.len() / 8, 4);
    let sh = s.primary_chart().unwrap().clone();
    let gap = (sh.eval_uv(0.0, 1.0).unwrap().0 - sh.eval_uv(0.0, 0.0).unwrap().0).length();
    assert!(gap < 1e-6, "expected 0 seam gap, got {}", gap);

    // 6. Reversed revolve range must not panic and must evaluate midpoint accurately
    let rev = build_revolve(&[(1.0, 0.0), (1.0, 1.0)], (0.0, -std::f64::consts::PI), 16).unwrap();
    let rh = rev.primary_chart().unwrap().clone();
    let mid = rh.eval_uv(-std::f64::consts::FRAC_PI_2, 0.5).unwrap().0;
    assert!((mid - P::new(0.0, -1.0, 0.5)).length() < 0.05, "got {:?}", mid);
    let inv = rh.inverse_uv(P::new(0.0, -1.0, 0.5)).unwrap();
    assert!(inv.x.is_finite() && inv.y.is_finite());

    // 7. Single-point loft section must return Err instead of panicking
    let bad = vec![vec![P::ZERO], vec![P::X, P::Y]];
    assert!(build_loft(&bad, 8, 2, false, false).is_err());
}

#[test]
fn ssi_bbox_clamp_and_interior_wrapped_occlusion() {
    let cfg = SsiSpec {
        bbox_min: P::splat(-2.5),
        bbox_max: P::splat(2.5),
        grid_res: 30,
        max_newton_iters: 14,
        tol: 1e-9,
        max_trace_steps: 400,
    };
    let branches = intersect_implicit_surfaces("x==0", "y==0", &[], cfg).unwrap();
    assert!(!branches.is_empty());
    for b in &branches {
        for p in b {
            assert!(p.z >= -2.501 && p.z <= 2.501, "SSI point escaped bbox: {:?}", p);
        }
    }

    // Interior blocker must punch a hole in a larger wrapped polygon
    let blocker = build_polyhedron(
        &[P::new(-0.25, -0.25, 1.0), P::new(0.25, -0.25, 1.0), P::new(0.25, 0.25, 1.0), P::new(-0.25, 0.25, 1.0)],
        &[vec![0, 1, 2, 3]],
        Default::default(),
    )
    .unwrap();
    let mat = MaterialSpec {
        base_color: ColorRgba::new(1.0, 0.0, 0.0, 1.0),
        back_color: None,
        specular: 0.0,
        shininess: 24.0,
        crease_angle_deg: 32.0,
        cel_bands: None,
        mesh_edge: None,
        transparency: TransparencyMode::PerSheetGroup,
        shading: ShadingMode::Faceted,
    };
    let sm = SceneMesh { mesh: blocker, material: mat, silhouette_stroke: None, hidden_silhouette_stroke: None };
    let poly = WrappedPolygon3D {
        vertices_3d: vec![
            P::new(-1.0, -1.0, 0.0),
            P::new(1.0, -1.0, 0.0),
            P::new(1.0, 1.0, 0.0),
            P::new(-1.0, 1.0, 0.0),
        ],
        normals_3d: vec![P::Z; 4],
        uv_vertices: vec![],
        triangles: vec![[0, 1, 2], [0, 2, 3]],
        boundary_loop: vec![0, 1, 2, 3],
        fill_visible: ColorRgba::rgb(0.0, 0.0, 1.0),
        surface_id: None,
    };
    let scene = Scene3D {
        meshes: vec![sm],
        curves: vec![],
        decals: vec![Decal::from(poly).into()],
        labels: vec![],
        markers_3d: vec![],
        overlays_2d: vec![],
        lighting: LightingSpec::default(),
        camera: CameraSpec::orthographic(P::Z * 5.0, P::ZERO, 2.0),
        tuning: TuningSpec::default(),
    };
    let r = scene.render_2d((200.0, 200.0)).unwrap();
    assert!(r.wrapped_polys[0].contours.len() >= 2, "expected exterior + hole, got {:?}", r.wrapped_polys[0].contours);
}
