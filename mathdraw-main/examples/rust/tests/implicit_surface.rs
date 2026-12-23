//! Bounded marching-tetrahedra feasibility experiment. No RPC or public API.
use glam::{DVec2, DVec3 as P};
use mathdraw_core::{is_watertight_mesh, MeshVertex, TriMesh3D};
use std::collections::HashMap;

struct Field {
    n: usize,
    values: Vec<f64>,
}

impl Field {
    fn point(n: usize, i: usize) -> P {
        let m = n + 1;
        let ijk = P::new((i % m) as f64, ((i / m) % m) as f64, (i / m / m) as f64);
        ijk * (2. / n as f64) - P::ONE
    }

    fn sample(n: usize, f: impl Fn(P) -> f64) -> Self {
        assert!((2..=64).contains(&n));
        let mut values: Vec<_> = (0..(n + 1).pow(3)).map(|i| f(Self::point(n, i))).collect();
        let residual = values.iter().map(|v| v.abs()).fold(0., f64::max) * 8. * f64::EPSILON;
        for v in &mut values {
            if v.abs() <= residual {
                *v = 0.;
            }
        }
        Self { n, values }
    }

    fn gradient(&self, i: usize) -> P {
        let m = self.n + 1;
        let diff = |step: usize| {
            let coord = (i / step) % m;
            let lo = if coord == 0 { i } else { i - step };
            let hi = if coord == self.n { i } else { i + step };
            (self.values[hi] - self.values[lo]) / ((hi - lo) / step) as f64
        };
        P::new(diff(1), diff(m), diff(m * m))
    }

    fn triangulate(&self) -> TriMesh3D {
        let mut out = Surface { field: self, edges: HashMap::new(), mesh: TriMesh3D::new() };
        let (n, m) = (self.n, self.n + 1);
        for i in 0..n.pow(3) {
            let start = i % n + (i / n % n) * m + (i / n / n) * m * m;
            let end = start + 1 + m + m * m;
            for (x, y) in [(1, m), (m, 1), (1, m * m), (m * m, 1), (m, m * m), (m * m, m)] {
                out.tetra([start, start + x, start + x + y, end]);
            }
        }
        out.mesh
    }
}

struct Surface<'a> {
    field: &'a Field,
    edges: HashMap<(usize, usize), usize>,
    mesh: TriMesh3D,
}

impl Surface<'_> {
    fn vertex(&mut self, a: usize, b: usize) -> usize {
        let f = self.field;
        let (x, y) = (f.values[a], f.values[b]);
        let key = if y == 0. { (b, b) } else { (a.min(b), a.max(b)) };
        *self.edges.entry(key).or_insert_with(|| {
            let t = x / (x - y);
            let pos = Field::point(f.n, a).lerp(Field::point(f.n, b), t);
            let normal = f.gradient(a).lerp(f.gradient(b), t).normalize_or_zero();
            self.mesh.vertices.push(MeshVertex { pos, normal, uv: DVec2::ZERO });
            self.mesh.vertices.len() - 1
        })
    }

    fn face(&mut self, a: usize, b: usize, c: usize, outward: P) {
        if a == b || b == c || c == a {
            return;
        }
        let [x, y, z] = [a, b, c].map(|i| self.mesh.vertices[i].pos);
        let n = (y - x).cross(z - x);
        if n.length_squared() == 0. {
            return;
        }
        self.mesh.indices.push(if n.dot(outward) > 0. { [a, b, c] } else { [a, c, b] });
    }

    fn tetra(&mut self, corners: [usize; 4]) {
        let mut ids = corners;
        ids.sort_unstable_by_key(|&i| self.field.values[i] >= 0.);
        let [a, b, c, d] = ids;
        let count = ids.iter().filter(|&&i| self.field.values[i] < 0.).count();
        if count == 0 || count == 4 {
            return;
        }
        let direction = Field::point(self.field.n, d) - Field::point(self.field.n, a);
        let ad = self.vertex(a, d);
        if count == 2 {
            let ac = self.vertex(a, c);
            let bc = self.vertex(b, c);
            let bd = self.vertex(b, d);
            self.face(ac, ad, bd, direction);
            self.face(ac, bd, bc, direction);
        } else {
            let (x, y) = if count == 1 {
                (self.vertex(a, b), self.vertex(a, c))
            } else {
                (self.vertex(b, d), self.vertex(c, d))
            };
            self.face(ad, x, y, direction);
        }
    }
}

#[test]
fn sphere_error_decreases_and_closed_surfaces_share_crossings() {
    let mut previous = f64::INFINITY;
    for n in [12, 24, 48] {
        let start = std::time::Instant::now();
        let mesh = Field::sample(n, |p| p.length_squared() - 0.25).triangulate();
        let error = mesh.vertices.iter().map(|v| (v.pos.length() - 0.5).abs()).fold(0., f64::max);
        println!(
            "sphere n={n} V={} F={} error={error} time={:?}",
            mesh.vertices.len(),
            mesh.indices.len(),
            start.elapsed()
        );
        assert!(error < previous / 2.);
        previous = error;
        assert!(is_watertight_mesh(&mesh));
        assert!(mesh.vertices.iter().all(|v| v.normal.dot(v.pos) > 0.));
        for face in mesh.indices {
            let [x, y, z] = face.map(|i| mesh.vertices[i].pos);
            assert!((y - x).cross(z - x).dot(x) > 0.);
        }
    }
    let torus =
        Field::sample(24, |p| (p.truncate().length() - 0.57).powi(2) + p.z * p.z - 0.18_f64.powi(2)).triangulate();
    assert!(is_watertight_mesh(&torus));
}

#[test]
fn truncation_singularities_and_subgrid_features() {
    let saddle = Field::sample(16, |p| p.z - p.x * p.y).triangulate();
    assert!(!saddle.indices.is_empty() && !is_watertight_mesh(&saddle));
    let cone = Field::sample(16, |p| p.x * p.x + p.y * p.y - p.z * p.z).triangulate();
    assert!(cone.vertices.iter().all(|v| v.normal.is_finite()));
    assert!(cone.vertices.iter().any(|v| v.pos == P::ZERO && v.normal == P::ZERO));
    let tiny = |p: P| p.distance(P::splat(0.125)) - 0.04;
    assert!(Field::sample(8, tiny).triangulate().indices.is_empty());
    assert!(!Field::sample(16, tiny).triangulate().indices.is_empty());
}

// On a sphere the trilinear interpolant of x^2+y^2+z^2-r^2 is affine in
// each cube. Its zero set is one convex polygon, so only unambiguous
// marching-cubes cases occur. Do not use this shortcut for general fields.
fn sphere_cubes(n: usize) -> TriMesh3D {
    let field = Field::sample(n, |p| p.length_squared() - 0.25);
    let mut out = Surface { field: &field, edges: HashMap::new(), mesh: TriMesh3D::new() };
    let m = n + 1;
    for i in 0..n.pow(3) {
        let start = i % n + (i / n % n) * m + (i / n / n) * m * m;
        let mut points = cube_crossings(&mut out, start, m);
        if points.len() < 3 {
            continue;
        }
        let center = Field::point(n, start) + P::splat(1. / n as f64);
        let (u, v) = center.normalize().any_orthonormal_pair();
        let origin = points.iter().map(|&i| out.mesh.vertices[i].pos).sum::<P>() / points.len() as f64;
        let angle = |i: &usize| {
            let delta = out.mesh.vertices[*i].pos - origin;
            delta.dot(v).atan2(delta.dot(u))
        };
        points.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
        for edge in points[1..].windows(2) {
            out.face(points[0], edge[0], edge[1], center);
        }
    }
    out.mesh
}

fn cube_crossings(out: &mut Surface<'_>, start: usize, m: usize) -> Vec<usize> {
    let mut points = Vec::new();
    for (axis, u, v) in [(1, m, m * m), (m, 1, m * m), (m * m, 1, m)] {
        for offset in [0, u, v, u + v] {
            let a = start + offset;
            let b = a + axis;
            if let Some(pair) = crossing(out.field, a, b) {
                points.push(out.vertex(pair.0, pair.1));
            }
        }
    }
    points.sort_unstable();
    points.dedup();
    points
}

fn crossing(f: &Field, a: usize, b: usize) -> Option<(usize, usize)> {
    match (f.values[a] < 0., f.values[b] < 0.) {
        (true, false) => Some((a, b)),
        (false, true) => Some((b, a)),
        _ => None,
    }
}

#[test]
fn compare_unambiguous_cube_cases() {
    for n in [12, 24, 48] {
        let start = std::time::Instant::now();
        let mesh = sphere_cubes(n);
        let error = mesh.vertices.iter().map(|v| (v.pos.length() - 0.5).abs()).fold(0., f64::max);
        println!(
            "cubes n={n} V={} F={} error={error} time={:?}",
            mesh.vertices.len(),
            mesh.indices.len(),
            start.elapsed()
        );
        assert!(is_watertight_mesh(&mesh));
        assert!(error < 4. / (n * n) as f64);
        for face in mesh.indices {
            let [a, b, c] = face.map(|j| mesh.vertices[j].pos);
            assert!((b - a).cross(c - a).dot(a) > 0.);
        }
    }
}
