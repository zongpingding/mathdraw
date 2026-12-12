use glam::DVec3 as P;
use mathdraw_core::*;
use mathdraw_export::{write_vector_pdf, write_vector_svg, ViewportPanel};

fn test_sphere_scene() -> Scene3D {
    let mesh = TriMesh3D::sphere(SphereSpec {
        center: P::ZERO,
        radius: 1.0,
        u_segs: 12,
        v_segs: 8,
    });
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
        meshes: vec![SceneMesh {
            mesh,
            material,
            silhouette_stroke: None,
            hidden_silhouette_stroke: None,
        }],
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
        let ps = [ViewportPanel {
            offset_x_pt: 0.0,
            offset_y_pt: 0.0,
            scene: &panel,
        }];
        (
            write_vector_svg(200.0, 200.0, &ps),
            write_vector_pdf(200.0, 200.0, &ps),
        )
    };

    let (svg_pf, pdf_pf) = render(&scene);
    scene.meshes[0].material.transparency = TransparencyMode::WholeObjectGroup;
    let (svg_wo, pdf_wo) = render(&scene);
    assert_ne!(svg_pf, svg_wo, "WholeObjectGroup must differ from PerFacet in SVG");
    assert_ne!(pdf_pf, pdf_wo, "WholeObjectGroup must differ from PerFacet in PDF");

    scene.meshes[0].material.mesh_edge =
        Some(StrokeStyle::solid(ColorRgba::rgb(0.0, 1.0, 0.0), 1.0));
    let (svg_edge, pdf_edge) = render(&scene);
    assert_ne!(svg_wo, svg_edge, "mesh_edge toggle must affect SVG output");
    assert_ne!(pdf_wo, pdf_edge, "mesh_edge toggle must affect PDF output");
}
