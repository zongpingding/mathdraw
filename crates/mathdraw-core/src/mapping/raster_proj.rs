use crate::camera::CameraSpec;
use crate::scene::ProjectedPoly2D;
use crate::types::{Asset2D, ColorRgba, RasterImage2D};
use crate::wrap::WrappedRaster3D;
use glam::{DVec2, DVec3};

/// Projected raster patch with inverse-UV sampled RGB buffer and pure-vector clip boundary.
#[derive(Clone, Debug)]
pub struct ProjectedRaster2D {
    pub bbox_min: DVec2,
    pub bbox_max: DVec2,
    pub width: u32,
    pub height: u32,
    /// Row-major top-to-bottom RGB8 pixels (width * height * 3 bytes).
    pub rgb: Vec<u8>,
    pub alpha: Vec<u8>,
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

struct ScreenTriUv {
    p: [DVec2; 3],
    uv: [DVec2; 3],
    depth: [f64; 3],
    perspective: bool,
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
        [img.rgba[i] as f64, img.rgba[i + 1] as f64, img.rgba[i + 2] as f64, img.rgba[i + 3] as f64]
    };
    let c00 = pix(x0, y0);
    let c10 = pix(x1, y0);
    let c01 = pix(x0, y1);
    let c11 = pix(x1, y1);

    let mut out = [255u8; 4];
    for ch in 0..4 {
        let top = c00[ch] * (1.0 - dx) + c10[ch] * dx;
        let bot = c01[ch] * (1.0 - dx) + c11[ch] * dx;
        out[ch] = (top * (1.0 - dy) + bot * dy).round().clamp(0.0, 255.0) as u8;
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn rasterize_tri_into_buf(
    tri: &ScreenTriUv,
    img: &RasterImage2D,
    bbox_min: DVec2,
    bbox_max: DVec2,
    bw: u32,
    bh: u32,
    rgb: &mut [u8],
    alpha: &mut [u8],
    zbuf: &mut [f64],
) {
    let span = (bbox_max - bbox_min).max(DVec2::splat(1e-6));
    let tmin = tri.p[0].min(tri.p[1]).min(tri.p[2]);
    let tmax = tri.p[0].max(tri.p[1]).max(tri.p[2]);

    let x0 = (((tmin.x - bbox_min.x) / span.x) * bw as f64).floor().max(0.0) as u32;
    let x1 = (((tmax.x - bbox_min.x) / span.x) * bw as f64).ceil().min(bw as f64) as u32;
    let y_bot = (((tmin.y - bbox_min.y) / span.y) * bh as f64).floor().max(0.0) as u32;
    let y_top = (((tmax.y - bbox_min.y) / span.y) * bh as f64).ceil().min(bh as f64) as u32;

    let v0 = tri.p[1] - tri.p[0];
    let v1 = tri.p[2] - tri.p[0];
    let det = v0.x * v1.y - v1.x * v0.y;
    if det.abs() < 1e-12 {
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
            if b0 < -0.01 || b1 < -0.01 || b2 < -0.01 {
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
            if depth >= zbuf[pidx] {
                continue;
            }
            zbuf[pidx] = depth;
            let uv = tri.uv[0] * w.x + tri.uv[1] * w.y + tri.uv[2] * w.z;
            let rgba = sample_bilinear_rgba(img, uv.x, uv.y);
            alpha[pidx] = rgba[3];
            rgb[pidx * 3..pidx * 3 + 3].copy_from_slice(&rgba[..3]);
        }
    }
}

/// Projects a WrappedRaster3D onto screen space via inverse-UV sampling + vector outer clip.
pub fn project_wrapped_raster_2d(
    wr: &WrappedRaster3D,
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> Option<ProjectedRaster2D> {
    project_wrapped_raster_2d_with_max_px(wr, camera, viewport_pt, 420)
}

/// Projects a WrappedRaster3D with a configurable maximum raster dimension (in pixels).
pub fn project_wrapped_raster_2d_with_max_px(
    wr: &WrappedRaster3D,
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    max_px: u32,
) -> Option<ProjectedRaster2D> {
    project_raster_with_cover(wr, camera, viewport_pt, max_px, None)
}

pub(crate) fn project_raster_with_cover(
    wr: &WrappedRaster3D,
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    max_px: u32,
    cover: Option<&crate::scene::order::Cover>,
) -> Option<ProjectedRaster2D> {
    let len = (wr.image.width as usize).checked_mul(wr.image.height as usize)?.checked_mul(4)?;
    if len == 0 || wr.image.rgba.len() != len {
        return None;
    }
    let mut tris = Vec::new();
    let mut bbox_min = DVec2::splat(f64::INFINITY);
    let mut bbox_max = DVec2::splat(f64::NEG_INFINITY);

    for &[i0, i1, i2] in &wr.triangles {
        let (p0, p1, p2) = (wr.vertices_3d[i0], wr.vertices_3d[i1], wr.vertices_3d[i2]);
        let n = (wr.normals_3d[i0] + wr.normals_3d[i1] + wr.normals_3d[i2]).normalize_or_zero();
        let view_dir = camera.view_dir_from((p0 + p1 + p2) / 3.0);
        if n.dot(view_dir) < 0.0 {
            continue;
        }
        let pts = [p0, p1, p2];
        let uv = [i0, i1, i2].map(|i| wr.uv_norm[i]);
        camera.clip_triangle(pts, |weights| {
            let [Some(a), Some(b), Some(c)] =
                weights.map(|w| camera.project_point(crate::geometry::clip::mix(pts, w), viewport_pt))
            else {
                return;
            };
            bbox_min = bbox_min.min(a.0).min(b.0).min(c.0);
            bbox_max = bbox_max.max(a.0).max(b.0).max(c.0);
            tris.push(ScreenTriUv {
                p: [a.0, b.0, c.0],
                depth: [a.1, b.1, c.1],
                perspective: !camera.is_orthographic(),
                uv: weights.map(|w| uv[0] * w.x + uv[1] * w.y + uv[2] * w.z),
            });
        });
    }
    if tris.is_empty() {
        return None;
    }

    let cap = max_px.clamp(16, 2048);
    let span = (bbox_max - bbox_min).max(DVec2::splat(1.0));
    let target = (cap as f64 * 0.76).max(32.0);
    let scale = (target / span.x.max(span.y)).clamp(1.5, 8.0);
    let bw = ((span.x * scale).ceil() as u32).clamp(16, cap);
    let bh = ((span.y * scale).ceil() as u32).clamp(16, cap);

    let mut rgb = vec![255u8; (bw * bh * 3) as usize];
    let mut alpha = vec![0; (bw * bh) as usize];
    let mut zbuf = vec![f64::INFINITY; (bw * bh) as usize];
    for tri in &tris {
        rasterize_tri_into_buf(tri, &wr.image, bbox_min, bbox_max, bw, bh, &mut rgb, &mut alpha, &mut zbuf);
    }

    let clip_rings = match cover {
        Some(c) => c.visible(tris.iter().map(|t| (t.p, t.depth)), wr.host_id),
        None => crate::scene::dissolve_tris_to_contours(&tris.iter().map(|t| t.p).collect::<Vec<_>>()),
    };
    Some(ProjectedRaster2D { bbox_min, bbox_max, width: bw, height: bh, rgb, alpha, clip_rings })
}

/// Projects a 3D billboard Label3D into screen-space 1:1 physical pt vector polygons.
pub fn project_label_3d(label: &Label3D, camera: &CameraSpec, viewport_pt: (f64, f64), out: &mut Vec<ProjectedPoly2D>) {
    let Some((anchor_2d, _)) = camera.project_point(label.anchor, viewport_pt) else {
        return;
    };
    let origin = anchor_2d + label.offset_pt;
    let Asset2D::Vector { shapes, .. } = &label.asset else {
        return;
    };

    for shape in shapes {
        if shape.exterior.len() < 3 {
            continue;
        }
        let mut contours = Vec::with_capacity(1 + shape.holes.len());
        contours.push(
            shape
                .exterior
                .iter()
                .map(|&[nx, ny]| DVec2::new(origin.x + nx * label.width_pt, origin.y + ny * label.height_pt))
                .collect(),
        );
        for hr in &shape.holes {
            if hr.len() >= 3 {
                contours.push(
                    hr.iter()
                        .map(|&[nx, ny]| DVec2::new(origin.x + nx * label.width_pt, origin.y + ny * label.height_pt))
                        .collect(),
                );
            }
        }
        let color = label.color_override.or(shape.fill).unwrap_or_else(|| ColorRgba::rgb(0.08, 0.10, 0.14));
        out.push(ProjectedPoly2D { tris: Vec::new(), contours, color, front_facing: true });
    }
}
