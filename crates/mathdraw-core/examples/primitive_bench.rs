use glam::DVec3 as P;
use mathdraw_core::*;
fn sphere_scene() -> Scene3D {
    let mesh = TriMesh3D::sphere(SphereSpec { center: P::ZERO, radius: 1., u_segs: 48, v_segs: 24 });
    let material = MaterialSpec {
        base_color: ColorRgba::new(1., 0., 0., 1.),
        back_color: None,
        specular: 0.,
        shininess: 24.,
        crease_angle_deg: 32.,
        cel_bands: None,
        mesh_edge: None,
        transparency: TransparencyMode::PerFacet,
        shading: ShadingMode::Faceted,
    };
    let sm = SceneMesh { mesh, material, silhouette_stroke: None, hidden_silhouette_stroke: None };
    Scene3D {
        meshes: vec![sm],
        curves: vec![],
        decals: vec![],
        labels: vec![],
        markers_3d: vec![],
        overlays_2d: vec![],
        lighting: LightingSpec::default(),
        camera: CameraSpec::orthographic(P::Z * 5., P::ZERO, 2.),
        tuning: TuningSpec::default(),
    }
}
const VP: (f64, f64) = (200., 200.);
fn curve(a: P, b: P) -> Curve3D {
    Curve3D {
        points: vec![a, b],
        visible_stroke: StrokeStyle::solid(ColorRgba::rgb(1., 0., 0.), 1.),
        hidden_stroke: None,
        engineering_lines: false,
        vertex_colors: None,
        markers: vec![],
    }
}
fn bench() {
    let mut s = sphere_scene();
    let time = |s: &Scene3D| {
        timing(|| {
            std::hint::black_box(s.render_2d(VP).unwrap());
        })
    };
    println!("{} triangles base {:.3} ms", s.meshes[0].mesh.indices.len(), time(&s));
    for i in 0..100 {
        let p = P::new(i as f64 / 50. - 1., 0., 1.2);
        s.curves.push(curve(p, p + P::Y * 0.1));
    }
    println!("100 curves {:.3} ms", time(&s));
    s.curves.clear();
    let asset = Asset2D::Vector {
        width_pt: 1.,
        height_pt: 1.,
        shapes: vec![VectorShape2D {
            exterior: vec![[0., 0.], [1., 0.], [0., 1.]],
            holes: vec![],
            fill: Some(ColorRgba::rgb(1., 0., 0.)),
            stroke: None,
        }],
    };
    for n in [1, 10, 100] {
        for depth_test in [false, true] {
            s.markers_3d = (0..n)
                .map(|i| Marker3D {
                    position: P::new(i as f64 / 50. - 1., 0., 1.2),
                    asset: asset.clone(),
                    width_pt: 1.,
                    height_pt: 1.,
                    color: None,
                    depth_test,
                })
                .collect();
            println!("{} markers depth={} {:.3} ms", n, depth_test, time(&s));
        }
    }
}
fn timing(mut f: impl FnMut()) -> f64 {
    f();
    let mut xs = Vec::new();
    for _ in 0..5 {
        let now = std::time::Instant::now();
        f();
        xs.push(now.elapsed().as_secs_f64() * 1000.);
    }
    xs.sort_by(f64::total_cmp);
    xs[2]
}
fn timings() {
    use std::hint::black_box;
    let s = sphere_scene();
    let a = timing(|| {
        black_box(VisibilityContext::build(&[&s.meshes[0].mesh], s.camera, VP, s.tuning));
    });
    println!("standalone context build {a:.3} ms");
    for n in [32, 64, 128] {
        let points = (0..n * n).map(|i| [(i % n) as f64, (i / n) as f64, 0.]).collect();
        let host = TriMesh3D::from_param_grid(ParamSurfaceGrid {
            u_count: n,
            v_count: n,
            u_range: (0., 1.),
            v_range: (0., 1.),
            points,
            normals: vec![[0., 0., 1.]; n * n],
            u_periodic: false,
            v_periodic: false,
        })
        .primary_chart()
        .unwrap()
        .clone();
        let t = timing(|| {
            for i in 0..1000 {
                let x = (i as f64 + 0.5) * (n - 1) as f64 / 1000.;
                black_box(host.inverse_uv(black_box(P::new(x, 0.4 * x, 0.))));
            }
        });
        println!("1000 inverse_uv {n}x{n} {t:.3} ms");
    }
}
fn main() {
    timings();
    bench();
    clipped_hlr();
    if !std::env::args().any(|a| a == "--base-only") {
        mapping();
    }
}

fn mapping() {
    use std::hint::black_box;
    let mut s = sphere_scene();
    let host = s.meshes[0].mesh.primary_chart().unwrap().clone();
    let svg = asset::load_svg_bytes(include_bytes!("../../../assets/p35_samples/badge_multicolor.svg")).unwrap();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/p35_samples/badge_multicolor.png");
    let png = asset::load_raster_image(&path).unwrap();
    let rect = UVRect { u_min: -1., u_max: 1., v_min: 0.2, v_max: 1.2 };
    let layer = |a: &Asset2D| {
        std::sync::Arc::new(
            wrap_asset_onto_host(&host, rect, Default::default(), a, WrapStyle { opacity: 0.4, ..Default::default() })
                .unwrap(),
        )
    };
    let now = std::time::Instant::now();
    let badge = layer(&svg);
    let panel = |scene: &Scene3D| {
        black_box(scene.render_2d(VP).unwrap());
    };
    s.decals.push(badge.clone());
    panel(&s);
    println!("SVG wrap + first render {:.3} ms", now.elapsed().as_secs_f64() * 1000.);
    println!("SVG render {:.3} ms", timing(|| panel(&s)));
    let formula = "$mat(alpha_1, beta^2, sqrt(x); 8, sum_(i=1)^n i, integral_0^1 f(x) dif x)$";
    if let Ok(input) = FormulaBackend::Typst.provider().compile(formula) {
        s.decals = vec![layer(&input.asset)];
        println!("Typst formula render {:.3} ms", timing(|| panel(&s)));
    }
    let image = layer(&png);
    s.decals = vec![image.clone(); 3];
    println!("3 PNG render {:.3} ms", timing(|| panel(&s)));
    s.decals = vec![badge.clone(), image.clone()];
    let items = [UVItem::Decal(badge), UVItem::Decal(image)];
    for k in 0..2 {
        let mut wall = s.meshes[0].clone();
        wall.mesh = build_polyhedron(
            &[[-1., -1., 1.2], [0., -1., 1.2], [0., 1., 1.4], [-1., 1., 1.4]]
                .map(|p| P::from_array(p) + P::new(0.25 * k as f64, 0., k as f64)),
            &[vec![0, 1, 2, 3]],
            Default::default(),
        )
        .unwrap();
        wall.material.base_color.a = 0.5;
        s.meshes.push(wall);
    }
    let p = s.render_2d(VP).unwrap();
    let images = p.wrapped_rasters.iter().map(|im| im.rgb.as_ptr()).collect::<std::collections::HashSet<_>>();
    println!(
        "{} projected triangles, {} paint entries, {} image masks, {} RGB buffers",
        p.meshes.iter().map(|m| m.front_tris.len() + m.back_tris.len()).sum::<usize>(),
        p.paint.len(),
        p.wrapped_rasters.len(),
        images.len()
    );
    println!("glass + SVG + PNG {:.3} ms", timing(|| panel(&s)));
    for seen in [false, true] {
        let t = timing(|| {
            let v = seen.then_some(UVView { scene: &s, viewport: VP, options: Default::default() });
            black_box(unwrap_items(&host, &items, VP, v).unwrap());
        });
        println!("UV visible={seen} {t:.3} ms");
    }
}

fn clipped_hlr() {
    let mut scene = sphere_scene();
    let stroke = StrokeStyle::solid(ColorRgba::rgb(0., 0., 0.), 0.5);
    let mesh = &mut scene.meshes[0];
    mesh.mesh = TriMesh3D::sphere(SphereSpec { center: P::ZERO, radius: 1., u_segs: 96, v_segs: 48 });
    mesh.silhouette_stroke = Some(stroke.clone());
    mesh.hidden_silhouette_stroke = Some(stroke);
    scene.camera = CameraSpec::perspective_with_clip(P::new(3., 4., 5.), P::ZERO, 22., 6.6, 20.);
    let now = std::time::Instant::now();
    let panel = scene.render_2d(VP).unwrap();
    println!("clip HLR first {:.3} ms", now.elapsed().as_secs_f64() * 1000.);
    let hot = timing(|| {
        std::hint::black_box(scene.render_2d(VP).unwrap());
    });
    println!("clip HLR hot {hot:.3} ms");
    let mesh = &panel.meshes[0];
    let curves = mesh.smooth_silhouettes.iter().chain(&mesh.hidden_smooth_silhouettes);
    let mut lines = 0;
    let mut curved = 0;
    for c in curves {
        let d = c.p3 - c.p0;
        let area = d.perp_dot(c.p1 - c.p0).abs().max(d.perp_dot(c.p2 - c.p0).abs());
        if area <= 64. * f64::EPSILON * VP.0 * VP.1 {
            lines += 1;
        } else {
            curved += 1;
        }
    }
    println!("clip HLR projected={} linear={lines} curved={curved}", mesh.front_tris.len() + mesh.back_tris.len());
}
