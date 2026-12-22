//! Four reproducible depth and topology studies. No external assets required.
use glam::{DVec2 as V, DVec3 as P};
use mathdraw_core::*;
use mathdraw_export::{write_vector_pdf, write_vector_svg, ViewportPanel};

const SECTION_DISTANCE_EPS: f64 = 1e-8;
const BLUE: ColorRgba = ColorRgba::rgb(0.085, 0.27, 0.62);
const GREEN: ColorRgba = ColorRgba::rgb(0.0, 0.59, 0.56);
const FIRE: ColorRgba = ColorRgba::rgb(0.97, 0.33, 0.18);
const INK: ColorRgba = ColorRgba::rgb(0.055, 0.105, 0.20);
const VP: (f64, f64) = (252., 164.);

fn scene(eye: P, span: f64) -> Scene3D {
    Scene3D {
        meshes: vec![],
        curves: vec![],
        decals: vec![],
        labels: vec![],
        markers_3d: vec![],
        overlays_2d: vec![],
        lighting: LightingSpec { ambient: 0.43, diffuse: 0.62, dir: P::new(3., -3., 5.) },
        camera: CameraSpec::orthographic(eye, P::ZERO, span),
        tuning: TuningSpec { panel_border_width_pt: 0., ..Default::default() },
    }
}
fn object(mesh: TriMesh3D, color: ColorRgba) -> SceneMesh {
    let material = MaterialSpec {
        base_color: color,
        back_color: None,
        specular: 0.,
        shininess: 24.,
        crease_angle_deg: 32.,
        cel_bands: None,
        mesh_edge: None,
        transparency: TransparencyMode::PerSheetGroup,
        shading: ShadingMode::Faceted,
    };
    SceneMesh { mesh, material, silhouette_stroke: None, hidden_silhouette_stroke: None }
}
fn line(points: Vec<P>, color: ColorRgba, width: f32) -> Curve3D {
    Curve3D {
        points,
        visible_stroke: StrokeStyle::solid(color, width),
        hidden_stroke: None,
        engineering_lines: false,
        vertex_colors: None,
        markers: vec![],
    }
}
fn sheet(pts: [P; 4], color: ColorRgba) -> SceneMesh {
    object(build_polyhedron(&pts, &[vec![0, 1, 2, 3]]).unwrap(), color)
}
fn crossed() -> Scene3D {
    let mut s = scene(P::new(2., -7., 4.), 1.82);
    for (sign, col) in [(1., FIRE), (-1., BLUE)] {
        let point = |x: f64, y: f64| P::new(x, y, sign * 0.6 * x);
        s.meshes.push(sheet([point(-1.6, -1.), point(1.6, -1.), point(1.6, 1.), point(-1.6, 1.)], col));
        for i in -4..=4 {
            let y = f64::from(i) / 5.;
            s.curves.push(line(vec![point(-1.6, y), point(1.6, y)], ColorRgba::rgb(1., 1., 1.), 0.55));
        }
    }
    s.curves.push(line(vec![P::NEG_Y, P::Y], INK, 1.6));
    s
}
fn cycle() -> Scene3D {
    let mut s = scene(P::Z * 6., 2.16);
    s.lighting.ambient = 1.;
    s.lighting.diffuse = 0.;
    let corners = [V::new(-1.28, -0.9), V::new(1.28, -0.9), V::new(0., 1.23)];
    for i in 0..3 {
        let (a, b) = (corners[i], corners[(i + 1) % 3]);
        let axis = (b - a).normalize();
        let side = axis.perp() * 0.29;
        let start = a - axis * 0.47;
        let end = b + axis * 0.47;
        s.meshes.push(sheet(
            [(start - side).extend(-1.), (end - side).extend(1.), (end + side).extend(1.), (start + side).extend(-1.)],
            [FIRE, GREEN, BLUE][i],
        ));
    }
    s
}
fn cut() -> Scene3D {
    let mut s = scene(P::new(4., -7., 3.8), 1.96);
    let cylinder = TriMesh3D::cylinder(CylinderSpec {
        center: P::ZERO,
        radius: 1.,
        z_min: -1.,
        z_max: 1.,
        u_segs: 64,
        v_segs: 8,
        capped: true,
    });
    let plane = [0.45, 0., 1., 0.];
    let cut = split_mesh(&cylinder, Cutter::Plane { plane, spec: Default::default() }, Default::default()).unwrap();
    for (piece, delta, col) in [(cut.negative, -1., GREEN), (cut.positive, 1., BLUE)] {
        assert!(is_watertight_mesh(&piece));
        let colors = piece
            .vertices
            .iter()
            .map(|v| {
                let c = if (v.pos.z + 0.45 * v.pos.x).abs() < SECTION_DISTANCE_EPS && v.normal.z.abs() > 0.8 {
                    FIRE
                } else {
                    col
                };
                [c.r, c.g, c.b]
            })
            .collect();
        let mesh = piece.with_vertex_colors(colors).translate(P::new(0.52, 0., 0.33) * delta).unwrap();
        s.meshes.push(object(mesh, col));
    }
    s
}
fn singular() -> Scene3D {
    let mut s = scene(P::new(6., -4., 2.), 2.52);
    let sphere = TriMesh3D::sphere(SphereSpec { center: P::ZERO, radius: 2., u_segs: 48, v_segs: 32 });
    let mut globe = object(sphere, BLUE.with_alpha(0.24));
    globe.material.shading = ShadingMode::Gouraud;
    globe.silhouette_stroke = Some(StrokeStyle::solid(BLUE, 0.85));
    s.meshes.push(globe);
    let cfg = SsiSpec { bbox_min: P::splat(-2.5), bbox_max: P::splat(2.5), grid_res: 36, ..Default::default() };
    let branches = intersect_implicit_surfaces("x^2+y^2+z^2==4", "(x-1)^2+y^2==1", &[P::X * 2.], cfg).unwrap();
    assert!(!branches.is_empty());
    for pts in branches {
        let mut c = line(pts, FIRE, 2.2);
        c.hidden_stroke = Some(StrokeStyle::dashed(BLUE, 1.2, 3., 2.));
        s.curves.push(c);
    }
    s
}
fn label(layer: &mut Overlay2DLayer, text: &str, x: f64, y: f64, size: f64, color: ColorRgba) {
    let spec = text::TextSpec { font: Default::default(), shaping: Default::default(), size_pt: size };
    let run = std::sync::Arc::new(text::shape_text(&spec, text).unwrap());
    let asset = run.asset(color);
    let (w, h) = asset.size_pt();
    layer.nodes.push(mathdraw_core::OverlayNode::Stamp(StampedAsset2D::from_asset(&asset, [x, y, w, h], None)));
}
fn headings() -> RenderedScene2D {
    let mut s = scene(P::Z * 6., 1.);
    let mut layer = Overlay2DLayer::default();
    label(
        &mut layer,
        "MATHDRAW    /    GEOMETRY STUDIES                                      01   -   04",
        31.,
        545.,
        10.,
        BLUE,
    );
    label(&mut layer, "Depth and intersection", 30., 504., 30., INK);
    for (i, (name, note)) in [
        ("Crossing planes", "Depth reverses along the intersection."),
        ("Cyclic occlusion", "Each band passes over the next."),
        ("Oblique section", "Both solids retain a closed cut face."),
        ("Viviani's curve", "Two branches meet at a singular point."),
    ]
    .iter()
    .enumerate()
    {
        let x = 31. + (i % 2) as f64 * 280.;
        let y = 288. - (i / 2) as f64 * 238.;
        label(&mut layer, &format!("0{}", i + 1), x, y, 12., GREEN);
        label(&mut layer, name, x + 25., y, 13., INK);
        label(&mut layer, note, x + 25., y - 16., 9.5, INK);
    }
    s.overlays_2d.push(layer);
    s.render_2d((590., 580.)).unwrap()
}

fn main() -> std::io::Result<()> {
    let diagrams = [crossed(), cycle(), cut(), singular()].map(|s| s.render_2d(VP).unwrap());
    let page = headings();
    let mut panels: Vec<_> = diagrams
        .iter()
        .enumerate()
        .map(|(i, scene)| ViewportPanel {
            offset_x_pt: 29. + (i % 2) as f32 * 280.,
            offset_y_pt: 316. - (i / 2) as f32 * 238.,
            scene,
        })
        .collect();
    panels.push(ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &page });
    std::fs::create_dir_all("review")?;
    std::fs::write(
        "review/boundary_demo.pdf",
        write_vector_pdf(590., 580., &panels, mathdraw_export::PdfTextMode::PdfOutlines)
            .map_err(std::io::Error::other)?
            .0,
    )?;
    if let Some(svg) = std::env::args_os().nth(1) {
        std::fs::write(svg, write_vector_svg(590., 580., &panels))?;
    }
    Ok(())
}
