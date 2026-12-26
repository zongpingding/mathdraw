//! Precise outlines and local colour support for clipped Gouraud meshes.
use crate::scene::{ccw_tri_2d, order, ProjectedTri2D};
use crate::tolerance::ScreenTolerancePt;
use crate::types::ColorRgba;
use glam::DVec2;
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::overlay::{FloatOverlay, OverlayOptions};

#[path = "shading_regions.rs"]
mod shading_regions;

/// One polygon loop in an even-odd clip path.
#[derive(Clone, Debug)]
pub struct ClipContour2D {
    pub points: Vec<DVec2>,
}

/// The clip is the exact coverage. The shading extends past its edges so
/// samples just outside the clip still have a colour at partial coverage.
pub struct GouraudMesh {
    pub clip: Vec<ClipContour2D>,
    pub tris: Vec<ProjectedTri2D>,
}

/// One opacity application. The base clip stays active for all its regions.
pub struct GouraudLayer {
    pub base: GouraudMesh,
    pub regions: Vec<GouraudMesh>,
}

pub(crate) fn outline(tris: &[ProjectedTri2D]) -> Vec<ClipContour2D> {
    let triangles: Vec<_> = tris.iter().filter_map(|t| ccw_tri_2d(t.p[0], t.p[1], t.p[2])).collect();
    if triangles.is_empty() {
        return Vec::new();
    }
    // Even a straight outline can have several different colour gradients.
    let mut opts = OverlayOptions::default();
    opts.preserve_output_collinear = true;
    let paths: Vec<_> = triangles.iter().map(|t| t.as_slice()).collect();
    FloatOverlay::with_subj_custom(&paths, opts, Default::default())
        .overlay(OverlayRule::Union, FillRule::NonZero)
        .into_iter()
        .flatten()
        .map(|ring| ClipContour2D { points: ring.into_iter().map(DVec2::from_array).collect() })
        .collect()
}

fn mix(a: ColorRgba, b: ColorRgba, t: f32) -> ColorRgba {
    ColorRgba::new(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, a.a + (b.a - a.a) * t)
}

// Match the entire segment, not two independent vertices. At a junction
// several unrelated surfaces may meet at exactly the same point.
fn edge_colors(tris: &[ProjectedTri2D], ids: &[usize], a: DVec2, b: DVec2) -> [ColorRgba; 2] {
    let mut best = f64::INFINITY;
    let mut colors = [tris[0].color; 2];
    for &idx in ids.iter().rev() {
        let tri = &tris[idx];
        for k in 0..3 {
            let j = (k + 1) % 3;
            let p = tri.p[k];
            let v = tri.p[j] - p;
            let scale = v.length_squared().max(ScreenTolerancePt::SEG_LEN_SQ_MIN_PT2);
            let t = [a, b].map(|q| ((q - p).dot(v) / scale).clamp(0., 1.));
            let err = a.distance_squared(p + v * t[0]).max(b.distance_squared(p + v * t[1]));
            if err >= best {
                continue;
            }
            best = err;
            colors = t.map(|u| mix(tri.vertex_colors[k], tri.vertex_colors[j], u as f32));
            if err < ScreenTolerancePt::CONTOUR_SNAP_PT.powi(2) {
                return colors;
            }
        }
    }
    colors
}

struct Rim {
    a: DVec2,
    b: DVec2,
    tangent: DVec2,
    colors: [ColorRgba; 2],
}

fn rims(tris: &[ProjectedTri2D], clip: &[ClipContour2D]) -> Vec<Rim> {
    let index = order::Index::projected(tris);
    let mut ids = Vec::new();
    let mut edges = Vec::new();
    for c in clip {
        for (&a, &b) in c.points.iter().zip(c.points.iter().cycle().skip(1)) {
            let mid = (a + b) * 0.5;
            index.touching(mid, mid, &mut ids);
            let colors = edge_colors(tris, &ids, a, b);
            edges.push(Rim { a, b, tangent: (b - a).normalize_or_zero(), colors });
        }
    }
    edges
}

impl Rim {
    fn strip(&self, side: f64, inner: f64, outer: f64, out: &mut Vec<ProjectedTri2D>) {
        let d = self.tangent;
        let normal = DVec2::new(d.y, -d.x) * side;
        let (u, v) = (normal - d, normal + d);
        let (a, b) = (self.a, self.b);
        let [ca, cb] = self.colors;
        let tri = |p, colors| ProjectedTri2D { source_face: u32::MAX, ..ProjectedTri2D::from_display(p, colors) };
        out.push(tri([a + u * inner, b + v * inner, b + v * outer], [ca, cb, cb]));
        out.push(tri([a + u * inner, b + v * outer, a + u * outer], [ca, cb, ca]));
    }
}

// Emit wider bands first across ALL loops. At a narrow gap, the colour
// nearest the sample wins regardless of the polygon traversal order.
// The base supplies both sides of a shared edge. A region only needs
// outward support, underneath its unmodified interior triangles.
fn bleed(rims: &[Vec<Rim>], two_sided: bool, out: &mut Vec<ProjectedTri2D>) {
    let bands = ScreenTolerancePt::GOURAUD_BLEED_BANDS;
    for k in 0..bands {
        let outer = ScreenTolerancePt::GOURAUD_BLEED_PT / (1 << k) as f64;
        let inner = if k + 1 == bands { 0. } else { 0.5 * outer };
        for edge in rims.iter().rev().flatten() {
            edge.strip(1., inner, outer, out);
            if two_sided {
                edge.strip(-1., inner, outer, out);
            }
        }
    }
}

fn pad(tris: &mut Vec<ProjectedTri2D>, edges: &[Vec<Rim>]) {
    let mut padded = Vec::new();
    bleed(edges, false, &mut padded);
    padded.append(tris);
    *tris = padded;
}

/// Attach colour support to a single continuous sheet. Geometry consumers
/// can distinguish this padding using `ProjectedTri2D::is_skirt`.
pub fn build_smooth_clip_and_skirt(tris: &mut Vec<ProjectedTri2D>) -> Vec<ClipContour2D> {
    let clip = outline(tris);
    let edges = rims(tris, &clip);
    pad(tris, &[edges]);
    clip
}

fn prepare(tris: Vec<ProjectedTri2D>, outer: Option<&[ProjectedTri2D]>) -> GouraudLayer {
    let mut groups = shading_regions::partition(tris);
    if groups.len() == 1 {
        let mut tris = groups.pop().unwrap();
        let clip = build_smooth_clip_and_skirt(&mut tris);
        return GouraudLayer { base: GouraudMesh { clip, tris }, regions: Vec::new() };
    }

    let mut regions = Vec::new();
    let mut edges = Vec::new();
    let mut base = Vec::new();
    for mut tris in groups {
        let clip = outline(&tris);
        edges.push(rims(&tris, &clip));
        base.extend_from_slice(&tris);
        pad(&mut tris, &edges[edges.len() - 1..]);
        regions.push(GouraudMesh { clip, tris });
    }
    // Use the coverage before local polygon differences. Tiny round-off
    // gaps between complementary fragments must not perforate the base.
    let clip = outline(outer.unwrap_or(&base));
    bleed(&edges, true, &mut base);
    GouraudLayer { base: GouraudMesh { clip, tris: base }, regions }
}

/// Resolve opacity first. Each layer then uses the same colour-continuity
/// partition for silhouettes, holes, depth changes and shared creases.
pub fn gouraud_layers(tris: &[ProjectedTri2D], per_facet: bool) -> impl Iterator<Item = GouraudLayer> + '_ {
    order::coverage_layers(tris, !per_facet)
        .into_iter()
        .map(move |visible| prepare(visible, (!per_facet).then_some(tris)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polygon_clip_preserves_exact_vertices_and_adds_bleed_skirt() {
        let n = 12;
        let r = 20.0_f64;
        let c = ColorRgba::new(0.8, 0.3, 0.2, 1.0);
        let mut tris = Vec::new();
        for i in 0..n {
            let a0 = 2.0 * std::f64::consts::PI * (i as f64) / (n as f64);
            let a1 = 2.0 * std::f64::consts::PI * ((i + 1) as f64) / (n as f64);
            tris.push(ProjectedTri2D {
                source_face: u32::MAX,
                p: [DVec2::ZERO, DVec2::new(r * a0.cos(), r * a0.sin()), DVec2::new(r * a1.cos(), r * a1.sin())],
                depth: 1.0,
                depth_key: glam::DVec3::splat(-1.),
                color: c,
                vertex_colors: [c, c, c],
                front_facing: true,
            });
        }
        let orig_len = tris.len();
        let contours = build_smooth_clip_and_skirt(&mut tris);
        assert_eq!(contours.len(), 1);
        assert_eq!(contours[0].points.len(), n);
        assert_eq!(tris.len(), orig_len + 2 * n * ScreenTolerancePt::GOURAUD_BLEED_BANDS);
        for p in &contours[0].points {
            assert!((p.length() - r).abs() < 1e-6);
        }
    }

    #[test]
    fn hexagon_cube_silhouette_stays_strictly_polygonal() {
        let c = ColorRgba::new(0.2, 0.4, 0.8, 1.0);
        let mut tris = vec![
            ProjectedTri2D {
                source_face: u32::MAX,
                p: [DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0), DVec2::new(10.0, 10.0)],
                depth: 1.0,
                depth_key: glam::DVec3::splat(-1.),
                color: c,
                vertex_colors: [c, c, c],
                front_facing: true,
            },
            ProjectedTri2D {
                source_face: u32::MAX,
                p: [DVec2::new(0.0, 0.0), DVec2::new(10.0, 10.0), DVec2::new(0.0, 10.0)],
                depth: 1.0,
                depth_key: glam::DVec3::splat(-1.),
                color: c,
                vertex_colors: [c, c, c],
                front_facing: true,
            },
        ];
        let contours = build_smooth_clip_and_skirt(&mut tris);
        assert_eq!(contours.len(), 1);
        assert_eq!(contours[0].points.len(), 4);
    }

    #[test]
    fn bleed_skirt_samples_frontmost_triangle_at_shared_rim_vertex() {
        let dark = ColorRgba::new(0.05, 0.05, 0.05, 1.0);
        let bright = ColorRgba::new(0.95, 0.80, 0.15, 1.0);
        // Painter's order: dark back cap (index 0) behind bright lit cone wall (index 1),
        // sharing the rim edge (0,0)-(10,0).
        let tris = vec![
            ProjectedTri2D {
                source_face: 0,
                p: [DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0), DVec2::new(5.0, 5.0)],
                depth: 2.0,
                depth_key: glam::DVec3::splat(-2.0),
                color: dark,
                vertex_colors: [dark, dark, dark],
                front_facing: false,
            },
            ProjectedTri2D {
                source_face: 1,
                p: [DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0), DVec2::new(5.0, 8.0)],
                depth: 1.0,
                depth_key: glam::DVec3::splat(-1.0),
                color: bright,
                vertex_colors: [bright, bright, bright],
                front_facing: true,
            },
        ];
        let sampled = edge_colors(&tris, &[0, 1], DVec2::ZERO, DVec2::new(10., 0.))[0];
        assert!(
            sampled.r > 0.8 && sampled.g > 0.7,
            "bleed skirt must sample frontmost lit triangle color, got {sampled:?}"
        );
    }
}
