use glam::DVec3 as P;
use mathdraw_core::*;
use mathdraw_export::{write_vector_pdf, write_vector_svg, ViewportPanel};

fn test_sphere_scene() -> Scene3D {
    let mesh = TriMesh3D::sphere(SphereSpec { center: P::ZERO, radius: 1.0, u_segs: 12, v_segs: 8 });
    let material = MaterialSpec {
        base_color: ColorRgba::new(1.0, 0.0, 0.0, 0.5),
        specular: 0.0,
        shininess: 24.0,
        crease_angle_deg: 32.0,
        cel_bands: None,
        mesh_edge: None,
        transparency: TransparencyMode::PerFacet,
        shading: ShadingMode::Faceted,
    };
    Scene3D {
        meshes: vec![SceneMesh { mesh, material, silhouette_stroke: None, hidden_silhouette_stroke: None }],
        curves: vec![],
        wrapped_polys: vec![],
        wrapped_rasters: vec![],
        labels: vec![],
        markers_3d: vec![],
        overlays_2d: vec![],
        lighting: LightingSpec::default(),
        camera: CameraSpec::orthographic(P::Z * 5.0, P::ZERO, 2.0),
        tuning: TuningSpec::default(),
    }
}

#[test]
fn whole_object_group_and_svg_mesh_edge_distinct() {
    let mut scene = test_sphere_scene();
    let render = |s: &Scene3D| {
        let panel = s.render_2d((200.0, 200.0));
        let ps = [ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &panel }];
        (write_vector_svg(200.0, 200.0, &ps), write_vector_pdf(200.0, 200.0, &ps))
    };

    let (svg_pf, pdf_pf) = render(&scene);
    scene.meshes[0].material.transparency = TransparencyMode::WholeObjectGroup;
    let (svg_wo, pdf_wo) = render(&scene);
    assert_ne!(svg_pf, svg_wo, "WholeObjectGroup must differ from PerFacet in SVG");
    assert_ne!(pdf_pf, pdf_wo, "WholeObjectGroup must differ from PerFacet in PDF");

    scene.meshes[0].material.mesh_edge = Some(StrokeStyle::solid(ColorRgba::rgb(0.0, 1.0, 0.0), 1.0));
    let (svg_edge, pdf_edge) = render(&scene);
    assert_ne!(svg_wo, svg_edge, "mesh_edge toggle must affect SVG output");
    assert_ne!(pdf_wo, pdf_edge, "mesh_edge toggle must affect PDF output");
}

const VP: (f64, f64) = (200., 200.);
fn crossing(alpha: f32) -> Scene3D {
    let mut s = test_sphere_scene();
    let sheet = |k: f64| {
        build_polyhedron(
            &[P::new(-1., -1., -k), P::new(1., -1., k), P::new(1., 1., k), P::new(-1., 1., -k)],
            &[vec![0, 1, 2, 3]],
        )
        .unwrap()
    };
    s.lighting.ambient = 1.;
    s.lighting.diffuse = 0.;
    s.meshes[0].mesh = sheet(0.5);
    let mut blue = s.meshes[0].clone();
    blue.material.base_color = ColorRgba::rgb(0., 0., 1.);
    blue.mesh = sheet(-0.5);
    s.meshes.push(blue);

    for m in &mut s.meshes {
        m.material.base_color.a = alpha;
    }
    s
}

fn colors_at(panel: &RenderedScene2D, x: f64) -> Vec<ColorRgba> {
    let q = glam::DVec2::new(x, 100.);
    panel
        .meshes
        .iter()
        .flat_map(|m| &m.front_tris)
        .filter(|tri| {
            let p = tri.p;
            let signs = [0, 1, 2].map(|i| (p[i] - q).perp_dot(p[(i + 1) % 3] - q));
            signs.iter().all(|d| *d >= 0.) || signs.iter().all(|d| *d <= 0.)
        })
        .map(|t| t.color)
        .collect()
}

#[test]
fn crossing_visibility_is_local_and_independent_of_input_order() {
    for alpha in [1., 0.5] {
        let mut s = crossing(alpha);
        for _ in 0..2 {
            let panel = s.render_2d(VP);
            let left = colors_at(&panel, 75.);
            let right = colors_at(&panel, 125.);
            assert!(left.last().unwrap().b > 0.99 && right.last().unwrap().r > 0.99);
            if alpha < 1. {
                assert!(left[0].r > 0.99 && right[0].b > 0.99);
            }
            s.meshes.reverse();
        }
    }
}

#[test]
fn gouraud_groups_preserve_both_shading_streams() {
    let mut s = test_sphere_scene();
    s.meshes[0].material.shading = ShadingMode::Gouraud;
    for mode in [TransparencyMode::WholeObjectGroup, TransparencyMode::PerSheetGroup] {
        s.meshes[0].material.transparency = mode;
        let panel = s.render_2d(VP);
        let pdf = write_vector_pdf(200., 200., &[ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &panel }]);
        assert_eq!(String::from_utf8_lossy(&pdf).matches("/ShadingType 4").count(), 2);
    }
}

#[test]
fn raster_keeps_alpha_in_both_exports() {
    use glam::DVec2 as V;
    let mut s = test_sphere_scene();
    s.meshes.clear();
    s.wrapped_rasters.push(WrappedRaster3D {
        host_id: None,
        vertices_3d: vec![P::ZERO, P::X, P::X + P::Y, P::Y],
        normals_3d: vec![P::Z; 4],
        uv_norm: vec![V::ZERO, V::X, V::ONE, V::Y],
        triangles: vec![[0, 1, 2], [0, 2, 3]],
        image: RasterImage2D { width: 1, height: 1, rgba: vec![200, 20, 0, 128] },
    });
    let panel = s.render_2d(VP);
    assert!(panel.wrapped_rasters[0].alpha.contains(&128));
    let panels = [ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &panel }];
    let pdf = write_vector_pdf(200., 200., &panels);
    assert!(String::from_utf8_lossy(&pdf).contains("/SMask"));
    let svg = write_vector_svg(200., 200., &panels);
    assert!(svg.contains("image/png"));
}

#[test]
fn partial_near_and_far_faces_are_retriangulated() {
    let mut s = test_sphere_scene();
    s.camera = CameraSpec::perspective_with_clip(P::ZERO, -P::Z, 90., 1., 10.);
    for z in [-0.5, -11.] {
        s.meshes[0].mesh =
            build_polyhedron(&[P::new(-1., -1., -2.), P::new(1., -1., -2.), P::new(0., 1., z)], &[vec![0, 1, 2]])
                .unwrap();
        let panel = s.render_2d(VP);
        let m = &panel.meshes[0];
        assert_eq!(m.front_tris.len() + m.back_tris.len(), 2);
    }
}
#[test]
fn independent_sphere_occludes_decal_interior() {
    let mut s = test_sphere_scene();
    let host = TriMesh3D::sphere(SphereSpec { center: P::ZERO, radius: 1., u_segs: 16, v_segs: 8 }).host.unwrap();
    let poly = Polygon2D::simple(vec![glam::DVec2::ZERO, glam::DVec2::X, glam::DVec2::ONE, glam::DVec2::Y]);
    let rect = UVRect { u_min: -0.6, u_max: 0.6, v_min: 1., v_max: 2. };
    s.camera = CameraSpec::orthographic(P::X * 5., P::ZERO, 2.);
    let w = wrap_onto_host(&host, rect, WrapOptions::default(), &poly, ColorRgba::rgb(1., 0., 0.), None);
    s.wrapped_polys.push(SceneWrappedPoly { poly: w });

    s.meshes[0].mesh = TriMesh3D::sphere(SphereSpec { center: 2. * P::X, radius: 0.15, u_segs: 24, v_segs: 12 });
    s.meshes[0].material.base_color.a = 1.;
    let panel = s.render_2d(VP);
    assert_eq!(panel.wrapped_polys[0].contours.len(), 2);
}

fn wrapped_square() -> SceneWrappedPoly {
    let corners = vec![P::new(-1., -1., 0.), P::new(1., -1., 0.), P::new(1., 1., 0.), P::new(-1., 1., 0.)];
    SceneWrappedPoly {
        poly: WrappedPolygon3D {
            vertices_3d: corners,
            normals_3d: vec![P::Z; 4],
            uv_vertices: vec![],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            boundary_loop: vec![0, 1, 2, 3],
            fill_visible: ColorRgba::new(0., 1., 0., 0.96),
            fill_hidden: None,
            host_id: None,
        },
    }
}

#[test]
fn vector_decal_straddling_a_translucent_surface_changes_layer_at_the_intersection() {
    let mut scene = crossing(0.95);
    scene.meshes.truncate(1);
    scene.meshes[0].material.transparency = TransparencyMode::PerSheetGroup;
    scene.wrapped_polys.push(wrapped_square());
    for cam in [scene.camera, CameraSpec::perspective(P::Z * 5., P::ZERO, 36.)] {
        scene.camera = cam;
        let panel = scene.render_2d(VP);
        let under = &panel.meshes[0].underlays;
        assert_eq!(under.len(), 1);
        let behind = &under[0].contours;
        assert!(!behind.is_empty() && behind.iter().flatten().all(|p| p.x >= 100. - 1e-5));
        let visible = &panel.wrapped_polys[0].contours;
        assert!(visible.iter().flatten().any(|p| p.x < 99.));
        let panels = [ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &panel }];
        let svg = write_vector_svg(200., 200., &panels);
        let ink: Vec<_> = svg.match_indices("fill-opacity=\"0.960\"").map(|(i, _)| i).collect();
        assert_eq!(ink.len(), 2);
        let surface = svg.find("opacity=\"0.950\"").unwrap();
        assert!(ink[0] < surface && surface < ink[1]);
    }
}

#[test]
fn multiple_translucent_layers_do_not_duplicate_vector_decal_ink() {
    let mut scene = crossing(0.95);
    scene.wrapped_polys.push(wrapped_square());
    for (i, m) in scene.meshes.iter_mut().enumerate() {
        for v in &mut m.mesh.vertices {
            v.pos.z = 1. + i as f64
        }
    }
    for _ in 0..2 {
        let panel = scene.render_2d(VP);
        assert_eq!(panel.meshes[0].underlays.len(), 1);
        assert!(panel.meshes[1].underlays.is_empty());
        assert!(panel.wrapped_polys[0].contours.is_empty());
        scene.meshes.reverse();
    }
}
