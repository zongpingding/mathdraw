//! Numerical experiment on sampled polylines. Parameters are normalized chord lengths.
use glam::DVec3 as P;
use mathdraw_core::WorldTolerance;

#[derive(Clone, Copy)]
struct Segment {
    p: P,
    d: P,
    start: f64,
    span: f64,
}

fn segments(points: &[P]) -> Vec<Segment> {
    let length: f64 = points.windows(2).map(|p| p[0].distance(p[1])).sum();
    let mut t = 0.;
    let mut out = vec![];
    for pair in points.windows(2) {
        let d = pair[1] - pair[0];
        if d == P::ZERO {
            continue;
        }
        let span = d.length() / length;
        out.push(Segment { p: pair[0], d, start: t, span });
        t += span;
    }
    out
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Kind {
    Crossing,
    Endpoint,
    Overlap,
    Near,
    Skew,
}

#[derive(Debug, Clone, Copy)]
struct Pair {
    points: [P; 2],
    parameters: [f64; 2],
    distance: f64,
    kind: Kind,
    end: Option<[f64; 2]>,
}

fn closest(a: Segment, b: Segment, eps: f64) -> Pair {
    let (u, v) = (a.d, b.d);
    let r = b.p - a.p;
    let (uu, vv, uv) = (u.length_squared(), v.length_squared(), u.dot(v));
    let (ur, vr) = (u.dot(r), v.dot(r));
    let det = u.cross(v).length_squared();
    let clamp = |s: f64| s.clamp(0., 1.);
    let parallel = det <= f64::EPSILON * uu * vv;
    let mut s = if parallel { 0. } else { clamp((ur * vv - uv * vr) / det) };
    let mut t = clamp((uv * s - vr) / vv);
    s = clamp((ur + uv * t) / uu);
    let world = WorldTolerance::from_scale(uu.max(vv).sqrt(), &Default::default()).position_eps;
    let param = |s, t| [a.start + a.span * s, b.start + b.span * t];
    let mut end = None;
    if parallel && r.cross(u).length() <= world * uu.sqrt() {
        let (x, y) = (ur / uu, (ur + uv) / uu);
        let (lo, hi) = (clamp(x.min(y)), clamp(x.max(y)));
        if (hi - lo) * uu.sqrt() > world {
            s = lo;
            t = clamp((uv * lo - vr) / vv);
            end = Some(param(hi, clamp((uv * hi - vr) / vv)));
        }
    }
    let points = [a.p + s * u, b.p + t * v];
    let distance = points[0].distance(points[1]);
    let kind = if distance > eps {
        Kind::Skew
    } else if distance > world {
        Kind::Near
    } else if end.is_some() {
        Kind::Overlap
    } else if s == 0. || t == 0. || s == 1. || t == 1. {
        Kind::Endpoint
    } else {
        Kind::Crossing
    };
    Pair { points, parameters: param(s, t), distance, kind, end }
}

struct Tree<'a> {
    min: P,
    max: P,
    items: &'a [Segment],
    children: Option<Box<[Tree<'a>; 2]>>,
}

impl<'a> Tree<'a> {
    fn build(slice: &'a mut [Segment]) -> Self {
        let (mut min, mut max) = (P::INFINITY, P::NEG_INFINITY);
        for seg in slice.iter() {
            min = min.min(seg.p).min(seg.p + seg.d);
            max = max.max(seg.p).max(seg.p + seg.d);
        }
        if slice.len() <= 8 {
            return Self { min, max, items: slice, children: None };
        }
        let size = max - min;
        let axis = (0..3).max_by(|&i, &j| size[i].total_cmp(&size[j])).unwrap();
        let mid = slice.len() / 2;
        slice.select_nth_unstable_by(mid, |a, b| a.p[axis].total_cmp(&b.p[axis]));
        let (l, r) = slice.split_at_mut(mid);
        Self { min, max, items: &[], children: Some(Box::new([Self::build(l), Self::build(r)])) }
    }

    fn bound(&self, s: Segment) -> f64 {
        let q = s.p + s.d;
        (self.min - s.p.max(q)).max(s.p.min(q) - self.max).max(P::ZERO).length()
    }

    fn visit(&self, s: Segment, query: &mut Query) {
        let best = query.nearest.map_or(f64::INFINITY, |p| p.distance);
        if self.bound(s) > best.max(query.eps) {
            return;
        }
        if let Some(nodes) = &self.children {
            let i = usize::from(nodes[0].bound(s) > nodes[1].bound(s));
            nodes[i].visit(s, query);
            nodes[1 - i].visit(s, query);
        }
        for &b in self.items {
            query.add(closest(s, b, query.eps));
        }
    }
}

#[derive(Default)]
struct Query {
    nearest: Option<Pair>,
    contacts: Vec<Pair>,
    tests: usize,
    eps: f64,
}

impl Query {
    fn add(&mut self, p: Pair) {
        self.tests += 1;
        if self.nearest.is_none_or(|b| p.distance < b.distance) {
            self.nearest = Some(p);
        }
        if p.kind != Kind::Skew {
            self.contacts.push(p);
        }
    }
}

fn query(a: &[P], b: &[P], eps: f64, accelerated: bool) -> Query {
    let mut q = Query { eps, ..Default::default() };
    let mut segs = segments(b);
    let root = if accelerated {
        Tree::build(&mut segs)
    } else {
        Tree { min: P::NEG_INFINITY, max: P::INFINITY, items: &segs, children: None }
    };
    for s in segments(a) {
        root.visit(s, &mut q);
    }
    q.contacts
        .sort_by(|a, b| a.parameters[0].total_cmp(&b.parameters[0]).then(a.parameters[1].total_cmp(&b.parameters[1])));
    q.contacts.dedup_by(|a, b| a.parameters == b.parameters && a.end == b.end);
    q
}

#[test]
fn orientation_overlap_and_near_miss() {
    for scale in [0.01, 1., 1000.] {
        let x = P::X * scale;
        let a = [P::ZERO, P::ZERO, 0.25 * x, x];
        let eps = scale / 10000.;
        let p = query(&a, &[x, 0.5 * x], eps, true).nearest.unwrap();
        assert_eq!(p.kind, Kind::Overlap);
        for (actual, expected) in p.parameters.into_iter().chain(p.end.unwrap()).zip([0.5, 1., 1., 0.]) {
            assert!((actual - expected).abs() < 8. * f64::EPSILON);
        }
        for (h, kind) in [(0., Kind::Crossing), (0.5, Kind::Near), (2., Kind::Skew)] {
            let c = 0.5 * x + h * eps * P::Z;
            let p = query(&a, &[c - P::Y, c + P::Y], eps, true).nearest.unwrap();
            assert_eq!(p.kind, kind);
            assert!(p.points[0].distance(0.5 * x) < eps);
            assert!((p.distance - h * eps).abs() < eps * 0.001);
        }
        let touch = query(&a, &[x + P::Y, x, x + P::Y], eps, true);
        assert_eq!(touch.contacts.len(), 1);
        assert_eq!(touch.contacts[0].kind, Kind::Endpoint);
    }
}

#[test]
fn hierarchy_agrees_with_exhaustive_segments() {
    let a: Vec<_> = (0..512).map(|i| P::new(i as f64, (i as f64 / 8.).sin(), 0.)).collect();
    let b: Vec<_> = (0..512).map(|i| P::new(i as f64, 0.1, 0.)).collect();
    let fast = query(&a, &b, 0.00001, true);
    let all = query(&a, &b, 0.00001, false);
    let params = |q: &Query| q.contacts.iter().map(|p| p.parameters).collect::<Vec<_>>();
    assert_eq!(params(&fast), params(&all));
    assert_eq!(fast.nearest.unwrap().distance, all.nearest.unwrap().distance);
    assert!(fast.tests < all.tests / 10);
    println!("contacts={} pairs={}/{}", fast.contacts.len(), fast.tests, all.tests);
}

#[test]
fn resampling_a_tangent_parabola_converges_from_above() {
    // Odd counts miss the analytic point of tangency. The nearest chord
    // lies exactly 1/n^2 above the tangent, so it must not be a crossing.
    let mut previous = f64::INFINITY;
    for n in [9, 19, 39, 79] {
        let samples: Vec<_> = (0..=n)
            .map(|i| {
                let x = 2. * f64::from(i) / f64::from(n) - 1.;
                P::new(x, x * x, 0.)
            })
            .collect();
        let axis = [-P::X, P::X];
        let gap = 1. / f64::from(n * n);
        let far = query(&samples, &axis, gap / 2., true);
        let near = query(&samples, &axis, gap * 2., true);
        let p = far.nearest.unwrap();
        assert!(far.contacts.is_empty());
        assert_eq!(near.nearest.unwrap().kind, Kind::Near);
        assert!((p.distance - gap).abs() < 8. * f64::EPSILON);
        assert!(p.distance < previous / 3.);
        previous = p.distance;
    }
}
