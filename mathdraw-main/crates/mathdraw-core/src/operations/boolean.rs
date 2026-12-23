use std::collections::{HashMap, HashSet};

use glam::{DVec2, DVec3};
use manifold_rust::linalg::Vec3 as MVec3;
use manifold_rust::manifold::Manifold;
use manifold_rust::types::{Box as MBox, Error as MError, MeshGL64};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

use std::sync::Arc;

use crate::mesh::{MeshVertex, TriMesh3D};
use crate::split::{ImplicitCutSpec, SplitError, SplitResult};
use crate::surface::{FaceSource, SurfaceId, SurfaceInstance};
use crate::types::GeometrySolver;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BoolOp {
    Union,
    Intersect,
    Difference,
}

fn weld_vertices(mesh: &TriMesh3D) -> (Vec<DVec3>, Vec<[usize; 3]>, Vec<usize>, Vec<usize>) {
    let mut sources = Vec::new();
    let mut positions: Vec<DVec3> = Vec::new();
    let mut remap = Vec::with_capacity(mesh.vertices.len());
    let mut map: HashMap<u32, usize> = HashMap::new();

    for (i, v) in mesh.vertices.iter().enumerate() {
        let tid = mesh.topology_id(i);
        let idx = *map.entry(tid).or_insert_with(|| {
            let id = positions.len();
            positions.push(v.pos);
            sources.push(i);
            id
        });
        remap.push(idx);
    }

    let mut tris = Vec::with_capacity(mesh.indices.len());
    let mut tri_sources = Vec::with_capacity(mesh.indices.len());
    for (t_idx, &[i0, i1, i2]) in mesh.indices.iter().enumerate() {
        let (a, b, c) = (remap[i0], remap[i1], remap[i2]);
        if a != b && b != c && c != a {
            tris.push([a, b, c]);
            tri_sources.push(t_idx);
        }
    }
    (positions, tris, sources, tri_sources)
}

/// Require consistently oriented twin half-edges and one incident fan per welded vertex.
pub fn is_watertight_mesh(mesh: &TriMesh3D) -> bool {
    mesh.validate().is_ok_and(|count| closed_links(mesh, count))
}

// At v, an oriented triangle (v,a,b) contributes the directed link a -> b.
// One cycle using every arc exactly once also proves twin-edge orientation.
// Dense IDs allow one scratch successor array reused across all fans.
pub(super) fn closed_links(mesh: &TriMesh3D, count: usize) -> bool {
    if mesh.indices.len() < 4 {
        return false;
    }
    let mut heads = vec![usize::MAX; count];
    let mut links = Vec::with_capacity(3 * mesh.indices.len());
    for face in &mesh.indices {
        let [a, b, c] = face.map(|i| mesh.topology_id(i) as usize);
        for (v, u, w) in [(a, b, c), (b, c, a), (c, a, b)] {
            let next = std::mem::replace(&mut heads[v], links.len());
            links.push((u, w, next));
        }
    }
    let mut successor = vec![usize::MAX; count];
    for mut index in heads.into_iter().filter(|&i| i != usize::MAX) {
        let start = links[index].0;
        let mut degree = 0;
        while index != usize::MAX {
            let (u, w, next) = links[index];
            if successor[u] != usize::MAX {
                return false;
            }
            successor[u] = w;
            degree += 1;
            index = next;
        }
        let mut v = start;
        for _ in 0..degree {
            v = std::mem::replace(&mut successor[v], usize::MAX);
            if v == usize::MAX {
                return false;
            }
        }
        if degree < 3 || v != start {
            return false;
        }
    }
    true
}

fn build_colored_gl_verts(
    mesh: &TriMesh3D,
    colors: &[[f32; 3]],
    tri_sources: &[usize],
) -> (Vec<f64>, Vec<u64>, Vec<u64>, Vec<u64>) {
    let mut vert_props = Vec::with_capacity(mesh.vertices.len() * 6);
    let mut first_for_topo: HashMap<u32, u64> = HashMap::new();
    let mut merge_from = Vec::new();
    let mut merge_to = Vec::new();
    for (vi, (v, c)) in mesh.vertices.iter().zip(colors.iter()).enumerate() {
        vert_props.extend(v.pos.to_array());
        vert_props.extend(c.map(f64::from));
        let tid = mesh.topology_id(vi);
        if let Some(&canon) = first_for_topo.get(&tid) {
            merge_from.push(vi as u64);
            merge_to.push(canon);
        } else {
            first_for_topo.insert(tid, vi as u64);
        }
    }
    let mut tri_verts = Vec::with_capacity(tri_sources.len() * 3);
    for &fi in tri_sources {
        let [a, b, c] = mesh.indices[fi];
        tri_verts.extend([a as u64, b as u64, c as u64]);
    }
    (vert_props, tri_verts, merge_from, merge_to)
}

fn build_manifold_from_welded(
    mesh: &TriMesh3D,
    positions: Vec<DVec3>,
    tris: Vec<[usize; 3]>,
    sources: Vec<usize>,
    tri_sources: Vec<usize>,
) -> Result<(Manifold, u32), String> {
    let colors =
        mesh.vertex_colors.as_ref().filter(|c| c.len() == mesh.vertices.len() && sources.len() == positions.len());
    let (stride, vert_properties, tri_verts, merge_from_vert, merge_to_vert) =
        if let Some(cols) = colors.filter(|_| tris.len() == mesh.indices.len()) {
            let (vp, tv, mf, mt) = build_colored_gl_verts(mesh, cols, &tri_sources);
            (6usize, vp, tv, mf, mt)
        } else {
            let stride = if colors.is_some() { 6 } else { 3 };
            let mut vp = Vec::with_capacity(positions.len() * stride);
            for (idx, p) in positions.into_iter().enumerate() {
                vp.extend(p.to_array());
                if let Some(c) = colors {
                    vp.extend(c[sources[idx]].map(f64::from));
                }
            }
            let mut tv = Vec::with_capacity(tris.len() * 3);
            for &[a, b, c] in &tris {
                tv.extend([a as u64, b as u64, c as u64]);
            }
            (stride, vp, tv, Vec::new(), Vec::new())
        };
    let orig_id = Manifold::reserve_ids(1);
    let run_index = vec![0, tri_verts.len() as u64];
    let run_original_id = vec![orig_id];
    let face_id = match mesh.face_sources.as_ref().filter(|p| p.len() == mesh.indices.len()) {
        Some(provs) => tri_sources
            .into_iter()
            .map(|i| mesh.surfaces.get(provs[i].surface as usize).map_or(0u64, |s| s.id.0))
            .collect(),
        None => Vec::new(),
    };
    let gl = MeshGL64 {
        num_prop: stride as _,
        vert_properties,
        tri_verts,
        merge_from_vert,
        merge_to_vert,
        run_index,
        run_original_id,
        face_id,
        ..MeshGL64::default()
    };
    let m = Manifold::from_mesh_gl64_robust(&gl);
    if m.status() != MError::NoError {
        return Err(format!("Manifold rejected input mesh: {:?}", m.status()));
    }
    Ok((m, orig_id))
}

fn to_manifold(mesh: &TriMesh3D) -> Result<(Manifold, u32), String> {
    let (positions, tris, sources, tri_sources) = weld_vertices(mesh);
    build_manifold_from_welded(mesh, positions, tris, sources, tri_sources)
}

type ManifoldSolid = (Manifold, u32);

fn to_manifold_pair(a: &TriMesh3D, b: &TriMesh3D) -> Result<(ManifoldSolid, ManifoldSolid), String> {
    let (mut pa, mut ta, sa, mut tsa) = weld_vertices(a);
    let (mut pb, mut tb, sb, mut tsb) = weld_vertices(b);
    if a.vertex_colors.is_none() {
        crate::operations::subdivision::presubdivide_overlapping_edges(&mut pa, &mut ta, &mut tsa, &pb, &tb);
    }
    if b.vertex_colors.is_none() {
        crate::operations::subdivision::presubdivide_overlapping_edges(&mut pb, &mut tb, &mut tsb, &pa, &ta);
    }
    let ma = build_manifold_from_welded(a, pa, ta, sa, tsa)?;
    let mb = build_manifold_from_welded(b, pb, tb, sb, tsb)?;
    Ok((ma, mb))
}

fn triangle_original_ids(gl: &MeshGL64) -> Result<Vec<u32>, String> {
    let n_tri = gl.num_tri();
    if n_tri == 0 {
        return Ok(Vec::new());
    }
    if !gl.face_id.is_empty() && gl.face_id.len() != n_tri {
        return Err(format!("Manifold face_id length {} != tri count {}", gl.face_id.len(), n_tri));
    }
    if gl.run_index.first() != Some(&0) {
        return Err("Manifold run_index does not cover all faces".into());
    }
    if !gl.run_index.is_empty() {
        if gl.run_original_id.len() + 1 != gl.run_index.len() {
            return Err("Manifold run_index/run_original_id length mismatch".to_string());
        }
        if gl.run_index.windows(2).any(|w| w[0] > w[1] || w[0] % 3 != 0)
            || *gl.run_index.last().unwrap() as usize != n_tri * 3
        {
            return Err("Manifold run_index is non-monotonic or misaligned".to_string());
        }
    }
    let mut out = vec![0u32; n_tri];
    for (run_idx, &orig_id) in gl.run_original_id.iter().enumerate() {
        let start = (gl.run_index[run_idx] / 3) as usize;
        let end = (gl.run_index[run_idx + 1] / 3) as usize;
        for slot in &mut out[start..end] {
            *slot = orig_id;
        }
    }
    Ok(out)
}

type SmoothCluster = (u64, bool, Option<[f32; 3]>, DVec3, DVec3, Option<Arc<SurfaceInstance>>);

fn colors_match(a: Option<[f32; 3]>, b: Option<[f32; 3]>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => {
            let e = crate::tolerance::seam::COLOR_SEAM_EPS;
            (x[0] - y[0]).abs() <= e && (x[1] - y[1]).abs() <= e && (x[2] - y[2]).abs() <= e
        }
        (None, None) => true,
        _ => false,
    }
}

fn support_normal(surface: &SurfaceInstance, p: DVec3) -> Option<DVec3> {
    if matches!(surface.geometry.as_ref(), crate::surface::SurfaceGeometry::SampledGrid(_)) {
        let uv = surface.curve_uv(p, None).ok()?;
        return surface.eval_uv(uv.x, uv.y)?.1.try_normalize();
    }
    surface.eval_implicit_world(p).map(|ev| ev.grad_world)
}

fn assign_smooth_cluster(
    clusters: &mut Vec<SmoothCluster>,
    surf: &Arc<SurfaceInstance>,
    flipped: bool,
    color: Option<[f32; 3]>,
    fnrm: DVec3,
    area_n: DVec3,
    cos_thresh: f64,
) -> usize {
    let surf_id = surf.id.0;
    let smooth_support = surf.kind() == crate::surface::SurfaceKind::SmoothCurved;
    for (idx, (c_sid, c_flip, c_col, ref_n, sum_n, _)) in clusters.iter_mut().enumerate() {
        if *c_sid == surf_id
            && *c_flip == flipped
            && colors_match(*c_col, color)
            && ((smooth_support && surf.has_implicit_eval()) || ref_n.dot(fnrm) >= cos_thresh)
        {
            *sum_n += area_n;
            return idx;
        }
    }
    let idx = clusters.len();
    clusters.push((surf_id, flipped, color, fnrm, area_n, smooth_support.then(|| Arc::clone(surf))));
    idx
}

fn walk_patch_component(
    start: usize,
    raw: &crate::operations::boundary::RawManifoldMesh,
    valid: &[(usize, [usize; 3], DVec3)],
    adj: &[Vec<usize>],
    visited: &mut [bool],
) -> (Vec<usize>, f64) {
    visited[start] = true;
    let mut stack = vec![start];
    let mut comp = Vec::new();
    let mut vote = 0.0_f64;
    while let Some(cur) = stack.pop() {
        comp.push(cur);
        let (t, [a, b, c], area_n) = valid[cur];
        let centroid = (raw.positions[a] + raw.positions[b] + raw.positions[c]) * (1.0 / 3.0);
        vote += support_normal(&raw.tri_surfaces[t], centroid).map_or(0.0, |normal| area_n.dot(normal));
        for &nb in &adj[cur] {
            if !visited[nb] {
                visited[nb] = true;
                stack.push(nb);
            }
        }
    }
    (comp, vote)
}

/// Computes per-connected-patch orientation (`flipped`) relative to each support's normal field.
fn compute_patch_flips(
    raw: &crate::operations::boundary::RawManifoldMesh,
    valid: &[(usize, [usize; 3], DVec3)],
) -> Vec<Option<bool>> {
    let n = valid.len();
    let mut edge_to_tris: HashMap<(u64, usize, usize), Vec<usize>> = HashMap::new();
    for (idx, &(t, [a, b, c], _)) in valid.iter().enumerate() {
        let sid = raw.tri_surfaces[t].id.0;
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let key = if u < v { (sid, u, v) } else { (sid, v, u) };
            edge_to_tris.entry(key).or_default().push(idx);
        }
    }
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for group in edge_to_tris.values() {
        for i in 0..group.len() {
            for j in (i + 1)..group.len() {
                adj[group[i]].push(group[j]);
                adj[group[j]].push(group[i]);
            }
        }
    }
    let mut visited = vec![false; n];
    let mut flipped = vec![None; n];
    for start in 0..n {
        if visited[start] {
            continue;
        }
        let (comp, vote) = walk_patch_component(start, raw, valid, &adj, &mut visited);
        let is_flipped = (vote.is_finite() && vote != 0.).then_some(vote < 0.0);
        for cur in comp {
            flipped[cur] = is_flipped;
        }
    }
    flipped
}

type SurfaceOrigEntry = (u32, HashMap<u64, Arc<SurfaceInstance>>, Arc<SurfaceInstance>);

struct SurfaceSourceMap<'a> {
    inputs: Vec<(u32, &'a TriMesh3D)>,
    by_orig: Vec<SurfaceOrigEntry>,
    unmatched: Arc<SurfaceInstance>,
}

impl SurfaceSourceMap<'_> {
    fn from_mesh(orig_id: u32, mesh: &TriMesh3D, fallback: Arc<SurfaceInstance>) -> SurfaceOrigEntry {
        let map = mesh.surfaces.iter().map(|s| (s.id.0, s.with_nonplanar_cut())).collect();
        (orig_id, map, fallback)
    }

    fn resolve(&self, orig_id: u32, face_id: Option<u64>) -> Arc<SurfaceInstance> {
        let Some((_, map, fallback)) = self.by_orig.iter().find(|(oid, _, _)| *oid == orig_id) else {
            return Arc::clone(&self.unmatched);
        };
        face_id.and_then(|fid| map.get(&fid)).cloned().unwrap_or_else(|| Arc::clone(fallback))
    }
}

fn resolve_manifold_topology(gl: &MeshGL64) -> Result<(Vec<usize>, Vec<DVec3>), String> {
    let n_verts = gl.num_vert();
    let stride = gl.num_prop.max(3) as usize;
    if gl.merge_from_vert.len() != gl.merge_to_vert.len() {
        return Err("Manifold merge_from_vert/merge_to_vert length mismatch".to_string());
    }
    let mut parent: Vec<usize> = (0..n_verts).collect();
    for (&from, &to) in gl.merge_from_vert.iter().zip(gl.merge_to_vert.iter()) {
        let (f, t) = (from as usize, to as usize);
        if f >= n_verts || t >= n_verts {
            return Err("Manifold merge index out of bounds".to_string());
        }
        parent[f] = t;
    }
    let mut dense = vec![usize::MAX; n_verts];
    let mut positions = Vec::new();
    for i in 0..n_verts {
        let mut root = i;
        for _ in 0..n_verts {
            if parent[root] == root {
                break;
            }
            root = parent[root];
        }
        if parent[root] != root {
            return Err("cyclic manifold merge mapping".into());
        }
        if dense[root] == usize::MAX {
            dense[root] = positions.len();
            let b = root * stride;
            positions.push(DVec3::new(gl.vert_properties[b], gl.vert_properties[b + 1], gl.vert_properties[b + 2]));
        }
        dense[i] = dense[root];
    }
    Ok((dense, positions))
}

fn extract_raw_manifold(
    m: &Manifold,
    sources: &SurfaceSourceMap,
) -> Result<crate::operations::boundary::RawManifoldMesh, String> {
    let gl = m.get_mesh_gl64(-1);
    let n_verts = gl.num_vert();
    let stride = gl.num_prop.max(3) as usize;
    let orig_ids = triangle_original_ids(&gl)?;
    let (vert_to_topo, positions) = resolve_manifold_topology(&gl)?;
    let n_tri = orig_ids.len();
    let mut tri_verts = Vec::with_capacity(n_tri * 3);
    let mut tri_corner_colors = (stride >= 6).then(|| Vec::with_capacity(n_tri));
    for t in 0..n_tri {
        let raw_idx =
            [gl.tri_verts[t * 3] as usize, gl.tri_verts[t * 3 + 1] as usize, gl.tri_verts[t * 3 + 2] as usize];
        if raw_idx.iter().any(|&v| v >= n_verts) {
            return Err(format!("Manifold triangle {t} vertex index out of bounds"));
        }
        tri_verts.extend(raw_idx.map(|v| vert_to_topo[v] as u64));
        if let Some(cols) = &mut tri_corner_colors {
            cols.push(raw_idx.map(|v| [3, 4, 5].map(|j| gl.vert_properties[v * stride + j] as f32)));
        }
    }
    let tri_surfaces: Vec<Arc<SurfaceInstance>> =
        orig_ids.iter().enumerate().map(|(t, &oid)| sources.resolve(oid, gl.face_id.get(t).copied())).collect();
    let retained = super::source_edges::trace(&sources.inputs, &orig_ids, &positions, &tri_verts);
    Ok(crate::operations::boundary::RawManifoldMesh {
        positions,
        tri_verts,
        tri_surfaces,
        tri_corner_colors,
        edges: Some(retained.table),
        grid: retained.grid,
    })
}

fn lock_uncertain_edges(raw: &mut crate::operations::boundary::RawManifoldMesh, face: [usize; 3]) {
    use crate::geometry::edge::{EdgeKey, EdgeReconstruction};
    let Some(table) = raw.edges.as_mut() else { return };
    for k in 0..3 {
        let key = EdgeKey::new(face[k] as u32, face[(k + 1) % 3] as u32);
        if let Some(rec) = table.records.get_mut(&key) {
            rec.reconstruction = EdgeReconstruction::Locked("unknown_orientation");
        }
    }
}

fn finalize_raw_manifold(
    mut raw: crate::operations::boundary::RawManifoldMesh,
    crease_angle_deg: f64,
) -> Result<TriMesh3D, String> {
    let n_verts = raw.positions.len();
    let n_tris = raw.tri_surfaces.len();
    let crease_cos = crease_angle_deg.clamp(0.0, 180.0).to_radians().cos();
    let mut valid_tris: Vec<(usize, [usize; 3], DVec3)> = Vec::with_capacity(n_tris);
    for t in 0..n_tris {
        let [a, b, c] =
            [raw.tri_verts[t * 3] as usize, raw.tri_verts[t * 3 + 1] as usize, raw.tri_verts[t * 3 + 2] as usize];
        if a >= n_verts || b >= n_verts || c >= n_verts || a == b || b == c || c == a {
            return Err(format!("invalid Manifold output face {t}: indices [{a}, {b}, {c}]"));
        }
        let area_n = (raw.positions[b] - raw.positions[a]).cross(raw.positions[c] - raw.positions[a]);
        if !area_n.is_finite() || area_n == DVec3::ZERO {
            return Err(format!("degenerate Manifold output face {t}"));
        }
        valid_tris.push((t, [a, b, c], area_n));
    }
    let patch_flips = compute_patch_flips(&raw, &valid_tris);
    let mut clusters: Vec<Vec<SmoothCluster>> = vec![Vec::new(); n_verts];
    let mut tri_clusters = Vec::with_capacity(valid_tris.len());
    let mut out_surfaces: Vec<Arc<SurfaceInstance>> = Vec::new();
    let mut surf_index: HashMap<u64, u32> = HashMap::new();
    let mut out_face_sources = Vec::with_capacity(valid_tris.len());

    for (&(t, [a, b, c], area_n), &flipped) in valid_tris.iter().zip(patch_flips.iter()) {
        let known = flipped.is_some();
        if !known {
            lock_uncertain_edges(&mut raw, [a, b, c]);
        }
        let surf = &raw.tri_surfaces[t];
        let flipped = flipped.unwrap_or_default();
        let fnrm = area_n.normalize_or_zero();
        let corner_cols = raw.tri_corner_colors.as_ref().map(|v| v[t]);
        let ca =
            assign_smooth_cluster(&mut clusters[a], surf, flipped, corner_cols.map(|k| k[0]), fnrm, area_n, crease_cos);
        let cb =
            assign_smooth_cluster(&mut clusters[b], surf, flipped, corner_cols.map(|k| k[1]), fnrm, area_n, crease_cos);
        let cc =
            assign_smooth_cluster(&mut clusters[c], surf, flipped, corner_cols.map(|k| k[2]), fnrm, area_n, crease_cos);
        if !known {
            for (v, k) in [(a, ca), (b, cb), (c, cc)] {
                clusters[v][k].5 = None;
            }
        }
        let s_idx = *surf_index.entry(surf.id.0).or_insert_with(|| {
            let idx = out_surfaces.len() as u32;
            out_surfaces.push(Arc::clone(surf));
            idx
        });
        tri_clusters.push(([a, b, c], [ca, cb, cc]));
        out_face_sources.push(FaceSource { surface: s_idx, flipped });
    }
    let mut result = build_final_manifold_mesh(&raw, &clusters, tri_clusters, out_surfaces, out_face_sources);
    restore_corner_uv(&mut result);
    result.validate().map_err(|e| format!("finalize: {e}"))?;
    Ok(result)
}

fn build_final_manifold_mesh(
    raw: &crate::operations::boundary::RawManifoldMesh,
    clusters: &[Vec<SmoothCluster>],
    tri_clusters: Vec<([usize; 3], [usize; 3])>,
    out_surfaces: Vec<Arc<SurfaceInstance>>,
    out_face_sources: Vec<FaceSource>,
) -> TriMesh3D {
    let mut vertices = Vec::new();
    let mut topo_ids = Vec::new();
    let mut colors = raw.tri_corner_colors.as_ref().map(|_| Vec::new());
    let mut base_offsets = vec![0usize; raw.positions.len()];
    for (i, group) in clusters.iter().enumerate() {
        base_offsets[i] = vertices.len();
        for (sid, flipped, col, _, sum_n, support) in group {
            if let Some(c) = &mut colors {
                c.push(col.unwrap_or([0.5, 0.5, 0.5]));
            }
            let pos = raw.positions[i];
            let avg = sum_n.normalize_or_zero();
            let normal = support
                .as_ref()
                // Do not smooth across separate facet clusters of a polygonal grid.
                .filter(|s| s.has_implicit_eval() || group.iter().filter(|c| c.0 == *sid).count() == 1)
                .and_then(|s| support_normal(s, pos))
                .map(|n| if *flipped { -n } else { n })
                .filter(|n| n.length_squared() >= 0.25)
                .unwrap_or(avg);
            vertices.push(MeshVertex { pos, normal, uv: DVec2::ZERO });
            topo_ids.push(i as u32);
        }
    }
    let indices = tri_clusters
        .into_iter()
        .map(|([a, b, c], [ca, cb, cc])| [base_offsets[a] + ca, base_offsets[b] + cb, base_offsets[c] + cc])
        .collect();
    TriMesh3D {
        vertices,
        indices,
        vertex_colors: colors,
        surfaces: out_surfaces,
        face_sources: Some(out_face_sources),
        grid_edges: raw.grid.as_ref().map(|g| super::source_edges::masks(&raw.tri_verts, g)),
        topology: crate::geometry::topology::TopologyMap::Indexed(topo_ids),
        edges: raw.edges.clone(),
    }
}

// A chart is required to interpret a UV. Keep each periodic triangle on one
// continuous sheet, duplicating only attribute vertices at the parameter seam.
fn restore_corner_uv(mesh: &mut TriMesh3D) {
    let Some(sources) = &mesh.face_sources else { return };
    let crate::TopologyMap::Indexed(ids) = &mut mesh.topology else { return };
    let mut assigned = vec![false; mesh.vertices.len()];
    let mut copies = HashMap::new();
    for (face, src) in mesh.indices.iter_mut().zip(sources) {
        let surface = &mesh.surfaces[src.surface as usize];
        let Some(chart) = &surface.chart else { continue };
        let [Some(a), Some(b), Some(c)] = face.map(|i| surface.inverse_uv(mesh.vertices[i].pos)) else { continue };
        for (i, mut uv) in face.iter_mut().zip([a, b, c]) {
            for (axis, period) in [chart.u_periodic, chart.v_periodic].into_iter().enumerate() {
                let Some(range) = period else { continue };
                let span = range.max - range.min;
                uv[axis] += ((a[axis] - uv[axis]) / span).round() * span;
            }
            if !assigned[*i] {
                mesh.vertices[*i].uv = uv;
                assigned[*i] = true;
            }
            if mesh.vertices[*i].uv == uv {
                continue;
            }
            let key = (*i, uv.x.to_bits(), uv.y.to_bits());
            *i = *copies.entry(key).or_insert_with(|| {
                ids.push(ids[*i]);
                if let Some(cols) = &mut mesh.vertex_colors {
                    cols.push(cols[*i]);
                }
                mesh.vertices.push(MeshVertex { uv, ..mesh.vertices[*i] });
                mesh.vertices.len() - 1
            });
        }
    }
}

fn from_manifold(
    m: &Manifold,
    crease_angle_deg: f64,
    sources: &SurfaceSourceMap,
    reproject_seams: bool,
) -> Result<TriMesh3D, String> {
    let mut raw = extract_raw_manifold(m, sources)?;
    if reproject_seams {
        crate::operations::boundary::reproject_single_mesh(&mut raw);
    }
    finalize_raw_manifold(raw, crease_angle_deg)
}

fn from_manifold_split_pair(
    neg_m: &Manifold,
    pos_m: &Manifold,
    crease_angle_deg: f64,
    src_neg: &SurfaceSourceMap,
    src_pos: &SurfaceSourceMap,
    interface_supports: &HashSet<SurfaceId>,
) -> Result<SplitResult, String> {
    let mut raw_neg = extract_raw_manifold(neg_m, src_neg)?;
    let mut raw_pos = extract_raw_manifold(pos_m, src_pos)?;
    let stats = crate::operations::boundary::reproject_split_pair(&mut raw_neg, &mut raw_pos, interface_supports);
    if (stats.rejected_coverage || stats.rejected_contact || stats.rolled_back > 0)
        && !super::coverage::reverse_patch(&raw_neg, &raw_pos, interface_supports)
    {
        return Err("split interface coverage mismatch after rollback".into());
    }
    Ok(SplitResult {
        negative: finalize_raw_manifold(raw_neg, crease_angle_deg)?,
        positive: finalize_raw_manifold(raw_pos, crease_angle_deg)?,
    })
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct BoolSpec {
    pub solver: GeometrySolver,
    pub crease_angle_deg: f64,
}

impl Default for BoolSpec {
    fn default() -> Self {
        Self { solver: GeometrySolver::Auto, crease_angle_deg: 32. }
    }
}

pub fn boolean_meshes(op: BoolOp, a: &TriMesh3D, b: &TriMesh3D) -> Result<TriMesh3D, String> {
    boolean_meshes_with(BoolSpec::default(), op, a, b)
}

pub fn boolean_meshes_with(spec: BoolSpec, op: BoolOp, a: &TriMesh3D, b: &TriMesh3D) -> Result<TriMesh3D, String> {
    boolean_meshes_checked(spec, op, a, b).map_err(|e| e.to_string())
}

/// Performs a validated 3D mesh boolean returning structured error codes.
pub fn boolean_meshes_checked(
    spec: BoolSpec,
    op: BoolOp,
    a: &TriMesh3D,
    b: &TriMesh3D,
) -> Result<TriMesh3D, SplitError> {
    let BoolSpec { solver, crease_angle_deg } = spec;
    if !crease_angle_deg.is_finite() || !(0.0..=180.0).contains(&crease_angle_deg) {
        return Err(SplitError::new("INVALID_ANGLE", "expected crease_angle_deg in [0, 180]"));
    }
    if solver == GeometrySolver::LightCut {
        return Err(SplitError::new("SOLVER_INCOMPATIBLE", "LightCut only supports plane cuts; use Auto or Manifold"));
    }
    if !is_watertight_mesh(a) || !is_watertight_mesh(b) {
        return Err(SplitError::new("SOLVER_INCOMPATIBLE", "Manifold boolean requires closed watertight meshes"));
    }

    let ((ma, orig_a), (mb, orig_b)) =
        to_manifold_pair(a, b).map_err(|e| SplitError::new("MANIFOLD_BOOLEAN_ERROR", e))?;
    let result = match op {
        BoolOp::Union => ma.union(&mb),
        BoolOp::Intersect => ma.intersection(&mb),
        BoolOp::Difference => ma.difference(&mb),
    };
    if result.status() != MError::NoError {
        return Err(SplitError::new(
            "MANIFOLD_BOOLEAN_ERROR",
            format!("Manifold boolean failed: {:?}", result.status()),
        ));
    }
    let sources = SurfaceSourceMap {
        inputs: vec![(orig_a, a), (orig_b, b)],
        by_orig: vec![
            SurfaceSourceMap::from_mesh(orig_a, a, SurfaceInstance::discrete()),
            SurfaceSourceMap::from_mesh(orig_b, b, SurfaceInstance::discrete()),
        ],
        unmatched: SurfaceInstance::discrete(),
    };
    from_manifold(&result, crease_angle_deg, &sources, true).map_err(|e| SplitError::new("MANIFOLD_BOOLEAN_ERROR", e))
}

/// Splits a watertight mesh by plane n.x + d = 0 using Manifold::split_by_plane.
pub(crate) fn split_by_plane_manifold(
    mesh: &TriMesh3D,
    plane: [f64; 4],
    crease_angle_deg: f64,
) -> Result<SplitResult, SplitError> {
    let p = plane;
    let (m, orig_m) = to_manifold(mesh).map_err(|e| SplitError::new("MANIFOLD_SPLIT_ERROR", e))?;
    let (upper_m, lower_m) = m.split_by_plane(MVec3::new(p[0], p[1], p[2]), -p[3]);
    if upper_m.status() != MError::NoError || lower_m.status() != MError::NoError {
        return Err(SplitError::new("MANIFOLD_SPLIT_ERROR", "Manifold plane split failed"));
    }
    let n_plane = DVec3::new(p[0], p[1], p[2]);
    let lower_map: HashMap<u64, Arc<SurfaceInstance>> =
        mesh.surfaces.iter().map(|s| (s.id.0, s.with_clip_plane(p.map(|x| -x)))).collect();
    let upper_map: HashMap<u64, Arc<SurfaceInstance>> =
        mesh.surfaces.iter().map(|s| (s.id.0, s.with_clip_plane(p))).collect();
    // Single shared mathematical plane support for both halves; opposite orientations are recorded via FaceSource::flipped.
    let shared_plane = SurfaceInstance::plane(n_plane, p[3]);
    let interface_supports: HashSet<SurfaceId> = [shared_plane.support_id].into_iter().collect();
    let src_lower = SurfaceSourceMap {
        inputs: vec![(orig_m, mesh)],
        by_orig: vec![(orig_m, lower_map, SurfaceInstance::discrete())],
        unmatched: Arc::clone(&shared_plane),
    };
    let src_upper = SurfaceSourceMap {
        inputs: vec![(orig_m, mesh)],
        by_orig: vec![(orig_m, upper_map, SurfaceInstance::discrete())],
        unmatched: shared_plane,
    };
    from_manifold_split_pair(&lower_m, &upper_m, crease_angle_deg, &src_lower, &src_upper, &interface_supports)
        .map_err(|e| SplitError::new("MANIFOLD_SPLIT_ERROR", e))
}

const MAX_IMPLICIT_SPLIT_VOXELS: u64 = 2_000_000;

/// Splits a watertight target mesh by a watertight cutter mesh using Manifold::split.
/// `positive` is the portion inside the cutter; `negative` is outside.
pub(crate) fn split_by_mesh_with(
    spec: BoolSpec,
    target: &TriMesh3D,
    cutter: &TriMesh3D,
) -> Result<SplitResult, SplitError> {
    let ((mt, orig_t), (mc, orig_c)) =
        to_manifold_pair(target, cutter).map_err(|e| SplitError::new("MANIFOLD_SPLIT_ERROR", e))?;
    let (inside_m, outside_m) = mt.split(&mc);
    if inside_m.status() != MError::NoError || outside_m.status() != MError::NoError {
        return Err(SplitError::new(
            "MANIFOLD_SPLIT_ERROR",
            format!("mesh split failed (inside={:?}, outside={:?})", inside_m.status(), outside_m.status()),
        ));
    }
    let sources = SurfaceSourceMap {
        inputs: vec![(orig_t, target), (orig_c, cutter)],
        by_orig: vec![
            SurfaceSourceMap::from_mesh(orig_t, target, SurfaceInstance::discrete()),
            SurfaceSourceMap::from_mesh(orig_c, cutter, SurfaceInstance::discrete()),
        ],
        unmatched: SurfaceInstance::discrete(),
    };
    let interface_supports: HashSet<SurfaceId> = cutter.surfaces.iter().map(|s| s.support_id).collect();
    from_manifold_split_pair(&outside_m, &inside_m, spec.crease_angle_deg, &sources, &sources, &interface_supports)
        .map_err(|e| SplitError::new("MANIFOLD_SPLIT_ERROR", e))
}

pub(super) fn validate_implicit_spec(opts: ImplicitCutSpec, crease_angle_deg: f64) -> Result<(), SplitError> {
    if !(0.0..=180.0).contains(&crease_angle_deg) {
        return Err(SplitError::new("INVALID_ANGLE", "expected crease_angle_deg in [0, 180]"));
    }
    if !opts.level.is_finite() {
        return Err(SplitError::new("INVALID_IMPLICIT_SPLIT", "level must be finite"));
    }
    if opts.edge_length.is_some_and(|e| !e.is_finite() || e <= 0.0) {
        return Err(SplitError::new("INVALID_IMPLICIT_SPLIT", "edge_length must be finite and > 0"));
    }
    if opts.tolerance.is_some_and(|t| !t.is_finite() || t <= 0.0) {
        return Err(SplitError::new("INVALID_IMPLICIT_SPLIT", "tolerance must be finite and > 0"));
    }
    Ok(())
}

pub(super) fn mesh_aabb(mesh: &TriMesh3D) -> Result<(DVec3, DVec3), SplitError> {
    if mesh.vertices.is_empty() {
        return Err(SplitError::new("INVALID_MESH", "target mesh has no vertices"));
    }
    let mut min = DVec3::splat(f64::INFINITY);
    let mut max = DVec3::splat(f64::NEG_INFINITY);
    for v in &mesh.vertices {
        let p = v.pos;
        if !p.is_finite() {
            return Err(SplitError::new("INVALID_MESH", "target mesh contains non-finite vertex coordinates"));
        }
        min = min.min(p);
        max = max.max(p);
    }
    Ok((min, max))
}

fn build_implicit_halfspace(
    expr: &crate::primitives::expr::Expr,
    min: DVec3,
    max: DVec3,
    opts: ImplicitCutSpec,
) -> Result<(Manifold, crate::expr::NumericFunction, DVec3, DVec3, f64), SplitError> {
    let (bmin, bmax, edge_length, tolerance) = implicit_grid(min, max, opts)?;
    let bounds = MBox::from_points(MVec3::new(bmin.x, bmin.y, bmin.z), MVec3::new(bmax.x, bmax.y, bmax.z));
    let compiled_cutter =
        crate::expr::ScalarFunction::new(vec!["x".to_string(), "y".to_string(), "z".to_string()], expr.clone())
            .and_then(|sf| sf.compile())
            .map_err(|e| {
                SplitError::new("INVALID_IMPLICIT_EXPR", format!("failed to compile implicit expression: {e}"))
            })?;
    let saw_non_finite = AtomicBool::new(false);
    let cutter = Manifold::level_set_with_tolerance(
        |p| {
            let v = compiled_cutter.eval(&[p.x, p.y, p.z]).unwrap_or(f64::NAN);
            if v.is_finite() {
                v
            } else {
                saw_non_finite.store(true, Ordering::Relaxed);
                -1.0
            }
        },
        bounds,
        edge_length,
        opts.level,
        tolerance,
    );
    if saw_non_finite.load(Ordering::Relaxed) {
        return Err(SplitError::new(
            "NON_FINITE_IMPLICIT",
            "implicit expression evaluated to NaN or Inf within padded bounds",
        ));
    }
    if cutter.status() != MError::NoError {
        return Err(SplitError::new("MANIFOLD_LEVEL_SET_ERROR", format!("{:?}", cutter.status())));
    }
    Ok((cutter, compiled_cutter, bmin, bmax, edge_length))
}

fn on_padded_wall(pts: [DVec3; 3], bmin: DVec3, bmax: DVec3, eps: f64) -> bool {
    (0..3).any(|axis| {
        pts.iter().all(|p| (p[axis] - bmin[axis]).abs() <= eps)
            || pts.iter().all(|p| (p[axis] - bmax[axis]).abs() <= eps)
    })
}

type ImplicitFaces = (HashMap<u64, Arc<SurfaceInstance>>, HashSet<u64>);
fn classify_implicit_cutter_faces(
    cutter: &Manifold,
    compiled: &crate::expr::NumericFunction,
    level: f64,
    bmin: DVec3,
    bmax: DVec3,
    edge_length: f64,
    imp_surf: &Arc<SurfaceInstance>,
) -> Result<ImplicitFaces, SplitError> {
    let gl = cutter.get_mesh_gl64(-1);
    let stride = gl.num_prop.max(3) as usize;
    let n_tri = gl.num_tri();
    let wall_eps = (edge_length * crate::tolerance::WorldTolerance::IMPLICIT_WALL_EPS_RATIO)
        .max(crate::tolerance::WorldTolerance::IMPLICIT_WALL_EPS_MIN);
    let mut real_faces = HashMap::new();
    let mut artificial_faces = HashSet::new();
    let mut ws = crate::expr::NumericWorkspace::for_function(compiled);
    for t in 0..n_tri {
        let fid = gl
            .face_id
            .get(t)
            .copied()
            .ok_or_else(|| SplitError::new("MISSING_SOURCE", "implicit cutter has no face ID"))?;
        let pts = [0, 1, 2].map(|k| {
            let v = gl.tri_verts[t * 3 + k] as usize * stride;
            DVec3::new(gl.vert_properties[v], gl.vert_properties[v + 1], gl.vert_properties[v + 2])
        });
        let on_wall = on_padded_wall(pts, bmin, bmax, wall_eps);
        let away_from_zero = pts.iter().any(|p| {
            compiled
                .eval_with(&[p.x, p.y, p.z], &mut ws)
                .map_or(true, |v| (v - level).abs() > crate::tolerance::WorldTolerance::IMPLICIT_WALL_ZERO_EPS)
        });
        if on_wall && away_from_zero {
            artificial_faces.insert(fid);
        } else {
            real_faces.entry(fid).or_insert_with(|| Arc::clone(imp_surf));
        }
    }
    if real_faces.keys().any(|k| artificial_faces.contains(k)) {
        return Err(SplitError::new("AMBIGUOUS_SOURCE", "implicit face ID covers wall and isosurface"));
    }
    Ok((real_faces, artificial_faces))
}

fn verify_no_artificial_closure(
    m: &Manifold,
    cutter_orig_id: u32,
    classified: &ImplicitFaces,
    bmin: DVec3,
    bmax: DVec3,
    edge_length: f64,
) -> Result<(), SplitError> {
    let gl = m.get_mesh_gl64(-1);
    let stride = gl.num_prop.max(3) as usize;
    let wall_eps = (edge_length * crate::tolerance::WorldTolerance::IMPLICIT_WALL_EPS_RATIO)
        .max(crate::tolerance::WorldTolerance::IMPLICIT_WALL_EPS_MIN);
    let orig_ids = triangle_original_ids(&gl).map_err(|e| SplitError::new("MANIFOLD_SPLIT_ERROR", e))?;
    for (t, &oid) in orig_ids.iter().enumerate() {
        if oid != cutter_orig_id {
            continue;
        }
        let fid = gl.face_id.get(t).copied();
        let pts = [0, 1, 2].map(|k| {
            let v = gl.tri_verts[t * 3 + k] as usize * stride;
            DVec3::new(gl.vert_properties[v], gl.vert_properties[v + 1], gl.vert_properties[v + 2])
        });
        if fid.is_some_and(|id| classified.1.contains(&id)) || on_padded_wall(pts, bmin, bmax, wall_eps) {
            return Err(SplitError::new(
                "ARTIFICIAL_CLOSURE_INTERSECTION",
                "implicit cutter padded closure wall intersected target geometry",
            ));
        }
        if !fid.is_some_and(|id| classified.0.contains_key(&id)) {
            return Err(SplitError::new("MISSING_SOURCE", "unknown output cutter face"));
        }
    }
    Ok(())
}

/// Splits a watertight target mesh along the implicit surface `expr(x, y, z) = level`.
/// `positive` is `{ expr >= level }`; `negative` is `{ expr <= level }`.
pub(crate) fn split_by_implicit_with(
    opts: ImplicitCutSpec,
    expr_str: &str,
    expr: crate::Expr,
    crease_angle_deg: f64,
    target: &TriMesh3D,
) -> Result<SplitResult, SplitError> {
    let (min, max) = mesh_aabb(target)?;
    let (cutter, compiled, bmin, bmax, edge_length) = build_implicit_halfspace(&expr, min, max, opts)?;
    let cutter_orig_id = cutter.original_id().max(0) as u32;
    let imp_surf = SurfaceInstance::implicit(Arc::new(expr), expr_str.to_string(), opts.level);
    let classified =
        classify_implicit_cutter_faces(&cutter, &compiled, opts.level, bmin, bmax, edge_length, &imp_surf)?;

    let (mt, orig_t) = to_manifold(target).map_err(|e| SplitError::new("MANIFOLD_SPLIT_ERROR", e))?;
    let (upper_m, lower_m) = mt.split(&cutter);
    if upper_m.status() != MError::NoError || lower_m.status() != MError::NoError {
        return Err(SplitError::new(
            "MANIFOLD_SPLIT_ERROR",
            format!("implicit split failed (upper={:?}, lower={:?})", upper_m.status(), lower_m.status()),
        ));
    }
    verify_no_artificial_closure(&lower_m, cutter_orig_id, &classified, bmin, bmax, edge_length)?;
    verify_no_artificial_closure(&upper_m, cutter_orig_id, &classified, bmin, bmax, edge_length)?;
    // All artificial closure faces are verified absent from lower_m and upper_m above; remaining cutter faces are true isosurface.
    let sources = SurfaceSourceMap {
        inputs: vec![(orig_t, target)],
        by_orig: vec![
            SurfaceSourceMap::from_mesh(orig_t, target, SurfaceInstance::discrete()),
            (cutter_orig_id, classified.0, SurfaceInstance::discrete()),
        ],
        unmatched: SurfaceInstance::discrete(),
    };
    let interface_supports: HashSet<SurfaceId> = [imp_surf.support_id].into_iter().collect();
    from_manifold_split_pair(&lower_m, &upper_m, crease_angle_deg, &sources, &sources, &interface_supports)
        .map_err(|e| SplitError::new("MANIFOLD_SPLIT_ERROR", e))
}

pub(super) fn implicit_grid(
    min: DVec3,
    max: DVec3,
    opts: ImplicitCutSpec,
) -> Result<(DVec3, DVec3, f64, f64), SplitError> {
    let diag = (max - min).length().max(crate::tolerance::WorldTolerance::IMPLICIT_SPLIT_DIAG_MIN);
    let edge_length = opts.edge_length.unwrap_or(diag / 32.0);
    let tolerance = opts
        .tolerance
        .unwrap_or((crate::tolerance::WorldTolerance::IMPLICIT_SPLIT_TOL_RATIO * diag).min(0.1 * edge_length));
    // Pad strictly beyond target AABB so artificial level-set box walls never intersect target.
    let pad = (2.5 * edge_length).max(0.1 * diag);
    let bmin = min - DVec3::splat(pad);
    let bmax = max + DVec3::splat(pad);
    let dim = bmax - bmin;
    let nx = ((dim.x / edge_length).ceil() as u64).saturating_add(1);
    let ny = ((dim.y / edge_length).ceil() as u64).saturating_add(1);
    let nz = ((dim.z / edge_length).ceil() as u64).saturating_add(1);
    let voxels = nx.saturating_mul(ny).saturating_mul(nz);
    if voxels > MAX_IMPLICIT_SPLIT_VOXELS {
        return Err(SplitError::new(
            "IMPLICIT_SPLIT_GRID_TOO_FINE",
            format!("{nx}x{ny}x{nz} ({voxels} voxels) exceeds limit {MAX_IMPLICIT_SPLIT_VOXELS}"),
        ));
    }
    if !bmin.is_finite() || !bmax.is_finite() || !dim.is_finite() {
        return Err(SplitError::new("INVALID_IMPLICIT_SPLIT", "non-finite sampling bounds"));
    }
    Ok((bmin, bmax, edge_length, tolerance))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{CylinderSpec, SphereSpec};

    #[test]
    fn manifold_boolean_difference_produces_watertight_mesh() {
        let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.5, u_segs: 24, v_segs: 16 });
        let cyl = TriMesh3D::cylinder(CylinderSpec {
            center: DVec3::new(0.6, 0.0, 0.0),
            radius: 0.7,
            z_min: -2.0,
            z_max: 2.0,
            u_segs: 24,
            v_segs: 6,
            capped: true,
        });
        let diff = boolean_meshes(BoolOp::Difference, &sph, &cyl).expect("manifold difference should succeed");
        assert!(diff.indices.len() > 20);
        assert!(is_watertight_mesh(&diff));
    }

    fn signed_volume(mesh: &TriMesh3D) -> f64 {
        let mut vol6 = 0.0;
        for tri in &mesh.indices {
            let a = mesh.vertices[tri[0]].pos;
            let b = mesh.vertices[tri[1]].pos;
            let c = mesh.vertices[tri[2]].pos;
            vol6 += a.dot(b.cross(c));
        }
        vol6 / 6.0
    }

    #[test]
    fn split_by_mesh_conserves_volume_and_watertightness() {
        let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.5, u_segs: 24, v_segs: 16 });
        let cyl = TriMesh3D::cylinder(CylinderSpec {
            center: DVec3::new(0.4, 0.0, 0.0),
            radius: 0.75,
            z_min: -2.0,
            z_max: 2.0,
            u_segs: 24,
            v_segs: 4,
            capped: true,
        });
        let res = crate::split::split_mesh(&sph, crate::split::Cutter::Mesh(&cyl), crate::split::SplitSpec::default())
            .expect("split_by_mesh should succeed");
        assert!(is_watertight_mesh(&res.negative));
        assert!(is_watertight_mesh(&res.positive));
        let v_orig = signed_volume(&sph);
        let v_sum = signed_volume(&res.negative) + signed_volume(&res.positive);
        assert!((v_orig - v_sum).abs() < 2.0e-2, "volume mismatch: orig={v_orig}, sum={v_sum}");
        assert!(signed_volume(&res.positive) > 0.5 && signed_volume(&res.negative) > 0.5);
    }

    #[test]
    fn split_by_implicit_wavy_surface_preserves_sign_and_volume() {
        let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.4, u_segs: 24, v_segs: 16 });
        let opts = ImplicitCutSpec { edge_length: Some(0.18), level: 0.0, tolerance: Some(1.0e-4) };
        let res = crate::split::split_mesh(
            &sph,
            crate::split::Cutter::Implicit { eq: "z - 0.25*sin(2*x)*cos(2*y)", spec: opts },
            crate::split::SplitSpec::default(),
        )
        .expect("split_by_implicit should succeed");
        assert!(is_watertight_mesh(&res.negative));
        assert!(is_watertight_mesh(&res.positive));
        let v_orig = signed_volume(&sph);
        let v_sum = signed_volume(&res.negative) + signed_volume(&res.positive);
        assert!((v_orig - v_sum).abs() < 2.5e-2, "volume mismatch: orig={v_orig}, sum={v_sum}");
        let expr = crate::primitives::expr::Expr::parse_implicit("z - 0.25*sin(2*x)*cos(2*y)").unwrap();
        let min_upper = res.positive.vertices.iter().map(|v| expr.eval_val(v.pos)).fold(f64::INFINITY, f64::min);
        let max_lower = res.negative.vertices.iter().map(|v| expr.eval_val(v.pos)).fold(f64::NEG_INFINITY, f64::max);
        assert!(min_upper >= -2.0e-2 && max_lower <= 2.0e-2, "min_upper={min_upper}, max_lower={max_lower}");
    }

    #[test]
    fn split_by_implicit_rejects_open_mesh_non_finite_and_excessive_grid() {
        let open_cyl = TriMesh3D::cylinder(CylinderSpec {
            center: DVec3::ZERO,
            radius: 1.0,
            z_min: -1.0,
            z_max: 1.0,
            u_segs: 16,
            v_segs: 2,
            capped: false,
        });
        let err_open = crate::split::split_mesh(
            &open_cyl,
            crate::split::Cutter::Implicit { eq: "z", spec: ImplicitCutSpec::default() },
            crate::split::SplitSpec::default(),
        )
        .unwrap_err();
        assert_eq!(err_open.code, "SOLVER_INCOMPATIBLE");

        let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.0, u_segs: 16, v_segs: 10 });
        let err_nan = crate::split::split_mesh(
            &sph,
            crate::split::Cutter::Implicit { eq: "sqrt(x)", spec: ImplicitCutSpec::default() },
            crate::split::SplitSpec::default(),
        )
        .unwrap_err();
        assert_eq!(err_nan.code, "NON_FINITE_IMPLICIT");

        let fine = ImplicitCutSpec { edge_length: Some(0.005), ..ImplicitCutSpec::default() };
        let err_fine = crate::split::split_mesh(
            &sph,
            crate::split::Cutter::Implicit { eq: "z", spec: fine },
            crate::split::SplitSpec::default(),
        )
        .unwrap_err();
        assert_eq!(err_fine.code, "IMPLICIT_SPLIT_GRID_TOO_FINE");
    }

    #[test]
    fn sphere_cylinder_split_projects_seam_vertices_onto_exact_analytic_intersection() {
        let sphere =
            TriMesh3D::sphere(crate::mesh::SphereSpec { center: DVec3::ZERO, radius: 1.45, u_segs: 56, v_segs: 36 });
        let cyl = TriMesh3D::cylinder(crate::mesh::CylinderSpec {
            center: DVec3::new(0.45, 0.0, 0.0),
            radius: 0.78,
            z_min: -2.0,
            z_max: 2.0,
            u_segs: 48,
            v_segs: 6,
            capped: true,
        });
        let res =
            crate::split::split_mesh(&sphere, crate::split::Cutter::Mesh(&cyl), crate::split::SplitSpec::default())
                .unwrap();
        let provs = res.negative.face_sources.as_ref().expect("provenance preserved");
        let mut srcs_by_pos: std::collections::HashMap<_, (_, std::collections::HashSet<_>)> =
            std::collections::HashMap::new();
        for (tri, prov) in res.negative.indices.iter().zip(provs.iter()) {
            for &vi in tri {
                let p = res.negative.vertices[vi].pos;
                srcs_by_pos
                    .entry(res.negative.topology_id(vi))
                    .or_insert_with(|| (p, Default::default()))
                    .1
                    .insert(prov.surface);
            }
        }
        let mut total_seam = 0usize;
        let mut worst = (0.0_f64, DVec3::ZERO);
        for (p, srcs) in srcs_by_pos.into_values() {
            if srcs.len() == 2 {
                let ds = (p.length() - 1.45).abs();
                let dc = ((p.x - 0.45).hypot(p.y) - 0.78).abs();
                total_seam += 1;
                if ds.max(dc) > worst.0 {
                    worst = (ds.max(dc), p);
                }
            }
        }
        assert!(total_seam > 20);
        assert!(worst.0 < 1e-8, "worst={worst:?}");
        assert!(is_watertight_mesh(&res.negative) && is_watertight_mesh(&res.positive));
    }
}

#[test]
fn absent_sources_and_zero_votes_do_not_authorize_analytic_normals() {
    let plane = SurfaceInstance::plane(DVec3::X, 0.);
    let discrete = SurfaceInstance::discrete();
    let sources = SurfaceSourceMap {
        inputs: vec![],
        by_orig: vec![(123, HashMap::from([(1, plane.clone())]), discrete.clone())],
        unmatched: discrete.clone(),
    };
    assert_eq!(sources.resolve(123, None).id, discrete.id);
    assert_eq!(sources.resolve(123, Some(2)).id, discrete.id);
    assert_eq!(sources.resolve(124, Some(1)).id, discrete.id);
    let raw = crate::operations::boundary::RawManifoldMesh {
        positions: vec![DVec3::ZERO, DVec3::X, DVec3::Y],
        tri_verts: vec![0, 1, 2],
        tri_surfaces: vec![sources.resolve(123, Some(1))],
        tri_corner_colors: None,
        edges: None,
        grid: None,
    };
    let mesh = finalize_raw_manifold(raw, 32.).unwrap();
    assert!(mesh.vertices.iter().all(|v| v.normal == DVec3::Z));
}
