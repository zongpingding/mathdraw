use glam::{DVec2, DVec3};

/// Camera-space triangle with its projected 2D screen vertices and payload index.
#[derive(Clone, Debug)]
pub struct NewellTri {
    pub cam: [DVec3; 3],
    pub screen: [DVec2; 3],
    pub z_min: f64,
    pub z_max: f64,
    pub bbox_min: DVec2,
    pub bbox_max: DVec2,
    pub payload_idx: usize,
}

impl NewellTri {
    pub fn new(cam: [DVec3; 3], screen: [DVec2; 3], payload_idx: usize) -> Self {
        let zs = [-cam[0].z, -cam[1].z, -cam[2].z];
        let z_min = zs[0].min(zs[1]).min(zs[2]);
        let z_max = zs[0].max(zs[1]).max(zs[2]);
        let bbox_min = screen[0].min(screen[1]).min(screen[2]);
        let bbox_max = screen[0].max(screen[1]).max(screen[2]);
        Self {
            cam,
            screen,
            z_min,
            z_max,
            bbox_min,
            bbox_max,
            payload_idx,
        }
    }
}

fn bboxes_overlap_2d(a: &NewellTri, b: &NewellTri) -> bool {
    let eps = 1e-4;
    !(a.bbox_max.x <= b.bbox_min.x + eps
        || b.bbox_max.x <= a.bbox_min.x + eps
        || a.bbox_max.y <= b.bbox_min.y + eps
        || b.bbox_max.y <= a.bbox_min.y + eps)
}

fn plane_of(tri: &NewellTri) -> (DVec3, f64) {
    let mut n = (tri.cam[1] - tri.cam[0]).cross(tri.cam[2] - tri.cam[0]);
    let len = n.length();
    if len < 1e-12 {
        return (DVec3::Z, 0.0);
    }
    n /= len;
    // Orient normal toward camera origin (0, 0, 0) in camera space.
    if n.dot(-tri.cam[0]) < 0.0 {
        n = -n;
    }
    (n, -n.dot(tri.cam[0]))
}

/// Newell plane separation test: returns true if `a` lies strictly behind `b`.
fn is_behind(a: &NewellTri, b: &NewellTri) -> bool {
    let eps = 1e-5;
    if !bboxes_overlap_2d(a, b) {
        return false;
    }
    if a.z_min >= b.z_max - eps {
        return true;
    }
    if b.z_min >= a.z_max - eps {
        return false;
    }
    let (nb, db) = plane_of(b);
    let a_behind_b = a.cam.iter().all(|&p| nb.dot(p) + db <= eps);
    if a_behind_b {
        return true;
    }
    let (na, da) = plane_of(a);
    b.cam.iter().all(|&p| na.dot(p) + da >= -eps)
}

struct TarjanState {
    index: usize,
    indices: Vec<Option<usize>>,
    lowlink: Vec<usize>,
    on_stack: Vec<bool>,
    stack: Vec<usize>,
    sccs: Vec<Vec<usize>>,
}

fn tarjan_strongconnect(v: usize, adj: &[Vec<usize>], st: &mut TarjanState) {
    st.indices[v] = Some(st.index);
    st.lowlink[v] = st.index;
    st.index += 1;
    st.stack.push(v);
    st.on_stack[v] = true;

    for &w in &adj[v] {
        if st.indices[w].is_none() {
            tarjan_strongconnect(w, adj, st);
            st.lowlink[v] = st.lowlink[v].min(st.lowlink[w]);
        } else if st.on_stack[w] {
            if let Some(wi) = st.indices[w] {
                st.lowlink[v] = st.lowlink[v].min(wi);
            }
        }
    }

    if st.indices[v] == Some(st.lowlink[v]) {
        let mut comp = Vec::new();
        while let Some(w) = st.stack.pop() {
            st.on_stack[w] = false;
            comp.push(w);
            if w == v {
                break;
            }
        }
        st.sccs.push(comp);
    }
}

/// Finds all strongly connected components in a directed graph using Tarjan's algorithm.
pub fn tarjan_scc(n: usize, adj: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut st = TarjanState {
        index: 0,
        indices: vec![None; n],
        lowlink: vec![0; n],
        on_stack: vec![false; n],
        stack: Vec::new(),
        sccs: Vec::new(),
    };
    for v in 0..n {
        if st.indices[v].is_none() {
            tarjan_strongconnect(v, adj, &mut st);
        }
    }
    st.sccs
}

fn add_newell_edge(tris: &[NewellTri], i: usize, j: usize, adj: &mut [Vec<usize>]) {
    if is_behind(&tris[i], &tris[j]) {
        adj[i].push(j);
    } else if is_behind(&tris[j], &tris[i]) {
        adj[j].push(i);
    }
}

fn build_newell_adj(tris: &[NewellTri]) -> Vec<Vec<usize>> {
    let n = tris.len();
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for i in 0..n {
        for j in (i + 1)..n {
            add_newell_edge(tris, i, j, &mut adj);
        }
    }
    adj
}

/// Computes a back-to-front draw order for camera-space triangles using Newell partial order
/// and Tarjan SCC detection (breaking any non-contact cyclic cluster by centroid depth).
pub fn sort_newell_scc(tris: &[NewellTri]) -> Vec<usize> {
    let n = tris.len();
    if n <= 1 {
        return (0..n).collect();
    }
    if n > 600 {
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&i, &j| {
            let zi = (tris[i].z_min + tris[i].z_max) * 0.5;
            let zj = (tris[j].z_min + tris[j].z_max) * 0.5;
            zj.total_cmp(&zi)
        });
        return order;
    }

    let adj = build_newell_adj(tris);
    let sccs = tarjan_scc(n, &adj);
    let mut order = Vec::with_capacity(n);
    for mut comp in sccs.into_iter().rev() {
        if comp.len() > 1 {
            comp.sort_by(|&i, &j| {
                let zi = (tris[i].z_min + tris[i].z_max) * 0.5;
                let zj = (tris[j].z_min + tris[j].z_max) * 0.5;
                zj.total_cmp(&zi)
            });
        }
        order.extend(comp);
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tarjan_detects_three_triangle_cycle() {
        let adj = vec![vec![1], vec![2], vec![0]];
        let sccs = tarjan_scc(3, &adj);
        assert_eq!(sccs.len(), 1);
        assert_eq!(sccs[0].len(), 3);
    }

    #[test]
    fn newell_orders_back_before_front() {
        let back = NewellTri::new(
            [
                DVec3::new(-1.0, -1.0, -10.0),
                DVec3::new(1.0, -1.0, -10.0),
                DVec3::new(0.0, 1.0, -10.0),
            ],
            [
                DVec2::new(0.0, 0.0),
                DVec2::new(100.0, 0.0),
                DVec2::new(50.0, 100.0),
            ],
            0,
        );
        let front = NewellTri::new(
            [
                DVec3::new(-1.0, -1.0, -5.0),
                DVec3::new(1.0, -1.0, -5.0),
                DVec3::new(0.0, 1.0, -5.0),
            ],
            [
                DVec2::new(10.0, 10.0),
                DVec2::new(90.0, 10.0),
                DVec2::new(50.0, 90.0),
            ],
            1,
        );
        let order = sort_newell_scc(&[front, back]);
        assert_eq!(order, vec![1, 0]);
    }
}
