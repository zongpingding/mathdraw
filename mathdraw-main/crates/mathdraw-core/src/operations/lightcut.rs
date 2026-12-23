use std::collections::{BTreeMap, HashMap};

use glam::{DVec2, DVec3};

use crate::geometry::edge::{EdgeConstraint, EdgeKey, EdgeReconstruction, EdgeRecord, EdgeRole, EdgeTable};
use crate::geometry::topology::{undirected_edge, TopologyMap};
use crate::mesh::{MeshVertex, TriMesh3D};
use crate::split::{PlaneCutSpec, SplitError, SplitResult};
use crate::surface::{FaceSource, SurfaceInstance};
use crate::tolerance::WorldTolerance;

#[derive(Clone, Copy)]
struct CutSegment {
    topo_a: u32,
    topo_b: u32,
    pos_a: DVec3,
    pos_b: DVec3,
    col_a: Option<[f32; 3]>,
    col_b: Option<[f32; 3]>,
}

#[derive(Clone, Copy)]
struct CapVertex {
    topo: u32,
    pos: DVec3,
    col: Option<[f32; 3]>,
}

#[derive(Clone, Copy)]
struct ColoredVert {
    v: MeshVertex,
    c: Option<[f32; 3]>,
    topo: u32,
}

struct SplitHalf {
    mesh: TriMesh3D,
    topo: Vec<u32>,
}

impl SplitHalf {
    fn new(surfaces: Vec<std::sync::Arc<SurfaceInstance>>, has_colors: bool, has_sources: bool) -> Self {
        let mut mesh = TriMesh3D::new();
        mesh.surfaces = surfaces;
        if has_colors {
            mesh.vertex_colors = Some(Vec::new());
        }
        if has_sources {
            mesh.face_sources = Some(Vec::new());
        }
        Self { mesh, topo: Vec::new() }
    }

    fn push_tri(&mut self, v0: ColoredVert, v1: ColoredVert, v2: ColoredVert, prov: Option<FaceSource>) {
        if v0.topo == v1.topo || v1.topo == v2.topo || v2.topo == v0.topo {
            return;
        }
        let base = self.mesh.vertices.len();
        self.mesh.vertices.push(v0.v);
        self.mesh.vertices.push(v1.v);
        self.mesh.vertices.push(v2.v);
        self.topo.push(v0.topo);
        self.topo.push(v1.topo);
        self.topo.push(v2.topo);
        self.mesh.indices.push([base, base + 1, base + 2]);
        if let (Some(cols), Some(c0), Some(c1), Some(c2)) = (&mut self.mesh.vertex_colors, v0.c, v1.c, v2.c) {
            cols.push(c0);
            cols.push(c1);
            cols.push(c2);
        }
        if let (Some(provs), Some(fp)) = (&mut self.mesh.face_sources, prov) {
            provs.push(fp);
        }
    }

    fn finalize(mut self, seam_edges: &[(u32, u32)]) -> (TriMesh3D, HashMap<u32, u32>) {
        if self.topo.is_empty() {
            return (self.mesh, HashMap::new());
        }
        let mut remap: HashMap<u32, u32> = HashMap::new();
        let mut next = 0u32;
        for tid in &mut self.topo {
            let mapped = *remap.entry(*tid).or_insert_with(|| {
                let id = next;
                next += 1;
                id
            });
            *tid = mapped;
        }
        self.mesh.topology = TopologyMap::Indexed(self.topo);
        if !seam_edges.is_empty() {
            let mut table = EdgeTable::new();
            let role = EdgeRole::OpenBoundary;
            let constraint = EdgeConstraint::None;
            let rec = EdgeRecord { role, constraint, reconstruction: EdgeReconstruction::Discrete("lightcut_plane") };
            for &(a, b) in seam_edges {
                let (Some(&na), Some(&nb)) = (remap.get(&a), remap.get(&b)) else { continue };
                if na != nb {
                    table.insert(EdgeKey::new(na, nb), rec);
                }
            }
            if !table.is_empty() {
                self.mesh.edges = Some(table);
            }
        }
        (self.mesh, remap)
    }
}

struct EdgeSplitCache {
    next_topo: u32,
    entries: HashMap<(u32, u32), (u32, DVec3)>,
}

impl EdgeSplitCache {
    fn new(start_topo: u32) -> Self {
        Self { next_topo: start_topo, entries: HashMap::new() }
    }

    fn split_vertex(&mut self, a: ColoredVert, b: ColoredVert, da: f64, db: f64) -> ColoredVert {
        let key = undirected_edge(a.topo, b.topo);
        let (canonical_t, t_ab) = if a.topo <= b.topo {
            let t = (da / (da - db)).clamp(0.0, 1.0);
            (t, t)
        } else {
            let t_ba = (db / (db - da)).clamp(0.0, 1.0);
            (t_ba, 1.0 - t_ba)
        };
        let (topo, pos) = *self.entries.entry(key).or_insert_with(|| {
            let id = self.next_topo;
            self.next_topo += 1;
            let p =
                if a.topo <= b.topo { a.v.pos.lerp(b.v.pos, canonical_t) } else { b.v.pos.lerp(a.v.pos, canonical_t) };
            (id, p)
        });
        let normal = a.v.normal.lerp(b.v.normal, t_ab).normalize_or_zero();
        let uv = a.v.uv.lerp(b.v.uv, t_ab);
        let c = match (a.c, b.c) {
            (Some(ca), Some(cb)) => Some(lerp_rgb(ca, cb, t_ab)),
            _ => None,
        };
        ColoredVert { v: MeshVertex { pos, normal, uv }, c, topo }
    }
}

fn eval_plane(plane: [f64; 4], p: DVec3) -> f64 {
    plane[0] * p.x + plane[1] * p.y + plane[2] * p.z + plane[3]
}

fn lerp_rgb(a: [f32; 3], b: [f32; 3], t: f64) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * (t as f32), a[1] + (b[1] - a[1]) * (t as f32), a[2] + (b[2] - a[2]) * (t as f32)]
}

fn find_next_by_topo(remaining: &[CutSegment], curr_topo: u32) -> Option<(usize, bool)> {
    for (idx, seg) in remaining.iter().enumerate() {
        if seg.topo_a == curr_topo {
            return Some((idx, false));
        }
        if seg.topo_b == curr_topo {
            return Some((idx, true));
        }
    }
    None
}

fn chain_segments_into_loops(segments: &[CutSegment]) -> Vec<Vec<CapVertex>> {
    let mut remaining: Vec<CutSegment> = segments.iter().copied().filter(|s| s.topo_a != s.topo_b).collect();
    let mut loops = Vec::new();
    while let Some(first) = remaining.pop() {
        let start_topo = first.topo_a;
        let mut curr_topo = first.topo_b;
        let mut ring = vec![
            CapVertex { topo: first.topo_a, pos: first.pos_a, col: first.col_a },
            CapVertex { topo: first.topo_b, pos: first.pos_b, col: first.col_b },
        ];
        let mut closed = false;
        while let Some((idx, reversed)) = find_next_by_topo(&remaining, curr_topo) {
            let seg = remaining.swap_remove(idx);
            let (next_topo, next_pos, next_col) =
                if reversed { (seg.topo_a, seg.pos_a, seg.col_a) } else { (seg.topo_b, seg.pos_b, seg.col_b) };
            curr_topo = next_topo;
            if curr_topo == start_topo && ring.len() >= 3 {
                closed = true;
                break;
            }
            ring.push(CapVertex { topo: curr_topo, pos: next_pos, col: next_col });
        }
        if closed && ring.len() >= 3 {
            loops.push(ring);
        }
    }
    loops
}

fn ring_area_2d(pts: &[DVec2]) -> f64 {
    let n = pts.len();
    let mut sum = 0.0;
    for i in 0..n {
        let j = (i + 1) % n;
        sum += pts[i].x * pts[j].y - pts[j].x * pts[i].y;
    }
    0.5 * sum
}

fn point_in_ring_2d(pt: DVec2, ring: &[DVec2]) -> bool {
    let mut inside = false;
    let n = ring.len();
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        let cond = (a.y > pt.y) != (b.y > pt.y);
        if cond && pt.x < (b.x - a.x) * (pt.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
    }
    inside
}

fn push_oriented_ring(
    ring: &[CapVertex],
    want_ccw: bool,
    t1: DVec3,
    t2: DVec3,
    origin: DVec3,
    flat_2d: &mut Vec<f64>,
    all_verts: &mut Vec<CapVertex>,
) {
    let pts: Vec<DVec2> = ring
        .iter()
        .map(|v| {
            let rel = v.pos - origin;
            DVec2::new(rel.dot(t1), rel.dot(t2))
        })
        .collect();
    let is_ccw = ring_area_2d(&pts) >= 0.0;
    let reverse = is_ccw != want_ccw;
    for i in 0..ring.len() {
        let idx = if reverse { ring.len() - 1 - i } else { i };
        flat_2d.push(pts[idx].x);
        flat_2d.push(pts[idx].y);
        all_verts.push(ring[idx]);
    }
}

fn triangulate_cap_polygon(
    outer: &[CapVertex],
    holes: &[&[CapVertex]],
    t1: DVec3,
    t2: DVec3,
    origin: DVec3,
) -> Option<(Vec<CapVertex>, Vec<usize>)> {
    let mut flat_2d = Vec::new();
    let mut hole_indices = Vec::new();
    let mut all_verts = Vec::new();
    push_oriented_ring(outer, true, t1, t2, origin, &mut flat_2d, &mut all_verts);
    for hole in holes {
        hole_indices.push(all_verts.len());
        push_oriented_ring(hole, false, t1, t2, origin, &mut flat_2d, &mut all_verts);
    }
    let mut tri_indices = earcutr::earcut(&flat_2d, &hole_indices, 2).ok()?;
    regularize_ears(&flat_2d, &mut tri_indices)?;
    Some((all_verts, tri_indices))
}

#[allow(clippy::too_many_arguments)]
fn append_shared_cap(
    half: &mut SplitHalf,
    all_verts: &[CapVertex],
    tri_indices: &[usize],
    cap_normal: DVec3,
    flip_winding: bool,
    t1: DVec3,
    t2: DVec3,
    origin: DVec3,
    cap_prov: FaceSource,
) {
    let base = half.mesh.vertices.len();
    for &v in all_verts {
        let rel = v.pos - origin;
        half.mesh.vertices.push(MeshVertex {
            pos: v.pos,
            normal: cap_normal,
            uv: DVec2::new(rel.dot(t1), rel.dot(t2)),
        });
        half.topo.push(v.topo);
        if let Some(cols) = &mut half.mesh.vertex_colors {
            cols.push(v.col.unwrap_or([0.5, 0.5, 0.5]));
        }
    }
    for chunk in tri_indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (base + chunk[0], base + chunk[1], base + chunk[2]);
        if half.topo[i0] == half.topo[i1] || half.topo[i1] == half.topo[i2] || half.topo[i2] == half.topo[i0] {
            continue;
        }
        if flip_winding {
            half.mesh.indices.push([i0, i2, i1]);
        } else {
            half.mesh.indices.push([i0, i1, i2]);
        }
        if let Some(provs) = &mut half.mesh.face_sources {
            provs.push(cap_prov);
        }
    }
}

fn split_triangle_by_plane(
    v: [ColoredVert; 3],
    plane: [f64; 4],
    eps: f64,
    prov: Option<FaceSource>,
    cache: &mut EdgeSplitCache,
    lower: &mut SplitHalf,
    upper: &mut SplitHalf,
) {
    let d = [eval_plane(plane, v[0].v.pos), eval_plane(plane, v[1].v.pos), eval_plane(plane, v[2].v.pos)];
    let pos_mask = [d[0] > eps, d[1] > eps, d[2] > eps];
    let neg_mask = [d[0] < -eps, d[1] < -eps, d[2] < -eps];
    let pos_cnt = pos_mask.iter().filter(|&&b| b).count();
    let neg_cnt = neg_mask.iter().filter(|&&b| b).count();

    if neg_cnt == 0 && pos_cnt == 0 {
        let n = (v[1].v.pos - v[0].v.pos).cross(v[2].v.pos - v[0].v.pos);
        let target = if n.dot(DVec3::new(plane[0], plane[1], plane[2])) < 0.0 { upper } else { lower };
        target.push_tri(v[0], v[1], v[2], prov);
        return;
    }
    if pos_cnt == 0 {
        lower.push_tri(v[0], v[1], v[2], prov);
        return;
    }
    if neg_cnt == 0 {
        upper.push_tri(v[0], v[1], v[2], prov);
        return;
    }
    if pos_cnt == 1 && neg_cnt == 1 {
        let p_idx = pos_mask.iter().position(|&b| b).unwrap();
        let n_idx = neg_mask.iter().position(|&b| b).unwrap();
        let z_idx = 3 - p_idx - n_idx;
        let p_mid = cache.split_vertex(v[p_idx], v[n_idx], d[p_idx], d[n_idx]);
        if (p_idx + 1) % 3 == n_idx {
            upper.push_tri(v[p_idx], p_mid, v[z_idx], prov);
            lower.push_tri(p_mid, v[n_idx], v[z_idx], prov);
        } else {
            upper.push_tri(v[p_idx], v[z_idx], p_mid, prov);
            lower.push_tri(p_mid, v[z_idx], v[n_idx], prov);
        }
        return;
    }
    let (lone_is_upper, a) = if pos_cnt == 1 {
        (true, pos_mask.iter().position(|&b| b).unwrap())
    } else {
        (false, neg_mask.iter().position(|&b| b).unwrap())
    };
    let (b, c) = ((a + 1) % 3, (a + 2) % 3);
    let p_ab = cache.split_vertex(v[a], v[b], d[a], d[b]);
    let p_ac = cache.split_vertex(v[a], v[c], d[a], d[c]);
    if lone_is_upper {
        upper.push_tri(v[a], p_ab, p_ac, prov);
        lower.push_tri(p_ab, v[b], v[c], prov);
        lower.push_tri(p_ab, v[c], p_ac, prov);
    } else {
        lower.push_tri(v[a], p_ab, p_ac, prov);
        upper.push_tri(p_ab, v[b], v[c], prov);
        upper.push_tri(p_ab, v[c], p_ac, prov);
    }
}

fn cap_cut_meshes(
    lower: &mut SplitHalf,
    upper: &mut SplitHalf,
    plane: [f64; 4],
    cut_segments: &[CutSegment],
    shared_plane: std::sync::Arc<SurfaceInstance>,
) -> Option<(u32, u32)> {
    let n_plane = DVec3::new(plane[0], plane[1], plane[2]).normalize_or_zero();
    if cut_segments.is_empty() || n_plane.length_squared() <= 0.5 {
        return None;
    }
    let helper = if n_plane.z.abs() < 0.9 { DVec3::Z } else { DVec3::X };
    let t1 = n_plane.cross(helper).normalize();
    let t2 = n_plane.cross(t1).normalize();
    let origin = cut_segments[0].pos_a;
    let loops = chain_segments_into_loops(cut_segments);
    if loops.is_empty() || loops.iter().map(Vec::len).sum::<usize>() != cut_segments.len() {
        return None;
    }
    let rings_2d: Vec<Vec<DVec2>> = loops
        .iter()
        .map(|r| {
            r.iter()
                .map(|v| {
                    let rel = v.pos - origin;
                    DVec2::new(rel.dot(t1), rel.dot(t2))
                })
                .collect()
        })
        .collect();
    let areas: Vec<f64> = rings_2d.iter().map(|r| ring_area_2d(r).abs()).collect();
    let mut parent: Vec<Option<usize>> = vec![None; loops.len()];
    let mut depth: Vec<usize> = vec![0; loops.len()];
    for i in 0..loops.len() {
        let probe = rings_2d[i][0];
        let mut best_p: Option<(usize, f64)> = None;
        for j in 0..loops.len() {
            if i == j || areas[j] <= areas[i] || !point_in_ring_2d(probe, &rings_2d[j]) {
                continue;
            }
            depth[i] += 1;
            if best_p.is_none_or(|(_, a)| areas[j] < a) {
                best_p = Some((j, areas[j]));
            }
        }
        parent[i] = best_p.map(|(j, _)| j);
    }

    let l_idx = lower.mesh.add_surface(shared_plane.clone());
    let u_idx = upper.mesh.add_surface(shared_plane);
    let lower_cap = FaceSource { surface: l_idx, flipped: false };
    let upper_cap = FaceSource { surface: u_idx, flipped: true };
    for i in 0..loops.len() {
        if !depth[i].is_multiple_of(2) {
            continue;
        }
        let holes: Vec<&[CapVertex]> = (0..loops.len())
            .filter(|&j| parent[j] == Some(i) && depth[j] == depth[i] + 1)
            .map(|j| loops[j].as_slice())
            .collect();
        let (all_verts, tri_indices) = triangulate_cap_polygon(&loops[i], &holes, t1, t2, origin)?;
        if tri_indices.len() != 3 * (all_verts.len() + 2 * holes.len() - 2) {
            return None;
        }
        append_shared_cap(lower, &all_verts, &tri_indices, n_plane, false, t1, t2, origin, lower_cap);
        append_shared_cap(upper, &all_verts, &tri_indices, -n_plane, true, t1, t2, origin, upper_cap);
    }
    Some((l_idx, u_idx))
}

/// Open boundary edges lying on the cutting plane, keyed purely by topological edge identity.
fn open_edges(half: &SplitHalf, p: [f64; 4], eps: f64) -> Result<CutEdges, SplitError> {
    let mut directed = std::collections::HashSet::new();
    let mut edges = BTreeMap::new();
    let color = |i: usize| half.mesh.vertex_colors.as_ref().and_then(|cs| cs.get(i).copied());
    for &[a, b, c] in &half.mesh.indices {
        for (i, j) in [(a, b), (b, c), (c, a)] {
            let (u, v) = (half.mesh.vertices[i].pos, half.mesh.vertices[j].pos);
            if eval_plane(p, u).abs() > eps || eval_plane(p, v).abs() > eps {
                continue;
            }
            let (ta, tb) = (half.topo[i], half.topo[j]);
            if ta == tb {
                continue;
            }
            if !directed.insert((ta, tb)) {
                return Err(SplitError::new("INTERFACE_MISMATCH", "LightCut: duplicate directed edge"));
            }
            let k = undirected_edge(ta, tb);
            if edges.remove(&k).is_none() {
                edges.insert(
                    k,
                    CutSegment { topo_a: ta, topo_b: tb, pos_a: u, pos_b: v, col_a: color(i), col_b: color(j) },
                );
            }
        }
    }
    Ok(edges)
}

type CutEdges = BTreeMap<(u32, u32), CutSegment>;

fn check_coverage(a: &CutEdges, b: &CutEdges, first_cut_id: u32) -> Result<(), SplitError> {
    for (key, edge) in a {
        match b.get(key) {
            Some(other)
                if edge.topo_a == other.topo_b
                    && edge.topo_b == other.topo_a
                    && edge.pos_a == other.pos_b
                    && edge.pos_b == other.pos_a => {}
            // Existing open boundaries can lie entirely in the cutting plane.
            None if key.1 < first_cut_id => (),
            _ => return Err(SplitError::new("INTERFACE_MISMATCH", "LightCut: unmatched or misoriented cut edge")),
        }
    }
    Ok(())
}

/// LightCut: topological plane splitter with shared edge-split cache, earcutr capping, and attribute preservation.
pub(crate) fn cut_by_plane(mesh: &TriMesh3D, plane: [f64; 4], opts: PlaneCutSpec) -> Result<SplitResult, SplitError> {
    let tol = WorldTolerance::for_mesh(mesh);
    let eps = opts
        .plane_eps
        .max(0.0)
        .min(tol.position_eps * WorldTolerance::LIGHTCUT_MAX_RATIO)
        .max(tol.position_eps * WorldTolerance::LIGHTCUT_MIN_RATIO);
    let (lo, hi) = mesh
        .vertices
        .iter()
        .map(|v| eval_plane(plane, v.pos))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), d| (a.min(d), b.max(d)));
    if hi <= eps {
        return Ok(SplitResult { negative: mesh.clone(), positive: TriMesh3D::new() });
    }
    if lo >= -eps {
        return Ok(SplitResult { negative: TriMesh3D::new(), positive: mesh.clone() });
    }
    let src_provs = mesh.face_sources.as_ref().filter(|p| p.len() == mesh.indices.len());
    let mut lower = SplitHalf::new(
        mesh.surfaces.iter().map(|s| s.with_clip_plane(plane.map(|x| -x))).collect(),
        mesh.vertex_colors.is_some(),
        true,
    );
    let mut upper = SplitHalf::new(
        mesh.surfaces.iter().map(|s| s.with_clip_plane(plane)).collect(),
        mesh.vertex_colors.is_some(),
        true,
    );
    let discrete = src_provs.is_none().then(|| {
        let surface = SurfaceInstance::discrete();
        let index = lower.mesh.add_surface(surface.clone());
        upper.mesh.add_surface(surface);
        FaceSource { surface: index, flipped: false }
    });
    let start_topo = mesh.topology.topo_count(mesh.vertices.len()) as u32;
    let mut cache = EdgeSplitCache::new(start_topo);

    for (tri_idx, &[i0, i1, i2]) in mesh.indices.iter().enumerate() {
        let c = |idx: usize| mesh.vertex_colors.as_ref().and_then(|v| v.get(idx).copied());
        let tri = [
            ColoredVert { v: mesh.vertices[i0], c: c(i0), topo: mesh.topology_id(i0) },
            ColoredVert { v: mesh.vertices[i1], c: c(i1), topo: mesh.topology_id(i1) },
            ColoredVert { v: mesh.vertices[i2], c: c(i2), topo: mesh.topology_id(i2) },
        ];
        split_triangle_by_plane(
            tri,
            plane,
            eps,
            src_provs.map(|p| p[tri_idx]).or(discrete),
            &mut cache,
            &mut lower,
            &mut upper,
        );
    }

    let mut edges = open_edges(&lower, plane, eps)?;
    let other = open_edges(&upper, plane, eps)?;
    check_coverage(&edges, &other, start_topo)?;
    check_coverage(&other, &edges, start_topo)?;
    edges.retain(|k, _| other.contains_key(k));
    let seam_pairs: Vec<(u32, u32)> = edges.keys().copied().collect();
    let plane_surf = SurfaceInstance::plane(DVec3::new(plane[0], plane[1], plane[2]), plane[3]);
    let mut segments: Vec<_> = edges.into_values().collect();
    let (mut negative, neg_map) = lower.finalize(&seam_pairs);
    let (mut positive, pos_map) = upper.finalize(&seam_pairs);
    inherit_edges(mesh, &mut negative, &neg_map, &cache);
    inherit_edges(mesh, &mut positive, &pos_map, &cache);
    if segments.is_empty() {
        return Ok(SplitResult { negative, positive });
    }
    let mapped_pairs: Vec<_> =
        seam_pairs.iter().map(|&(a, b)| ((neg_map[&a], neg_map[&b]), (pos_map[&a], pos_map[&b]))).collect();
    crate::operations::boundary::reproject_lightcut_pair(&mut negative, &mut positive, &mapped_pairs, &plane_surf);

    if !opts.cut_cap {
        negative.add_surface(plane_surf.clone());
        positive.add_surface(plane_surf);
        return Ok(SplitResult { negative, positive });
    }
    let mut lower = decoded(negative, &neg_map);
    let mut upper = decoded(positive, &pos_map);
    let coords: HashMap<_, _> = lower.topo.iter().copied().zip(lower.mesh.vertices.iter().map(|v| v.pos)).collect();
    for seg in &mut segments {
        seg.pos_a = coords[&seg.topo_a];
        seg.pos_b = coords[&seg.topo_b];
    }
    let counts = [lower.mesh.indices.len(), upper.mesh.indices.len()];
    let interface_id = plane_surf.support_id.0;
    cap_cut_meshes(&mut lower, &mut upper, plane, &segments, plane_surf)
        .ok_or_else(|| SplitError::new("CAP_FAILED", "LightCut: incomplete boundary or triangulation"))?;
    let negative = finish_cap(lower, &neg_map, counts[0], interface_id)?;
    let positive = finish_cap(upper, &pos_map, counts[1], interface_id)?;
    Ok(SplitResult { negative, positive })
}

fn inherit_edges(src: &TriMesh3D, dst: &mut TriMesh3D, ids: &HashMap<u32, u32>, cache: &EdgeSplitCache) {
    let mut originals = HashMap::new();
    for (t, f) in src.indices.iter().enumerate() {
        for k in 0..3 {
            let edge = EdgeKey::new(src.topology_id(f[k]), src.topology_id(f[(k + 1) % 3]));
            let grid = src.grid_edges.as_ref().is_some_and(|m| m[t] & (1 << k) != 0);
            let record = src.edges.as_ref().and_then(|t| t.get(edge)).copied();
            if !grid && record.is_none() {
                continue;
            }
            let cut = cache.entries.get(&(edge.0, edge.1)).map(|v| v.0);
            let (Some(&a), Some(&b)) =
                (ids.get(&edge.0).or_else(|| ids.get(&cut?)), ids.get(&edge.1).or_else(|| ids.get(&cut?)))
            else {
                continue;
            };
            originals.insert(EdgeKey::new(a, b), (grid, record, cut.is_some()));
        }
    }
    let mut masks = vec![0; dst.indices.len()];
    for (t, f) in dst.indices.iter().enumerate() {
        for k in 0..3 {
            let key = EdgeKey::new(dst.topology_id(f[k]), dst.topology_id(f[(k + 1) % 3]));
            let Some(&(grid, record, cut)) = originals.get(&key) else { continue };
            masks[t] |= u8::from(grid) << k;
            let Some(mut rec) = record else { continue };
            if cut && rec.reconstruction == EdgeReconstruction::Verified {
                rec.reconstruction = EdgeReconstruction::Locked("retained_subinterval");
            }
            dst.edges.get_or_insert_with(EdgeTable::new).records.entry(key).or_insert(rec);
        }
    }
    dst.grid_edges = src.grid_edges.as_ref().map(|_| masks);
}

// Preserve dense IDs and edge semantics while adding a single shared triangulation.
fn decoded(mut mesh: TriMesh3D, ids: &HashMap<u32, u32>) -> SplitHalf {
    let mut inverse = vec![0; ids.len()];
    for (&old, &dense) in ids {
        inverse[dense as usize] = old;
    }
    let topo = (0..mesh.vertices.len()).map(|i| inverse[mesh.topology_id(i) as usize]).collect();
    mesh.topology = TopologyMap::Identity;
    SplitHalf { mesh, topo }
}

fn finish_cap(
    half: SplitHalf,
    ids: &HashMap<u32, u32>,
    start: usize,
    interface_id: u64,
) -> Result<TriMesh3D, SplitError> {
    let SplitHalf { mut mesh, topo } = half;
    let dense: Vec<_> = topo.into_iter().map(|id| ids[&id]).collect();
    mesh.topology = TopologyMap::Indexed(dense);
    if let Some(table) = &mut mesh.edges {
        for rec in table.records.values_mut() {
            if rec.role == EdgeRole::OpenBoundary
                && matches!(rec.constraint, EdgeConstraint::SurfacePair { interface_id: Some(id), .. } if id == interface_id)
            {
                rec.role = EdgeRole::Intersection;
            }
        }
    }
    if let Some(masks) = &mut mesh.grid_edges {
        masks.resize(mesh.indices.len(), 0);
    }
    let coords =
        crate::geometry::topology::topo_positions(&mesh).map_err(|e| SplitError::new("CAP_FAILED", e.to_string()))?;
    let faces: Vec<_> = mesh.indices.iter().map(|f| f.map(|v| mesh.topology_id(v) as usize)).collect();
    if !super::contact::clear_cap(&coords, &faces, start) {
        return Err(SplitError::new("CAP_FAILED", "cap intersects another face"));
    }
    Ok(mesh)
}

// Earcut may isolate a nearly collinear boundary sample. Exchange its interior
// diagonal, retaining the complete ring rather than dropping a topology point.
fn regularize_ears(xy: &[f64], indices: &mut [usize]) -> Option<()> {
    let p = |i: usize| DVec2::new(xy[2 * i], xy[2 * i + 1]);
    let positive = |[a, b, c]: [usize; 3]| {
        let (u, v) = (p(b) - p(a), p(c) - p(a));
        u.perp_dot(v) > crate::tolerance::region2::RING_DOUBLE_AREA_REL_MIN * u.length().max(v.length()).powi(2)
    };
    let (tris, _) = indices.as_chunks_mut::<3>();
    for _ in 0..tris.len() {
        let Some(t) = tris.iter().position(|&f| !positive(f)) else { return Some(()) };
        let [a, b, c] = long_edge(tris[t], p);
        let (j, d) = tris.iter().enumerate().find_map(|(j, f)| {
            let k = (0..3).find(|&i| f[i] == b && f[(i + 1) % 3] == a)?;
            Some((j, f[(k + 2) % 3]))
        })?;
        if !positive([c, a, d]) || !positive([d, b, c]) {
            return None;
        }
        tris[t] = [c, a, d];
        tris[j] = [d, b, c];
    }
    tris.iter().all(|&f| positive(f)).then_some(())
}

fn long_edge(f: [usize; 3], point: impl Fn(usize) -> DVec2) -> [usize; 3] {
    let len = |i: usize| point(f[i]).distance_squared(point(f[(i + 1) % 3]));
    let i = (0..3).max_by(|&i, &j| len(i).total_cmp(&len(j))).unwrap();
    [f[i], f[(i + 1) % 3], f[(i + 2) % 3]]
}

#[test]
fn missing_or_misoriented_cut_edge_rejects_the_interface() {
    let segment = CutSegment { topo_a: 1, topo_b: 3, pos_a: DVec3::X, pos_b: DVec3::Y, col_a: None, col_b: None };
    let one = CutEdges::from([((1, 3), segment)]);
    assert!(check_coverage(&one, &one, 3).is_err());
    assert!(check_coverage(&one, &CutEdges::new(), 3).is_err());
    assert!(check_coverage(&one, &CutEdges::new(), 4).is_ok());
}
