//! Shared source, surface and camera coordinates for both kinds of decal.
use super::*;
use crate::geometry::clip::{clip_weights, distance, mix};
use crate::raster_proj::{sample_patch, ScreenTriUv};
use crate::{RasterImage2D, WrappedAsset3D};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy)]
pub(crate) struct Patch {
    pub p: [DVec3; 3],
    pub n: [DVec3; 3],
    pub uv: [DVec2; 3],
}

pub(crate) fn interpolate(p: [DVec2; 3], w: DVec3) -> DVec2 {
    p[0] * w.x + p[1] * w.y + p[2] * w.z
}

impl Patch {
    fn portion(self, w: [DVec3; 3]) -> Self {
        Self { p: w.map(|t| mix(self.p, t)), n: w.map(|t| mix(self.n, t)), uv: w.map(|t| interpolate(self.uv, t)) }
    }

    pub(crate) fn clipped(self, decal: &Decal, extra: &[[f64; 4]], view: Option<(&CameraSpec, bool)>) -> Vec<Self> {
        let mut w = vec![DVec3::X, DVec3::Y, DVec3::Z];
        let uv = decal.host_uv(self.uv);
        for (axis, &(a, b)) in decal.domain.iter().enumerate() {
            if decal.periodic[axis] || !a.is_finite() || !b.is_finite() {
                continue;
            }
            let q = DVec3::from_array(uv.map(|x| x[axis]));
            clip_weights(&mut w, q - DVec3::splat(a.min(b)));
            clip_weights(&mut w, DVec3::splat(a.max(b)) - q);
        }
        for &plane in decal.planes.iter().chain(extra) {
            let d = std::array::from_fn(|i| distance(plane, self.p[i]));
            clip_weights(&mut w, DVec3::from_array(d));
        }
        if let Some((cam, front)) = view {
            let side = DVec3::from_array(std::array::from_fn(|i| self.n[i].dot(cam.view_dir_from(self.p[i]))));
            if !front && side.min_element() >= 0. {
                return vec![];
            }
            clip_weights(&mut w, if front { side } else { -side });
        }
        // Clip and classify on the support surface, then offset toward the printed side.
        let lift = view.map_or(0., |(_, front)| if front { decal.lift } else { -decal.lift });
        (2..w.len())
            .map(|i| {
                let mut piece = self.portion([w[0], w[i - 1], w[i]]);
                for (p, n) in piece.p.iter_mut().zip(piece.n) {
                    *p += n.normalize_or_zero() * lift;
                }
                piece
            })
            .collect()
    }

    pub(crate) fn project(self, camera: &CameraSpec, vp: (f64, f64), out: &mut Vec<ScreenTriUv>) {
        camera.clip_triangle(self.p, |w| {
            let [Some(a), Some(b), Some(c)] = w.map(|t| camera.project_point(mix(self.p, t), vp)) else {
                return;
            };
            if ccw_tri_2d(a.0, b.0, c.0).is_none() {
                return;
            }
            out.push(ScreenTriUv {
                p: [a.0, b.0, c.0],
                depth: [a.1, b.1, c.1],
                uv: w.map(|t| interpolate(self.uv, t)),
                perspective: !camera.is_orthographic(),
            });
        });
    }
}

impl Decal {
    pub(crate) fn host_uv(&self, uv: [DVec2; 3]) -> [DVec2; 3] {
        if matches!(self.asset, WrappedAsset3D::Raster(_)) {
            uv.map(|q| self.uv(q))
        } else {
            uv
        }
    }

    pub(crate) fn uv(&self, p: DVec2) -> DVec2 {
        let r = self.rect;
        DVec2::new(r.u_min + (r.u_max - r.u_min) * p.x, r.v_min + (r.v_max - r.v_min) * p.y)
    }

    pub(crate) fn patches(&self, mut emit: impl FnMut(Option<ColorRgba>, Vec<Patch>)) {
        match &self.asset {
            WrappedAsset3D::Polys(ps) => {
                for poly in ps {
                    let tris = poly
                        .triangles
                        .iter()
                        .map(|ids| Patch {
                            p: ids.map(|i| poly.vertices_3d[i]),
                            n: ids.map(|i| poly.normals_3d[i]),
                            uv: ids.map(|i| poly.uv_vertices.get(i).copied().unwrap_or_default()),
                        })
                        .collect();
                    emit(Some(poly.fill_visible), tris);
                }
            }
            WrappedAsset3D::Raster(r) => {
                let tris = r
                    .triangles
                    .iter()
                    .map(|ids| Patch {
                        p: ids.map(|i| r.vertices_3d[i]),
                        n: ids.map(|i| r.normals_3d[i]),
                        uv: ids.map(|i| r.uv_norm[i]),
                    })
                    .collect();
                emit(None, tris);
            }
        }
    }
}

fn is_hairpin(a: DVec2, b: DVec2, c: DVec2, eps: f64) -> bool {
    let u = a - b;
    let v = c - b;
    if u.dot(v) <= 0.0 {
        return false;
    }
    let longest = u.length().max(v.length());
    u.perp_dot(v).abs() <= eps * longest
}

// Overlay difference against coincident blocker edges can leave zero-width
// hairpin spikes extending into the occluded region, which PDF viewers render
// as faint anti-aliased hairlines.
fn clean_ring(mut pts: Vec<DVec2>) -> Option<Vec<DVec2>> {
    let eps = crate::ScreenTolerancePt::SPIKE_PRUNE_PT;
    let eps_sq = eps * eps;
    loop {
        let before = pts.len();
        pts.dedup_by(|a, b| a.distance_squared(*b) <= eps_sq);
        while pts.len() >= 2 && pts[0].distance_squared(*pts.last().unwrap()) <= eps_sq {
            pts.pop();
        }
        if pts.len() < 3 {
            return None;
        }
        let n = pts.len();
        let mut kept = Vec::with_capacity(n);
        for i in 0..n {
            let prev = pts[(i + n - 1) % n];
            let curr = pts[i];
            let next = pts[(i + 1) % n];
            if !is_hairpin(prev, curr, next, eps) {
                kept.push(curr);
            }
        }
        pts = kept;
        if pts.len() == before {
            break;
        }
    }
    if pts.len() < 3 {
        return None;
    }
    let n = pts.len();
    let mut twice_area = 0.0;
    let mut perim = 0.0;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        twice_area += a.perp_dot(b);
        perim += a.distance(b);
    }
    (twice_area.abs() > eps * perim).then_some(pts)
}

pub(crate) fn contours(region: order::Region) -> Vec<Vec<DVec2>> {
    region.into_iter().filter_map(|r| clean_ring(r.into_iter().map(DVec2::from_array).collect())).collect()
}

impl RenderedScene2D {
    pub(crate) fn vectors(&mut self, before: usize, opacity: f32, polys: Vec<ProjectedPoly2D>) {
        if polys.is_empty() || opacity <= 0. {
            return;
        }
        let start = self.wrapped_polys.len();
        self.wrapped_polys.extend(polys);
        self.paint.push(Paint { before, opacity, ink: Ink::Polys(start..self.wrapped_polys.len()) });
    }
    pub(crate) fn image(&mut self, before: usize, opacity: f32, image: ProjectedRaster2D) {
        self.paint.push(Paint { before, opacity, ink: Ink::Raster(self.wrapped_rasters.len()) });
        self.wrapped_rasters.push(image);
    }
}

fn raster(tris: &[ScreenTriUv], image: &RasterImage2D, max_px: u32) -> ProjectedRaster2D {
    let mut lo = DVec2::splat(f64::INFINITY);
    let mut hi = -lo;
    for t in tris {
        let (a, b) = tri_bbox_2d(&t.p);
        lo = lo.min(a);
        hi = hi.max(b);
    }
    sample_patch(tris, image, max_px, lo, hi, vec![])
}

struct Side<'a> {
    decal: &'a Decal,
    front: bool,
    opacity: f32,
    paths: Vec<(Option<ColorRgba>, Vec<ScreenTriUv>)>,
}

impl<'a> Side<'a> {
    fn project(decal: &'a Decal, front: bool, opacity: f32, cam: &CameraSpec, vp: (f64, f64)) -> Option<Self> {
        if opacity <= 0. {
            return None;
        }
        let mut paths = Vec::new();
        decal.patches(|color, patches| {
            let mut tris = Vec::new();
            for patch in patches.into_iter().flat_map(|p| p.clipped(decal, &[], Some((cam, front)))) {
                patch.project(cam, vp, &mut tris);
            }
            if !tris.is_empty() {
                paths.push((color, tris));
            }
        });
        (!paths.is_empty()).then_some(Self { decal, front, opacity, paths })
    }

    fn paint(
        &self,
        panel: &mut RenderedScene2D,
        cover: &order::Cover,
        max_px: u32,
        masks: &[order::Region],
        order: &mut Vec<std::cmp::Reverse<usize>>,
    ) {
        let mut groups = BTreeMap::<_, Vec<ProjectedPoly2D>>::new();
        for (color, tris) in &self.paths {
            let parts = cover.partition(tris.iter(), self.decal, false);
            let mut rasterized = None;
            let pieces = parts.into_iter().flat_map(|piece| {
                order::rank(piece.rings, masks).into_iter().map(move |(rank, rings)| (piece.before, rank, rings))
            });
            for (before, rank, rings) in pieces {
                match (color, &self.decal.asset) {
                    (Some(color), _) => groups.entry((before, rank)).or_default().push(ProjectedPoly2D {
                        tris: vec![],
                        contours: contours(rings),
                        color: *color,
                        front_facing: self.front,
                    }),
                    (_, WrappedAsset3D::Raster(r)) => {
                        let base = rasterized.get_or_insert_with(|| raster(tris, &r.image, max_px));
                        panel.image(
                            before,
                            self.opacity,
                            ProjectedRaster2D { clip_rings: contours(rings), ..base.clone() },
                        );
                        order.push(rank);
                    }
                    _ => unreachable!(),
                }
            }
        }
        for ((slot, rank), polys) in groups {
            panel.vectors(slot, self.opacity, polys);
            order.push(rank);
        }
    }
}

pub(super) fn render(
    panel: &mut RenderedScene2D,
    decals: &[Arc<Decal>],
    cover: &order::Cover,
    cam: &CameraSpec,
    max_px: u32,
) {
    let mut sides = vec![];
    for d in decals {
        if let Some(k) = d.back {
            sides.extend(Side::project(d, false, d.opacity * k, cam, panel.viewport_pt));
        }
        sides.extend(Side::project(d, true, d.opacity, cam, panel.viewport_pt));
    }
    let indexes: Vec<_> = sides
        .iter()
        .filter(|_| sides.len() > 1)
        .map(|s| order::DecalIndex::build(s.paths.iter().flat_map(|(_, ts)| ts.iter().map(|t| (t.p, t.depth))), cam))
        .collect();
    let mut ranks = vec![];
    for (i, side) in sides.iter().enumerate() {
        let mut masks = vec![];
        for (j, index) in indexes.iter().enumerate() {
            if i == j {
                continue;
            }
            let other = &sides[j];
            if side.front == other.front
                && side.decal.host_id().is_some()
                && side.decal.host_id() == other.decal.host_id()
                && side.decal.lift == other.decal.lift
                && side.decal.transform == other.decal.transform
            {
                continue;
            }
            let mask = indexes[i].nearer(index);
            if !mask.is_empty() {
                masks.push(mask);
            }
        }
        side.paint(panel, cover, max_px, &masks, &mut ranks);
    }
    if sides.len() > 1 {
        let mut ordered: Vec<_> = ranks.into_iter().zip(panel.paint.drain(..)).collect();
        ordered.sort_by_key(|(rank, p)| (p.before, *rank));
        panel.paint.extend(ordered.into_iter().map(|(_, p)| p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_ring_prunes_overlay_hairpin_spike() {
        // Exact contour from clipped floor glyph with a 5.5pt zero-width spike.
        let ring = vec![
            DVec2::new(208.14745, 165.97711),
            DVec2::new(204.07646, 162.27650),
            DVec2::new(211.91866, 169.40523),
            DVec2::new(210.66410, 169.78111),
            DVec2::new(206.88463, 166.36046),
            DVec2::new(207.49797, 166.17427),
        ];
        let cleaned = clean_ring(ring).expect("visible trapezoid should survive");
        assert_eq!(cleaned.len(), 5);
        assert!(cleaned.iter().all(|p| p.y > 165.0), "occluded spike vertex must be removed");
    }

    #[test]
    fn clean_ring_drops_zero_width_sliver_polygon() {
        let sliver = vec![
            DVec2::new(0.0, 0.0),
            DVec2::new(10.0, 0.0),
            DVec2::new(10.0, 1e-6),
            DVec2::new(0.0, 1e-6),
        ];
        assert!(clean_ring(sliver).is_none());
    }
}
