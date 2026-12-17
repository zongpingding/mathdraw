use std::collections::HashMap;

use glam::{DVec2, DVec3};
use manifold_rust::linalg::Vec3 as MVec3;
use manifold_rust::manifold::Manifold;
use manifold_rust::types::{Box as MBox, Error as MError, MeshGL64};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::lightcut::CutResult;
use crate::mesh::{fresh_source_id, FaceProvenance, MeshVertex, SurfaceKind, TriMesh3D};
use crate::types::{GeometrySolver, ParametricHost};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BoolOp {
    Union,
    Intersect,
    Difference,
}

fn quantize_pos(p: DVec3, s: f64) -> (i64, i64, i64) {
    ((p.x * s).round() as i64, (p.y * s).round() as i64, (p.z * s).round() as i64)
}

fn weld_vertices(mesh: &TriMesh3D) -> (Vec<DVec3>, Vec<[usize; 3]>, Vec<usize>, Vec<usize>) {
    let mut sources = Vec::new();
    let scale = crate::WorldTolerance::for_mesh(mesh).weld_eps.recip();
    let origin = mesh.vertices.first().map_or(DVec3::ZERO, |v| v.pos);
    let mut map: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut positions: Vec<DVec3> = Vec::new();
    let mut remap = Vec::with_capacity(mesh.vertices.len());

    for (i, v) in mesh.vertices.iter().enumerate() {
        let key = quantize_pos(v.pos - origin, scale);
        let idx = *map.entry(key).or_insert_with(|| {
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

// Every welded vertex needs one connected link, even when all edge counts are two.
fn connected_link(pairs: &[(usize, usize)]) -> bool {
    let Some(&(start, mut next)) = pairs.first() else { return true };
    // Index large fans such as the pole of a high-resolution cone.
    let mut links = HashMap::new();
    if pairs.len() > 16 {
        for &(a, b) in pairs {
            links.entry(a).or_insert_with(Vec::new).push(b);
            links.entry(b).or_insert_with(Vec::new).push(a);
        }
    }
    let mut prev = start;
    for length in 1..=pairs.len() {
        if next == start {
            return length == pairs.len();
        }
        let step = if let Some(neighbors) = links.get(&next) {
            neighbors.iter().copied().find(|&v| v != prev)
        } else {
            pairs.iter().find_map(|&(a, b)| {
                if a == next && b != prev {
                    Some(b)
                } else if b == next && a != prev {
                    Some(a)
                } else {
                    None
                }
            })
        };
        let Some(end) = step else {
            return false;
        };
        prev = next;
        next = end;
    }
    false
}

/// Require two faces per welded edge and one incident fan per vertex.
pub fn is_watertight_mesh(mesh: &TriMesh3D) -> bool {
    let (positions, tris, _, _) = weld_vertices(mesh);
    let mut links = vec![Vec::new(); positions.len()];
    if tris.len() < 4 {
        return false;
    }
    let mut edge_counts: HashMap<(usize, usize), u32> = HashMap::new();
    for &[a, b, c] in &tris {
        links[a].push((b, c));
        links[b].push((c, a));
        links[c].push((a, b));
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let key = if u < v { (u, v) } else { (v, u) };
            *edge_counts.entry(key).or_insert(0) += 1;
        }
    }
    !edge_counts.is_empty() && edge_counts.values().all(|&cnt| cnt == 2) && links.iter().all(|v| connected_link(v))
}

fn build_manifold_from_welded(
    mesh: &TriMesh3D,
    positions: Vec<DVec3>,
    tris: Vec<[usize; 3]>,
    sources: Vec<usize>,
    tri_sources: Vec<usize>,
) -> Result<(Manifold, u32), String> {
    let colors = mesh
        .vertex_colors
        .as_ref()
        .filter(|c| c.len() == mesh.vertices.len() && sources.len() == positions.len());
    let stride = if colors.is_some() { 6 } else { 3 };
    let mut vert_properties = Vec::with_capacity(positions.len() * stride);
    for (idx, p) in positions.into_iter().enumerate() {
        vert_properties.extend(p.to_array());
        if let Some(c) = colors {
            vert_properties.extend(c[sources[idx]].map(f64::from));
        }
    }
    let mut tri_verts = Vec::with_capacity(tris.len() * 3);
    for &[a, b, c] in &tris {
        tri_verts.push(a as u64);
        tri_verts.push(b as u64);
        tri_verts.push(c as u64);
    }
    let orig_id = Manifold::reserve_ids(1);
    let run_index = vec![0, tri_verts.len() as u64];
    let run_original_id = vec![orig_id];
    let face_id = match mesh.face_provenance.as_ref().filter(|p| p.len() == mesh.indices.len()) {
        Some(provs) => tri_sources.into_iter().map(|i| provs[i].source_id as u64).collect(),
        None => Vec::new(),
    };

    let gl = MeshGL64 {
        num_prop: stride as _,
        vert_properties,
        tri_verts,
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
        crate::operations::seam_project::presubdivide_overlapping_edges(&mut pa, &mut ta, &mut tsa, &pb, &tb);
    }
    if b.vertex_colors.is_none() {
        crate::operations::seam_project::presubdivide_overlapping_edges(&mut pb, &mut tb, &mut tsb, &pa, &ta);
    }
    let ma = build_manifold_from_welded(a, pa, ta, sa, tsa)?;
    let mb = build_manifold_from_welded(b, pb, tb, sb, tsb)?;
    Ok((ma, mb))
}

struct SeamCtx<'a> {
    orig_a: u32,
    orig_b: u32,
    host_a: Option<&'a ParametricHost>,
    host_b: Option<&'a ParametricHost>,
}

fn triangle_original_ids(gl: &MeshGL64) -> Vec<u32> {
    let n_tri = gl.num_tri();
    let mut out = vec![0u32; n_tri];
    for (run_idx, &orig_id) in gl.run_original_id.iter().enumerate() {
        let start = (gl.run_index.get(run_idx).copied().unwrap_or(0) / 3) as usize;
        let end_raw = gl.run_index.get(run_idx + 1).copied().unwrap_or((n_tri * 3) as u64);
        let end = (end_raw / 3) as usize;
        for slot in out.iter_mut().take(end.min(n_tri)).skip(start.min(n_tri)) {
            *slot = orig_id;
        }
    }
    out
}

fn assign_smooth_cluster(
    clusters: &mut Vec<(u32, DVec3, DVec3)>,
    orig_id: u32,
    fnrm: DVec3,
    area_n: DVec3,
    cos_thresh: f64,
) -> usize {
    for (idx, (c_orig, ref_n, sum_n)) in clusters.iter_mut().enumerate() {
        if *c_orig == orig_id && ref_n.dot(fnrm) >= cos_thresh {
            *sum_n += area_n;
            return idx;
        }
    }
    let idx = clusters.len();
    clusters.push((orig_id, fnrm, area_n));
    idx
}

struct ProvSource {
    orig_id: u32,
    kinds: Option<Vec<(u32, SurfaceKind)>>,
    fallback: FaceProvenance,
}

fn collect_source_kinds(mesh: &TriMesh3D) -> Option<Vec<(u32, SurfaceKind)>> {
    let provs = mesh.face_provenance.as_ref().filter(|p| p.len() == mesh.indices.len())?;
    let mut kinds: Vec<(u32, SurfaceKind)> = Vec::new();
    for fp in provs {
        if !kinds.iter().any(|&(id, _)| id == fp.source_id) {
            kinds.push((fp.source_id, fp.kind));
        }
    }
    Some(kinds)
}

fn resolve_tri_prov(
    orig_id: u32,
    face_id: Option<u64>,
    sources: &[ProvSource],
    cap_prov: FaceProvenance,
) -> FaceProvenance {
    let Some(src) = sources.iter().find(|s| s.orig_id == orig_id) else {
        return cap_prov;
    };
    let lookup = src.kinds.as_ref().zip(face_id).and_then(|(ks, fid)| {
        let sid = fid as u32;
        ks.iter().find(|&&(id, _)| id == sid).map(|&(_, kind)| FaceProvenance { source_id: sid, kind })
    });
    lookup.unwrap_or(src.fallback)
}

fn from_manifold(
    m: &Manifold,
    host: Option<ParametricHost>,
    crease_angle_deg: f64,
    sources: &[ProvSource],
    unmatched_prov: FaceProvenance,
) -> TriMesh3D {
    from_manifold_with_seam(m, host, crease_angle_deg, sources, unmatched_prov, None)
}

fn from_manifold_with_seam(
    m: &Manifold,
    host: Option<ParametricHost>,
    crease_angle_deg: f64,
    sources: &[ProvSource],
    unmatched_prov: FaceProvenance,
    seam: Option<SeamCtx<'_>>,
) -> TriMesh3D {
    let gl = m.get_mesh_gl64(-1);
    let n_verts = gl.num_vert();
    let stride = gl.num_prop.max(3) as usize;
    let mut positions = Vec::with_capacity(n_verts);
    for i in 0..n_verts {
        let base = i * stride;
        positions.push(DVec3::new(
            gl.vert_properties[base],
            gl.vert_properties[base + 1],
            gl.vert_properties[base + 2],
        ));
    }

    // Split vertices across distinct source solids (orig_id) and sharp creases (> ~26 deg)
    // so Gouraud shading and silhouettes never bleed normals across boolean or plane-cut seams.
    let crease_cos = crease_angle_deg.clamp(0.0, 180.0).to_radians().cos();
    let orig_ids = triangle_original_ids(&gl);
    if let Some(ctx) = seam {
        crate::operations::seam_project::reproject_analytic_seam(
            &mut positions,
            &gl.tri_verts,
            &orig_ids,
            crate::operations::seam_project::AnalyticSeamPair {
                orig_a: ctx.orig_a,
                orig_b: ctx.orig_b,
                host_a: ctx.host_a,
                host_b: ctx.host_b,
            },
        );
    }
    let track_prov = sources.iter().any(|s| s.kinds.is_some());
    let mut raw_tris = Vec::with_capacity(gl.num_tri());
    let mut clusters: Vec<Vec<(u32, DVec3, DVec3)>> = vec![Vec::new(); n_verts];
    let mut tri_clusters = Vec::with_capacity(gl.num_tri());
    let mut out_provs = track_prov.then(|| Vec::with_capacity(gl.num_tri()));

    for (t, &orig_id) in orig_ids.iter().enumerate() {
        let a = gl.tri_verts[t * 3] as usize;
        let b = gl.tri_verts[t * 3 + 1] as usize;
        let c = gl.tri_verts[t * 3 + 2] as usize;
        if a >= n_verts || b >= n_verts || c >= n_verts {
            continue;
        }
        let area_n = (positions[b] - positions[a]).cross(positions[c] - positions[a]);
        let fnrm = area_n.normalize_or_zero();
        if fnrm.length_squared() < 0.25 {
            continue;
        }
        let ca = assign_smooth_cluster(&mut clusters[a], orig_id, fnrm, area_n, crease_cos);
        let cb = assign_smooth_cluster(&mut clusters[b], orig_id, fnrm, area_n, crease_cos);
        let cc = assign_smooth_cluster(&mut clusters[c], orig_id, fnrm, area_n, crease_cos);
        raw_tris.push([a, b, c]);
        tri_clusters.push([ca, cb, cc]);
        if let Some(provs) = &mut out_provs {
            provs.push(resolve_tri_prov(orig_id, gl.face_id.get(t).copied(), sources, unmatched_prov));
        }
    }

    let mut vertices = Vec::new();
    let mut colors = (stride >= 6).then(Vec::new);
    let mut base_offsets = vec![0usize; n_verts];
    for i in 0..n_verts {
        base_offsets[i] = vertices.len();
        for &(_, _, sum_n) in &clusters[i] {
            if let Some(c) = &mut colors {
                c.push([3, 4, 5].map(|j| gl.vert_properties[i * stride + j] as f32));
            }
            vertices.push(MeshVertex { pos: positions[i], normal: sum_n.normalize_or_zero(), uv: DVec2::ZERO });
        }
    }

    let indices = raw_tris
        .into_iter()
        .zip(tri_clusters)
        .map(|([a, b, c], [ca, cb, cc])| [base_offsets[a] + ca, base_offsets[b] + cb, base_offsets[c] + cc])
        .collect();

    TriMesh3D { grid_edges: None, vertices, indices, vertex_colors: colors, host, face_provenance: out_provs }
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
    let BoolSpec { solver, crease_angle_deg } = spec;
    if !(0.0..=180.0).contains(&crease_angle_deg) {
        return Err("invalid crease angle".into());
    }
    if solver == GeometrySolver::LightCut {
        return Err("SOLVER_INCOMPATIBLE: LightCut only supports plane cuts; use Auto or Manifold".to_string());
    }
    if !is_watertight_mesh(a) || !is_watertight_mesh(b) {
        return Err("SOLVER_INCOMPATIBLE: Manifold boolean requires closed watertight meshes".to_string());
    }

    let ((ma, orig_a), (mb, orig_b)) = to_manifold_pair(a, b)?;
    let result = match op {
        BoolOp::Union => ma.union(&mb),
        BoolOp::Intersect => ma.intersection(&mb),
        BoolOp::Difference => ma.difference(&mb),
    };
    if result.status() != MError::NoError {
        return Err(format!("Manifold boolean failed: {:?}", result.status()));
    }
    let host = match (&a.host, &b.host) {
        (Some(x), Some(y)) if x.host_id == y.host_id && x.clip_planes == y.clip_planes => Some(x.clone()),
        _ => None,
    };
    let sources = [
        ProvSource {
            orig_id: orig_a,
            kinds: collect_source_kinds(a),
            fallback: FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::Unknown },
        },
        ProvSource {
            orig_id: orig_b,
            kinds: collect_source_kinds(b),
            fallback: FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::Unknown },
        },
    ];
    let unknown = FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::Unknown };
    let seam = SeamCtx { orig_a, orig_b, host_a: a.host.as_ref(), host_b: b.host.as_ref() };
    Ok(from_manifold_with_seam(&result, host, crease_angle_deg, &sources, unknown, Some(seam)))
}

/// Splits a watertight mesh by plane n.x + d = 0 using Manifold::split_by_plane.
pub fn split_by_plane_manifold(mesh: &TriMesh3D, plane: [f64; 4]) -> Result<CutResult, String> {
    if !is_watertight_mesh(mesh) {
        return Err("SOLVER_INCOMPATIBLE: Manifold split_by_plane requires a closed watertight mesh".to_string());
    }
    let p = crate::geometry::clip::normalized_plane(plane).ok_or("INVALID_PLANE")?;
    let (m, orig_m) = to_manifold(mesh)?;
    let (upper_m, lower_m) = m.split_by_plane(MVec3::new(p[0], p[1], p[2]), -p[3]);
    if upper_m.status() != MError::NoError || lower_m.status() != MError::NoError {
        return Err("Manifold split failed".into());
    }
    let src = [ProvSource {
        orig_id: orig_m,
        kinds: collect_source_kinds(mesh),
        fallback: FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::Unknown },
    }];
    let cap_lower = FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::Planar };
    let cap_upper = FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::Planar };
    let mut lower = from_manifold(&lower_m, None, 32., &src, cap_lower);
    let mut upper = from_manifold(&upper_m, None, 32., &src, cap_upper);
    crate::lightcut::set_cut_hosts(mesh, p, &mut lower, &mut upper);
    Ok(CutResult { lower, upper })
}

const MAX_IMPLICIT_SPLIT_VOXELS: u64 = 2_000_000;

fn default_crease_angle_deg() -> f64 {
    32.0
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct ImplicitSplitSpec {
    #[serde(default)]
    pub edge_length: Option<f64>,
    #[serde(default)]
    pub level: f64,
    #[serde(default)]
    pub tolerance: Option<f64>,
    #[serde(default = "default_crease_angle_deg")]
    pub crease_angle_deg: f64,
}

impl Default for ImplicitSplitSpec {
    fn default() -> Self {
        Self { edge_length: None, level: 0.0, tolerance: None, crease_angle_deg: default_crease_angle_deg() }
    }
}

/// Splits a watertight target mesh by a watertight cutter mesh using Manifold::split.
/// `upper` is the portion inside the cutter (target intersect cutter); `lower` is outside (target minus cutter).
pub fn split_by_mesh_with(spec: BoolSpec, target: &TriMesh3D, cutter: &TriMesh3D) -> Result<CutResult, String> {
    if !(0.0..=180.0).contains(&spec.crease_angle_deg) {
        return Err("INVALID_ANGLE: expected crease_angle_deg in [0, 180]".into());
    }
    if spec.solver == GeometrySolver::LightCut {
        return Err("SOLVER_INCOMPATIBLE: LightCut only supports plane cuts; use Auto or Manifold".into());
    }
    if !is_watertight_mesh(target) || !is_watertight_mesh(cutter) {
        return Err("SOLVER_INCOMPATIBLE: Manifold split_by_mesh requires closed watertight meshes".into());
    }
    let ((mt, orig_t), (mc, orig_c)) = to_manifold_pair(target, cutter)?;
    let (inside_m, outside_m) = mt.split(&mc);
    if inside_m.status() != MError::NoError || outside_m.status() != MError::NoError {
        return Err(format!(
            "MANIFOLD_SPLIT_ERROR: split_by_mesh failed (inside={:?}, outside={:?})",
            inside_m.status(),
            outside_m.status()
        ));
    }
    let sources = [
        ProvSource {
            orig_id: orig_t,
            kinds: collect_source_kinds(target),
            fallback: FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::Unknown },
        },
        ProvSource {
            orig_id: orig_c,
            kinds: collect_source_kinds(cutter),
            fallback: FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::Unknown },
        },
    ];
    let unknown = FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::Unknown };
    let seam = SeamCtx { orig_a: orig_t, orig_b: orig_c, host_a: target.host.as_ref(), host_b: cutter.host.as_ref() };
    let lower = from_manifold_with_seam(&outside_m, None, spec.crease_angle_deg, &sources, unknown, Some(seam));
    let seam_u = SeamCtx { orig_a: orig_t, orig_b: orig_c, host_a: target.host.as_ref(), host_b: cutter.host.as_ref() };
    let upper = from_manifold_with_seam(&inside_m, None, spec.crease_angle_deg, &sources, unknown, Some(seam_u));
    Ok(CutResult { lower, upper })
}

fn validate_implicit_split_spec(spec: ImplicitSplitSpec) -> Result<(), String> {
    if !(0.0..=180.0).contains(&spec.crease_angle_deg) {
        return Err("INVALID_ANGLE: expected crease_angle_deg in [0, 180]".into());
    }
    if !spec.level.is_finite() {
        return Err("INVALID_IMPLICIT_SPLIT: level must be finite".into());
    }
    if spec.edge_length.is_some_and(|e| !e.is_finite() || e <= 0.0) {
        return Err("INVALID_IMPLICIT_SPLIT: edge_length must be finite and > 0".into());
    }
    if spec.tolerance.is_some_and(|t| !t.is_finite() || t <= 0.0) {
        return Err("INVALID_IMPLICIT_SPLIT: tolerance must be finite and > 0".into());
    }
    Ok(())
}

fn mesh_aabb(mesh: &TriMesh3D) -> Result<(DVec3, DVec3), String> {
    if mesh.vertices.is_empty() {
        return Err("INVALID_MESH: target mesh has no vertices".into());
    }
    let mut min = DVec3::splat(f64::INFINITY);
    let mut max = DVec3::splat(f64::NEG_INFINITY);
    for v in &mesh.vertices {
        let p = v.pos;
        if !p.is_finite() {
            return Err("INVALID_MESH: target mesh contains non-finite vertex coordinates".into());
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
    spec: ImplicitSplitSpec,
) -> Result<Manifold, String> {
    let diag = (max - min).length().max(crate::tolerance::WorldTolerance::IMPLICIT_SPLIT_DIAG_MIN);
    let edge_length = spec.edge_length.unwrap_or(diag / 32.0);
    let tolerance = spec
        .tolerance
        .unwrap_or((crate::tolerance::WorldTolerance::IMPLICIT_SPLIT_TOL_RATIO * diag).min(0.1 * edge_length));
    let pad = (2.5 * edge_length).max(0.1 * diag);
    let bmin = min - DVec3::splat(pad);
    let bmax = max + DVec3::splat(pad);
    let dim = bmax - bmin;
    let nx = ((dim.x / edge_length).ceil() as u64).saturating_add(1);
    let ny = ((dim.y / edge_length).ceil() as u64).saturating_add(1);
    let nz = ((dim.z / edge_length).ceil() as u64).saturating_add(1);
    let voxels = nx.saturating_mul(ny).saturating_mul(nz);
    if voxels > MAX_IMPLICIT_SPLIT_VOXELS {
        return Err(format!(
            "IMPLICIT_SPLIT_GRID_TOO_FINE: {nx}x{ny}x{nz} ({voxels} voxels) exceeds limit {MAX_IMPLICIT_SPLIT_VOXELS}"
        ));
    }
    let bounds = MBox::from_points(MVec3::new(bmin.x, bmin.y, bmin.z), MVec3::new(bmax.x, bmax.y, bmax.z));
    let saw_non_finite = AtomicBool::new(false);
    let cutter = Manifold::level_set_with_tolerance(
        |p| {
            let v = expr.eval_val(DVec3::new(p.x, p.y, p.z));
            if v.is_finite() {
                v
            } else {
                saw_non_finite.store(true, Ordering::Relaxed);
                -1.0
            }
        },
        bounds,
        edge_length,
        spec.level,
        tolerance,
    );
    if saw_non_finite.load(Ordering::Relaxed) {
        return Err("NON_FINITE_IMPLICIT: implicit expression evaluated to NaN or Inf within padded bounds".into());
    }
    if cutter.status() != MError::NoError {
        return Err(format!("MANIFOLD_LEVEL_SET_ERROR: {:?}", cutter.status()));
    }
    Ok(cutter)
}

/// Splits a watertight target mesh along the implicit surface `expr(x, y, z) = level`.
/// `upper` is the positive half-space `{ expr >= level }`; `lower` is `{ expr <= level }`.
pub fn split_by_implicit_with(
    spec: ImplicitSplitSpec,
    expr_str: &str,
    target: &TriMesh3D,
) -> Result<CutResult, String> {
    validate_implicit_split_spec(spec)?;
    if !is_watertight_mesh(target) {
        return Err("SOLVER_INCOMPATIBLE: Manifold split_by_implicit requires a closed watertight mesh".into());
    }
    let expr = crate::primitives::expr::Expr::parse_implicit(expr_str)?;
    let (min, max) = mesh_aabb(target)?;
    let cutter = build_implicit_halfspace(&expr, min, max, spec)?;
    let (mt, orig_t) = to_manifold(target)?;
    let (upper_m, lower_m) = mt.split(&cutter);
    if upper_m.status() != MError::NoError || lower_m.status() != MError::NoError {
        return Err(format!(
            "MANIFOLD_SPLIT_ERROR: split_by_implicit failed (upper={:?}, lower={:?})",
            upper_m.status(),
            lower_m.status()
        ));
    }
    let sources = [
        ProvSource {
            orig_id: orig_t,
            kinds: collect_source_kinds(target),
            fallback: FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::Unknown },
        },
        ProvSource {
            orig_id: cutter.original_id().max(0) as u32,
            kinds: None,
            fallback: FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::Unknown },
        },
    ];
    let unknown = FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::Unknown };
    let lower = from_manifold(&lower_m, None, spec.crease_angle_deg, &sources, unknown);
    let upper = from_manifold(&upper_m, None, spec.crease_angle_deg, &sources, unknown);
    Ok(CutResult { lower, upper })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{CylinderSpec, SphereSpec};

    #[test]
    fn manifold_boolean_difference_produces_watertight_mesh() {
        let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.5, u_segs: 24, v_segs: 16 });
        let cyl = TriMesh3D::cylinder(
            CylinderSpec {
                center: DVec3::new(0.6, 0.0, 0.0),
                radius: 0.7,
                z_min: -2.0,
                z_max: 2.0,
                u_segs: 24,
                v_segs: 6,
                capped: true,
            },
            7,
        );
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
        let cyl = TriMesh3D::cylinder(
            CylinderSpec {
                center: DVec3::new(0.4, 0.0, 0.0),
                radius: 0.75,
                z_min: -2.0,
                z_max: 2.0,
                u_segs: 24,
                v_segs: 4,
                capped: true,
            },
            9,
        );
        let res = split_by_mesh_with(BoolSpec::default(), &sph, &cyl).expect("split_by_mesh should succeed");
        assert!(is_watertight_mesh(&res.lower));
        assert!(is_watertight_mesh(&res.upper));
        let v_orig = signed_volume(&sph);
        let v_sum = signed_volume(&res.lower) + signed_volume(&res.upper);
        assert!((v_orig - v_sum).abs() < 2.0e-2, "volume mismatch: orig={v_orig}, sum={v_sum}");
        assert!(signed_volume(&res.upper) > 0.5 && signed_volume(&res.lower) > 0.5);
    }

    #[test]
    fn split_by_implicit_wavy_surface_preserves_sign_and_volume() {
        let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.4, u_segs: 24, v_segs: 16 });
        let spec =
            ImplicitSplitSpec { edge_length: Some(0.18), level: 0.0, tolerance: Some(1.0e-4), crease_angle_deg: 32.0 };
        let res =
            split_by_implicit_with(spec, "z - 0.25*sin(2*x)*cos(2*y)", &sph).expect("split_by_implicit should succeed");
        assert!(is_watertight_mesh(&res.lower));
        assert!(is_watertight_mesh(&res.upper));
        let v_orig = signed_volume(&sph);
        let v_sum = signed_volume(&res.lower) + signed_volume(&res.upper);
        assert!((v_orig - v_sum).abs() < 1.0e-2, "volume mismatch: orig={v_orig}, sum={v_sum}");
        let expr = crate::primitives::expr::Expr::parse_implicit("z - 0.25*sin(2*x)*cos(2*y)").unwrap();
        let min_upper = res.upper.vertices.iter().map(|v| expr.eval_val(v.pos)).fold(f64::INFINITY, f64::min);
        let max_lower = res.lower.vertices.iter().map(|v| expr.eval_val(v.pos)).fold(f64::NEG_INFINITY, f64::max);
        assert!(min_upper >= -2.0e-2 && max_lower <= 2.0e-2, "min_upper={min_upper}, max_lower={max_lower}");
    }

    #[test]
    fn split_by_implicit_rejects_open_mesh_non_finite_and_excessive_grid() {
        let open_cyl = TriMesh3D::cylinder(
            CylinderSpec {
                center: DVec3::ZERO,
                radius: 1.0,
                z_min: -1.0,
                z_max: 1.0,
                u_segs: 16,
                v_segs: 2,
                capped: false,
            },
            10,
        );
        let err_open = split_by_implicit_with(ImplicitSplitSpec::default(), "z", &open_cyl).unwrap_err();
        assert!(err_open.contains("SOLVER_INCOMPATIBLE"), "got: {err_open}");

        let sph = TriMesh3D::sphere(SphereSpec { center: DVec3::ZERO, radius: 1.0, u_segs: 16, v_segs: 10 });
        let err_nan = split_by_implicit_with(ImplicitSplitSpec::default(), "sqrt(x)", &sph).unwrap_err();
        assert!(err_nan.contains("NON_FINITE_IMPLICIT"), "got: {err_nan}");

        let fine = ImplicitSplitSpec { edge_length: Some(0.005), ..ImplicitSplitSpec::default() };
        let err_fine = split_by_implicit_with(fine, "z", &sph).unwrap_err();
        assert!(err_fine.contains("IMPLICIT_SPLIT_GRID_TOO_FINE"), "got: {err_fine}");
    }

    #[test]
    fn sphere_cylinder_split_projects_seam_vertices_onto_exact_analytic_intersection() {
        let sphere = TriMesh3D::sphere(crate::mesh::SphereSpec { center: DVec3::ZERO, radius: 1.45, u_segs: 56, v_segs: 36 });
        let cyl = TriMesh3D::cylinder(
            crate::mesh::CylinderSpec {
                center: DVec3::new(0.45, 0.0, 0.0),
                radius: 0.78,
                z_min: -2.0,
                z_max: 2.0,
                u_segs: 48,
                v_segs: 6,
                capped: true,
            },
            2,
        );
        let res = split_by_mesh_with(BoolSpec::default(), &sphere, &cyl).unwrap();
        let provs = res.lower.face_provenance.as_ref().expect("provenance preserved");
        let qkey = |v: DVec3| ((v.x * 1e5).round() as i64, (v.y * 1e5).round() as i64, (v.z * 1e5).round() as i64);
        let mut srcs_by_pos: std::collections::HashMap<_, (_, std::collections::HashSet<_>)> =
            std::collections::HashMap::new();
        for (tri, prov) in res.lower.indices.iter().zip(provs.iter()) {
            for &vi in tri {
                let p = res.lower.vertices[vi].pos;
                srcs_by_pos.entry(qkey(p)).or_insert_with(|| (p, Default::default())).1.insert(prov.source_id);
            }
        }
        let mut checked = 0usize;
        for (p, srcs) in srcs_by_pos.into_values() {
            if srcs.len() == 2 {
                let ds = (p.length() - 1.45).abs();
                let dc = ((p.x - 0.45).hypot(p.y) - 0.78).abs();
                assert!(ds < 1e-8 && dc < 1e-8, "seam vertex not projected onto analytic intersection: ds={ds:.3e} dc={dc:.3e}");
                checked += 1;
            }
        }
        assert!(checked > 20, "expected sphere-cylinder seam vertices, checked={checked}");
    }
}
