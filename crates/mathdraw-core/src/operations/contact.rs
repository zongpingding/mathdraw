//! Local collision checks on the swept bounds of staged boundary triangles.
use glam::DVec3;
use parry3d_f64::{
    bounding_volume::Aabb, math::Point, partitioning::Qbvh, query::visitors::BoundingVolumeIntersectionsVisitor,
};

type Face = [usize; 3];
type Triangle = [DVec3; 3];

fn bounds(face: Face, old: &[DVec3], new: &[DVec3]) -> Aabb {
    let mut lo = old[face[0]];
    let mut hi = lo;
    for v in face {
        lo = lo.min(old[v]).min(new[v]);
        hi = hi.max(old[v]).max(new[v]);
    }
    Aabb::new(Point::from(lo.to_array()), Point::from(hi.to_array()))
}

fn axes([a, b, c]: Triangle) -> ([DVec3; 3], DVec3) {
    ([b - a, c - b, a - c], (b - a).cross(c - a))
}

// SAT includes in-plane edge normals for coplanar triangles and segments.
fn intersects(a: Triangle, b: Triangle) -> bool {
    let (ea, na) = axes(a);
    let (eb, nb) = axes(b);
    let span = |t: Triangle, n: DVec3| {
        let d = t.map(|p| n.dot(p - a[0]));
        (d[0].min(d[1]).min(d[2]), d[0].max(d[1]).max(d[2]))
    };
    let separates = |n: DVec3| {
        let (x, y) = span(a, n);
        let (u, v) = span(b, n);
        x > v || u > y
    };
    !separates(na)
        && !separates(nb)
        && !ea
            .iter()
            .any(|e| separates(e.cross(na)) || separates(e.cross(nb)) || eb.iter().any(|f| separates(e.cross(*f))))
        && !eb.iter().any(|f| separates(f.cross(nb)) || separates(f.cross(na)))
}

fn opposite(mut t: Triangle, i: usize) -> Triangle {
    t[i] = t[(i + 1) % 3];
    t
}

fn overlap(a: Face, b: Face, p: &[DVec3]) -> bool {
    let x = a.map(|v| p[v]);
    let y = b.map(|v| p[v]);
    let shared = a.map(|i| b.contains(&i));
    match shared.iter().filter(|&&s| s).count() {
        0 => intersects(x, y),
        1 => {
            // With a common point, an illegal intersection must reach an opposite edge.
            let Some(i) = shared.iter().position(|s| *s) else { return true };
            let Some(j) = b.iter().position(|v| *v == a[i]) else { return true };
            intersects(opposite(x, i), y) || intersects(x, opposite(y, j))
        }
        2 => {
            let Some(i) = shared.iter().position(|s| !*s) else { return true };
            let Some(j) = b.iter().position(|v| !a.contains(v)) else { return true };
            let origin = x[(i + 1) % 3];
            let edge = x[(i + 2) % 3] - origin;
            let nx = edge.cross(x[i] - origin);
            let ny = edge.cross(y[j] - origin);
            nx.dot(ny) > 0. && nx.cross(ny).length() <= f64::EPSILON * 64. * nx.length() * ny.length()
        }
        _ => true,
    }
}

pub(super) fn clear(old: &[DVec3], new: &[DVec3], faces: &[Face]) -> bool {
    if old == new || faces.is_empty() {
        return true;
    }
    verify(old, new, faces, |_, f| f.iter().any(|&v| old[v] != new[v]))
}

pub(super) fn clear_cap(points: &[DVec3], faces: &[Face], start: usize) -> bool {
    verify(points, points, faces, |i, _| i >= start)
}

fn verify(old: &[DVec3], new: &[DVec3], faces: &[Face], moved: impl Fn(usize, Face) -> bool) -> bool {
    let mut tree = Qbvh::<u32>::new();
    tree.clear_and_rebuild(faces.iter().enumerate().map(|(t, &f)| (t as u32, bounds(f, old, new))), 0.);

    for (i, &f) in faces.iter().enumerate().filter(|(i, f)| moved(*i, **f)) {
        let bb = bounds(f, old, new);
        let mut safe = true;
        tree.traverse_depth_first(&mut BoundingVolumeIntersectionsVisitor::new(&bb, |&idx: &u32| {
            let j = idx as usize;
            if i == j || (j < i && moved(j, faces[j])) {
                return true;
            }
            safe = !overlap(f, faces[j], new);
            safe
        }));
        if !safe {
            return false;
        }
    }
    true
}

#[test]
fn rejects_thin_sheet_crossing_and_adjacent_overlap() {
    let p = [
        DVec3::ZERO,
        DVec3::X,
        DVec3::Y,
        DVec3::new(0.2, 0.2, 0.001),
        DVec3::new(0.3, 0.2, 0.001),
        DVec3::new(0.2, 0.3, 0.001),
    ];
    let mut q = p;
    q[3].z = -0.001;
    assert!(!clear(&p, &q, &[[0, 1, 2], [3, 4, 5]]));
    q[3].z = 0.;
    assert!(overlap([0, 1, 2], [1, 0, 3], &q));
    q[3].y = -0.2;
    assert!(!overlap([0, 1, 2], [1, 0, 3], &q));
}

#[test]
fn degenerate_duplicate_vertex_face_does_not_panic() {
    let p = [DVec3::ZERO, DVec3::X, DVec3::Y];
    assert!(overlap([0, 1, 2], [0, 0, 1], &p));
    assert!(overlap([0, 0, 1], [0, 1, 2], &p));
}
