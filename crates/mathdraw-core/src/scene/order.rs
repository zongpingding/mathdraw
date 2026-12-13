//! Newell ordering on actual screen overlaps. A depth equality on two planes
//! is their spatial intersection projected into the viewport.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct Face {
    p: [DVec2; 3],
    z: DVec3,
    lo: DVec2,
    hi: DVec2,
    area: f64,
    front: bool,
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
    fn new(p: [DVec2; 3], z: DVec3, front: bool) -> Self {
        let (lo, hi) = tri_bbox_2d(&p);
        // Larger values are nearer. In perspective, reciprocal depth is affine.
        Self { p, z, lo, hi, area: (p[1] - p[0]).perp_dot(p[2] - p[0]), front }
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
        if self.area.abs() < 1e-12 || b.area.abs() < 1e-12 || self.lo.cmpge(b.hi).any() || b.lo.cmpge(self.hi).any() {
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
        if area.abs() < 1e-10 {
            return None;
        }
        Some(DVec3::from_array(weights.map(|w| w.dot(b.z))) - self.z)
    }
}

struct Index {
    side: usize,
    faces: Vec<Face>,
    bins: Vec<Vec<usize>>,
    lo: DVec2,
    scale: DVec2,
    hi: DVec2,
}

impl Index {
    fn new(faces: Vec<Face>) -> Self {
        let lo = faces.iter().fold(DVec2::splat(f64::INFINITY), |a, f| a.min(f.lo));
        let hi = faces.iter().fold(-DVec2::splat(f64::INFINITY), |a, f| a.max(f.hi));
        let side = ((faces.len() as f64).sqrt().ceil() as usize).clamp(1, 32);
        let mut tree = Self {
            side,
            lo,
            hi,
            scale: side as f64 / (hi - lo).max(DVec2::splat(1e-8)),
            faces,
            bins: vec![Vec::new(); side * side],
        };
        for (i, f) in tree.faces.iter().enumerate() {
            for bin in tree.bins_for(f) {
                tree.bins[bin].push(i);
            }
        }
        tree
    }

    fn bins_for(&self, f: &Face) -> impl Iterator<Item = usize> {
        let side = self.side;
        let cell =
            |p: DVec2| ((p - self.lo) * self.scale).clamp(DVec2::ZERO, DVec2::splat((side - 1) as f64)).as_uvec2();
        let (a, b) = (cell(f.lo), cell(f.hi));
        (a.y..=b.y).flat_map(move |y| (a.x..=b.x).map(move |x| y as usize * side + x as usize))
    }

    fn candidates(&self, f: &Face, ids: &mut Vec<usize>) {
        ids.clear();
        for bin in self.bins_for(f) {
            ids.extend_from_slice(&self.bins[bin]);
        }
        ids.sort_unstable();
        ids.dedup();
    }

    fn relation(&self, b: &Self) -> (bool, bool) {
        let (mut behind, mut ahead) = (false, false);
        let (mut ids, mut poly) = (Vec::new(), Vec::new());
        for f in &self.faces {
            b.candidates(f, &mut ids);
            for &id in &ids {
                let Some(delta) = f.overlap(&b.faces[id], &mut poly) else { continue };
                let eps = f.z.abs().max_element().max(1.) * 1e-10;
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

type Region = Vec<Vec<[f64; 2]>>;

fn mask(f: &Face, b: &Index, opaque: bool) -> Region {
    let (mut ids, mut poly) = (Vec::new(), Vec::new());
    let mut result = Vec::new();
    b.candidates(f, &mut ids);
    for id in ids {
        let other = &b.faces[id];
        if !opaque && f.front != other.front {
            continue;
        }
        let Some(d) = f.overlap(other, &mut poly) else { continue };
        if poly.iter().all(|w| w.dot(d) <= f.z.abs().max_element().max(1.) * 1e-10) {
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
) {
    let mut layers = Vec::new();
    for &(tree, opaque) in others {
        if solid && !opaque {
            continue;
        }
        let cover = mask(f, tree, opaque);
        if cover.is_empty() {
            continue;
        }
        if layers.is_empty() {
            layers.push((0, vec![f.p.map(|p| p.to_array()).to_vec()]));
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
    for (rank, r) in layers {
        append_region(dst.entry(rank).or_default(), &tri, f, r);
    }
}

// Split only a mutually dependent component. Opaque blockers remove covered
// fragments. Translucent fragments are grouped by the number of nearer sheets.
fn split_component(group: &[usize], slots: &mut [Option<ProjectedMesh2D>], indexes: &[Index]) -> Vec<ProjectedMesh2D> {
    let solid: Vec<_> = slots.iter().map(|m| m.as_ref().is_some_and(|m| m.material.base_color.a >= 0.999)).collect();
    let mut layers = Vec::new();
    for &i in group {
        let mut mesh = slots[i].take().unwrap();
        let others: Vec<_> = group.iter().filter(|&&j| j != i).map(|&j| (&indexes[j], solid[j])).collect();
        let mut buckets = BTreeMap::new();
        let tris = mesh.front_tris.drain(..).chain(mesh.back_tris.drain(..));
        for (tri, face) in tris.zip(&indexes[i].faces) {
            split_face(&mut buckets, tri, face, &others, solid[i]);
        }
        buckets.entry(0).or_default();
        for (rank, tris) in buckets {
            let mut m = mesh.clone();
            if rank != 0 {
                m.front_mesh_edges.clear();
                m.back_mesh_edges.clear();
                m.silhouette_edges.clear();
                m.smooth_silhouettes.clear();
                m.hidden_smooth_silhouettes.clear();
            }
            (m.front_tris, m.back_tris) = tris.into_iter().partition(|t| t.front_facing);
            layers.push((!solid[i], std::cmp::Reverse(rank), m));
        }
    }
    layers.sort_by_key(|x| (x.0, x.1));
    layers.into_iter().map(|x| x.2).collect()
}

pub(super) fn finish(m: &mut ProjectedMesh2D) {
    m.back_tris.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    m.front_tris.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    if m.material.shading == ShadingMode::Gouraud {
        m.back_clip_contours = build_smooth_clip_and_skirt(&mut m.back_tris);
        m.front_clip_contours = build_smooth_clip_and_skirt(&mut m.front_tris);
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

pub(super) fn order(projected: Vec<ProjectedMesh2D>, raw: &[&SceneMesh], cam: &CameraSpec) -> Vec<ProjectedMesh2D> {
    let n = projected.len();
    let mut indexes = Vec::new();
    let mut slots = Vec::new();
    for m in projected {
        if n > 1 {
            let faces =
                m.front_tris.iter().chain(&m.back_tris).map(|t| Face::new(t.p, t.depth_key, t.front_facing)).collect();
            indexes.push(Index::new(faces));
        }
        slots.push(Some(m));
    }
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
    let mut result = Vec::new();
    for group in tarjan_scc(n, &adj).into_iter().rev() {
        if group.len() == 1 {
            result.push(slots[group[0]].take().unwrap());
        } else {
            result.extend(split_component(&group, &mut slots, &indexes));
        }
    }
    result
}

struct Blocker {
    host: Option<u64>,
    index: Index,
    before: Option<usize>,
}

/// Use the resolved mesh layers, before any anti-aliasing skirts are added.
pub(crate) struct Cover {
    blockers: Vec<Blocker>,
    perspective: bool,
}

fn contours(region: Region) -> Vec<Vec<DVec2>> {
    region.into_iter().map(|r| r.into_iter().map(DVec2::from_array).collect()).collect()
}

impl Cover {
    pub(super) fn new(meshes: &[ProjectedMesh2D], camera: &CameraSpec, include_translucent: bool) -> Self {
        let mut blockers = Vec::new();
        for (i, sm) in meshes.iter().enumerate() {
            let alpha = sm.material.base_color.a;
            let before = (alpha < 0.999).then_some(i);
            if alpha <= 0. || (before.is_some() && !include_translucent) || sm.front_tris.is_empty() {
                continue;
            }
            let faces = sm.front_tris.iter().map(|t| Face::new(t.p, t.depth_key, true)).collect();
            blockers.push(Blocker { host: sm.host_id, index: Index::new(faces), before });
        }
        Self { blockers, perspective: !camera.is_orthographic() }
    }

    fn regions(
        &self,
        tris: impl Iterator<Item = WrappedTriDepth>,
        host: Option<u64>,
        translucent: bool,
    ) -> (Region, BTreeMap<usize, Region>) {
        let mut subject = Vec::new();
        let mut opaque = Vec::new();
        let mut layers = BTreeMap::<usize, Region>::new();
        for (p, z) in tris {
            let Some(t) = ccw_tri_2d(p[0], p[1], p[2]) else { continue };
            subject.push(t);
            let face = Face::new(p, depth_key(z, self.perspective), true);
            for b in &self.blockers {
                if (host.is_some() && b.host == host) || (!translucent && b.before.is_some()) {
                    continue;
                }
                let covered = mask(&face, &b.index, true);
                if covered.is_empty() {
                    continue;
                }
                match b.before {
                    Some(i) => layers.entry(i).or_default().extend(covered),
                    None => opaque.extend(covered),
                }
            }
        }
        let refs: Vec<_> = subject.iter().map(|t| t.as_slice()).collect();
        let visible = refs.overlay(&opaque, OverlayRule::Difference, FillRule::NonZero);
        (visible.into_iter().flatten().collect(), layers)
    }

    pub(crate) fn visible(&self, tris: impl Iterator<Item = WrappedTriDepth>, host: Option<u64>) -> Vec<Vec<DVec2>> {
        contours(self.regions(tris, host, false).0)
    }

    pub(super) fn place(
        &self,
        tris: &[WrappedTriDepth],
        host: Option<u64>,
        color: ColorRgba,
        meshes: &mut [ProjectedMesh2D],
    ) -> Vec<Vec<DVec2>> {
        let (mut remaining, layers) = self.regions(tris.iter().copied(), host, true);
        // Paint each piece once, before its farthest covering transparent layer.
        for (i, mask) in layers {
            if remaining.is_empty() {
                break;
            }
            let behind = remaining.overlay(&mask, OverlayRule::Intersect, FillRule::NonZero);
            if behind.is_empty() {
                continue;
            }
            meshes[i].underlays.push(ProjectedPoly2D {
                tris: Vec::new(),
                contours: contours(behind.into_iter().flatten().collect()),
                color,
                front_facing: true,
            });
            remaining =
                remaining.overlay(&mask, OverlayRule::Difference, FillRule::NonZero).into_iter().flatten().collect();
        }
        contours(remaining)
    }
}
