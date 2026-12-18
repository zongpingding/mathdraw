//! Recover retained source-edge subintervals before moving boundary samples.
use crate::{
    geometry::edge::{EdgeKey, EdgeReconstruction, EdgeRecord, EdgeTable},
    TriMesh3D, WorldTolerance,
};
use glam::DVec3;
use parry3d_f64::{
    bounding_volume::Aabb, math::Point, partitioning::Qbvh, query::visitors::BoundingVolumeIntersectionsVisitor,
};
use std::collections::{HashMap, HashSet};

struct Segment {
    a: DVec3,
    b: DVec3,
    grid: bool,
    record: Option<EdgeRecord>,
}
fn bounds(a: DVec3, b: DVec3, pad: f64) -> Aabb {
    let d = DVec3::splat(pad);
    Aabb::new(Point::from((a.min(b) - d).to_array()), Point::from((a.max(b) + d).to_array()))
}
impl Segment {
    fn contains(&self, p: DVec3, eps: f64) -> bool {
        let d = self.b - self.a;
        let t = ((p - self.a).dot(d) / d.length_squared()).clamp(0., 1.);
        (self.a + t * d).distance_squared(p) <= eps * eps
    }
}
#[derive(Default)]
pub(super) struct Retained {
    pub grid: Option<HashSet<EdgeKey>>,
    pub table: EdgeTable,
}
fn segments(mesh: &TriMesh3D) -> Vec<Segment> {
    let mut edges = HashMap::new();
    for (t, face) in mesh.indices.iter().enumerate() {
        for k in 0..3 {
            let (i, j) = (face[k], face[(k + 1) % 3]);
            let key = EdgeKey::new(mesh.topology_id(i), mesh.topology_id(j));
            let grid = mesh.grid_edges.as_ref().is_some_and(|m| m[t] & (1 << k) != 0);
            let record = mesh.edges.as_ref().and_then(|table| table.get(key)).copied();
            if grid || record.is_some() {
                edges.insert(key, Segment { a: mesh.vertices[i].pos, b: mesh.vertices[j].pos, grid, record });
            }
        }
    }
    edges.into_values().collect()
}

fn identify(tree: &Qbvh<u32>, lines: &[Segment], a: DVec3, b: DVec3, eps: f64) -> Option<usize> {
    let mut found = None;
    let mut ambiguous = false;
    tree.traverse_depth_first(&mut BoundingVolumeIntersectionsVisitor::new(&bounds(a, b, 0.), |&i: &u32| {
        let line = &lines[i as usize];
        if line.contains(a, eps) && line.contains(b, eps) {
            ambiguous |= found.replace(i as usize).is_some();
        }
        !ambiguous
    }));
    found.filter(|_| !ambiguous)
}

pub(super) fn trace(inputs: &[(u32, &TriMesh3D)], origins: &[u32], positions: &[DVec3], faces: &[u64]) -> Retained {
    let mut out = Retained::default();
    if inputs.iter().all(|(_, m)| m.grid_edges.is_some()) {
        out.grid = Some(HashSet::new());
    }
    for &(id, mesh) in inputs {
        if mesh.edges.as_ref().is_none_or(EdgeTable::is_empty) && out.grid.is_none() {
            continue;
        }
        let eps = WorldTolerance::for_mesh(mesh).weld_eps;
        let lines = segments(mesh);
        if lines.is_empty() {
            continue;
        }
        let mut tree = Qbvh::new();
        tree.clear_and_rebuild(lines.iter().enumerate().map(|(i, e)| (i as u32, bounds(e.a, e.b, eps))), 0.);
        trace_input(&mut out, (id, origins), positions, faces, &lines, &tree, eps);
    }
    out
}

fn trace_input(
    out: &mut Retained,
    source: (u32, &[u32]),
    positions: &[DVec3],
    faces: &[u64],
    lines: &[Segment],
    tree: &Qbvh<u32>,
    eps: f64,
) {
    let mut seen = HashSet::new();
    for (_, face) in faces.as_chunks::<3>().0.iter().enumerate().filter(|(t, _)| source.1[*t] == source.0) {
        for k in 0..3 {
            let key = EdgeKey::new(face[k] as u32, face[(k + 1) % 3] as u32);
            if !seen.insert(key) {
                continue;
            }
            let Some(i) = identify(tree, lines, positions[key.0 as usize], positions[key.1 as usize], eps) else {
                continue;
            };
            out.mark(key, &lines[i], positions);
        }
    }
}
impl Retained {
    fn mark(&mut self, key: EdgeKey, line: &Segment, positions: &[DVec3]) {
        if let Some(grid) = self.grid.as_mut().filter(|_| line.grid) {
            grid.insert(key);
        }
        if let Some(mut record) = line.record {
            let (u, v) = (positions[key.0 as usize], positions[key.1 as usize]);
            let whole = (line.a == u && line.b == v) || (line.a == v && line.b == u);
            if !whole && record.reconstruction == EdgeReconstruction::Verified {
                record.reconstruction = EdgeReconstruction::Locked("retained_subinterval");
            }
            self.table.insert(key, record);
        }
    }
}

pub(super) fn masks(faces: &[u64], grid: &HashSet<EdgeKey>) -> Vec<u8> {
    faces
        .as_chunks::<3>()
        .0
        .iter()
        .map(|f| {
            (0..3).fold(0, |mask, k| {
                let key = EdgeKey::new(f[k] as u32, f[(k + 1) % 3] as u32);
                mask | (u8::from(grid.contains(&key)) << k)
            })
        })
        .collect()
}
