use crate::camera::CameraSpec;
use crate::tolerance::{parametric, ScreenTolerancePt, WorldTolerance};
use crate::types::{Asset2D, ColorRgba, RasterImage2D};
use crate::StampedAsset2D;
use glam::{DVec2, DVec3};
use std::sync::Arc;

/// Projected raster patch with inverse-UV sampled RGB buffer and pure-vector clip boundary.
#[derive(Clone, Debug)]
pub struct ProjectedRaster2D {
    pub interpolate: bool,
    pub bbox_min: DVec2,
    pub bbox_max: DVec2,
    pub width: u32,
    pub height: u32,
    /// Row-major top-to-bottom RGB8 pixels (width * height * 3 bytes).
    pub rgb: Arc<[u8]>,
    pub alpha: Arc<[u8]>,
    /// Pure-vector outer silhouette polygons (in pt) used for PDF/SVG clipping.
    pub clip_rings: Vec<Vec<DVec2>>,
}

/// 3D-anchored screen-aligned (billboard) 1:1 physical pt vector label.
#[derive(Clone, Debug)]
pub struct Label3D {
    pub anchor: DVec3,
    pub offset_pt: DVec2,
    pub width_pt: f64,
    pub height_pt: f64,
    pub asset: Asset2D,
    pub color_override: Option<ColorRgba>,
}

pub(crate) struct ScreenTriUv {
    pub(crate) p: [DVec2; 3],
    pub(crate) uv: [DVec2; 3],
    pub(crate) depth: [f64; 3],
    pub(crate) perspective: bool,
}

fn sample_bilinear_rgba(img: &RasterImage2D, u: f64, v: f64) -> [u8; 4] {
    let w = img.width.max(1) as f64;
    let h = img.height.max(1) as f64;
    let fx = (u.clamp(0.0, 1.0) * (w - 1.0)).clamp(0.0, w - 1.0);
    // Flip Y because image rows are top-to-bottom while UV v=1 is top.
    let fy = ((1.0 - v.clamp(0.0, 1.0)) * (h - 1.0)).clamp(0.0, h - 1.0);

    let x0 = fx.floor() as u32;
    let y0 = fy.floor() as u32;
    let x1 = (x0 + 1).min(img.width - 1);
    let y1 = (y0 + 1).min(img.height - 1);
    let dx = fx - x0 as f64;
    let dy = fy - y0 as f64;

    let pix = |x: u32, y: u32| -> [f64; 4] {
        let i = ((y * img.width + x) * 4) as usize;
        let a = img.rgba[i + 3] as f64;
        [img.rgba[i] as f64 * a, img.rgba[i + 1] as f64 * a, img.rgba[i + 2] as f64 * a, a]
    };
    let c00 = pix(x0, y0);
    let c10 = pix(x1, y0);
    let c01 = pix(x0, y1);
    let c11 = pix(x1, y1);

    let channel = |ch: usize| {
        let top = c00[ch] * (1. - dx) + c10[ch] * dx;
        let bot = c01[ch] * (1. - dx) + c11[ch] * dx;
        top * (1. - dy) + bot * dy
    };
    let a = channel(3);
    if a <= 0. {
        return [0; 4];
    }
    let c = |i| (channel(i) / a).round() as u8;
    [c(0), c(1), c(2), a.round() as u8]
}

type Samples = std::collections::HashMap<usize, Vec<(f64, [u8; 4])>>;

fn blend(dst: &mut [u8], alpha: &mut u8, src: [u8; 4]) {
    let a = src[3] as f64;
    let b = (1. - a / 255.) * (*alpha as f64);
    for i in 0..3 {
        dst[i] = ((src[i] as f64 * a + dst[i] as f64 * b) / (a + b)).round() as u8;
    }
    *alpha = (a + b).round() as u8;
}

struct RasterTarget<'a> {
    bbox_min: DVec2,
    bbox_max: DVec2,
    bw: u32,
    bh: u32,
    rgb: &'a mut [u8],
    alpha: &'a mut [u8],
    zbuf: &'a mut [f64],
    samples: &'a mut Samples,
}

fn rasterize_tri_into_buf(tri: &ScreenTriUv, img: &RasterImage2D, dst: &mut RasterTarget<'_>) {
    let (bbox_min, bbox_max, bw, bh) = (dst.bbox_min, dst.bbox_max, dst.bw, dst.bh);
    let (rgb, alpha, zbuf, samples) = (&mut *dst.rgb, &mut *dst.alpha, &mut *dst.zbuf, &mut *dst.samples);
    let span = (bbox_max - bbox_min).max(DVec2::splat(ScreenTolerancePt::RASTER_SPAN_MIN_PT));
    let tmin = tri.p[0].min(tri.p[1]).min(tri.p[2]);
    let tmax = tri.p[0].max(tri.p[1]).max(tri.p[2]);

    let x0 = (((tmin.x - bbox_min.x) / span.x) * bw as f64).floor().max(0.0) as u32;
    let x1 = (((tmax.x - bbox_min.x) / span.x) * bw as f64).ceil().min(bw as f64) as u32;
    let y_bot = (((tmin.y - bbox_min.y) / span.y) * bh as f64).floor().max(0.0) as u32;
    let y_top = (((tmax.y - bbox_min.y) / span.y) * bh as f64).ceil().min(bh as f64) as u32;

    let v0 = tri.p[1] - tri.p[0];
    let v1 = tri.p[2] - tri.p[0];
    let det = v0.x * v1.y - v1.x * v0.y;
    if det.abs() < ScreenTolerancePt::TRI_DOUBLE_AREA_MIN_PT2 {
        return;
    }

    for py_up in y_bot..y_top {
        let sy = bbox_min.y + ((py_up as f64 + 0.5) / bh as f64) * span.y;
        let row = bh - 1 - py_up;
        for px in x0..x1 {
            let sx = bbox_min.x + ((px as f64 + 0.5) / bw as f64) * span.x;
            let q = DVec2::new(sx, sy) - tri.p[0];
            let b1 = (q.x * v1.y - v1.x * q.y) / det;
            let b2 = (v0.x * q.y - q.x * v0.y) / det;
            let b0 = 1.0 - b1 - b2;
            if b0 < -parametric::BARY_EPS || b1 < -parametric::BARY_EPS || b2 < -parametric::BARY_EPS {
                continue;
            }
            let pidx = (row * bw + px) as usize;
            let mut w = DVec3::new(b0, b1, b2);
            let z = DVec3::from_array(tri.depth);
            if tri.perspective {
                w /= z;
                w /= w.element_sum();
            }
            let depth = w.dot(z);
            if depth >= zbuf[pidx] && alpha[pidx] == 255 {
                continue;
            }

            let uv = tri.uv[0] * w.x + tri.uv[1] * w.y + tri.uv[2] * w.z;
            let rgba = sample_bilinear_rgba(img, uv.x, uv.y);
            if rgba[3] == 0 {
                continue;
            }
            if rgba[3] < 255 {
                samples.entry(pidx).or_default().push((depth, rgba));
                continue;
            }
            zbuf[pidx] = depth;
            alpha[pidx] = rgba[3];
            rgb[pidx * 3..pidx * 3 + 3].copy_from_slice(&rgba[..3]);
        }
    }
}

pub(crate) fn sample_patch(
    tris: &[ScreenTriUv],
    image: &RasterImage2D,
    max_px: u32,
    bbox_min: DVec2,
    bbox_max: DVec2,
    clip_rings: Vec<Vec<DVec2>>,
) -> ProjectedRaster2D {
    let cap = max_px.clamp(16, 2048);
    let span = (bbox_max - bbox_min).max(DVec2::splat(1.0));
    let target_px = (cap as f64 * 0.76).max(32.0);
    let scale = (target_px / span.x.max(span.y)).clamp(1.5, 8.0);
    let bw = ((span.x * scale).ceil() as u32).clamp(16, cap);
    let bh = ((span.y * scale).ceil() as u32).clamp(16, cap);

    let mut rgb = vec![255u8; (bw * bh * 3) as usize];
    let mut alpha = vec![0; (bw * bh) as usize];
    let mut zbuf = vec![f64::INFINITY; (bw * bh) as usize];
    let mut samples = Samples::new();
    let mut target = RasterTarget {
        bbox_min,
        bbox_max,
        bw,
        bh,
        rgb: &mut rgb,
        alpha: &mut alpha,
        zbuf: &mut zbuf,
        samples: &mut samples,
    };
    for tri in tris {
        rasterize_tri_into_buf(tri, image, &mut target);
    }
    for (i, mut values) in samples {
        values.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        values.dedup_by(|a, b| (a.0 - b.0).abs() < WorldTolerance::RASTER_DEPTH_EPS);
        for (_, c) in values.into_iter().filter(|(z, _)| *z < zbuf[i]) {
            blend(&mut rgb[i * 3..i * 3 + 3], &mut alpha[i], c);
        }
    }
    ProjectedRaster2D {
        interpolate: false,
        bbox_min,
        bbox_max,
        width: bw,
        height: bh,
        rgb: rgb.into(),
        alpha: alpha.into(),
        clip_rings,
    }
}

/// Retain the resolved billboard alongside all other labels, before user overlays.
pub fn project_label_3d(label: &Label3D, camera: &CameraSpec, viewport_pt: (f64, f64)) -> Option<StampedAsset2D> {
    let (anchor, _) = camera.project_point(label.anchor, viewport_pt)?;
    let pos = anchor + label.offset_pt;
    if matches!(label.asset, Asset2D::Raster { .. }) {
        return None;
    }
    let rect = [pos.x, pos.y, label.width_pt, label.height_pt];
    let mut stamp = StampedAsset2D::from_asset(&label.asset, rect, label.color_override);
    if let crate::StampContent::Vector(shapes) = &mut stamp.content {
        for shape in shapes {
            shape.fill = Some(label.color_override.or(shape.fill).unwrap_or_else(|| ColorRgba::rgb(0.08, 0.10, 0.14)));
        }
    }
    Some(stamp)
}

/// Use the overlay's exact path clip for both raster and vector content.
pub(crate) fn project_stamp(image: &RasterImage2D, [x, y, w, h]: [f64; 4]) -> ProjectedRaster2D {
    let count = image.rgba.len() / 4;
    let mut rgb = Vec::with_capacity(count * 3);
    let mut alpha = Vec::with_capacity(count);
    for px in image.rgba.as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
        alpha.push(px[3]);
    }
    let min = DVec2::new(x, y);
    let max = DVec2::new(x + w, y + h);
    ProjectedRaster2D {
        interpolate: image.interpolate,
        width: image.width,
        height: image.height,
        rgb: rgb.into(),
        alpha: alpha.into(),
        bbox_min: min,
        bbox_max: max,
        clip_rings: vec![vec![min, DVec2::new(max.x, min.y), max, DVec2::new(min.x, max.y)]],
    }
}
