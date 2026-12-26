use glam::DVec3 as P;
use mathdraw_core::*;
use mathdraw_export::{write_vector_pdf, write_vector_svg, ViewportPanel};

fn page_ops(pdf: &[u8]) -> String {
    use std::io::Read;
    let start = pdf.windows(8).rposition(|s| s == b"\nstream\n").unwrap() + 8;
    let mut content = String::new();
    flate2::read::ZlibDecoder::new(&pdf[start..]).read_to_string(&mut content).unwrap();
    content
}

fn check_sphere_opacity(ops: &str) {
    let half = format!("/GS{0}_{0} gs", 0.5_f32.to_bits());
    let mut states = Vec::new();
    let mut half_alpha = false;
    let mut draws = Vec::new();
    for cmd in ops.lines() {
        match cmd {
            "q" => states.push(half_alpha),
            "Q" => half_alpha = states.pop().unwrap(),
            _ if cmd.ends_with(" gs") => half_alpha = cmd == half,
            _ if cmd.ends_with(" Do") => {
                assert!(half_alpha, "sphere covering painted with wrong opacity: {ops}");
                draws.push(cmd);
            }
            _ => assert!(!cmd.ends_with(" sh"), "unisolated shading: {ops}"),
        }
    }
    assert_eq!(draws, ["/XO0 Do", "/XO1 Do"], "{ops}");
}

fn test_sphere_scene() -> Scene3D {
    let mesh = TriMesh3D::sphere(SphereSpec { center: P::ZERO, radius: 1.0, u_segs: 12, v_segs: 8 });
    let material = MaterialSpec {
        base_color: ColorRgba::new(1.0, 0.0, 0.0, 0.5),
        back_color: None,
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
        decals: vec![],
        labels: vec![],
        markers_3d: vec![],
        overlays_2d: vec![],
        lighting: LightingSpec::default(),
        camera: CameraSpec::orthographic(P::Z * 5.0, P::ZERO, 2.0),
        tuning: TuningSpec::default(),
    }
}

#[test]
fn translucent_sphere_keeps_both_coverings_in_direct_and_raw_pdf() {
    use mathdraw_export::{transform_scene, BoxTransformSpec, RasterPolicy, TriVectorizeMode};
    let spec = BoxTransformSpec {
        tri_mode: TriVectorizeMode::KeepRaw,
        stroke_rdo: None,
        poly_rdo: None,
        raster_policy: RasterPolicy::Keep,
    };
    let mut scene = test_sphere_scene();
    for shading in [ShadingMode::Faceted, ShadingMode::Gouraud] {
        scene.meshes[0].material.shading = shading;
        let panel = scene.render_2d((200., 200.)).unwrap();
        let transformed = transform_scene(&panel, &spec).unwrap();
        for scene in [&panel, &transformed] {
            let ps = [ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene }];
            let (bytes, _) = write_vector_pdf(200., 200., &ps, mathdraw_export::PdfTextMode::PdfOutlines).unwrap();
            let data = String::from_utf8_lossy(&bytes);
            // Each side contributes its opacity once, even when a side has multiple colour regions.
            assert_eq!(data.matches("/S /Transparency").count(), 2);
            assert_eq!(data.matches("/I true").count(), 2);
            check_sphere_opacity(&page_ops(&bytes));
            let count = data.matches("/ShadingType 4").count();
            if shading == ShadingMode::Gouraud {
                assert_eq!(count, 2);
            } else {
                assert!(count > 2, "flat colours need separate clips on each side");
            }
        }
    }
}

#[test]
fn whole_object_group_and_svg_mesh_edge_distinct() {
    let mut scene = test_sphere_scene();
    let render = |s: &Scene3D| {
        let panel = s.render_2d((200.0, 200.0)).unwrap();
        let ps = [ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &panel }];
        (
            write_vector_svg(200.0, 200.0, &ps),
            write_vector_pdf(200.0, 200.0, &ps, mathdraw_export::PdfTextMode::PdfOutlines).expect("PDF export").0,
        )
    };

    let (svg_pf, pdf_pf) = render(&scene);
    scene.meshes[0].material.transparency = TransparencyMode::WholeObjectGroup;
    let (svg_wo, pdf_wo) = render(&scene);
    assert_ne!(svg_pf, svg_wo, "WholeObjectGroup must differ from PerFacet in SVG");
    assert_ne!(pdf_pf, pdf_wo, "WholeObjectGroup must differ from PerFacet in PDF");

    scene.meshes[0].material.mesh_edge =
        Some(mathdraw_core::MeshEdge::TriangleEdges(StrokeStyle::solid(ColorRgba::rgb(0.0, 1.0, 0.0), 1.0)));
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
            let panel = s.render_2d(VP).unwrap();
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
        let panel = s.render_2d(VP).unwrap();
        let pdf = write_vector_pdf(
            200.,
            200.,
            &[ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &panel }],
            mathdraw_export::PdfTextMode::PdfOutlines,
        )
        .expect("PDF export")
        .0;
        assert_eq!(String::from_utf8_lossy(&pdf).matches("/ShadingType 4").count(), 2);
    }
}

#[test]
fn raster_keeps_alpha_in_both_exports() {
    use glam::DVec2 as V;
    let mut s = test_sphere_scene();
    s.meshes.clear();
    s.decals.push(
        Decal::from(WrappedAsset3D::Raster(WrappedRaster3D {
            surface_id: None,
            vertices_3d: vec![P::ZERO, P::X, P::X + P::Y, P::Y],
            normals_3d: vec![P::Z; 4],
            uv_norm: vec![V::ZERO, V::X, V::ONE, V::Y],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            image: RasterImage2D { width: 1, height: 1, rgba: vec![200, 20, 0, 128], interpolate: true },
        }))
        .into(),
    );
    let mut panel = s.render_2d(VP).unwrap();
    let layer = panel.paint.pop().unwrap();
    panel.wrapped_rasters.push(panel.wrapped_rasters[0].clone());
    let next = Paint { ink: Ink::Raster(1), ..layer.clone() };
    panel.paint.push(Paint { before: 0, opacity: 0.25, ink: Ink::Group(vec![layer, next]) });
    assert!(panel.wrapped_rasters[0].alpha.contains(&128));
    let panels = [ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &panel }];
    let pdf = write_vector_pdf(200., 200., &panels, mathdraw_export::PdfTextMode::PdfOutlines).expect("PDF export").0;
    assert!(String::from_utf8_lossy(&pdf).contains("/SMask"));
    let svg = write_vector_svg(200., 200., &panels);
    assert_eq!(svg.matches("image/png").count(), 1);
    println!("shared image, two masks: PDF {} bytes, SVG {} bytes", pdf.len(), svg.len());
    assert!(svg.contains(r#"<g opacity="0.25">"#));
    let txt = String::from_utf8_lossy(&pdf);
    assert!(txt.contains("/ca 0.25"));
    assert_eq!(txt.matches("/IM0 ").count(), 2);
    assert_eq!(txt.matches("/Subtype /Image").count(), 2);
}

#[test]
fn partial_near_and_far_faces_are_retriangulated() {
    let mut s = test_sphere_scene();
    s.camera = CameraSpec::perspective_with_clip(P::ZERO, -P::Z, 90., 1., 10.);
    for z in [-0.5, -11.] {
        s.meshes[0].mesh =
            build_polyhedron(&[P::new(-1., -1., -2.), P::new(1., -1., -2.), P::new(0., 1., z)], &[vec![0, 1, 2]])
                .unwrap();
        let panel = s.render_2d(VP).unwrap();
        let m = &panel.meshes[0];
        assert_eq!(m.front_tris.len() + m.back_tris.len(), 2);
    }
}
#[test]
fn independent_sphere_occludes_decal_interior() {
    let mut s = test_sphere_scene();
    let host = TriMesh3D::sphere(SphereSpec { center: P::ZERO, radius: 1., u_segs: 16, v_segs: 8 })
        .primary_chart()
        .unwrap()
        .clone();
    let poly = Polygon2D::simple(vec![glam::DVec2::ZERO, glam::DVec2::X, glam::DVec2::ONE, glam::DVec2::Y]);
    let rect = UVRect { u_min: -0.6, u_max: 0.6, v_min: 1., v_max: 2. };
    s.camera = CameraSpec::orthographic(P::X * 5., P::ZERO, 2.);
    let w = wrap_onto_host(&host, rect, WrapSpec::default(), &poly, ColorRgba::rgb(1., 0., 0.)).unwrap();
    s.decals.push(Decal::from(w).into());

    s.meshes[0].mesh = TriMesh3D::sphere(SphereSpec { center: 2. * P::X, radius: 0.15, u_segs: 24, v_segs: 12 });
    s.meshes[0].material.base_color.a = 1.;
    let panel = s.render_2d(VP).unwrap();
    assert_eq!(panel.wrapped_polys[0].contours.len(), 2);
}

fn wrapped_square() -> std::sync::Arc<Decal> {
    let corners = vec![P::new(-1., -1., 0.), P::new(1., -1., 0.), P::new(1., 1., 0.), P::new(-1., 1., 0.)];
    Decal::from(WrappedPolygon3D {
        vertices_3d: corners,
        normals_3d: vec![P::Z; 4],
        uv_vertices: vec![],
        triangles: vec![[0, 1, 2], [0, 2, 3]],
        boundary_loop: vec![0, 1, 2, 3],
        fill_visible: ColorRgba::new(0., 1., 0., 0.96),
        surface_id: None,
    })
    .into()
}

#[test]
fn vector_decal_straddling_a_translucent_surface_changes_layer_at_the_intersection() {
    let mut scene = crossing(0.95);
    scene.meshes.truncate(1);
    scene.meshes[0].material.transparency = TransparencyMode::PerSheetGroup;
    scene.decals.push(wrapped_square());
    for cam in [scene.camera, CameraSpec::perspective(P::Z * 5., P::ZERO, 36.)] {
        scene.camera = cam;
        let panel = scene.render_2d(VP).unwrap();
        assert_eq!(panel.paint.len(), 2);
        assert_eq!(panel.paint[0].before, 1);
        let behind = &panel.wrapped_polys[0].contours;
        assert!(!behind.is_empty() && behind.iter().flatten().all(|p| p.x >= 100. - 1e-5));
        let visible = &panel.wrapped_polys[1].contours;
        assert!(visible.iter().flatten().any(|p| p.x < 99.));
        let panels = [ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &panel }];
        let svg = write_vector_svg(200., 200., &panels);
        let ink: Vec<_> = svg.match_indices("fill-opacity=\"0.96\"").map(|(i, _)| i).collect();
        assert_eq!(ink.len(), 2);
        let surface = svg.find("opacity=\"0.95\"").unwrap();
        assert!(ink[0] < surface && surface < ink[1]);
    }
}

#[test]
fn multiple_translucent_layers_do_not_duplicate_vector_decal_ink() {
    let mut scene = crossing(0.95);
    scene.decals.push(wrapped_square());
    for (i, m) in scene.meshes.iter_mut().enumerate() {
        for v in &mut m.mesh.vertices {
            v.pos.z = 1. + i as f64
        }
    }
    for _ in 0..2 {
        let panel = scene.render_2d(VP).unwrap();
        assert_eq!(panel.paint.len(), 1);
        // Place the decal before the first pane, after its empty back sheet.
        assert_eq!(panel.paint[0].before, 1);
        scene.meshes.reverse();
    }
}

#[test]
fn glb_contains_exact_cone_geometry_without_camera_baking() {
    let mut s = test_sphere_scene();
    s.meshes[0].mesh = build_cone(ConeSpec {
        center: P::ZERO,
        r_bottom: 1.,
        r_top: 0.,
        height: 2.,
        u_segs: 24,
        v_segs: 2,
        capped: true,
        apex_eps_ratio: 0.,
    });
    let glb = mathdraw_export::write_scene_glb(&s);
    let n = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let doc: serde_json::Value = serde_json::from_slice(&glb[20..20 + n]).unwrap();
    let prim = &doc["meshes"][0]["primitives"][0];
    for name in ["POSITION", "NORMAL"] {
        let i = prim["attributes"][name].as_u64().unwrap() as usize;
        assert_eq!(doc["accessors"][i]["count"], s.meshes[0].mesh.vertices.len());
    }
    s.camera = CameraSpec::perspective(P::X * 4., P::ZERO, 45.);
    assert_eq!(glb, mathdraw_export::write_scene_glb(&s));
}

#[test]
fn hidden_dash_phase_survives_glass_layer_changes_and_color_samples() {
    let mut s = test_sphere_scene();
    let pane = |w: f64, z: f64| {
        build_polyhedron(
            &[P::new(-w, -1., z), P::new(w, -1., z), P::new(w, 1., z), P::new(-w, 1., z)],
            &[vec![0, 1, 2, 3]],
        )
        .unwrap()
    };
    s.meshes[0].mesh = pane(1., 2.);
    let mut narrow = s.meshes[0].clone();
    narrow.mesh = pane(0.25, 1.);
    s.meshes.push(narrow);
    let red = ColorRgba::rgb(1., 0., 0.);
    let blue = ColorRgba::rgb(0., 0., 1.);
    s.curves.push(Curve3D {
        points: vec![-P::X * 0.8, P::ZERO, P::X * 0.8],
        visible_stroke: StrokeStyle::solid(blue, 1.),
        hidden_stroke: Some(StrokeStyle::dashed(red, 1., 4., 3.)),
        engineering_lines: false,
        markers: vec![],
        vertex_colors: None,
    });
    for colored in [false, true] {
        s.curves[0].vertex_colors = colored.then(|| vec![blue, red, blue]);
        let panel = s.render_2d(VP).unwrap();
        let mut offsets =
            panel.curves.iter().flat_map(|c| c.segments.iter().map(|seg| seg.dash_offset_pt)).collect::<Vec<_>>();
        offsets.sort_by(f64::total_cmp);
        assert_eq!(offsets, vec![0., 27.5, 52.5]);
        let ps = [ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &panel }];
        let svg = write_vector_svg(200., 200., &ps);
        let pdf = write_vector_pdf(200., 200., &ps, mathdraw_export::PdfTextMode::PdfOutlines).expect("PDF export").0;
        let content = page_ops(&pdf);
        for phase in ["6.5", "3.5"] {
            assert!(content.contains(&format!("[4 3] {phase} d")));
            assert!(svg.contains(&format!(r#"stroke-dashoffset="{phase}""#)));
        }
        if colored {
            assert!(content.contains("[4 3] 5 d"));
            assert!(svg.contains(r#"stroke-dashoffset="5""#));
        }
    }
}

#[test]
fn translucent_color_samples_share_one_stroke_opacity() {
    use std::io::Read;
    let mut s = test_sphere_scene();
    s.meshes.clear();
    let red = ColorRgba::rgb(1., 0., 0.);
    let blue = ColorRgba::rgb(0., 0., 1.);
    let ink = ColorRgba::new(0., 0., 0., 0.5);
    s.curves.push(Curve3D {
        points: vec![-P::X * 0.02, P::ZERO, P::X * 0.02],
        visible_stroke: StrokeStyle::dashed(ink, 1.25, 2.8, 2.2),
        hidden_stroke: None,
        engineering_lines: false,
        markers: vec![],
        vertex_colors: Some(vec![red, red, blue]),
    });
    let panel = s.render_2d(VP).unwrap();
    let ps = [ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &panel }];
    let svg = write_vector_svg(200., 200., &ps);
    assert_eq!(svg.matches(r#"<g opacity="0.5">"#).count(), 1);
    assert_eq!(svg.matches(r#"stroke-opacity="1""#).count(), 2);
    assert!(!svg.contains(r#"stroke-opacity="0.5""#));
    let pdf = write_vector_pdf(200., 200., &ps, mathdraw_export::PdfTextMode::PdfOutlines).expect("PDF export").0;
    let streams = pdf
        .windows(8)
        .enumerate()
        .filter(|(_, w)| *w == b"\nstream\n")
        .map(|(i, _)| {
            let mut text = String::new();
            flate2::read::ZlibDecoder::new(&pdf[i + 8..]).read_to_string(&mut text).unwrap();
            text
        })
        .collect::<Vec<_>>();
    assert_eq!(streams.len(), 2);
    let half = format!("/GS{0}_{0} gs", 0.5_f32.to_bits());
    assert!(!streams[0].contains(&half));
    assert_eq!(streams[0].matches(" RG").count(), 2);
    assert_eq!(streams[1].matches(&half).count(), 1);
    assert_eq!(streams[1].matches(" Do").count(), 1);
}

#[test]
fn svg_hairlines_are_visible_and_background_precedes_ink() {
    let mut scene = test_sphere_scene();
    let hairline = StrokeStyle::solid(ColorRgba::rgb(0., 0., 0.), 0.);
    scene.meshes[0].material.mesh_edge = Some(MeshEdge::ParameterGrid(hairline));
    let panel = scene
        .render_with(VP, RenderSpec { background: Some(ColorRgba::rgb(0., 1., 0.)), ..Default::default() })
        .unwrap();
    let panels = [ViewportPanel { scene: &panel, offset_x_pt: 0., offset_y_pt: 0. }];
    let svg = write_vector_svg(200., 200., &panels);
    let bg = svg.find("fill=\"#00ff00\"").unwrap();
    let edge = svg.find("stroke-width=\"1px\" vector-effect=\"non-scaling-stroke\"").unwrap();
    assert!(bg < edge);
    assert!(svg.contains("@media screen and (min-resolution:"));
    for width in ["0.50000", "0.25000", "0.12500"] {
        assert!(svg.contains(&format!(r#"[vector-effect="non-scaling-stroke"] {{stroke-width:{width}px"#)));
    }
    assert!(!svg.contains("stroke-width=\"0.00\""));
}

#[test]
fn identical_panels_share_forms_only_for_the_same_drawing() {
    let mut scene = test_sphere_scene();
    scene.meshes[0].material.shading = ShadingMode::Gouraud;
    let drawing = scene.render_2d((80., 80.)).unwrap();
    let copy = drawing.clone();
    let panels = [
        ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &drawing },
        ViewportPanel { offset_x_pt: 90., offset_y_pt: 15., scene: &drawing },
        ViewportPanel { offset_x_pt: 180., offset_y_pt: 0., scene: &copy },
    ];
    let svg = write_vector_svg(270., 100., &panels);
    assert!(svg.contains(r##"<use href="#panel_0" x="90" y="-15"/>"##));
    assert!(svg.contains("vp_2") && !svg.contains("vp_1"));
    let pdf = write_vector_pdf(270., 100., &panels, mathdraw_export::PdfTextMode::PdfOutlines).expect("PDF export").0;
    let data = String::from_utf8_lossy(&pdf);
    let single =
        write_vector_pdf(270., 100., &panels[..1], mathdraw_export::PdfTextMode::PdfOutlines).expect("PDF export").0;
    let one = String::from_utf8_lossy(&single);
    assert_eq!(data.matches("/Subtype /Form").count(), one.matches("/Subtype /Form").count() * 2 + 1);
    assert_eq!(data.matches("/ShadingType 4").count(), one.matches("/ShadingType 4").count() * 2);
}

#[test]
fn back_facing_wall_is_painted_after_the_floor_behind_it() {
    let mut scene = crossing(1.);
    for v in &mut scene.meshes[0].mesh.vertices {
        v.pos.z = 0.;
    }
    let wall = &mut scene.meshes[1];
    for v in &mut wall.mesh.vertices {
        v.pos.z = 1.;
    }
    for t in &mut wall.mesh.indices {
        t.swap(1, 2);
    }
    wall.material.back_color = Some(ColorRgba::rgb(0., 1., 0.));
    for _ in 0..2 {
        let panel = scene.render_2d(VP).unwrap();
        let ps = [ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &panel }];
        let svg = write_vector_svg(200., 200., &ps);
        assert!(svg.find("#ff0000").unwrap() < svg.find("#00ff00").unwrap());
        scene.meshes.reverse();
    }
}

#[test]
fn empty_overlay_clip_suppresses_vector_drawing_in_pdf_and_svg() {
    let tri = Path2DItem {
        cmds: vec![
            PathCmd::MoveTo { x: 0.0, y: 0.0 },
            PathCmd::LineTo { x: 50.0, y: 50.0 },
            PathCmd::LineTo { x: 0.0, y: 50.0 },
            PathCmd::Close,
        ],
        fill: Some(ColorRgba::rgb(0.0, 0.0, 0.0)),
        fill_rule: mathdraw_core::FillRule::NonZero,
        stroke: None,
        dash_offset_pt: 0.0,
    };
    let mut panel = RenderedScene2D {
        background: None,
        viewport_pt: (100.0, 100.0),
        meshes: vec![],
        curves: vec![],
        paint: vec![],
        wrapped_polys: vec![],
        wrapped_rasters: vec![],
        labels: vec![],
        overlays_2d: vec![Overlay2DLayer {
            clip_cmds: Some(vec![]),
            nodes: vec![mathdraw_core::OverlayNode::Path(tri)],
            ..Default::default()
        }],
        tuning: TuningSpec::default(),
    };
    let ps = [ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &panel }];
    let svg_empty = write_vector_svg(100.0, 100.0, &ps);
    assert!(!svg_empty.contains("#000000"), "empty clip must suppress SVG overlay fill");
    let pdf_empty =
        write_vector_pdf(100.0, 100.0, &ps, mathdraw_export::PdfTextMode::PdfOutlines).expect("PDF export").0;

    panel.overlays_2d[0].clip_cmds = None;
    let ps_unclipped = [ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &panel }];
    let svg_open = write_vector_svg(100.0, 100.0, &ps_unclipped);
    assert!(svg_open.contains("#000000"), "None clip must draw SVG overlay fill");
    let pdf_open =
        write_vector_pdf(100.0, 100.0, &ps_unclipped, mathdraw_export::PdfTextMode::PdfOutlines).expect("PDF export").0;
    assert!(pdf_empty.len() < pdf_open.len(), "empty-clipped PDF must omit triangle stream");
}

#[test]
fn unified_overlay_tree_transparency_group_evenodd_and_tribatch_across_pdf_svg_mdva() {
    use glam::DVec2;
    use mathdraw_core::{FillRule, Overlay2DLayer, OverlayNode, Path2DItem, PathCmd, ProjectedTri2D, RenderedScene2D};
    use mathdraw_export::display_list::{lower_page_to_sink, DisplayFillRule, RecordedOp, RecordingSink, ResolvedPage};
    use mathdraw_export::{write_vector_pdf, write_vector_svg, PdfTextMode, ViewportPanel};

    let clip_rect = vec![
        PathCmd::MoveTo { x: 10.0, y: 10.0 },
        PathCmd::LineTo { x: 90.0, y: 10.0 },
        PathCmd::LineTo { x: 90.0, y: 90.0 },
        PathCmd::LineTo { x: 10.0, y: 90.0 },
        PathCmd::Close,
    ];
    let tri = ProjectedTri2D::from_display(
        [DVec2::new(20.0, 20.0), DVec2::new(80.0, 20.0), DVec2::new(50.0, 80.0)],
        [ColorRgba::rgb(0.9, 0.2, 0.2), ColorRgba::rgb(0.2, 0.9, 0.2), ColorRgba::rgb(0.2, 0.2, 0.9)],
    );
    let inner_path = Path2DItem {
        cmds: vec![
            PathCmd::MoveTo { x: 25.0, y: 25.0 },
            PathCmd::LineTo { x: 75.0, y: 25.0 },
            PathCmd::LineTo { x: 75.0, y: 75.0 },
            PathCmd::LineTo { x: 25.0, y: 75.0 },
            PathCmd::Close,
        ],
        fill: Some(ColorRgba::rgb(0.1, 0.4, 0.8)),
        fill_rule: FillRule::EvenOdd,
        stroke: None,
        dash_offset_pt: 0.0,
    };
    let child_group = Overlay2DLayer {
        clip_cmds: Some(clip_rect),
        clip_rule: FillRule::EvenOdd,
        opacity: 0.55,
        nodes: vec![OverlayNode::Path(inner_path), OverlayNode::TriBatch(vec![tri])],
    };
    let mut scene = RenderedScene2D::empty((100.0, 100.0));
    scene.overlays_2d.push(Overlay2DLayer::from_nodes(vec![OverlayNode::Group(child_group)]));

    let panels = [ViewportPanel { scene: &scene, offset_x_pt: 0.0, offset_y_pt: 0.0 }];
    let (pdf_bytes, _) = write_vector_pdf(100.0, 100.0, &panels, PdfTextMode::PdfOutlines).expect("PDF");
    let pdf_str = String::from_utf8_lossy(&pdf_bytes);
    assert!(pdf_bytes.starts_with(b"%PDF-"));
    assert!(pdf_str.contains("/S /Transparency"), "PDF must emit isolated transparency group");
    assert!(pdf_str.contains("/ShadingType 4"), "PDF must emit Type 4 Gouraud shading for OverlayNode::TriBatch");

    let svg = write_vector_svg(100.0, 100.0, &panels);
    assert!(svg.contains(r#"opacity="0.5500""#), "SVG must emit opacity group");
    assert!(svg.contains(r#"clip-rule="evenodd""#), "SVG must emit evenodd clip rule");
    assert!(svg.contains(r#"fill-rule="evenodd""#), "SVG must emit evenodd fill rule");

    let page =
        ResolvedPage { width_pt: 100.0, height_pt: 100.0, background: ColorRgba::rgb(1.0, 1.0, 1.0), panels: &panels };
    let mut sink = RecordingSink::default();
    lower_page_to_sink(&page, &mut sink).expect("lower");
    assert!(sink.ops.iter().any(|op| matches!(op, RecordedOp::PushGroup(a) if (*a - 0.55).abs() < 1e-4)));
    assert!(sink.ops.iter().any(|op| matches!(op, RecordedOp::PushClip(DisplayFillRule::EvenOdd, _))));
    assert!(sink.ops.iter().any(|op| matches!(op, RecordedOp::PathFill(DisplayFillRule::EvenOdd, _, _))));
    assert!(sink.ops.iter().any(|op| matches!(op, RecordedOp::TriBatch(ts) if ts.len() == 1)));
}

#[test]
fn crossing_glass_keeps_the_underlying_colour_on_both_sides() {
    let mut scene = crossing(1.);
    scene.meshes[1].material.base_color.a = 0.44;
    for mesh in &mut scene.meshes {
        mesh.material.shading = ShadingMode::Gouraud;
    }
    for _ in 0..2 {
        let panel = scene.render_2d(VP).unwrap();
        let left = colors_at(&panel, 75.);
        let right = colors_at(&panel, 125.);
        assert_eq!(left.len(), 2, "glass in front must blend once over the red plane");
        assert_eq!(right.len(), 2, "glass must continue behind the antialiased red edge");
        assert!(left[0].r > 0.99 && left[1].b > 0.99);
        assert!(right[0].b > 0.99 && right[1].r > 0.99);
        scene.meshes.reverse();
    }
}
