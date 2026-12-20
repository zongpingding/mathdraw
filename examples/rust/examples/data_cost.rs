//! Each invocation measures one input in a fresh process. See the stress plan.
use glam::{DMat4, DVec3 as P};
use mathdraw_core::*;
use mathdraw_export::*;
use std::{fmt::Write, hint::black_box, time::Instant};

fn rss() -> String {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find(|s| s.starts_with("VmHWM"))
        .unwrap_or("unavailable")
        .to_owned()
}

fn instances(n: usize) {
    let proto = TriMesh3D::sphere(SphereSpec { center: P::ZERO, radius: 0.4, u_segs: 8, v_segs: 4 });
    let w = (n as f64).sqrt().ceil();
    let transforms = (0..n)
        .map(|i| {
            let p = P::new(i as f64 % w, (i as f64 / w).floor(), 0.) - P::new(w - 1., w - 1., 0.) / 2.;
            (DMat4::from_translation(p).to_cols_array(), None)
        })
        .collect::<Vec<_>>();
    let t = Instant::now();
    let mesh = build_instanced_mesh(&proto, &transforms).unwrap();
    let build = t.elapsed();
    let scene = Scene3D {
        meshes: vec![SceneMesh {
            mesh,
            material: MaterialSpec {
                base_color: ColorRgba::new(0.8, 0.4, 0.2, 1.),
                back_color: None,
                specular: 0.,
                shininess: 32.,
                crease_angle_deg: 32.,
                cel_bands: None,
                mesh_edge: None,
                transparency: TransparencyMode::PerFacet,
                shading: ShadingMode::Faceted,
            },
            silhouette_stroke: None,
            hidden_silhouette_stroke: None,
        }],
        camera: CameraSpec::orthographic(P::Z * 5., P::ZERO, w * 0.55),
        curves: vec![],
        decals: vec![],
        labels: vec![],
        markers_3d: vec![],
        overlays_2d: vec![],
        lighting: Default::default(),
        tuning: Default::default(),
    };
    if n == 1 {
        repeated_panels(&scene);
    }
    let t = Instant::now();
    let rendered = scene.render_2d((400., 400.)).unwrap();
    let project = t.elapsed();
    let panels = [ViewportPanel { scene: &rendered, offset_x_pt: 0., offset_y_pt: 0. }];
    let pdf = write_vector_pdf(400., 400., &panels, mathdraw_export::PdfTextMode::PdfOutlines).expect("PDF export").0;
    let svg = write_vector_svg(400., 400., &panels);
    let glb = write_scene_glb(&scene);
    println!(
        "instances {n} build={build:?} project={project:?} pdf={} svg={} glb={} forms={} uses={} {}",
        pdf.len(),
        svg.len(),
        glb.len(),
        pdf.windows(14).filter(|s| *s == b"/Subtype /Form").count(),
        svg.matches("<use").count(),
        rss()
    );
}

// The control references distinct copies with identical contents.
fn repeated_panels(scene: &Scene3D) {
    let dir = std::path::Path::new("target/stress/panels");
    std::fs::create_dir_all(dir).unwrap();
    let mut scene = scene.clone();
    scene.meshes[0].material.shading = ShadingMode::Gouraud;
    let drawing = scene.render_2d((80., 80.)).unwrap();
    let panels = vec![drawing; 100];
    for unique in [true, false] {
        let placed: Vec<_> = panels
            .iter()
            .enumerate()
            .map(|(i, p)| ViewportPanel {
                scene: if unique { p } else { &panels[0] },
                offset_x_pt: (i % 10) as f32 * 90. + 5.,
                offset_y_pt: (i / 10) as f32 * 90. + 5.,
            })
            .collect();
        let pdf =
            write_vector_pdf(900., 900., &placed, mathdraw_export::PdfTextMode::PdfOutlines).expect("PDF export").0;
        let svg = write_vector_svg(900., 900., &placed);
        let mode = if unique { "copies" } else { "shared" };
        println!("panels {mode} pdf={} svg={}", pdf.len(), svg.len());
        std::fs::write(dir.join(format!("{mode}.pdf")), pdf).unwrap();
        std::fs::write(dir.join(format!("{mode}.svg")), svg).unwrap();
    }
}

fn generate(kind: &str, n: usize) -> Vec<u8> {
    let mut data = Vec::new();
    let mut text = String::new();
    match kind {
        "stl" => {
            data.resize(80, 0);
            data.extend((n as u32).to_le_bytes());
        }
        "ascii" => text.push_str("solid grid\n"),
        "uv" => text.push_str("vn 0 0 1\nvt 0 0\nvt 1 0\nvt 0 1\n"),
        "obj" => (),
        _ => panic!("expected stl, ascii, obj or uv"),
    }
    for i in 0..n {
        let (x, y) = (i % 1000, i / 1000);
        let corners = [(x, y), (x + 1, y), (x, y + 1)];
        match kind {
            "stl" => binary(&mut data, corners),
            "ascii" => ascii(&mut text, corners),
            _ => obj(&mut text, corners, i * 3 + 1, kind == "uv"),
        }
    }
    if kind == "ascii" {
        text.push_str("endsolid grid\n");
    }
    if data.is_empty() {
        text.into_bytes()
    } else {
        data
    }
}

fn binary(data: &mut Vec<u8>, corners: [(usize, usize); 3]) {
    data.extend([0u8; 12]);
    for (x, y) in corners {
        data.extend((x as f32).to_le_bytes());
        data.extend((y as f32).to_le_bytes());
        data.extend([0u8; 4]);
    }
    data.extend([0u8; 2]);
}

fn ascii(text: &mut String, corners: [(usize, usize); 3]) {
    text.push_str("facet normal 0 0 1\nouter loop\n");
    for (x, y) in corners {
        writeln!(text, "vertex {x} {y} 0").unwrap();
    }
    text.push_str("endloop\nendfacet\n");
}

fn obj(text: &mut String, corners: [(usize, usize); 3], i: usize, uv: bool) {
    for (x, y) in corners {
        writeln!(text, "v {x} {y} 0").unwrap();
    }
    if uv {
        writeln!(text, "f {i}/1/1 {}/2/1 {}/3/1", i + 1, i + 2).unwrap();
    } else {
        writeln!(text, "f {i} {} {}", i + 1, i + 2).unwrap();
    }
}

fn import(kind: &str, n: usize) {
    let bytes = generate(kind, n);
    let t = Instant::now();
    let parser = if matches!(kind, "stl" | "ascii") { parse_stl_bytes } else { parse_obj_bytes };
    let mesh = parser(&bytes, MeshImportSpec::default()).unwrap();
    assert_eq!(mesh.indices.len(), n);
    println!(
        "{kind} {n} bytes={} vertices={} parse+normals={:?} {}",
        bytes.len(),
        mesh.vertices.len(),
        t.elapsed(),
        rss()
    );
    drop(bytes);
    let t = Instant::now();
    let hits = intersect_curve_surface(&[P::new(0.25, 0.25, -1.), P::new(0.25, 0.25, 1.)], &mesh);
    assert_eq!(hits.len(), 1);
    println!("intersection={:?} {}", t.elapsed(), rss());
}

fn color(n: usize) {
    let t = Instant::now();
    let result = (0..n).map(|i| eval_colormap(Colormap::Viridis, black_box(i as f64 / n as f64))).collect::<Vec<_>>();
    println!("rust viridis {n} {:?} {}", t.elapsed(), rss());
    black_box(result);
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let n = args[2].parse().unwrap();
    match args[1].as_str() {
        "instances" => instances(n),
        "color" => color(n),
        other => import(other, n),
    }
}
