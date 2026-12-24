//! A planar region and its extrusion share winding, validation and triangulation.
use crate::geometry::topology::TopologyMap;
use crate::{MeshVertex, TriMesh3D, WorldTolerance};
use glam::{DVec2 as V, DVec3 as P};

#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct ExtrudeSpec {
    pub height: f64,
    pub v_segs: usize,
    pub capped: bool,
}

impl Default for ExtrudeSpec {
    fn default() -> Self {
        Self { height: 1., v_segs: 1, capped: true }
    }
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct ProfileRegion {
    pub outer: Vec<[f64; 2]>,
    pub holes: Vec<Vec<[f64; 2]>>,
}

// Limit expanded geometry, including indices, independently of the wire payload.
fn check_size(vertices: usize) -> Result<(), String> {
    const MAX_BYTES: usize = 256 * 1024 * 1024;
    let stride = size_of::<MeshVertex>() + 2 * size_of::<[usize; 3]>();
    if vertices > MAX_BYTES / stride {
        return Err("expanded profile exceeds the 256 MiB geometry budget".into());
    }
    Ok(())
}

impl crate::Asset2D {
    /// Extrude filled contours in normalized asset coordinates, retaining islands.
    pub fn extrude(&self, height: f64, spec: ExtrudeSpec) -> Result<TriMesh3D, String> {
        if matches!(self, Self::Text(_)) {
            return crate::mesh_extrude(&crate::region_from_asset(height, self)?, spec);
        }
        let Self::Vector { width_pt, height_pt, shapes } = self else {
            return Err("raster assets have no vector contours".into());
        };
        let width = height * width_pt / height_pt;
        if !height.is_finite() || height <= 0. || !width.is_finite() || width <= 0. {
            return Err("invalid vector asset dimensions".into());
        }
        let mut mesh = TriMesh3D::new();
        let mut topo = Vec::new();
        let mut next_topo = 0u32;
        let ring = |points: &Vec<[f64; 2]>| points.iter().map(|[x, y]| [x * width, y * height]).collect();
        for shape in shapes.iter().filter(|s| s.fill.is_some()) {
            let region = ProfileRegion { outer: ring(&shape.exterior), holes: shape.holes.iter().map(ring).collect() };
            let part = region.mesh_extrude(spec)?;
            let base = mesh.vertices.len();
            check_size(base + part.vertices.len())?;
            let part_tcount = part.topology.topo_count(part.vertices.len()) as u32;
            for vi in 0..part.vertices.len() {
                topo.push(part.topology_id(vi) + next_topo);
            }
            next_topo += part_tcount;
            mesh.vertices.extend(part.vertices);
            mesh.indices.extend(part.indices.into_iter().map(|f| f.map(|i| i + base)));
        }
        if mesh.indices.is_empty() {
            return Err("asset has no filled contours".into());
        }
        mesh.topology = TopologyMap::Indexed(topo);
        Ok(mesh)
    }
}

fn edges(r: &[V]) -> impl Iterator<Item = (V, V)> + '_ {
    r.iter().copied().zip(r.iter().copied().cycle().skip(1))
}

fn overlaps((a, b): (V, V), (c, d): (V, V), eps: f64) -> bool {
    let separated = |a: V, b: V, c: V, d: V| {
        let n = (b - a).normalize().perp();
        let (x, y) = (n.dot(c - a), n.dot(d - a));
        x.min(y) > eps || x.max(y) < -eps
    };
    let gap = a.min(b).max(c.min(d)) - a.max(b).min(c.max(d));
    gap.max_element() <= eps && !separated(a, b, c, d) && !separated(c, d, a, b)
}

fn contains(r: &[V], p: V) -> bool {
    edges(r).filter(|&(a, b)| (a.y > p.y) != (b.y > p.y) && p.x - a.x < (p.y - a.y) * (b.x - a.x) / (b.y - a.y)).count()
        % 2
        == 1
}

pub(crate) fn validate_ring(raw: &[[f64; 2]], hole: bool, eps: f64) -> Result<Vec<V>, String> {
    let mut r: Vec<_> = raw.iter().copied().map(V::from_array).collect();
    r.dedup_by(|a, b| a.distance(*b) <= eps);
    if r.len() > 1 && r[0].distance(*r.last().unwrap()) <= eps {
        r.pop();
    }
    if r.len() < 3 {
        return Err("profile ring needs three distinct vertices".into());
    }
    for (i, (a, b)) in edges(&r).enumerate() {
        let c = r[(i + 2) % r.len()];
        if (b - a).normalize().perp_dot(c - b).abs() <= eps && (a - b).dot(c - b) > 0. {
            return Err("overlapping adjacent profile edges".into());
        }
        let end = if i == 0 { r.len() - 1 } else { r.len() };
        if edges(&r).take(end).skip(i + 2).any(|other| overlaps((a, b), other, eps)) {
            return Err("self-intersecting profile ring".into());
        }
    }
    let area: f64 = edges(&r).map(|(a, b)| (a - r[0]).perp_dot(b - r[0])).sum();
    if !area.is_finite() || area.abs() <= eps * eps {
        return Err("degenerate profile ring".into());
    }
    if (area < 0.) != hole {
        r.reverse();
    }
    Ok(r)
}

impl ProfileRegion {
    fn rings(&self) -> Result<Vec<Vec<V>>, String> {
        let mut lo = V::splat(f64::INFINITY);
        let mut hi = -lo;
        for xy in self.outer.iter().chain(self.holes.iter().flatten()) {
            let p = V::from_array(*xy);
            if !p.is_finite() {
                return Err("non-finite profile coordinate".into());
            }
            lo = lo.min(p);
            hi = hi.max(p);
        }
        let eps = (hi - lo).length() * WorldTolerance::REL_POSITION_EPS;
        let mut rings = vec![validate_ring(&self.outer, false, eps)?];
        for raw in &self.holes {
            let h = validate_ring(raw, true, eps)?;
            for (i, r) in rings.iter().enumerate() {
                let touches = edges(r).any(|a| edges(&h).any(|b| overlaps(a, b, eps)));
                if touches || contains(r, h[0]) != (i == 0) || (i > 0 && contains(&h, r[0])) {
                    return Err("profile holes must be strictly inside and disjoint".into());
                }
            }
            rings.push(h);
        }
        Ok(rings)
    }

    fn triangulate_rings(rings: &[Vec<V>]) -> Result<Vec<usize>, String> {
        let mut flat = Vec::new();
        let mut holes = Vec::new();
        for (i, r) in rings.iter().enumerate() {
            if i > 0 {
                holes.push(flat.len() / 2);
            }
            flat.extend(r.iter().flat_map(|p| p.to_array()));
        }
        let ids = earcutr::earcut(&flat, &holes, 2).map_err(|_| "could not triangulate profile")?;
        if ids.is_empty() {
            return Err("empty profile triangulation".into());
        }
        Ok(ids)
    }

    /// Triangulates this profile region into a planar mesh on `z = 0` facing `+Z`.
    pub fn mesh_planar(&self) -> Result<TriMesh3D, String> {
        let rings = self.rings()?;
        let count: usize = rings.iter().map(Vec::len).sum();
        check_size(count)?;
        let ids = Self::triangulate_rings(&rings)?;
        let mut mesh = TriMesh3D::new();
        append_cap_layer(&mut mesh, None, &rings, &ids, 0.0, P::Z, 0);
        Ok(mesh)
    }

    /// Extrudes this profile region vertically along `+Z` according to `spec`.
    pub fn mesh_extrude(&self, spec: ExtrudeSpec) -> Result<TriMesh3D, String> {
        if !spec.height.is_finite() || spec.height < WorldTolerance::EXTRUDE_HEIGHT_MIN || spec.v_segs == 0 {
            return Err("expected positive extrusion height and subdivisions".into());
        }
        let rings = self.rings()?;
        let count: usize = rings.iter().map(Vec::len).sum();
        let wall_verts = spec
            .v_segs
            .checked_add(1)
            .and_then(|rows| count.checked_mul(2).and_then(|c2| rows.checked_mul(c2)))
            .ok_or("extrusion size overflow")?;
        let cap_verts = if spec.capped { count.checked_mul(2).ok_or("extrusion size overflow")? } else { 0 };
        let total_verts = wall_verts.checked_add(cap_verts).ok_or("extrusion size overflow")?;
        check_size(total_verts)?;
        let mut mesh = TriMesh3D::new();
        mesh.vertices.try_reserve(total_verts).map_err(|_| "extrusion too large")?;
        let mut topo = Vec::with_capacity(total_verts);
        let mut ring_bases = Vec::with_capacity(rings.len());
        let mut next_topo = 0u32;
        for r in &rings {
            ring_bases.push(next_topo);
            walls(&mut mesh, &mut topo, r, spec, next_topo);
            let step = (spec.v_segs + 1)
                .checked_mul(r.len())
                .and_then(|n| u32::try_from(n).ok())
                .ok_or("extrusion topology overflow")?;
            next_topo = next_topo.checked_add(step).ok_or("extrusion topology overflow")?;
        }
        if spec.capped {
            let ids = Self::triangulate_rings(&rings)?;
            append_cap_layer(&mut mesh, Some((&mut topo, &ring_bases)), &rings, &ids, 0.0, P::NEG_Z, 0);
            append_cap_layer(&mut mesh, Some((&mut topo, &ring_bases)), &rings, &ids, spec.height, P::Z, spec.v_segs);
        }
        mesh.topology = TopologyMap::Indexed(topo);
        Ok(mesh)
    }
}

fn append_cap_layer(
    mesh: &mut TriMesh3D,
    topo_info: Option<(&mut Vec<u32>, &[u32])>,
    rings: &[Vec<V>],
    ids: &[usize],
    z: f64,
    normal: P,
    layer: usize,
) {
    let base = mesh.vertices.len();
    mesh.vertices.extend(rings.iter().flatten().map(|&uv| MeshVertex { pos: uv.extend(z), uv, normal }));
    if let Some((topo, ring_bases)) = topo_info {
        for (ri, r) in rings.iter().enumerate() {
            let rbase = ring_bases[ri] + (layer * r.len()) as u32;
            for i in 0..r.len() {
                topo.push(rbase + i as u32);
            }
        }
    }
    for &[a, b, c] in ids.as_chunks::<3>().0 {
        let mut face = [base + a, base + b, base + c];
        if normal.z < 0.0 {
            face.swap(1, 2);
        }
        mesh.indices.push(face);
    }
}

fn walls(mesh: &mut TriMesh3D, topo: &mut Vec<u32>, ring: &[V], s: ExtrudeSpec, ring_base: u32) {
    let rlen = ring.len();
    for (i, (a, b)) in edges(ring).enumerate() {
        let next_i = (i + 1) % rlen;
        let normal = (-(b - a).perp()).normalize().extend(0.);
        let base = mesh.vertices.len();
        for j in 0..=s.v_segs {
            let v = j as f64 / s.v_segs as f64;
            let layer_base = ring_base + (j * rlen) as u32;
            for (k, (p, ri)) in [(a, i), (b, next_i)].into_iter().enumerate() {
                mesh.vertices.push(MeshVertex {
                    pos: p.extend(s.height * v),
                    normal,
                    uv: V::new((i + k) as f64 / rlen as f64, v),
                });
                topo.push(layer_base + ri as u32);
            }
        }
        for j in 0..s.v_segs {
            let k = base + 2 * j;
            mesh.indices.extend([[k, k + 1, k + 3], [k, k + 3, k + 2]]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn glyph_extrusion_keeps_counters_and_separate_accents() {
        let black = crate::ColorRgba { r: 0., g: 0., b: 0., a: 1. };
        for text in ["B", "O", "\u{e9}", "e\u{301}", "B  O"] {
            let asset = std::sync::Arc::new(
                crate::text::shape_text(
                    &crate::text::TextSpec { size_pt: 32., font: Default::default(), shaping: Default::default() },
                    text,
                )
                .unwrap(),
            )
            .asset(black);
            let solid = asset.extrude(2., ExtrudeSpec::default()).unwrap();
            assert!(crate::is_watertight_mesh(&solid), "{text}");
        }
    }

    fn square(r: f64) -> Vec<[f64; 2]> {
        vec![[-r, -r], [r, -r], [r, r], [-r, r], [-r, -r]]
    }

    #[test]
    fn region_area_and_volume_survive_reversed_winding() {
        let mut region = ProfileRegion { outer: square(2.), holes: vec![square(1.)] };
        region.outer.reverse();
        let face = region.mesh_planar().unwrap();
        let area: f64 = face
            .indices
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| face.vertices[i].pos);
                (b - a).cross(c - a).z * 0.5
            })
            .sum();
        assert_eq!(area, 12.);
        let solid = region.mesh_extrude(ExtrudeSpec { height: 2., v_segs: 3, capped: true }).unwrap();
        assert!(crate::is_watertight_mesh(&solid));
        let volume: f64 = solid
            .indices
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| solid.vertices[i].pos);
                a.dot(b.cross(c)) / 6.
            })
            .sum();
        assert!((volume - 24.).abs() < 1e-10);
        assert!(!crate::is_watertight_mesh(
            &region.mesh_extrude(ExtrudeSpec { capped: false, ..Default::default() }).unwrap()
        ));
    }

    #[test]
    fn profile_rejects_touching_exterior_nested_and_crossing_rings() {
        for holes in [
            vec![square(2.)],
            vec![square(3.)],
            vec![square(1.), square(0.2)],
            vec![vec![[-1., -1.], [1., 1.], [1., -1.], [-1., 1.]]],
        ] {
            assert!(ProfileRegion { outer: square(2.), holes }.mesh_planar().is_err());
        }
    }
}
