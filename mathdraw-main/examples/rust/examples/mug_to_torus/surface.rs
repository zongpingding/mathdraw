//! A single closed subdivision cage. The two sockets share their boundary
//! vertices with the handle. All poses use exactly the same connectivity.
use glam::DVec3 as P;
use std::{
    collections::BTreeMap,
    f64::consts::{PI, TAU},
};

const N: usize = 24;
const STEPS: usize = 12;
const TOP: usize = 10;
const LOW: usize = 5;
const X: f64 = -0.34;
type Face = Vec<usize>;
type Edge = (usize, usize);
fn edge(a: usize, b: usize) -> Edge {
    (a.min(b), a.max(b))
}
fn sides(f: &Face) -> impl Iterator<Item = Edge> + '_ {
    f.iter().copied().zip(f.iter().copied().cycle().skip(1))
}

#[derive(Default)]
pub struct Surface {
    poses: Vec<[P; 4]>,
    pub faces: Vec<Face>,
    pub grid: Vec<(usize, usize, usize)>,
}

fn socket(j: usize, sign: isize) -> [usize; 8] {
    [(0, 1), (1, 1), (1, 0), (1, -1), (0, -1), (-1, -1), (-1, 0), (-1, 1)]
        .map(|(i, k): (isize, isize)| j.checked_add_signed(sign * k).unwrap() * N + i.rem_euclid(N as isize) as usize)
}

impl Surface {
    fn body(&mut self) {
        // Cup profile and its filled intermediate. The floor rises before the rim contracts.
        let profile = [
            (0.24, -0.94, 0.24, -0.94),
            (0.67, -0.94, 0.67, -0.94),
            (0.81, -0.94, 0.81, -0.94),
            (0.87, -0.88, 0.87, -0.88),
            (0.87, -0.70, 0.87, -0.70),
            (0.87, -0.49, 0.87, -0.49),
            (0.87, -0.28, 0.87, -0.28),
            (0.87, -0.09, 0.87, -0.09),
            (0.87, 0.09, 0.87, 0.09),
            (0.87, 0.28, 0.87, 0.28),
            (0.87, 0.49, 0.87, 0.49),
            (0.87, 0.70, 0.87, 0.70),
            (0.87, 0.90, 0.86, 0.81),
            (0.855, 0.97, 0.83, 0.87),
            (0.75, 0.97, 0.77, 0.91),
            (0.735, 0.90, 0.70, 0.93),
            (0.735, 0.55, 0.61, 0.94),
            (0.735, 0.18, 0.53, 0.95),
            (0.735, -0.18, 0.45, 0.96),
            (0.735, -0.58, 0.37, 0.97),
            (0.70, -0.74, 0.30, 0.98),
            (0.58, -0.78, 0.23, 0.99),
            (0.24, -0.78, 0.14, 1.0),
        ];
        for (j, (r, z, s, h)) in profile.into_iter().enumerate() {
            for i in 0..N {
                let a = TAU * i as f64 / N as f64;
                let point = |r: f64, z| P::new(X + r * a.cos(), r * a.sin(), z);
                self.poses.push([point(r, z), point(s, h), P::ZERO, P::ZERO]);
                let hole = [LOW, TOP].iter().any(|&k| j == k || j + 1 == k) && (i == 0 || i == N - 1);
                if j + 1 == profile.len() || hole {
                    continue;
                }
                let a = j * N + i;
                let b = j * N + (i + 1) % N;
                self.face(vec![a, b, b + N, a + N]);
            }
        }
        self.face((0..N).rev().collect());
        self.face((self.poses.len() - N..self.poses.len()).collect());
    }
    fn face(&mut self, f: Face) {
        for (k, (a, b)) in sides(&f).enumerate() {
            if a < b {
                self.grid.push((a, b, k % 2));
            }
        }
        self.faces.push(f);
    }
    fn handle(&mut self) {
        let mut prev = socket(TOP, 1);
        for j in 1..=STEPS {
            let a = PI * j as f64 / STEPS as f64;
            let next = if j == STEPS {
                socket(LOW, -1)
            } else {
                std::array::from_fn(|i| {
                    let v = TAU * i as f64 / 8.;
                    let r = if j == 1 || j == STEPS - 1 { 0.175 } else { 0.154 };
                    let p =
                        P::new(X + 0.87 + (0.69 + r * v.cos()) * a.sin(), r * v.sin(), (0.49 + r * v.cos()) * a.cos());
                    self.poses.push([p, p, P::ZERO, P::ZERO]);
                    self.poses.len() - 1
                })
            };
            for i in 0..8 {
                let k = (i + 1) % 8;
                self.face(vec![prev[i], next[i], next[k], prev[k]]);
            }
            prev = next;
        }
    }

    // Harmonic coordinates on the two symmetric halves. Cut along the middle
    // handle ring for longitude and the symmetry plane for latitude.
    fn unwrap(&mut self) {
        let mut neighbors = vec![vec![]; self.poses.len()];
        for f in &self.faces {
            for (a, b) in sides(f) {
                neighbors[a].push(b);
            }
        }
        let mut uv = vec![[PI, PI / 2.]; neighbors.len()];
        let body = uv.len() - 8 * (STEPS - 1);
        let mut fixed = vec![[false; 2]; uv.len()];
        for i in 0..body {
            let j = i / N;
            if i % N == 0 || i % N == N / 2 {
                fixed[i][1] = true;
                uv[i][1] = if i % N == 0 && j > LOW && j < TOP { PI } else { 0. };
            }
        }
        for j in 0..=STEPS {
            let ring = match j {
                0 => socket(TOP, 1),
                STEPS => socket(LOW, -1),
                _ => std::array::from_fn(|k| body + (j - 1) * 8 + k),
            };
            for (k, i) in ring.into_iter().enumerate() {
                let u = 1.30 * (1. - 2. * j as f64 / STEPS as f64);
                uv[i] = [if u < 0. { u + TAU } else { u }, PI * (k.min(8 - k) as f64) / 4.];
                fixed[i] = [true, true];
            }
        }
        for _ in 0..900 {
            for (i, n) in neighbors.iter().enumerate() {
                if n.is_empty() {
                    continue;
                }
                for k in (0..2).filter(|&k| !fixed[i][k]) {
                    uv[i][k] = n.iter().map(|&j| uv[j][k]).sum::<f64>() / n.len() as f64;
                }
            }
        }
        for (p, [u, v]) in self.poses.iter_mut().zip(uv) {
            let v = v.copysign(p[0].y);
            p[2] = P::new(u.cos(), u.sin(), v.cos());
            p[3].x = v.sin();
        }
    }
    pub fn new() -> Self {
        let mut s = Self::default();
        s.body();
        s.handle();
        s.unwrap();
        for _ in 0..3 {
            s = s.refine();
        }
        for p in &mut s.poses {
            let q = p[2];
            let u = q.y.atan2(q.x);
            let v = p[3].x.atan2(q.z);
            let r = 0.98 + 0.435 * v.cos();
            p[2] = P::new(r * u.cos(), 0.435 * v.sin(), r * u.sin());
        }
        s
    }
    pub fn points(&self, a: f64, b: f64) -> Vec<P> {
        self.poses.iter().map(|p| p[0].lerp(p[1], a).lerp(p[2], b)).collect()
    }

    fn refine(&self) -> Self {
        let mut out = Self { poses: self.poses.clone(), ..Self::default() };
        let mut centers = Vec::new();
        let mut edges = BTreeMap::new();
        let mut sums = vec![[P::ZERO; 4]; self.poses.len()];
        let mut counts = vec![0; self.poses.len()];
        for f in &self.faces {
            let c = std::array::from_fn(|k| f.iter().map(|&i| self.poses[i][k]).sum::<P>() / f.len() as f64);
            centers.push(out.poses.len());
            out.poses.push(c);
            for (a, b) in sides(f) {
                let e = *edges.entry(edge(a, b)).or_insert_with(|| {
                    let i = out.poses.len();
                    out.poses.push([P::ZERO; 4]);
                    i
                });
                counts[a] += 1;
                for (k, x) in c.iter().enumerate() {
                    let p = self.poses[a][k];
                    let q = self.poses[b][k];
                    out.poses[e][k] += (*x + p) * 0.25;
                    sums[a][k] += *x + q - 2. * p;
                }
            }
        }
        for (i, n) in counts.iter().enumerate() {
            if *n == 0 {
                continue;
            }
            for k in 0..4 {
                out.poses[i][k] += sums[i][k] / ((*n as f64).powi(2));
            }
        }
        for (center, f) in centers.into_iter().zip(&self.faces) {
            for (i, (a, b)) in sides(f).enumerate() {
                let prev = f[(i + f.len() - 1) % f.len()];
                out.faces.push(vec![a, edges[&edge(a, b)], center, edges[&edge(prev, a)]]);
            }
        }
        for &(a, b, k) in &self.grid {
            let e = edges[&edge(a, b)];
            out.grid.extend([(a, e, k), (e, b, k)]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_poses_are_closed_and_preserve_local_orientation() {
        let s = Surface::new();
        let mut neighbors = BTreeMap::new();
        for (i, f) in s.faces.iter().enumerate() {
            for (a, b) in sides(f) {
                assert!(neighbors.insert((a, b), i).is_none());
            }
        }
        let vertices = neighbors.keys().map(|e| e.0).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(vertices.len() + s.faces.len(), neighbors.len() / 2);
        for k in 0..=40 {
            let m = k as f64 / 40.;
            let p = s.points(crate::ease(0., 0.48, m), crate::ease(0.30, 1., m));
            let normals: Vec<_> =
                s.faces.iter().map(|f| (p[f[2]] - p[f[0]]).cross(p[f[3]] - p[f[1]]).normalize()).collect();
            let bad =
                neighbors.iter().filter(|&(&(a, b), &i)| normals[i].dot(normals[neighbors[&(b, a)]]) < 0.).count();
            assert!(normals.iter().all(|n| n.is_finite()));
            assert_eq!(bad, 0, "at {m}");
            for f in &s.faces {
                let a = p[f[0]];
                let b = p[f[1]];
                let c = p[f[2]];
                let d = p[f[3]];
                assert!((b - a).cross(c - a).dot((c - a).cross(d - a)) > 0., "at {m} {f:?}");
            }
        }
    }
}
