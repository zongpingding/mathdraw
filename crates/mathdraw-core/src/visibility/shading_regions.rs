//! Partition the visible triangulation along jumps in its piecewise affine RGB field.
use super::{mix, ProjectedTri2D};
use crate::scene::{order::Index, tri_bbox_2d};
use crate::tolerance::{seam, ScreenTolerancePt};
use glam::DVec2;
use std::cmp::Reverse;
use std::collections::VecDeque;

/// A triangle edge with the interior on its left.
struct Edge {
    start: DVec2,
    end: DVec2,
    colors: [crate::ColorRgba; 2],
}

impl Edge {
    fn of(t: &ProjectedTri2D) -> [Self; 3] {
        let [a, b, c] = t.p;
        let ccw = (b - a).perp_dot(c - a) > 0.;
        [(0, 1), (1, 2), (2, 0)].map(|(i, j)| {
            let (i, j) = if ccw { (i, j) } else { (j, i) };
            Self { start: t.p[i], end: t.p[j], colors: [t.vertex_colors[i], t.vertex_colors[j]] }
        })
    }

    fn rgb(&self, t: f64) -> glam::Vec3 {
        let c = mix(self.colors[0], self.colors[1], t.clamp(0., 1.) as f32);
        glam::Vec3::new(c.r, c.g, c.b)
    }

    // A clipped neighbour can cover just part of this edge. Two linear
    // interpolants agree on that interval iff they agree at both ends.
    fn contact(&self, other: &Self) -> Option<(bool, f64)> {
        let eps = ScreenTolerancePt::CONTOUR_SNAP_PT;
        let delta = self.end - self.start;
        let len = delta.length();
        if len <= eps {
            return None;
        }
        let dir = delta / len;
        let (p, q) = (other.start - self.start, other.end - self.start);
        if dir.perp_dot(p).abs().max(dir.perp_dot(q).abs()) > eps {
            return None;
        }
        let (x, y) = (dir.dot(p), dir.dot(q));
        let (lo, hi) = (y.max(0.), x.min(len));
        if hi - lo <= eps {
            return None;
        }
        let continuous = [lo, hi].into_iter().all(|s| {
            let diff = self.rgb(s / len) - other.rgb((s - x) / (y - x));
            diff.abs().max_element() < seam::GOURAUD_RGB_STEP
        });
        Some((continuous, hi - lo))
    }
}

#[derive(Default)]
struct Region {
    faces: Vec<usize>,
    // Original face IDs remain valid when their region is merged.
    conflicts: Vec<usize>,
}

struct Adjacency {
    regions: Vec<Region>,
    smooth: Vec<Vec<usize>>,
    links: Vec<(usize, usize, f64)>,
}

impl Adjacency {
    fn new(tris: &[ProjectedTri2D]) -> Self {
        let index = Index::projected(tris);
        let mut graph = Self {
            regions: (0..tris.len()).map(|i| Region { faces: vec![i], ..Default::default() }).collect(),
            smooth: vec![vec![]; tris.len()],
            links: vec![],
        };
        let mut ids = Vec::new();
        for (i, t) in tris.iter().enumerate() {
            let (lo, hi) = tri_bbox_2d(&t.p);
            index.touching(lo, hi, &mut ids);
            let edges = Edge::of(t);
            for &j in ids.iter().take_while(|&&j| j < i) {
                let neighbour = Edge::of(&tris[j]);
                let contact = edges.iter().find_map(|a| neighbour.iter().find_map(|b| a.contact(b)));
                if let Some((continuous, len)) = contact {
                    graph.connect(j, i, continuous, len);
                }
            }
        }
        graph
    }

    fn connect(&mut self, i: usize, j: usize, continuous: bool, len: f64) {
        if continuous {
            self.links.push((i, j, len));
            self.smooth[i].push(j);
            self.smooth[j].push(i);
        } else {
            self.regions[i].conflicts.push(j);
            self.regions[j].conflicts.push(i);
        }
    }

    // A smooth sheet can reconnect around the end of an occluding fold.
    // Grow out from the two sides of jumps first so the unavoidable cut
    // through the smooth interior stays away from the sharp boundary.
    fn distances(&self) -> Vec<usize> {
        let mut dist = vec![usize::MAX; self.regions.len()];
        let mut queue = VecDeque::new();
        for (i, region) in self.regions.iter().enumerate() {
            if !region.conflicts.is_empty() {
                dist[i] = 0;
                queue.push_back(i);
            }
        }
        while let Some(i) = queue.pop_front() {
            for &j in &self.smooth[i] {
                if dist[j] == usize::MAX {
                    dist[j] = dist[i] + 1;
                    queue.push_back(j);
                }
            }
        }
        dist
    }

    fn merge(&mut self, ids: &mut [usize], i: usize, j: usize) {
        let (mut a, mut b) = (ids[i], ids[j]);
        if a == b {
            return;
        }
        if self.regions[a].faces.len() < self.regions[b].faces.len() {
            std::mem::swap(&mut a, &mut b);
        }
        if self.regions[b].conflicts.iter().any(|&k| ids[k] == a) {
            return;
        }
        let mut src = std::mem::take(&mut self.regions[b]);
        for &k in &src.faces {
            ids[k] = a;
        }
        self.regions[a].faces.append(&mut src.faces);
        self.regions[a].conflicts.append(&mut src.conflicts);
    }

    fn paint_ids(mut self) -> Vec<usize> {
        let dist = self.distances();
        let mut ids: Vec<_> = (0..self.regions.len()).collect();
        let mut links = std::mem::take(&mut self.links);
        links.sort_unstable_by(|&(i, j, l), &(a, b, r)| {
            let key = |i: usize, j: usize| (dist[i].max(dist[j]), dist[i].min(dist[j]));
            key(i, j).cmp(&key(a, b)).then_with(|| r.total_cmp(&l)).then((i, j).cmp(&(a, b)))
        });
        for (i, j, _) in links {
            self.merge(&mut ids, i, j);
        }

        // Graph colouring can combine distant regions. Regions on opposite
        // sides of any jump must always belong to different clip paths.
        let mut order: Vec<_> = (0..ids.len()).filter(|&i| !self.regions[i].conflicts.is_empty()).collect();
        order.sort_unstable_by_key(|&i| Reverse((self.regions[i].faces.len(), i)));
        let mut paint = vec![0; ids.len()];
        for &i in &order {
            paint[i] = usize::MAX;
        }
        for i in order {
            let mut slot = 0;
            while self.regions[i].conflicts.iter().any(|&j| paint[ids[j]] == slot) {
                slot += 1;
            }
            paint[i] = slot;
        }
        ids.into_iter().map(|id| paint[id]).collect()
    }
}

pub(super) fn partition(tris: Vec<ProjectedTri2D>) -> Vec<Vec<ProjectedTri2D>> {
    let graph = Adjacency::new(&tris);
    if graph.regions.iter().all(|r| r.conflicts.is_empty()) {
        return vec![tris];
    }
    let slots = graph.paint_ids();
    let mut groups = vec![Vec::new(); slots.iter().max().copied().unwrap_or_default() + 1];
    for (tri, slot) in tris.into_iter().zip(slots) {
        groups[slot].push(tri);
    }
    groups
}
