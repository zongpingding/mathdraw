//! Validate the original shared patch when paired reconstruction rolls back.
//! Manifold can return different diagonals or subdivided edges at tangencies.
use super::boundary::RawManifoldMesh;
use crate::{geometry::clip::clip_weights, surface::SurfaceId, WorldTolerance};
use glam::DVec3;
use parry3d_f64::{
    bounding_volume::Aabb, math::Point, partitioning::Qbvh, query::visitors::BoundingVolumeIntersectionsVisitor,
};
use std::collections::HashSet;

struct Face {
    id: SurfaceId,
    v: [DVec3; 3],
    n: DVec3,
}

impl Face {
    fn bounds(&self) -> Aabb {
        let [a, b, c] = self.v;
        Aabb::new(Point::from(a.min(b).min(c).to_array()), Point::from(a.max(b).max(c).to_array()))
    }

    fn overlap(&self, other: &Face, eps: f64) -> f64 {
        if self.id != other.id || self.n.dot(other.n) >= 0. {
            return 0.;
        }
        let normal = self.n.normalize();
        if other.v.iter().any(|&p| (p - self.v[0]).dot(normal).abs() > eps) {
            return 0.;
        }
        let mut polygon = vec![DVec3::X, DVec3::Y, DVec3::Z];
        for i in 0..3 {
            let p = other.v[i];
            let inward = (other.v[(i + 1) % 3] - p).cross(normal);
            clip_weights(&mut polygon, DVec3::from_array(self.v.map(|v| (v - p).dot(inward))));
            if polygon.len() < 3 {
                return 0.;
            }
        }
        polygon[1..].windows(2).map(|w| (w[0] - polygon[0]).cross(w[1] - polygon[0]).z.abs()).sum::<f64>()
    }

    fn covered(&self, fraction: f64, eps: f64) -> bool {
        let [a, b, c] = self.v;
        let perimeter = a.distance(b) + b.distance(c) + c.distance(a);
        fraction > 0. && (1. - fraction).abs() * self.n.length() <= eps * perimeter
    }
}

fn patch(raw: &RawManifoldMesh, ids: &HashSet<SurfaceId>) -> Vec<Face> {
    raw.tri_verts
        .as_chunks::<3>()
        .0
        .iter()
        .zip(&raw.tri_surfaces)
        .filter(|(_, s)| ids.contains(&s.support_id))
        .map(|(f, s)| {
            let [a, b, c] = f.map(|k| raw.positions[k as usize]);
            Face { id: s.support_id, v: [a, b, c], n: (b - a).cross(c - a) }
        })
        .collect()
}

fn covers(a: &[Face], b: &[Face], eps: f64) -> bool {
    let mut tree = Qbvh::<u32>::new();
    tree.clear_and_rebuild(b.iter().enumerate().map(|(i, f)| (i as u32, f.bounds())), 0.);
    a.iter().all(|f| {
        let mut sum = 0.;
        let mut bbox = f.bounds();
        bbox.mins.coords.add_scalar_mut(-eps);
        bbox.maxs.coords.add_scalar_mut(eps);
        tree.traverse_depth_first(&mut BoundingVolumeIntersectionsVisitor::new(&bbox, |&i: &u32| {
            sum += f.overlap(&b[i as usize], eps);
            true
        }));
        f.covered(sum, eps)
    })
}

pub(super) fn reverse_patch(a: &RawManifoldMesh, b: &RawManifoldMesh, ids: &HashSet<SurfaceId>) -> bool {
    let (_, scale) = super::boundary::combined_bounds(&a.positions, &b.positions);
    let eps = WorldTolerance::from_scale(scale, &crate::TuningSpec::default()).weld_eps;
    let (x, y) = (patch(a, ids), patch(b, ids));
    if x.is_empty() || y.is_empty() {
        return x.is_empty() && y.is_empty();
    }
    covers(&x, &y, eps) && covers(&y, &x, eps)
}
