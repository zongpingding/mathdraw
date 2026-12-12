use glam::DVec3 as P;
use mathdraw_core::*;
fn sphere_scene() -> Scene3D {
    let mesh = TriMesh3D::sphere(SphereSpec { center: P::ZERO, radius: 1., u_segs: 48, v_segs: 24 });
    let material = MaterialSpec {
        base_color: ColorRgba::new(1., 0., 0., 1.),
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
        wrapped_polys: vec![],
        wrapped_rasters: vec![],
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
        vertex_colors: None,
        markers: vec![],
    }
}
fn bench() {
    let mut s = sphere_scene();
    let time = |s: &Scene3D| {
        timing(|| {
            std::hint::black_box(s.render_2d(VP));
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
        black_box(VisibilityContext::build(&[&s.meshes[0].mesh], &[], s.camera, VP, s.tuning));
    });
    println!("standalone context build {a:.3} ms");
    for n in [32, 64, 128] {
        let points = (0..n * n).map(|i| [(i % n) as f64, (i / n) as f64, 0.]).collect();
        let host = TriMesh3D::from_param_grid(
            ParamSurfaceGrid {
                u_count: n,
                v_count: n,
                u_range: (0., 1.),
                v_range: (0., 1.),
                points,
                normals: vec![[0., 0., 1.]; n * n],
                u_periodic: false,
                v_periodic: false,
            },
            5,
        )
        .host
        .unwrap();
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
}
