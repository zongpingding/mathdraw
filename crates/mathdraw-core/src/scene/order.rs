//! Newell ordering on actual screen overlaps. A depth equality on two planes
//! is their spatial intersection projected into the viewport.
use super::*;
use crate::tolerance::{parametric, ScreenTolerancePt, WorldTolerance};
use std::collections::{BTreeMap, HashSet};

#[path = "face_order.rs"]
mod face_order;
#[path = "face_pool.rs"]
mod face_pool;
#[path = "face_resolve.rs"]
mod face_resolve;

#[derive(Clone, Copy)]
struct Face {
    p: [DVec2; 3],
    z: DVec3,
    lo: DVec2,
    hi: DVec2,
    area: f64,
}

pub(super) fn depth_key(depths: [f64; 3], perspective: bool) -> DVec3 {
    let z = DVec3::from_array(depths);
    if perspective {
        z.recip()
    } else {
        -z
    }
}

impl Face {
    fn new(p: [DVec2; 3], z: DVec3) -> Self {
        let (lo, hi) = tri_bbox_2d(&p);
        // Larger values are nearer. In perspective, reciprocal depth is affine.
        Self { p, z, lo, hi, area: (p[1] - p[0]).perp_dot(p[2] - p[0]) }
    }
    fn bary(&self, q: DVec2) -> DVec3 {
        let v = q - self.p[0];
        let b = v.perp_dot(self.p[2] - self.p[0]) / self.area;
        let c = (self.p[1] - self.p[0]).perp_dot(v) / self.area;
        DVec3::new(1. - b - c, b, c)
    }
    fn at(&self, w: DVec3) -> DVec2 {
        self.p[0] * w.x + self.p[1] * w.y + self.p[2] * w.z
    }

    fn overlap(&self, b: &Self, polygon: &mut Vec<DVec3>) -> Option<DVec3> {
        if self.area.abs() < ScreenTolerancePt::TRI_DOUBLE_AREA_MIN_PT2
            || b.area.abs() < ScreenTolerancePt::TRI_DOUBLE_AREA_MIN_PT2
            || self.lo.cmpge(b.hi).any()
            || b.lo.cmpge(self.hi).any()
        {
            return None;
        }
        let weights = self.p.map(|q| b.bary(q));
        polygon.clear();
        polygon.extend([DVec3::X, DVec3::Y, DVec3::Z]);
        for k in 0..3 {
            crate::geometry::clip::clip_weights(polygon, DVec3::from_array(weights.map(|w| w[k])));
            if polygon.len() < 3 {
                return None;
            }
        }
        let area = polygon[1..]
            .windows(2)
            .map(|w| (self.at(w[0]) - self.at(polygon[0])).perp_dot(self.at(w[1]) - self.at(polygon[0])))
            .sum::<f64>();
        if area.abs() < ScreenTolerancePt::OVERLAP_AREA_PT2 {
            return None;
        }
        Some(DVec3::from_array(weights.map(|w| w.dot(b.z))) - self.z)
    }
}

pub(crate) struct Index {
    faces: Vec<Face>,
    tree: face_pool::BvhIndex,
    lo: DVec2,
    hi: DVec2,
}

impl Index {
    fn new(faces: Vec<Face>) -> Self {
        let lo = faces.iter().fold(DVec2::splat(f64::INFINITY), |a, f| a.min(f.lo));
        let hi = faces.iter().fold(-DVec2::splat(f64::INFINITY), |a, f| a.max(f.hi));
        let ids: Vec<_> = (0..faces.len()).collect();
        let tree = face_pool::BvhIndex::build(ids, |i| &faces[i]);
        Self { faces, tree, lo, hi }
    }

    fn candidates(&self, f: &Face, ids: &mut Vec<usize>) {
        self.tree.query(f.lo, f.hi, ids);
    }

    pub(crate) fn projected(tris: &[ProjectedTri2D]) -> Self {
        Self::new(tris.iter().map(|t| Face::new(t.p, DVec3::ZERO)).collect())
    }

    // Include touching edges and rounding introduced by polygon clipping.
    pub(crate) fn touching(&self, lo: DVec2, hi: DVec2, ids: &mut Vec<usize>) {
        let pad = DVec2::splat(ScreenTolerancePt::CONTOUR_SNAP_PT);
        let (lo, hi) = (lo - pad, hi + pad);
        self.tree.query(lo, hi, ids);
        ids.retain(|&id| !self.faces[id].lo.cmpgt(hi).any() && !lo.cmpgt(self.faces[id].hi).any());
    }

    fn relation(&self, b: &Self) -> (bool, bool) {
        let (mut behind, mut ahead) = (false, false);
        let (mut ids, mut poly) = (Vec::new(), Vec::new());
        for f in &self.faces {
            b.candidates(f, &mut ids);
            for &id in &ids {
                let Some(delta) = f.overlap(&b.faces[id], &mut poly) else { continue };
                let eps = WorldTolerance::depth_order_eps(f.z.abs().max_element());
                behind |= poly.iter().any(|w| w.dot(delta) > eps);
                ahead |= poly.iter().any(|w| w.dot(delta) < -eps);
                if behind && ahead {
                    return (true, true);
                }
            }
        }
        (behind, ahead)
    }
}

pub(crate) type Region = Vec<Vec<[f64; 2]>>;

fn mask(f: &Face, b: &Index) -> Region {
    mask_with_bias(f, b, |_| WorldTolerance::DEPTH_TIE_REL_EPS, false)
}
fn mask_with_bias(f: &Face, b: &Index, bias: impl Fn(usize) -> f64, full_blocker: bool) -> Region {
    let (mut ids, mut poly) = (Vec::new(), Vec::new());
    let mut result = Vec::new();
    b.candidates(f, &mut ids);
    for id in ids {
        let other = &b.faces[id];
        let Some(d) = f.overlap(other, &mut poly) else { continue };
        let eps = f.z.abs().max_element().max(1.) * bias(id);
        if poly.iter().all(|w| w.dot(d) <= eps) {
            continue;
        }
        if full_blocker && poly.iter().all(|w| w.dot(d) > eps) {
            let mut tri = other.p.map(|p| p.to_array());
            if other.area < 0. {
                tri.swap(1, 2);
            }
            result.push(tri.to_vec());
            continue;
        }
        crate::geometry::clip::clip_weights(&mut poly, d);
        if poly.len() < 3 {
            continue;
        }
        if f.area < 0. {
            poly.reverse();
        }
        result.push(poly.iter().map(|&w| f.at(w).to_array()).collect());
    }
    result
}

fn split_layers(layers: Vec<(usize, Region)>, cover: &Region, opaque: bool) -> Vec<(usize, Region)> {
    let mut out = Vec::new();
    for (rank, region) in layers {
        let remain = region.overlay(cover, OverlayRule::Difference, FillRule::NonZero);
        out.extend(remain.into_iter().map(|r| (rank, r)));
        if !opaque {
            let behind = region.overlay(cover, OverlayRule::Intersect, FillRule::NonZero);
            out.extend(behind.into_iter().map(|r| (rank + 1, r)));
        }
    }
    out
}

fn append_region(out: &mut Vec<ProjectedTri2D>, src: &ProjectedTri2D, f: &Face, region: Region) {
    let mut coords = Vec::new();
    let mut holes = Vec::new();
    for ring in region {
        if !coords.is_empty() {
            holes.push(coords.len() / 2);
        }
        coords.extend(ring.into_iter().flatten());
    }
    let Ok(ids) = earcutr::earcut(&coords, &holes, 2) else { return };
    for tri in ids.as_chunks::<3>().0 {
        let p = tri.map(|i| DVec2::new(coords[2 * i], coords[2 * i + 1]));
        // Overlay quantization can leave long, almost collinear ears. A bevel
        // would promote them to visible strokes across the occluding surface.
        let [a, b, c] = p;
        let longest = a.distance_squared(b).max(a.distance_squared(c)).max(b.distance_squared(c));
        let twice_area = (b - a).perp_dot(c - a);
        if twice_area.abs() <= crate::ScreenTolerancePt::CONTOUR_SNAP_PT * longest.sqrt() {
            continue;
        }
        let vertex_colors = p.map(|q| {
            let w = f.bary(q);
            let [a, b, c] = src.vertex_colors;
            let channel = |x: f32, y: f32, z: f32| w.as_vec3().dot(glam::Vec3::new(x, y, z)).clamp(0., 1.);
            ColorRgba::new(channel(a.r, b.r, c.r), channel(a.g, b.g, c.g), channel(a.b, b.b, c.b), a.a)
        });
        let depth_key = DVec3::from_array(p.map(|q| f.bary(q).dot(f.z)));
        out.push(ProjectedTri2D { p, depth_key, vertex_colors, ..src.clone() });
    }
}

fn split_face(
    dst: &mut BTreeMap<usize, Vec<ProjectedTri2D>>,
    tri: ProjectedTri2D,
    f: &Face,
    others: &[(&Index, bool)],
    solid: bool,
    prof: &mut Option<profile::VisibilityProfile>,
) {
    let mut layers = Vec::new();
    for &(tree, opaque) in others {
        if solid && !opaque {
            continue;
        }
        let cover = mask(f, tree);
        if cover.is_empty() {
            continue;
        }
        if layers.is_empty() {
            layers.push((0, vec![f.p.map(|p| p.to_array()).to_vec()]));
        }
        if let Some(pr) = prof.as_mut() {
            pr.occlusion_diff_calls += layers.len();
            pr.occlusion_diff_verts += cover.iter().map(Vec::len).sum::<usize>();
        }
        layers = split_layers(layers, &cover, opaque);
        if layers.is_empty() {
            return;
        }
    }
    if layers.is_empty() {
        dst.entry(0).or_default().push(tri);
        return;
    }
    if let Some(pr) = prof.as_mut() {
        pr.split_orig_faces += 1;
    }
    for (rank, r) in layers {
        let bucket = dst.entry(rank).or_default();
        let before = bucket.len();
        append_region(bucket, &tri, f, r);
        if let Some(pr) = prof.as_mut() {
            pr.fragments += bucket.len().saturating_sub(before);
        }
    }
}

fn edge_spans(fragments: &[&ProjectedTri2D], start: DVec2, dir: DVec2, length: f64) -> Vec<(f64, f64)> {
    let eps = ScreenTolerancePt::CONTOUR_SNAP_PT;
    let mut spans = Vec::new();
    for t in fragments {
        let [a, b, c] = t.p.map(|p| p - start);
        for (u, v) in [(a, b), (b, c), (c, a)] {
            if dir.perp_dot(u).abs().max(dir.perp_dot(v).abs()) > eps {
                continue;
            }
            let (s, t) = (dir.dot(u), dir.dot(v));
            spans.push((s.min(t).max(0.), s.max(t).min(length)));
        }
    }
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (a, b) in spans {
        if b - a <= eps {
            continue;
        }
        if let Some(prev) = merged.last_mut().filter(|prev| a <= prev.1 + eps) {
            prev.1 = prev.1.max(b);
        } else {
            merged.push((a, b));
        }
    }
    merged
}

// Only collinear parts of original edges survive a split. Newly created
// diagonals and occlusion boundaries must not acquire a mesh stroke.
fn fragment_edges(edges: &[ProjectedEdge2D], tris: &[ProjectedTri2D]) -> Vec<ProjectedEdge2D> {
    if edges.is_empty() || tris.is_empty() {
        return Vec::new();
    }
    let mut by_face = std::collections::HashMap::<_, Vec<_>>::new();
    for tri in tris {
        by_face.entry(tri.source_face).or_default().push(tri);
    }
    let mut out = Vec::new();
    for e in edges {
        let Some(fragments) = by_face.get(&e.source_face) else { continue };
        let length = e.a.distance(e.b);
        let eps = ScreenTolerancePt::CONTOUR_SNAP_PT;
        if length <= eps {
            continue;
        }
        let dir = (e.b - e.a) / length;
        let merged = edge_spans(fragments, e.a, dir, length);
        for (s, t) in merged {
            out.push(ProjectedEdge2D { a: e.a + dir * s, b: e.a + dir * t, ..*e });
        }
    }
    out
}

// Split only a mutually dependent component. Opaque blockers remove covered
// fragments. Translucent fragments are grouped by the number of nearer sheets.
fn split_component(
    group: &[usize],
    slots: &mut [Option<ProjectedMesh2D>],
    indexes: &[Index],
    prof: &mut Option<profile::VisibilityProfile>,
) -> Vec<ProjectedMesh2D> {
    let sc_t = profile::start_timer(prof);
    let solid: Vec<_> = slots.iter().map(|m| m.as_ref().is_some_and(|m| m.material.base_color.a >= 1.0)).collect();
    let mut layers = Vec::new();
    for &i in group {
        let mut mesh = slots[i].take().unwrap();
        let others: Vec<_> = group.iter().filter(|&&j| j != i).map(|&j| (&indexes[j], solid[j])).collect();
        let mut buckets = BTreeMap::new();
        let tris = mesh.front_tris.drain(..).chain(mesh.back_tris.drain(..));
        for (tri, face) in tris.zip(&indexes[i].faces) {
            split_face(&mut buckets, tri, face, &others, solid[i], prof);
        }
        buckets.entry(0).or_default();
        for (rank, tris) in buckets {
            let mut m = mesh.clone();
            if rank != 0 {
                m.smooth_silhouettes.clear();
                m.hidden_smooth_silhouettes.clear();
            }
            (m.front_tris, m.back_tris) = tris.into_iter().partition(|t| t.front_facing);
            m.front_mesh_edges = fragment_edges(&mesh.front_mesh_edges, &m.front_tris);
            m.back_mesh_edges = fragment_edges(&mesh.back_mesh_edges, &m.back_tris);
            layers.push((!solid[i], std::cmp::Reverse(rank), m));
        }
    }
    layers.sort_by_key(|x| (x.0, x.1));
    if let Some(pr) = prof.as_mut() {
        pr.split_component_us += sc_t.map_or(0, |t| t.elapsed().as_micros());
    }
    layers.into_iter().map(|x| x.2).collect()
}

fn add_tri_order_edge(faces: &[Face], i: usize, j: usize, poly: &mut Vec<DVec3>, adj: &mut [Vec<usize>]) {
    let Some(delta) = faces[i].overlap(&faces[j], poly) else { return };
    let eps = WorldTolerance::depth_order_eps(faces[i].z.abs().max_element());
    let behind = poly.iter().any(|w| w.dot(delta) > eps);
    let ahead = poly.iter().any(|w| w.dot(delta) < -eps);
    if behind && !ahead {
        adj[i].push(j);
    } else if ahead && !behind {
        adj[j].push(i);
    }
}

fn sub_tri_from_weights(src: &ProjectedTri2D, f: &Face, ws: [DVec3; 3]) -> Option<ProjectedTri2D> {
    let p = ws.map(|w| f.at(w));
    let twice_area = (p[1] - p[0]).perp_dot(p[2] - p[0]);
    if twice_area.abs() <= ScreenTolerancePt::TRI_DOUBLE_AREA_MIN_PT2 {
        return None;
    }
    let depth_key = DVec3::from_array(ws.map(|w| w.dot(f.z)));
    let depth = if depth_key.x < 0.0 && depth_key.y < 0.0 && depth_key.z < 0.0 {
        -(depth_key.x + depth_key.y + depth_key.z) / 3.0
    } else if depth_key.x > 0.0 && depth_key.y > 0.0 && depth_key.z > 0.0 {
        (depth_key.x.recip() + depth_key.y.recip() + depth_key.z.recip()) / 3.0
    } else {
        src.depth
    };
    let [c0, c1, c2] = src.vertex_colors;
    let vertex_colors = ws.map(|w| {
        let wv = w.as_vec3();
        let ch = |a: f32, b: f32, c: f32| wv.dot(glam::Vec3::new(a, b, c)).clamp(0.0, 1.0);
        ColorRgba::new(ch(c0.r, c1.r, c2.r), ch(c0.g, c1.g, c2.g), ch(c0.b, c1.b, c2.b), c0.a)
    });
    let color = ColorRgba::new(
        (vertex_colors[0].r + vertex_colors[1].r + vertex_colors[2].r) / 3.0,
        (vertex_colors[0].g + vertex_colors[1].g + vertex_colors[2].g) / 3.0,
        (vertex_colors[0].b + vertex_colors[1].b + vertex_colors[2].b) / 3.0,
        c0.a,
    );
    Some(ProjectedTri2D { p, depth, depth_key, color, vertex_colors, ..src.clone() })
}

fn split_polygons(polys: Vec<Vec<DVec3>>, delta: DVec3, eps: f64, limit: usize) -> Vec<Vec<DVec3>> {
    let mut next = Vec::with_capacity(polys.len() * 2);
    for p in polys {
        let has_pos = p.iter().any(|w| w.dot(delta) > eps);
        let has_neg = p.iter().any(|w| w.dot(delta) < -eps);
        if !has_pos || !has_neg || next.len() >= limit {
            next.push(p);
            continue;
        }
        let mut pos = p.clone();
        crate::geometry::clip::clip_weights(&mut pos, delta);
        if pos.len() >= 3 {
            next.push(pos);
        }
        let mut neg = p;
        crate::geometry::clip::clip_weights(&mut neg, -delta);
        if neg.len() >= 3 {
            next.push(neg);
        }
    }
    next
}

fn append_split_tri(tri: &ProjectedTri2D, face: &Face, splits: &[DVec3], out: &mut Vec<ProjectedTri2D>) {
    const MAX_POLYS_PER_TRI: usize = 24;
    let eps = WorldTolerance::depth_order_eps(face.z.abs().max_element());
    let mut polys = vec![vec![DVec3::X, DVec3::Y, DVec3::Z]];
    for &delta in splits {
        if polys.len() >= MAX_POLYS_PER_TRI {
            break;
        }
        polys = split_polygons(polys, delta, eps, MAX_POLYS_PER_TRI);
    }
    for p in polys {
        for edge in p.windows(2).skip(1) {
            if let Some(sub) = sub_tri_from_weights(tri, face, [p[0], edge[0], edge[1]]) {
                out.push(sub);
            }
        }
    }
}

/// Splits triangles that genuinely penetrate each other in 3D space along their
/// exact projected intersection line `w.dot(delta) == 0` so painter ordering
/// produces smooth self-intersection boundaries instead of mesh staircasing.
fn split_penetrating_tris(tris: &mut Vec<ProjectedTri2D>) {
    const MAX_INPUT_TRIS: usize = 20_000;
    const MAX_OUT_TRIS: usize = 60_000;

    let n = tris.len();
    if n <= 1 || n > MAX_INPUT_TRIS {
        return;
    }
    let faces: Vec<Face> = tris.iter().map(|t| Face::new(t.p, t.depth_key)).collect();
    let index = Index::new(faces);
    let mut splits: Vec<Vec<DVec3>> = vec![Vec::new(); n];
    let mut any_split = false;
    let (mut ids, mut poly) = (Vec::new(), Vec::new());
    for i in 0..n {
        let fi = &index.faces[i];
        let eps = WorldTolerance::depth_order_eps(fi.z.abs().max_element());
        index.candidates(fi, &mut ids);
        // Splitting one participant suffices to order both halves against
        // the intact triangle and leaves a continuous surface under the cut.
        for &j in ids.iter().take_while(|&&j| j < i) {
            let Some(delta) = fi.overlap(&index.faces[j], &mut poly) else { continue };
            let behind = poly.iter().any(|w| w.dot(delta) > eps);
            let ahead = poly.iter().any(|w| w.dot(delta) < -eps);
            if behind && ahead {
                splits[i].push(delta);
                any_split = true;
            }
        }
    }
    if !any_split {
        return;
    }

    let mut out = Vec::with_capacity(n + n / 4);
    for (i, tri) in tris.drain(..).enumerate() {
        if splits[i].is_empty() || out.len() >= MAX_OUT_TRIS {
            out.push(tri);
            continue;
        }
        let fi = &index.faces[i];
        append_split_tri(&tri, fi, &splits[i], &mut out);
    }
    *tris = out;
}

fn sort_tris_overlap(tris: &mut Vec<ProjectedTri2D>) {
    split_penetrating_tris(tris);
    let n = tris.len();
    if n <= 1 {
        return;
    }
    if n > 32_000 {
        tris.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        return;
    }
    let faces: Vec<Face> = tris.iter().map(|t| Face::new(t.p, t.depth_key)).collect();
    let index = Index::new(faces);
    let mut adj = vec![Vec::new(); n];
    let (mut ids, mut poly) = (Vec::new(), Vec::new());
    for i in 0..n {
        index.candidates(&index.faces[i], &mut ids);
        for &j in &ids {
            if j > i {
                add_tri_order_edge(&index.faces, i, j, &mut poly, &mut adj);
            }
        }
    }
    let mut slots: Vec<Option<ProjectedTri2D>> = tris.drain(..).map(Some).collect();
    for mut comp in tarjan_scc(n, &adj).into_iter().rev() {
        if comp.len() > 1 {
            comp.sort_by(|&a, &b| {
                let da = slots[a].as_ref().map_or(0.0, |t| t.depth);
                let db = slots[b].as_ref().map_or(0.0, |t| t.depth);
                db.total_cmp(&da)
            });
        }
        for idx in comp {
            if let Some(tri) = slots[idx].take() {
                tris.push(tri);
            }
        }
    }
}

// Group nearer triangles into masks with disjoint interiors. Counting the
// masks covering a point is then equivalent to counting individual facets.
fn overlap_masks(
    index: &Index,
    i: usize,
    ranks: &[Option<usize>],
    opaque: bool,
    candidates: &mut Vec<usize>,
) -> (usize, usize, BTreeMap<usize, Region>) {
    let mut rank = 0;
    let mut covered = 0;
    let face = &index.faces[i];
    let mut polygon = Vec::new();
    let mut masks = BTreeMap::<usize, Region>::new();
    index.candidates(face, candidates);
    for &j in candidates.iter().take_while(|&&j| j < i) {
        let Some(other_rank) = ranks[j] else { continue };
        let other = &index.faces[j];
        if face.overlap(other, &mut polygon).is_none() {
            continue;
        }
        rank = rank.max(other_rank + 1);
        // A convex blocker containing all three vertices covers the whole
        // triangle. Preserve its coordinates and avoid unnecessary overlays.
        if face.p.iter().all(|&q| other.bary(q).min_element() >= 0.) {
            covered += 1;
            if opaque {
                break;
            }
            continue;
        }
        let mut ring = other.p.map(|p| p.to_array());
        if other.area < 0. {
            ring.swap(1, 2);
        }
        // One union suffices for opaque coverage. Alpha must count
        // every overlapping facet, including ones behind another facet.
        masks.entry(if opaque { 0 } else { other_rank }).or_default().push(ring.to_vec());
    }
    (rank, covered, masks)
}

// A single facet can be the first layer at one point and the third at
// another. Split at the change in coverage, never at an arbitrary batch edge.
pub(super) fn facet_layers(tris: &[ProjectedTri2D]) -> Vec<Vec<ProjectedTri2D>> {
    coverage_layers(tris, false)
}

pub(crate) fn coverage_layers(tris: &[ProjectedTri2D], opaque: bool) -> Vec<Vec<ProjectedTri2D>> {
    // Count from the eye. Hidden folds may start and end under a continuous
    // foreground facet. They must not cut that facet into separate alpha groups.
    let index = Index::new(tris.iter().rev().map(|tri| Face::new(tri.p, DVec3::ZERO)).collect());
    let mut layers = BTreeMap::<usize, Vec<ProjectedTri2D>>::new();
    let mut ranks = Vec::with_capacity(tris.len());
    let mut candidates = Vec::new();
    for (i, face) in index.faces.iter().enumerate() {
        let src = &tris[tris.len() - 1 - i];
        let (rank, covered, masks) = overlap_masks(&index, i, &ranks, opaque, &mut candidates);
        if opaque && covered != 0 {
            ranks.push(None);
            continue;
        }
        ranks.push(Some(rank));
        if masks.is_empty() {
            layers.entry(covered).or_default().push(src.clone());
            continue;
        }
        let mut parts = vec![(covered, vec![face.p.map(|p| p.to_array()).to_vec()])];
        for mask in masks.into_values() {
            parts = split_layers(parts, &mask, opaque);
        }
        let mut visible = false;
        for (rank, region) in parts {
            let dst = layers.entry(rank).or_default();
            let before = dst.len();
            append_region(dst, src, face, region);
            visible |= dst.len() > before;
        }
        if opaque && !visible {
            ranks[i] = None;
        }
    }
    layers.into_values().rev().filter(|layer| !layer.is_empty()).collect()
}

pub(super) fn finish(m: &mut ProjectedMesh2D) {
    let per_facet = m.material.transparency == crate::TransparencyMode::PerFacet && m.material.base_color.a < 1.0;
    let mix_per_facet = per_facet && !m.back_tris.is_empty() && !m.front_tris.is_empty();
    if mix_per_facet {
        m.front_tris.append(&mut m.back_tris);
        m.front_mesh_edges.append(&mut m.back_mesh_edges);
    }
    sort_tris_overlap(&mut m.back_tris);
    sort_tris_overlap(&mut m.front_tris);
    // Keep projected geometry free of PDF padding. Only grouped SVG
    // sheets need a clip here. The PDF exporter sees the full paint run.
    if m.material.shading == ShadingMode::Gouraud
        && m.material.transparency == crate::TransparencyMode::PerSheetGroup
        && m.material.base_color.a < 1.0
    {
        m.back_clip_contours = crate::clip_contour::outline(&m.back_tris);
        m.front_clip_contours = crate::clip_contour::outline(&m.front_tris);
    }
}

fn separated(i: usize, j: usize, planes: &[Option<(DVec3, DVec3)>], raw: &[&SceneMesh]) -> Option<bool> {
    if let Some((p, n)) = planes[j] {
        if let Some(r) = classify_mesh_vs_plane(&raw[i].mesh, p, n) {
            return Some(r);
        }
    }
    planes[i].and_then(|(p, n)| classify_mesh_vs_plane(&raw[j].mesh, p, n)).map(|r| !r)
}

pub(super) fn order(
    projected: Vec<ProjectedMesh2D>,
    raw: &[&SceneMesh],
    cam: &CameraSpec,
    prof: &mut Option<profile::VisibilityProfile>,
) -> Vec<ProjectedMesh2D> {
    let n = projected.len();
    if n < 2 {
        return projected;
    }
    let idx_t = profile::start_timer(prof);
    let mut indexes = Vec::new();
    let mut slots = Vec::new();
    for m in projected {
        let faces = m.front_tris.iter().chain(&m.back_tris).map(|t| Face::new(t.p, t.depth_key)).collect();
        indexes.push(Index::new(faces));
        slots.push(Some(m));
    }
    if let Some(pr) = prof.as_mut() {
        pr.index_us += idx_t.map_or(0, |t| t.elapsed().as_micros());
        let face_mem: usize = indexes.iter().map(|idx| idx.faces.len() * std::mem::size_of::<Face>()).sum();
        pr.note_temp_mem(face_mem);
    }
    let graph_t = profile::start_timer(prof);
    let planes: Vec<_> = raw.iter().map(|m| detect_mesh_plane(&m.mesh, cam)).collect();
    let mut adj = vec![Vec::new(); n];
    for i in 0..n {
        for j in i + 1..n {
            if indexes[i].faces.is_empty() || indexes[j].faces.is_empty() {
                continue;
            }
            let a = &indexes[i];
            let b = &indexes[j];
            if a.lo.cmpge(b.hi).any() || b.lo.cmpge(a.hi).any() {
                continue;
            }
            let (behind, ahead) = separated(i, j, &planes, raw).map(|r| (r, !r)).unwrap_or_else(|| a.relation(b));
            if behind {
                adj[i].push(j);
            }
            if ahead {
                adj[j].push(i);
            }
        }
    }
    if let Some(pr) = prof.as_mut() {
        pr.graph_us += graph_t.map_or(0, |t| t.elapsed().as_micros());
    }
    let res_t = profile::start_timer(prof);
    let mut result = Vec::new();
    for group in tarjan_scc(n, &adj).into_iter().rev() {
        if group.len() == 1 {
            result.push(slots[group[0]].take().unwrap());
            continue;
        }
        if let Some(pr) = prof.as_mut() {
            pr.mesh_scc_count += 1;
            pr.max_mesh_scc_meshes = pr.max_mesh_scc_meshes.max(group.len());
            let tris: usize = group.iter().map(|&i| indexes[i].faces.len()).sum();
            pr.max_mesh_scc_tris = pr.max_mesh_scc_tris.max(tris);
        }
        result.extend(resolve_scc(&group, &mut slots, &indexes, prof));
    }
    if let Some(pr) = prof.as_mut() {
        pr.resolve_us += res_t.map_or(0, |t| t.elapsed().as_micros());
    }
    result
}

fn can_split_sheets(m: &ProjectedMesh2D) -> bool {
    m.material.transparency != crate::TransparencyMode::WholeObjectGroup || m.material.base_color.a >= 1.0
}

fn avg_tri_depth(tris: &[ProjectedTri2D], fallback: f64) -> f64 {
    if tris.is_empty() {
        fallback
    } else {
        tris.iter().map(|t| t.depth).sum::<f64>() / tris.len() as f64
    }
}

fn split_front_back_mesh(mut m: ProjectedMesh2D) -> Vec<ProjectedMesh2D> {
    if !can_split_sheets(&m) || m.back_tris.is_empty() || m.front_tris.is_empty() {
        return vec![m];
    }
    let mut back = m.clone();
    back.front_tris.clear();
    back.front_clip_contours.clear();
    back.front_mesh_edges.clear();
    back.smooth_silhouettes.clear();
    back.hidden_smooth_silhouettes.clear();
    back.avg_depth = avg_tri_depth(&back.back_tris, m.avg_depth);

    m.back_tris.clear();
    m.back_clip_contours.clear();
    m.back_mesh_edges.clear();
    m.avg_depth = avg_tri_depth(&m.front_tris, m.avg_depth);
    vec![back, m]
}

fn build_mesh_graph(meshes: Vec<ProjectedMesh2D>) -> (Vec<Option<ProjectedMesh2D>>, Vec<Index>, Vec<Vec<usize>>) {
    let n = meshes.len();
    let mut indexes = Vec::with_capacity(n);
    let mut slots = Vec::with_capacity(n);
    for m in meshes {
        let faces = m.front_tris.iter().chain(&m.back_tris).map(|t| Face::new(t.p, t.depth_key)).collect();
        indexes.push(Index::new(faces));
        slots.push(Some(m));
    }
    let mut adj = vec![Vec::new(); n];
    for i in 0..n {
        for j in i + 1..n {
            if indexes[i].faces.is_empty() || indexes[j].faces.is_empty() {
                continue;
            }
            let (a, b) = (&indexes[i], &indexes[j]);
            if a.lo.cmpge(b.hi).any() || b.lo.cmpge(a.hi).any() {
                continue;
            }
            let (behind, ahead) = a.relation(b);
            if behind {
                adj[i].push(j);
            }
            if ahead {
                adj[j].push(i);
            }
        }
    }
    (slots, indexes, adj)
}

fn classify_tri_vs_others(f: &Face, others: &[&Index], ids: &mut Vec<usize>, poly: &mut Vec<DVec3>) -> (bool, bool) {
    let (mut any_in_front, mut any_behind) = (false, false);
    let eps = WorldTolerance::depth_order_eps(f.z.abs().max_element());
    for other in others {
        other.candidates(f, ids);
        for &id in ids.iter() {
            let Some(delta) = f.overlap(&other.faces[id], poly) else { continue };
            any_in_front |= poly.iter().any(|w| w.dot(delta) > eps);
            any_behind |= poly.iter().any(|w| w.dot(delta) < -eps);
            if any_in_front && any_behind {
                return (true, true);
            }
        }
    }
    (any_in_front, any_behind)
}

fn build_partitioned_mesh(
    template: &ProjectedMesh2D,
    tris: Vec<ProjectedTri2D>,
    is_behind_layer: bool,
) -> ProjectedMesh2D {
    let mut m = template.clone();
    m.back_clip_contours.clear();
    m.front_clip_contours.clear();
    if is_behind_layer {
        // Match split_component(rank != 0): keep both visible and hidden
        // silhouette streams on the frontmost sheet so dashed hidden lines
        // are not buried under nearer translucent layers.
        m.smooth_silhouettes.clear();
        m.hidden_smooth_silhouettes.clear();
    }
    (m.front_tris, m.back_tris) = tris.into_iter().partition(|t| t.front_facing);
    m.front_mesh_edges = fragment_edges(&template.front_mesh_edges, &m.front_tris);
    m.back_mesh_edges = fragment_edges(&template.back_mesh_edges, &m.back_tris);
    let fallback = template.avg_depth;
    let total = m.front_tris.len() + m.back_tris.len();
    m.avg_depth = if total == 0 {
        fallback
    } else {
        m.front_tris.iter().chain(&m.back_tris).map(|t| t.depth).sum::<f64>() / total as f64
    };
    m
}

fn split_occluded_sheet(mesh: ProjectedMesh2D, index: &Index, others: &[&Index]) -> Vec<ProjectedMesh2D> {
    if !can_split_sheets(&mesh) {
        return vec![mesh];
    }
    let (mut behind_tris, mut rest_tris) = (Vec::new(), Vec::new());
    let (mut ids, mut poly) = (Vec::new(), Vec::new());
    let all_tris = mesh.front_tris.iter().chain(&mesh.back_tris);
    for (tri, face) in all_tris.zip(&index.faces) {
        let (in_front, behind) = classify_tri_vs_others(face, others, &mut ids, &mut poly);
        if in_front && !behind {
            behind_tris.push(tri.clone());
        } else {
            rest_tris.push(tri.clone());
        }
    }
    if behind_tris.is_empty() || rest_tris.is_empty() {
        return vec![mesh];
    }
    vec![build_partitioned_mesh(&mesh, behind_tris, true), build_partitioned_mesh(&mesh, rest_tris, false)]
}

fn resolve_scc_depth_layers(
    group: &[usize],
    slots: &mut [Option<ProjectedMesh2D>],
    indexes: &[Index],
    prof: &mut Option<profile::VisibilityProfile>,
) -> Vec<ProjectedMesh2D> {
    let mut split_meshes = Vec::with_capacity(group.len() * 2);
    for &i in group {
        let others: Vec<_> = group.iter().filter(|&&j| j != i).map(|&j| &indexes[j]).collect();
        let mesh = slots[i].take().unwrap();
        split_meshes.extend(split_occluded_sheet(mesh, &indexes[i], &others));
    }
    if split_meshes.len() == group.len() {
        for (&i, mesh) in group.iter().zip(split_meshes) {
            slots[i] = Some(mesh);
        }
        return split_component(group, slots, indexes, prof);
    }
    let (mut sub_slots, sub_indexes, sub_adj) = build_mesh_graph(split_meshes);
    let mut out = Vec::new();
    for sub in tarjan_scc(sub_slots.len(), &sub_adj).into_iter().rev() {
        if sub.len() == 1 {
            out.push(sub_slots[sub[0]].take().unwrap());
        } else {
            out.extend(split_component(&sub, &mut sub_slots, &sub_indexes, prof));
        }
    }
    out
}

// Before invoking per-triangle 2D boolean splitting on a cyclic component,
// decompose double-sided shells into separate back/front sheets and then
// peel strictly-behind triangles from remaining cyclic shells.
fn resolve_scc(
    group: &[usize],
    slots: &mut [Option<ProjectedMesh2D>],
    indexes: &[Index],
    prof: &mut Option<profile::VisibilityProfile>,
) -> Vec<ProjectedMesh2D> {
    if let Some(ordered) = face_order::try_face_order_scc(group, slots, indexes, prof) {
        return ordered;
    }
    let mut split_meshes = Vec::with_capacity(group.len() * 2);
    for &i in group {
        split_meshes.extend(split_front_back_mesh(slots[i].take().unwrap()));
    }
    if split_meshes.len() == group.len() {
        for (&i, mesh) in group.iter().zip(split_meshes) {
            slots[i] = Some(mesh);
        }
        return resolve_scc_depth_layers(group, slots, indexes, prof);
    }
    let (mut sub_slots, sub_indexes, sub_adj) = build_mesh_graph(split_meshes);
    let mut out = Vec::new();
    for sub in tarjan_scc(sub_slots.len(), &sub_adj).into_iter().rev() {
        if sub.len() == 1 {
            out.push(sub_slots[sub[0]].take().unwrap());
        } else {
            out.extend(resolve_scc_depth_layers(&sub, &mut sub_slots, &sub_indexes, prof));
        }
    }
    out
}

fn source_cell(mesh: &TriMesh3D, id: u32) -> [glam::Vec2; 2] {
    let [a, b, c] = mesh.indices[id as usize].map(|i| mesh.vertices[i].uv.as_vec2());
    [a.min(b).min(c), a.max(b).max(c)]
}

// A matching instance is insufficient: a folded surface can occlude itself.
// Only a nearby supporting cell qualifies for the slightly larger depth tolerance.
fn local_cell(cell: [glam::Vec2; 2], uv: [DVec2; 3], d: &crate::Decal) -> bool {
    let lo = uv[0].min(uv[1]).min(uv[2]);
    let hi = uv[0].max(uv[1]).max(uv[2]);
    for axis in 0..2 {
        let (a, b) = (cell[0][axis] as f64, cell[1][axis] as f64);
        let mut dist = 0.5 * (a + b - lo[axis] - hi[axis]);
        if d.periodic[axis] {
            let span = d.domain[axis].1 - d.domain[axis].0;
            dist -= (dist / span).round() * span;
        }
        if dist.abs() > 0.5 * (b - a + hi[axis] - lo[axis]) + parametric::CELL_OVERLAP_EPS {
            return false;
        }
    }
    true
}

struct Blocker {
    marker: bool,
    cells: Vec<[glam::Vec2; 2]>,
    face_surfaces: Vec<Option<crate::surface::SurfaceId>>,
    raw_face_surfaces: Vec<Option<crate::surface::SurfaceId>>,
    face_front: Vec<bool>,
    index: Index,
    before: usize,
    alpha: f32,
}

impl Blocker {
    fn bias_for(
        &self,
        id: usize,
        target_sid: Option<crate::surface::SurfaceId>,
        target_support: Option<crate::surface::SurfaceId>,
        front: Option<bool>,
        uv: [DVec2; 3],
        decal: &crate::Decal,
    ) -> f64 {
        if target_sid.is_some()
            && self.face_surfaces.get(id).copied().flatten() == target_sid
            && local_cell(self.cells[id], uv, decal)
        {
            return WorldTolerance::DECAL_DEPTH_REL_EPS;
        }
        if target_support.is_some()
            && self.raw_face_surfaces.get(id).copied().flatten() == target_support
            && self.face_surfaces.get(id).copied().flatten().is_none()
            && front.is_none_or(|f| self.face_front.get(id).copied() == Some(f))
        {
            return WorldTolerance::DECAL_DEPTH_REL_EPS;
        }
        WorldTolerance::DEPTH_TIE_REL_EPS
    }

    fn covers(&self, p: DVec2, z: f64, ids: &mut Vec<usize>) -> bool {
        let f = Face::new([p; 3], DVec3::splat(z));
        self.index.candidates(&f, ids);
        ids.iter().any(|&i| {
            let face = &self.index.faces[i];
            let w = face.bary(p);
            w.min_element() >= -parametric::BARY_EPS
                && w.dot(face.z) > z + WorldTolerance::DEPTH_OCCLUDE_REL_EPS * z.abs().max(1.)
        })
    }
}

pub(crate) struct Cover {
    blockers: Vec<Blocker>,
    present_surfaces: HashSet<crate::surface::SurfaceId>,
    has_markers: bool,
    perspective: bool,
    pub(crate) end: usize,
}

pub(crate) struct Piece {
    pub before: usize,
    pub transmission: f32,
    pub rings: Region,
}

fn dissolve_mask(mut regions: Region) -> Region {
    if regions.len() < 2 {
        return regions;
    }
    let step = ScreenTolerancePt::CONTOUR_SNAP_PT;
    for p in regions.iter_mut().flatten() {
        *p = p.map(|x| (x / step).round() * step);
    }
    // Adjacent intersections share edges. Dissolve them once before
    // splitting each visible piece by this same mask.
    i_overlay::float::overlay::FloatOverlay::with_subj(&regions)
        .overlay(OverlayRule::Union, FillRule::NonZero)
        .into_iter()
        .flatten()
        .collect()
}

fn combine(a: &Region, b: &Region, op: OverlayRule) -> Region {
    a.overlay(b, op, FillRule::NonZero).into_iter().flatten().collect()
}

impl Cover {
    fn push_mesh_side(&mut self, i: usize, mesh: &ProjectedMesh2D, src_mesh: &TriMesh3D, marker: bool, front: bool) {
        let alpha = mesh.material.base_color.a;
        let whole = mesh.material.transparency == crate::TransparencyMode::WholeObjectGroup && alpha < 1.;
        if alpha <= 0. || (whole && !front) {
            return;
        }
        let tris = if front { &mesh.front_tris } else { &mesh.back_tris };
        let (mut cells, mut face_surfaces, mut raw_face_surfaces, mut face_front) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let has_surfaces = !mesh.surface_ids.is_empty();
        let faces: Vec<_> = tris
            .iter()
            .map(|t| (t, front))
            .chain(mesh.back_tris.iter().filter(|_| whole).map(|t| (t, false)))
            .inspect(|&(t, is_front)| {
                face_front.push(is_front);
                if has_surfaces {
                    let cell = source_cell(src_mesh, t.source_face);
                    let uv_valid = (cell[1] - cell[0]).length_squared() > parametric::UV_CELL_SPAN_SQ_MIN;
                    let surf = src_mesh
                        .face_sources
                        .as_ref()
                        .and_then(|fs| fs.get(t.source_face as usize))
                        .and_then(|fs| src_mesh.surfaces.get(fs.surface as usize));
                    let raw_sid = surf.map(|s| s.support_id);
                    if !marker {
                        self.present_surfaces.extend(raw_sid);
                    }
                    let sid = surf
                        .filter(|s| {
                            uv_valid && !matches!(s.retained_domain(), crate::surface::RetainedDomain::UnresolvedTrim)
                        })
                        .map(|s| s.id);
                    cells.push(cell);
                    face_surfaces.push(sid);
                    raw_face_surfaces.push(raw_sid);
                }
            })
            .map(|(t, _)| Face::new(t.p, t.depth_key))
            .collect();
        if faces.is_empty() {
            return;
        }
        let before = 2 * i + usize::from(front);
        self.blockers.push(Blocker {
            marker,
            cells,
            face_surfaces,
            raw_face_surfaces,
            face_front,
            index: Index::new(faces),
            before,
            alpha,
        });
    }

    pub(crate) fn new(meshes: &[ProjectedMesh2D], raw: &[&SceneMesh], scene: &Scene3D, needed: bool) -> Self {
        let has_markers = raw.len() > scene.meshes.len();
        let mut cover = Self {
            blockers: vec![],
            present_surfaces: HashSet::new(),
            has_markers,
            perspective: !scene.camera.is_orthographic(),
            end: 2 * meshes.len(),
        };
        if !needed && !has_markers {
            return cover;
        }
        for (i, mesh) in meshes.iter().enumerate() {
            let marker = mesh.source_mesh >= scene.meshes.len();
            if !needed && !marker {
                continue;
            }
            let src_mesh = &raw[mesh.source_mesh].mesh;
            for front in [false, true] {
                cover.push_mesh_side(i, mesh, src_mesh, marker, front);
            }
        }
        cover
    }

    fn host_support_mask(&self, face: &Face, target_sid: crate::surface::SurfaceId, front: bool, lift: f64) -> Region {
        let mut support = Vec::new();
        let (mut ids, mut poly) = (Vec::new(), Vec::new());
        let max_gap = (lift.abs() * 14.0).max(0.28);
        for b in &self.blockers {
            if b.marker {
                continue;
            }
            b.index.candidates(face, &mut ids);
            for &id in &ids {
                if b.raw_face_surfaces.get(id).copied().flatten() != Some(target_sid)
                    || b.face_front.get(id).copied() != Some(front)
                {
                    continue;
                }
                let Some(d) = face.overlap(&b.index.faces[id], &mut poly) else { continue };
                let w_avg = poly.iter().copied().sum::<DVec3>() / poly.len() as f64;
                let z_d = w_avg.dot(face.z);
                let z_h = z_d + w_avg.dot(d);
                let depth_diff = if self.perspective { (1.0 / z_h - 1.0 / z_d).abs() } else { (z_h - z_d).abs() };
                if !depth_diff.is_finite() || depth_diff > max_gap {
                    continue;
                }
                let mut ring: Vec<[f64; 2]> = poly.iter().map(|&w| face.at(w).to_array()).collect();
                if face.area < 0.0 {
                    ring.reverse();
                }
                support.push(ring);
            }
        }
        support
    }

    pub(crate) fn partition<'a>(
        &self,
        tris: impl Iterator<Item = &'a crate::raster_proj::ScreenTriUv>,
        decal: &crate::Decal,
        front: Option<bool>,
        attenuate: bool,
    ) -> Vec<Piece> {
        let mut visible_parts: Region = Vec::new();
        let mut layers = BTreeMap::<usize, (f32, Region)>::new();
        let target_sid = decal.surface_id();
        let target_support = decal.support_id;
        let host_clip =
            front.and_then(|f| target_support.filter(|sid| self.present_surfaces.contains(sid)).map(|sid| (sid, f)));
        for tri in tris {
            let (p, z) = (tri.p, tri.depth);
            let uv = decal.host_uv(tri.uv);
            let Some(t) = ccw_tri_2d(p[0], p[1], p[2]) else { continue };
            let face = Face::new(p, depth_key(z, self.perspective));
            let base: Region = if let Some((sid, is_front)) = host_clip {
                let support = self.host_support_mask(&face, sid, is_front, decal.lift);
                if support.is_empty() {
                    continue;
                }
                [t.as_slice()]
                    .overlay(&support, OverlayRule::Intersect, FillRule::NonZero)
                    .into_iter()
                    .flatten()
                    .collect()
            } else {
                vec![t.to_vec()]
            };
            if base.is_empty() {
                continue;
            }
            let mut tri_opaque = Vec::new();
            for b in &self.blockers {
                let bias = |id| b.bias_for(id, target_sid, target_support, front, uv, decal);
                let covered = mask_with_bias(&face, &b.index, bias, b.alpha >= 1.);
                if covered.is_empty() {
                    continue;
                }
                if b.alpha >= 1. {
                    tri_opaque.extend(covered);
                } else {
                    layers.entry(b.before).or_insert_with(|| (b.alpha, Vec::new())).1.extend(covered);
                }
            }
            if tri_opaque.is_empty() {
                visible_parts.extend(base);
            } else {
                visible_parts.extend(combine(&base, &tri_opaque, OverlayRule::Difference));
            }
        }
        if visible_parts.is_empty() {
            return vec![];
        }
        let visible: Region = if visible_parts.len() == 1 {
            visible_parts
        } else {
            i_overlay::float::overlay::FloatOverlay::with_subj(&visible_parts)
                .overlay(OverlayRule::Union, FillRule::NonZero)
                .into_iter()
                .flatten()
                .collect()
        };
        if visible.is_empty() {
            return vec![];
        }
        let mut parts = vec![Piece { before: self.end, transmission: 1., rings: visible }];
        for (before, (alpha, mask)) in layers {
            let mask = dissolve_mask(mask);
            let mut next = Vec::new();
            for mut part in parts {
                if !attenuate && part.before < before {
                    next.push(part);
                    continue;
                }
                let behind = combine(&part.rings, &mask, OverlayRule::Intersect);
                if !behind.is_empty() {
                    part.rings = combine(&part.rings, &mask, OverlayRule::Difference);
                    next.push(Piece {
                        before: before.min(part.before),
                        transmission: part.transmission * (1. - alpha),
                        rings: behind,
                    });
                }
                if !part.rings.is_empty() {
                    next.push(part);
                }
            }
            parts = next;
        }
        parts
    }

    // Curve bias compensates for chord error on sampled hosts. It can exceed
    // the entire thickness of a small arrowhead, which has no such error.
    pub(super) fn behind_marker(&self, p: DVec3, ctx: &crate::VisibilityContext) -> bool {
        if !self.has_markers {
            return false;
        }
        let Some((q, depth)) = ctx.camera.project_point(p, ctx.viewport_pt) else { return false };
        let z = if self.perspective { depth.recip() } else { -depth };
        let mut ids = Vec::new();
        self.blockers.iter().rev().find(|b| b.alpha >= 1. && b.covers(q, z, &mut ids)).is_some_and(|b| b.marker)
    }

    pub(crate) fn at(&self, p: DVec2, depth: f64) -> (usize, f32) {
        let mut slot = self.end;
        let mut transmission = 1.;
        let z = if self.perspective { depth.recip() } else { -depth };
        let mut ids = Vec::new();
        for b in &self.blockers {
            if b.covers(p, z, &mut ids) {
                slot = slot.min(b.before);
                transmission *= 1. - b.alpha;
            }
        }
        (slot, transmission)
    }
}

/// Local depth ordering of transparent decal groups. Coplanar ties retain input order.
pub(super) struct DecalIndex(Index);

impl DecalIndex {
    pub(super) fn build(tris: impl Iterator<Item = WrappedTriDepth>, cam: &CameraSpec) -> Self {
        let faces = tris.map(|(p, z)| Face::new(p, depth_key(z, !cam.is_orthographic()))).collect();
        Self(Index::new(faces))
    }

    pub(super) fn nearer(&self, other: &Self) -> Region {
        let (a, b) = (&self.0, &other.0);
        if a.lo.cmpge(b.hi).any() || b.lo.cmpge(a.hi).any() {
            return vec![];
        }
        let mut regions = Vec::new();
        for f in &a.faces {
            regions.extend(mask(f, b));
        }
        dissolve_mask(regions)
    }
}

pub(super) fn rank(rings: Region, masks: &[Region]) -> BTreeMap<std::cmp::Reverse<usize>, Region> {
    let mut parts = vec![(0, rings)];
    for mask in masks {
        parts = split_layers(parts, mask, false);
    }
    let mut result = BTreeMap::<_, Region>::new();
    for (i, r) in parts {
        result.entry(std::cmp::Reverse(i)).or_default().extend(r);
    }
    result
}

#[cfg(test)]
mod self_intersection_tests {
    use super::*;

    fn mk_tri(p: [DVec2; 3], depths: [f64; 3], front_facing: bool, color: ColorRgba) -> ProjectedTri2D {
        let dk = depth_key(depths, false);
        let depth = (depths[0] + depths[1] + depths[2]) / 3.0;
        ProjectedTri2D { source_face: 0, p, depth, depth_key: dk, color, vertex_colors: [color; 3], front_facing }
    }

    #[test]
    fn hidden_fold_does_not_split_the_front_gradient() {
        let red = ColorRgba::new(1., 0., 0., 0.5);
        let blue = ColorRgba::new(0., 0., 1., 0.5);
        let hidden = mk_tri([DVec2::ZERO, DVec2::X, DVec2::Y], [2.; 3], false, blue);
        let mut front = mk_tri([DVec2::ZERO, DVec2::X * 3., DVec2::Y * 3.], [1.; 3], true, red);
        front.vertex_colors[1] = blue;
        let layers = facet_layers(&[hidden.clone(), hidden, front.clone()]);
        assert_eq!(layers.len(), 3);
        assert_eq!(layers[2].len(), 1);
        assert_eq!(layers[2][0].p, front.p);
        assert_eq!(layers[2][0].vertex_colors.map(|c| c.b), [0., 1., 0.]);
    }

    #[test]
    fn facet_layers_follow_local_coverage_and_paint_order() {
        let square = |x, color| {
            let a = DVec2::new(x, 0.);
            let b = a + DVec2::X * 10.;
            let c = a + DVec2::splat(10.);
            let d = a + DVec2::Y * 10.;
            [[a, b, c], [a, d, c]].map(|p| mk_tri(p, [1.; 3], true, color))
        };
        let red = ColorRgba::new(1., 0., 0., 0.5);
        let blue = ColorRgba::new(0., 0., 1., 0.5);
        let first = square(0., red);
        assert_eq!(facet_layers(&first).len(), 1);
        let layers = facet_layers(&[first.clone(), square(5., blue), first].concat());
        assert_eq!(layers.len(), 3);
        let area = |ts: &[ProjectedTri2D]| ts.iter().map(|t| Face::new(t.p, t.depth_key).area.abs() * 0.5).sum::<f64>();
        for (ts, expected) in layers.iter().zip([50., 100., 150.]) {
            assert!((area(ts) - expected).abs() < ScreenTolerancePt::CONTOUR_SNAP_PT);
        }
        let sample = |x| {
            layers
                .iter()
                .flatten()
                .filter(|t| Face::new(t.p, t.depth_key).bary(DVec2::new(x, 3.75)).min_element() > 0.)
                .map(|t| t.color.r)
                .collect::<Vec<_>>()
        };
        assert_eq!(sample(2.), [1., 1.]);
        assert_eq!(sample(7.), [1., 0., 1.]);
        assert_eq!(sample(12.), [0.]);
    }

    #[test]
    fn split_penetrating_tris_eliminates_3d_intersections() {
        let blue = ColorRgba::new(0.1, 0.5, 0.9, 0.55);
        let coral = ColorRgba::new(0.9, 0.4, 0.1, 0.55);
        // Two overlapping triangles that cross in depth along x = 50:
        // Tri A slopes from z = 2 (left) to z = 8 (right); Tri B is flat at z = 5.
        let tri_a = mk_tri(
            [DVec2::new(0.0, 0.0), DVec2::new(100.0, 0.0), DVec2::new(50.0, 100.0)],
            [2.0, 8.0, 5.0],
            true,
            blue,
        );
        let tri_b = mk_tri(
            [DVec2::new(0.0, 100.0), DVec2::new(100.0, 100.0), DVec2::new(50.0, 0.0)],
            [5.0, 5.0, 5.0],
            false,
            coral,
        );
        let mut tris = vec![tri_a, tri_b];
        sort_tris_overlap(&mut tris);
        assert_eq!(tris.len(), 3, "one intact support and two halves at the crossing");
        assert_eq!(tris.iter().filter(|t| t.color.b == blue.b).count(), 1);

        // Verify zero penetrating pairs remain after splitting.
        let faces: Vec<Face> = tris.iter().map(|t| Face::new(t.p, t.depth_key)).collect();
        let mut poly = Vec::new();
        for i in 0..faces.len() {
            let eps = WorldTolerance::depth_order_eps(faces[i].z.abs().max_element());
            for j in (i + 1)..faces.len() {
                if let Some(delta) = faces[i].overlap(&faces[j], &mut poly) {
                    let behind = poly.iter().any(|w| w.dot(delta) > eps);
                    let ahead = poly.iter().any(|w| w.dot(delta) < -eps);
                    assert!(!(behind && ahead), "residual penetrating pair ({i}, {j}) after split");
                }
            }
        }
    }

    #[test]
    fn finish_mixes_front_and_back_for_translucent_per_facet() {
        let blue = ColorRgba::new(0.1, 0.5, 0.9, 0.55);
        let coral = ColorRgba::new(0.9, 0.4, 0.1, 0.55);
        let far_front = mk_tri(
            [DVec2::new(0.0, 0.0), DVec2::new(60.0, 0.0), DVec2::new(30.0, 60.0)],
            [10.0, 10.0, 10.0],
            true,
            blue,
        );
        let near_back = mk_tri(
            [DVec2::new(0.0, 0.0), DVec2::new(60.0, 0.0), DVec2::new(30.0, 60.0)],
            [4.0, 4.0, 4.0],
            false,
            coral,
        );
        let mut mesh = ProjectedMesh2D {
            material: MaterialSpec {
                base_color: blue,
                back_color: Some(coral),
                specular: 0.2,
                shininess: 16.0,
                crease_angle_deg: 32.0,
                mesh_edge: None,
                transparency: crate::TransparencyMode::PerFacet,
                shading: ShadingMode::Gouraud,
                cel_bands: None,
            },
            silhouette_stroke: None,
            hidden_silhouette_stroke: None,
            back_tris: vec![near_back],
            front_tris: vec![far_front],
            back_mesh_edges: Vec::new(),
            front_mesh_edges: Vec::new(),
            smooth_silhouettes: crate::silhouette::SilhouettePaths::default(),
            hidden_smooth_silhouettes: crate::silhouette::SilhouettePaths::default(),
            back_clip_contours: Vec::new(),
            front_clip_contours: Vec::new(),
            avg_depth: 7.0,
            surface_ids: Vec::new(),
            source_mesh: 0,
        };
        finish(&mut mesh);
        assert!(mesh.back_tris.is_empty(), "PerFacet translucent mesh should unify back_tris into front_tris");
        assert_eq!(mesh.front_tris.len(), 2);
        // Farther front_facing triangle (z=10) must be painted before nearer back_facing triangle (z=4).
        assert!(mesh.front_tris[0].front_facing);
        assert!(!mesh.front_tris[1].front_facing);
    }
}
