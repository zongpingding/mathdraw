// Exact tests on the same quantized coordinates as the triangle encoder.
use std::collections::{BTreeMap, HashSet};

pub(super) type Point = [i32; 2];
type Edge = (Point, Point);
pub(super) const MAX_BOUNDARY: usize = 1024;
const MAX_RUN: usize = 32768;
const MAX_PAIRS: usize = 1_000_000;

fn cross(a: Point, b: Point, c: Point) -> i128 {
    let [x, y] = a.map(i128::from);
    (i128::from(b[0]) - x) * (i128::from(c[1]) - y) - (i128::from(b[1]) - y) * (i128::from(c[0]) - x)
}

fn edges(ring: &[Point]) -> impl Iterator<Item = Edge> + '_ {
    ring.iter().copied().zip(ring.iter().copied().cycle().skip(1))
}

fn intersects((a, b): Edge, (c, d): Edge) -> bool {
    if a[1].min(b[1]) > c[1].max(d[1]) || a[1].max(b[1]) < c[1].min(d[1]) {
        return false;
    }
    let ab = [cross(a, b, c), cross(a, b, d)];
    if a == c || a == d || b == c || b == d {
        // Lexicographically ordered collinear edges may meet only end to start.
        return ab == [0, 0] && (a == c || b == d);
    }
    ab[0].signum() * ab[1].signum() <= 0 && cross(c, d, a).signum() * cross(c, d, b).signum() <= 0
}

// Sorted x intervals are the broad phase. Budget even the rejected y intervals.
fn planar(mut segments: Vec<Edge>) -> bool {
    segments.sort_unstable();
    let mut remaining = MAX_PAIRS;
    for (i, &edge) in segments.iter().enumerate() {
        let end = segments.partition_point(|s| s.0[0] <= edge.1[0]);
        let active = &segments[i + 1..end];
        if active.len() > remaining || active.iter().any(|&s| intersects(edge, s)) {
            return false;
        }
        remaining -= active.len();
    }
    true
}

fn contains(ring: &[Point], p: Point) -> bool {
    edges(ring).filter(|&(a, b)| (a[1] > p[1]) != (b[1] > p[1]) && (cross(a, b, p) > 0) == (b[1] > a[1])).count() % 2
        == 1
}

fn winding(rings: &[Vec<Point>]) -> Option<i128> {
    let areas: Vec<_> = rings.iter().map(|r| edges(r).map(|(a, b)| cross([0, 0], a, b)).sum::<i128>()).collect();
    let area = areas.iter().sum::<i128>();
    if area == 0 {
        return None;
    }
    for (i, r) in rings.iter().enumerate() {
        let holes = rings.iter().enumerate().filter(|(j, other)| *j != i && contains(other, r[0])).count();
        let expected = if holes % 2 == 0 { area.signum() } else { -area.signum() };
        if areas[i].signum() != expected {
            return None;
        }
    }
    Some(area)
}

pub(super) fn valid(rings: &[Vec<Point>]) -> bool {
    let mut seen = HashSet::new();
    let mut segments = Vec::new();
    for ring in rings {
        if ring.len() < 3 || ring.iter().any(|p| !seen.insert(*p)) {
            return false;
        }
        segments.extend(edges(ring).map(|(a, b)| (a.min(b), a.max(b))));
    }
    planar(segments) && winding(rings).is_some()
}

fn trace(mut next: BTreeMap<Point, Point>) -> Option<Vec<Vec<Point>>> {
    if next.len() > MAX_BOUNDARY {
        return None;
    }
    let mut rings = vec![];
    while let Some((&start, _)) = next.first_key_value() {
        let mut ring = vec![start];
        let mut p = next.remove(&start)?;
        while p != start {
            ring.push(p);
            p = next.remove(&p)?;
        }
        if ring.len() < 3 {
            return None;
        }
        rings.push(ring);
    }
    Some(rings)
}

pub(super) fn boundary(points: &[Point], faces: &[[u16; 3]]) -> Option<Vec<Vec<Point>>> {
    if faces.len() > MAX_RUN {
        return None;
    }
    let mut segments = BTreeMap::new();
    let mut area = 0i128;
    for face in faces {
        let tri = face.map(|id| points[id as usize]);
        let signed = cross(tri[0], tri[1], tri[2]);
        if signed == 0 || (area != 0 && signed.signum() != area.signum()) {
            return None;
        }
        area += signed;
        for (a, b) in edges(&tri) {
            let flag = if a < b { 1u8 } else { 2 };
            let slot = segments.entry((a.min(b), a.max(b))).or_insert(0u8);
            if *slot & flag != 0 {
                return None;
            }
            *slot |= flag;
        }
    }
    let mut next = BTreeMap::new();
    for (&(a, b), &flag) in &segments {
        if flag == 3 {
            continue;
        }
        let (from, to) = if flag == 1 { (a, b) } else { (b, a) };
        if next.insert(from, to).is_some() {
            return None;
        }
    }
    let rings = trace(next)?;
    // With a planar edge graph and consistent face orientation, winding counts
    // triangle multiplicity. Alternate nested rings prove that it is zero or one.
    if !planar(segments.into_keys().collect()) || winding(&rings)? != area {
        return None;
    }
    Some(rings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_degenerate_and_non_manifold_runs() {
        let points = [[0, 0], [20, 0], [20, 20], [0, 20], [10, 0], [10, 10], [10, -10], [3, 2], [7, 2], [7, 4]];
        let square = [[0, 1, 2], [2, 3, 0]];
        assert!(boundary(&points, &square).is_some());
        for invalid in [
            [0, 0, 1], // collapsed
            [0, 4, 1], // collinear
            [0, 1, 2], // duplicate
            [0, 2, 1], // reversed duplicate
            [0, 2, 3], // third owner
            [0, 6, 4], // T-junction
            [6, 1, 5], // crossing
            [7, 8, 9], // strictly contained overlap
        ] {
            let mut faces = square.to_vec();
            faces.push(invalid);
            assert!(boundary(&points, &faces).is_none(), "{invalid:?}");
        }
        assert!(!valid(&[vec![[0, 0], [4, 4], [0, 3], [3, 0]]]));
        assert!(!valid(&[vec![[0, 0], [7, 0], [7, 7], [0, 7]], vec![[2, 2], [4, 2], [4, 4]]]));
        assert!(!valid(&[vec![[0, 0], [7, 0], [7, 7], [0, 7]], vec![[7, 7], [8, 7], [8, 8]]]));
        let extreme = [
            [-1073741824, -1073741824],
            [1073741823, -1073741824],
            [1073741823, 1073741823],
            [-1073741824, 1073741823],
        ];
        assert!(boundary(&extreme, &square).is_some());
    }
}
