//! UV panels retain the source parameterization, including periodic chart copies.
use crate::geometry::clip;
use crate::raster_proj::ScreenTriUv;
use crate::scene::{
    decal::{contours, interpolate},
    order::{Cover, Region},
};
use crate::tolerance::parametric;
use crate::*;
use glam::{DVec2 as V, DVec3 as P};
use i_overlay::{
    core::{fill_rule::FillRule, overlay_rule::OverlayRule},
    float::single::SingleFloatOverlay,
};
use std::{collections::BTreeMap, sync::Arc};

pub enum UVItem {
    Curve(Curve3D),
    Decal(Arc<Decal>),
}

pub struct UVView<'a> {
    pub scene: &'a Scene3D,
    pub viewport: (f64, f64),
    pub options: RenderSpec,
}

struct View {
    cover: Cover,
    lines: VisibilityContext,
}

impl View {
    fn new(view: UVView<'_>, has_curves: bool) -> Result<Self, &'static str> {
        let UVView { scene, viewport: vp, options } = view;
        let heads = scene.heads().map_err(|_| "invalid marker placement")?;
        let clipped: Vec<_> =
            scene.meshes.iter().chain(&heads).map(|m| scene::clip::clipped(m, &scene.camera)).collect();
        let all: Vec<_> = clipped.iter().map(|m| m.as_ref()).collect();
        let surfaces = scene.project_meshes(options, &all, vp);
        let active: Vec<_> = all.iter().filter(|m| m.material.base_color.a > 0.).map(|m| &m.mesh).collect();
        Ok(Self {
            cover: Cover::new(&surfaces, &all, scene, true),
            // UV curves are supplied independently of the scene's own curves.
            lines: if has_curves {
                VisibilityContext::build(&active, scene.camera, vp, scene.tuning)
            } else {
                VisibilityContext::for_scene(scene, &active, vp)
            },
        })
    }

    fn visible(&self, t: &ScreenTriUv, decal: &Decal, mut emit: impl FnMut(f32, Vec<V>)) {
        let (width, height) = self.lines.viewport_pt;
        let bounds = [[0., 0.], [width, 0.], [width, height], [0., height]];
        let inside = t.p.iter().all(|p| p.min_element() >= 0. && p.x <= width && p.y <= height);
        let parts = self.cover.partition(std::iter::once(t), decal, None, true);
        for part in parts {
            if inside {
                for ring in part.rings {
                    emit(part.transmission, ring.into_iter().map(|p| reverse(t, V::from_array(p))).collect());
                }
                continue;
            }
            let shapes = part.rings.overlay(&bounds, OverlayRule::Intersect, FillRule::NonZero);
            for ring in shapes.into_iter().flatten() {
                emit(part.transmission, ring.into_iter().map(|q| reverse(t, V::from_array(q))).collect());
            }
        }
    }
}

fn reverse(t: &ScreenTriUv, p: V) -> V {
    let a = t.p[1] - t.p[0];
    let b = t.p[2] - t.p[0];
    let q = p - t.p[0];
    let x = q.perp_dot(b) / a.perp_dot(b);
    let y = a.perp_dot(q) / a.perp_dot(b);
    let mut w = P::new(1. - x - y, x, y);
    if t.perspective {
        w /= P::from_array(t.depth);
        w /= w.element_sum();
    }
    interpolate(t.uv, w)
}

struct Chart<'a> {
    host: &'a SurfaceInstance,
    origin: V,
    extent: V,
    view: Option<View>,
    size: V,
    padding: f64,
}

fn bounds(points: impl Iterator<Item = V>) -> (V, V) {
    points.fold((V::splat(f64::INFINITY), V::splat(f64::NEG_INFINITY)), |(lo, hi), v| (lo.min(v), hi.max(v)))
}

impl Chart<'_> {
    fn screen(&self, q: V) -> V {
        V::splat(self.padding) + self.size * q
    }

    // Work in unit chart coordinates, splitting on both periodic boundaries.
    fn copies(&self, lo: V, hi: V) -> Vec<V> {
        let shifts = |axis: usize, periodic: bool| {
            if periodic {
                (-hi[axis]).ceil() as i32..=(1. - lo[axis]).floor() as i32
            } else {
                0..=0
            }
        };
        let mut offsets = vec![];
        for x in shifts(0, self.host.chart.as_ref().is_some_and(|c| c.u_periodic.is_some())).take(3) {
            for y in shifts(1, self.host.chart.as_ref().is_some_and(|c| c.v_periodic.is_some())).take(3) {
                offsets.push(V::new(x as f64, y as f64));
            }
        }
        offsets
    }

    fn unit(&self, uv: V) -> V {
        (uv - self.origin) / self.extent
    }

    fn regions(&self, d: &Decal) -> BTreeMap<(u32, usize), Region> {
        let mut groups = BTreeMap::<(u32, usize), Region>::new();
        let view = self.view.as_ref().map(|v| (&v.lines.camera, true));
        let mut path = 0;
        d.patches(|_, tris| {
            for p in tris.into_iter().flat_map(|t| {
                t.clipped(d, self.host.chart.as_ref().map_or(&[][..], |c| c.clip_planes.as_slice()), view)
            }) {
                let mut add = |alpha: f32, ring: Vec<V>| {
                    if alpha <= 0. {
                        return;
                    }
                    let q: Vec<_> = ring
                        .into_iter()
                        .map(|v| self.unit(if matches!(d.asset, WrappedAsset3D::Raster(_)) { d.uv(v) } else { v }))
                        .collect();
                    let entry = groups.entry((alpha.to_bits(), path)).or_default();
                    let (lo, hi) = bounds(q.iter().copied());
                    let shifts = self.copies(lo, hi);

                    for offset in shifts {
                        let ring = q.iter().map(|p| (*p + offset).to_array()).collect::<Vec<_>>();
                        entry.push(ring);
                    }
                };
                if let Some(v) = &self.view {
                    let mut screen = vec![];
                    p.project(&v.lines.camera, v.lines.viewport_pt, &mut screen);
                    for t in &screen {
                        v.visible(t, d, &mut add);
                    }
                } else {
                    add(1., p.uv.to_vec());
                }
            }
            path += 1;
        });
        groups
    }

    fn draw(&self, d: &Decal, panel: &mut RenderedScene2D) {
        let unit = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        let mut vectors = BTreeMap::<u32, Vec<ProjectedPoly2D>>::new();
        let image = match &d.asset {
            WrappedAsset3D::Raster(r) => Some(self.source_image(d, &r.image)),
            _ => None,
        };
        for ((bits, path), groups) in self.regions(d) {
            let shapes = groups.overlay(&unit, OverlayRule::Intersect, FillRule::NonZero);
            let rings: Region = shapes.into_iter().flatten().collect();
            if rings.is_empty() {
                continue;
            }
            match &d.asset {
                WrappedAsset3D::Polys(ps) => {
                    let contours =
                        contours(rings).into_iter().map(|r| r.into_iter().map(|q| self.screen(q)).collect()).collect();
                    vectors.entry(bits).or_default().push(ProjectedPoly2D {
                        tris: vec![],
                        contours,
                        color: ps[path].fill_visible,
                        front_facing: true,
                    });
                }
                WrappedAsset3D::Raster(_) => self.image(panel, d, image.as_ref().unwrap(), bits, &rings),
            }
        }
        for (bits, polys) in vectors {
            panel.vectors(bits as usize, d.opacity, polys);
        }
    }

    fn source_image(&self, d: &Decal, img: &RasterImage2D) -> ProjectedRaster2D {
        let a = self.unit(d.uv(V::ZERO));
        let b = self.unit(d.uv(V::ONE));

        let mut rgb = vec![];
        let mut alpha = vec![];
        for y in 0..img.height {
            let row = if a.y > b.y { img.height - 1 - y } else { y };
            for x in 0..img.width {
                let col = if a.x > b.x { img.width - 1 - x } else { x };
                let i = 4 * (row * img.width + col) as usize;
                rgb.extend(&img.rgba[i..i + 3]);
                alpha.push(img.rgba[i + 3]);
            }
        }
        ProjectedRaster2D {
            interpolate: false,
            rgb: rgb.into(),
            alpha: alpha.into(),
            width: img.width,
            height: img.height,
            bbox_min: a.min(b),
            bbox_max: a.max(b),
            clip_rings: vec![],
        }
    }
    fn image(&self, panel: &mut RenderedScene2D, d: &Decal, img: &ProjectedRaster2D, bits: u32, rings: &Region) {
        let (lo, hi) = (img.bbox_min, img.bbox_max);
        for shift in self.copies(lo, hi) {
            let (u, v) = (lo + shift, hi + shift);
            let bbox = [u.to_array(), [v.x, u.y], v.to_array(), [u.x, v.y]];
            let mask = rings.overlay(&bbox, OverlayRule::Intersect, FillRule::NonZero);
            if mask.is_empty() {
                continue;
            }
            let clip_rings = mask
                .into_iter()
                .flatten()
                .map(|r| r.into_iter().map(|q| self.screen(V::from_array(q))).collect())
                .collect();
            panel.image(
                bits as usize,
                d.opacity,
                ProjectedRaster2D { bbox_min: self.screen(u), bbox_max: self.screen(v), clip_rings, ..img.clone() },
            );
        }
    }
}

impl Chart<'_> {
    fn clip_view(&self, view: &View, a: P, b: P, lo: f64, hi: f64) -> Option<(f64, f64)> {
        let cam = &view.lines.camera;
        let vp = view.lines.viewport_pt;
        let (p, z) = cam.project_point(a.lerp(b, lo), vp)?;
        let (q, w) = cam.project_point(a.lerp(b, hi), vp)?;
        let bounds = [[1., 0., 0., 0.], [-1., 0., 0., vp.0], [0., 1., 0., 0.], [0., -1., 0., vp.1]];
        let (s, t) = clip::interval(p.extend(0.), q.extend(0.), &bounds)?;
        let to_world = |x| lo + (hi - lo) * hlr::screen_s_to_world_t(x, z, w, cam.is_orthographic());
        let (mut left, mut right) = (to_world(s), to_world(t));
        let facing = |x| {
            let uv = self.host.inverse_uv(a.lerp(b, x)).unwrap_or(V::ZERO);
            let (pos, n) = self.host.eval_uv(uv.x, uv.y).unwrap_or((P::ZERO, P::Z));
            n.dot(cam.view_dir_from(pos))
        };
        let (fa, fb) = (facing(left), facing(right));
        if fa <= 0. && fb <= 0. {
            return None;
        }
        if fa * fb < 0. {
            let cut = left + (right - left) * fa / (fa - fb);
            if fa < 0. {
                left = cut;
            } else {
                right = cut;
            }
        }
        (left < right).then_some((left, right))
    }

    fn intervals(&self, a: P, b: P) -> Vec<(f64, f64, f32)> {
        let Some((start, end)) =
            clip::interval(a, b, self.host.chart.as_ref().map_or(&[][..], |c| c.clip_planes.as_slice()))
        else {
            return vec![];
        };
        let Some(view) = &self.view else {
            return vec![(start, end, 1.)];
        };
        let mut pieces = vec![];
        hlr::split_curve_segment(a, b, &view.lines, &mut pieces);
        let mut intervals = vec![];
        for (_, _, _, lo, hi) in pieces {
            let (lo, hi) = (lo.max(start), hi.min(end));
            if hi <= lo {
                continue;
            }
            let Some((lo, hi)) = self.clip_view(view, a, b, lo, hi) else { continue };
            let mid = a.lerp(b, (lo + hi) * 0.5);
            let uv = self.host.inverse_uv(mid).unwrap_or(V::ZERO);
            let (surface, n) = self.host.eval_uv(uv.x, uv.y).unwrap_or((P::ZERO, P::Z));
            if n.dot(view.lines.camera.view_dir_from(surface)) <= 0. {
                continue;
            }
            let Some((p, z)) = view.lines.camera.project_point(surface, view.lines.viewport_pt) else {
                continue;
            };

            let (_, alpha) = view.cover.at(p, z);
            if alpha > 0. {
                intervals.push((lo, hi, alpha));
            }
        }
        intervals
    }

    fn curve(&self, panel: &mut RenderedScene2D, c: &Curve3D) -> Result<(), &'static str> {
        let mut parts = BTreeMap::<u32, Vec<hlr::HlrColorPiece>>::new();
        let Some(&first) = c.points.first() else { return Ok(()) };
        let mut last = self.host.curve_uv(first, None)?;
        for (i, seg) in c.points.windows(2).enumerate() {
            let a = last;
            let b = self.host.curve_uv(seg[1], Some(a))?;
            last = b;
            let mut delta = self.unit(b) - self.unit(a);
            if self.host.chart.as_ref().is_some_and(|c| c.u_periodic.is_some()) {
                delta.x -= delta.x.round();
            }
            if self.host.chart.as_ref().is_some_and(|c| c.v_periodic.is_some()) {
                delta.y -= delta.y.round();
            }
            let uv = |t: f64| self.unit(a) + t * delta;
            for (lo, hi, alpha) in self.intervals(seg[0], seg[1]) {
                let out = parts.entry(alpha.to_bits()).or_default();
                let colors = c.vertex_colors.as_ref().filter(|v| v.len() == c.points.len()).map(|v| (v[i], v[i + 1]));
                self.segment(uv(lo), uv(hi), lo, hi, colors, out);
            }
        }
        for (bits, raw) in parts {
            if raw.is_empty() {
                continue;
            }
            let style = c.visible_stroke.clone();
            panel.curve(
                bits as usize,
                ProjectedCurve2D {
                    visible_clip: vec![],
                    segments: hlr::chain_curve_pieces(raw),
                    visible_stroke: style,
                },
            );
        }
        Ok(())
    }

    fn segment(
        &self,
        a: V,
        b: V,
        lo: f64,
        hi: f64,
        colors: Option<(ColorRgba, ColorRgba)>,
        out: &mut Vec<hlr::HlrColorPiece>,
    ) {
        let planes = [[1., 0., 0., 0.], [-1., 0., 0., 1.], [0., 1., 0., 0.], [0., -1., 0., 1.]];
        for shift in self.copies(a.min(b), a.max(b)) {
            let x = a + shift;
            let y = b + shift;
            let Some((s, t)) = clip::interval(x.extend(0.), y.extend(0.), &planes) else {
                continue;
            };
            let cols = colors.map(|(c, d)| {
                let sample = |u| hlr::lerp_rgba(c, d, lo + (hi - lo) * u);
                (sample(s), sample(t))
            });
            out.push((self.screen(x.lerp(y, s)), self.screen(x.lerp(y, t)), true, cols));
        }
    }
}

pub fn unwrap_items(
    host: &SurfaceInstance,
    items: &[UVItem],
    vp: (f64, f64),
    view: Option<UVView<'_>>,
) -> Result<RenderedScene2D, &'static str> {
    let ((u, v), (s, t)) = host.uv_bounds().ok_or("MISSING_UV")?;
    let extent = V::new(v - u, t - s);
    if !extent.is_finite() || extent.abs().min_element() < parametric::CHART_SPAN_MIN {
        return Err("MISSING_UV");
    }
    let padding = 16f64.min(vp.0.min(vp.1) * 0.1);
    if matches!(host.retained_domain(), crate::surface::RetainedDomain::UnresolvedTrim) {
        return Err("UNRESOLVED_TRIM_DOMAIN: host surface has an unresolved non-planar trim domain");
    }
    let chart = Chart {
        host,
        origin: V::new(u, s),
        extent,
        view: view.map(|v| View::new(v, items.iter().any(|i| matches!(i, UVItem::Curve(_))))).transpose()?,
        size: V::new(vp.0, vp.1) - V::splat(2. * padding),
        padding,
    };
    let mut panel = RenderedScene2D::empty(vp);
    for item in items {
        match item {
            UVItem::Curve(c) => {
                if c.points.iter().any(|p| !p.is_finite()) {
                    return Err("MISSING_UV");
                }
                chart.curve(&mut panel, c)?;
            }
            UVItem::Decal(d) => {
                if (d.surface_id() != Some(host.id) && d.surface_id() != Some(host.support_id))
                    || d.transform != host.placement.mat.to_cols_array()
                {
                    return Err("HOST_MISMATCH");
                }
                if matches!(&d.asset,WrappedAsset3D::Polys(ps) if ps.iter().any(|p|p.uv_vertices.len()!=p.vertices_3d.len()))
                {
                    return Err("MISSING_UV");
                }
                if d.opacity > 0. {
                    chart.draw(d, &mut panel);
                }
            }
        }
    }
    flatten_transmission(&mut panel);
    Ok(panel)
}

// Chart slots temporarily encode transmission, not 3D mesh order.
// Apply each foreground mask once to the composited selection.
fn flatten_transmission(panel: &mut RenderedScene2D) {
    let mut groups = BTreeMap::<usize, Vec<Paint>>::new();
    for mut item in panel.paint.drain(..) {
        let slot = std::mem::take(&mut item.before);
        groups.entry(slot).or_default().push(item);
    }
    for (slot, children) in groups {
        let opacity = f32::from_bits(slot as u32);
        if opacity == 1. {
            panel.paint.extend(children);
        } else {
            panel.paint.push(Paint { before: 0, opacity, ink: Ink::Group(children) });
        }
    }
}
