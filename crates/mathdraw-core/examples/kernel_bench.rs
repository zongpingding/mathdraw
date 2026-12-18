//! Run in release mode, single process. Allocation counts exclude compilation and warmup.
use glam::DVec3;
use mathdraw_core::*;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};
struct Counter;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
// SAFETY: forward the original layout and pointer unchanged to the system allocator.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static GLOBAL: Counter = Counter;

fn numeric() {
    let start = Instant::now();
    let f = ScalarFunction::parse_implicit_xyz("z-0.32*sin(2.1*x)*cos(2.1*y)").unwrap().compile().unwrap();
    println!("compile_us {:.3}", start.elapsed().as_secs_f64() * 1e6);
    let mut ws = NumericWorkspace::for_function(&f);
    for jet in [false, true] {
        let mut evaluate = |x: f64| {
            let p = DVec3::new(x, 0.5, 0.6);
            if jet {
                black_box(f.eval_jet3_with(p, &mut ws).unwrap());
            } else {
                black_box(f.eval_with(&p.to_array(), &mut ws).unwrap());
            }
        };
        evaluate(0.);
        let t = Instant::now();
        let n = ALLOCS.load(Ordering::Relaxed);
        for i in 0..1_000_000 {
            evaluate(i as f64 / 1e6);
        }
        let allocations = ALLOCS.load(Ordering::Relaxed) - n;
        println!("jet_{jet}_ms {:.3} allocations={allocations}", t.elapsed().as_secs_f64() * 1000.);
        assert_eq!(allocations, 0);
    }
}

fn seam(m: &TriMesh3D) -> Vec<DVec3> {
    let mut points = std::collections::BTreeMap::new();
    for (t, face) in m.indices.iter().enumerate() {
        let s = m.face_surface_id(t);
        for &i in face {
            let p = points.entry(m.topo_of(i)).or_insert((s, m.vertices[i].pos, false));
            p.2 |= p.0 != s;
        }
    }
    points.into_values().filter(|x| x.2).map(|x| x.1).collect()
}
fn gap(a: &[DVec3], b: &[DVec3]) -> f64 {
    a.iter().map(|p| b.iter().map(|q| p.distance(*q)).fold(f64::INFINITY, f64::min)).fold(0., f64::max)
}
fn geometry() {
    let s = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.45, u_segs: 40, v_segs: 24 });
    let c = TriMesh3D::cylinder(CylinderSpec {
        center: DVec3::new(0.45, 0., 0.),
        radius: 0.78,
        z_min: -2.,
        z_max: 2.,
        u_segs: 36,
        v_segs: 4,
        capped: true,
    });
    let plane = Cutter::Plane { plane: [0.25, 0.15, 1., 0.], spec: PlaneCutSpec::default() };
    let wave = Cutter::Implicit {
        eq: "z-0.32*sin(2.1*x)*cos(2.1*y)",
        spec: ImplicitCutSpec { edge_length: Some(0.16), level: 0., tolerance: Some(1e-4) },
    };
    let t = Instant::now();
    let m = boolean_meshes(BoolOp::Difference, &s, &c).unwrap();
    println!("boolean_ms {:.3} faces={}", t.elapsed().as_secs_f64() * 1000., m.indices.len());
    for (tag, cut, solver) in [
        ("light", plane, GeometrySolver::LightCut),
        ("plane", plane, GeometrySolver::Manifold),
        ("cylinder", Cutter::Mesh(&c), GeometrySolver::Manifold),
        ("wave", wave, GeometrySolver::Manifold),
    ] {
        let t = Instant::now();
        let r = split_mesh(&s, cut, SplitSpec { solver, ..Default::default() }).unwrap();
        let ms = t.elapsed().as_secs_f64() * 1000.;
        if tag == "wave" {
            maxima(tag, &r.negative, 1.45, |p| p.z - 0.32 * (2.1 * p.x).sin() * (2.1 * p.y).cos());
        }
        let (a, b) = (seam(&r.negative), seam(&r.positive));
        assert!(!a.is_empty() && !b.is_empty());
        let residual = a
            .iter()
            .chain(&b)
            .map(|p| {
                let err = match cut {
                    Cutter::Plane { .. } => p.dot(DVec3::new(0.25, 0.15, 1.).normalize()),
                    Cutter::Mesh(_) => (p.truncate() - glam::DVec2::new(0.45, 0.)).length() - 0.78,
                    Cutter::Implicit { .. } => p.z - 0.32 * (2.1 * p.x).sin() * (2.1 * p.y).cos(),
                };
                err.abs().max((p.length() - 1.45).abs())
            })
            .fold(0., f64::max);
        let faces = r.negative.indices.len() + r.positive.indices.len();
        println!(
            "{tag}_ms {ms:.3} faces={faces} edges={} seam={} residual={residual:e} gaps={:e},{:e}",
            3 * faces / 2,
            a.len(),
            gap(&a, &b),
            gap(&b, &a)
        );
    }
}

fn main() {
    numeric();
    geometry();
    precision();
}

fn maxima(tag: &str, m: &TriMesh3D, radius: f64, f: impl Fn(DVec3) -> f64) {
    let points = seam(m);
    for axis in 0..2 {
        let err = |p: DVec3| [(p.length() - radius).abs(), f(p).abs()][axis];
        let p = *points.iter().max_by(|&&a, &&b| err(a).total_cmp(&err(b))).unwrap();
        let i = m.vertices.iter().position(|v| v.pos == p).unwrap();
        println!("worst {tag} axis={axis} n={} id={:?} point={p:?} residual={:e}", points.len(), m.topo_of(i), err(p));
    }
}
fn precision() {
    let s = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.45, u_segs: 56, v_segs: 36 });
    let c = TriMesh3D::cylinder(CylinderSpec {
        center: DVec3::new(0.45, 0., 0.),
        radius: 0.78,
        z_min: -2.,
        z_max: 2.,
        u_segs: 48,
        v_segs: 6,
        capped: true,
    });
    let r = split_mesh(&s, Cutter::Mesh(&c), SplitSpec::default()).unwrap();
    maxima("sphere-cylinder", &r.negative, 1.45, |p| (p.x - 0.45).hypot(p.y) - 0.78);
    let s = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.4, u_segs: 28, v_segs: 18 });
    for (tag, eq) in [("x1", "z - 0.25*sin(2*x)*cos(2*y)"), ("x1000", "1000*(z - 0.25*sin(2*x)*cos(2*y))")] {
        let spec = ImplicitCutSpec { edge_length: Some(0.18), level: 0., tolerance: Some(1.0e-4) };
        let r = split_mesh(&s, Cutter::Implicit { eq, spec }, SplitSpec::default()).unwrap();
        maxima(tag, &r.negative, 1.4, |p| p.z - 0.25 * (2. * p.x).sin() * (2. * p.y).cos());
    }
}
