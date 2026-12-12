use glam::{DVec2, DVec3};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;

use crate::camera::CameraSpec;
use crate::scene::ProjectedPoly2D;
use crate::types::{Asset2D, ColorRgba, RasterImage2D};
use crate::wrap::WrappedRaster3D;

/// Projected raster patch with inverse-UV sampled RGB buffer and pure-vector clip boundary.
#[derive(Clone, Debug)]
pub struct ProjectedRaster2D {
    pub bbox_min: DVec2,
    pub bbox_max: DVec2,
    pub width: u32,
    pub height: u32,
    /// Row-major top-to-bottom RGB8 pixels (width * height * 3 bytes).
    pub rgb: Vec<u8>,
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
    depth: f64,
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
        [
            img.rgba[i] as f64,
            img.rgba[i + 1] as f64,
            img.rgba[i + 2] as f64,
            img.rgba[i + 3] as f64,
        ]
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

fn rasterize_tri_into_buf(
    tri: &ScreenTriUv,
    img: &RasterImage2D,
    bbox_min: DVec2,
    bbox_max: DVec2,
    bw: u32,
    bh: u32,
    rgb: &mut [u8],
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
            if tri.depth >= zbuf[pidx] {
                continue;
            }
            zbuf[pidx] = tri.depth;
            let uv = tri.uv[0] * b0 + tri.uv[1] * b1 + tri.uv[2] * b2;
            let rgba = sample_bilinear_rgba(img, uv.x, uv.y);
            let a = rgba[3] as f64 / 255.0;
            let base = pidx * 3;
            for ch in 0..3 {
                let blended = rgba[ch] as f64 * a + 255.0 * (1.0 - a);
                rgb[base + ch] = blended.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

fn ccw_tri(p: [DVec2; 3]) -> Option<Vec<[f64; 2]>> {
    let area2 = (p[1].x - p[0].x) * (p[2].y - p[0].y) - (p[1].y - p[0].y) * (p[2].x - p[0].x);
    if area2.abs() < 1e-10 {
        return None;
    }
    if area2 > 0.0 {
        Some(vec![[p[0].x, p[0].y], [p[1].x, p[1].y], [p[2].x, p[2].y]])
    } else {
        Some(vec![[p[0].x, p[0].y], [p[2].x, p[2].y], [p[1].x, p[1].y]])
    }
}

/// Projects a WrappedRaster3D onto screen space via inverse-UV sampling + vector outer clip.
pub fn project_wrapped_raster_2d(
    wr: &WrappedRaster3D,
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
) -> Option<ProjectedRaster2D> {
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
        let (Some((s0, z0)), Some((s1, z1)), Some((s2, z2))) = (
            camera.project_point(p0, viewport_pt),
            camera.project_point(p1, viewport_pt),
            camera.project_point(p2, viewport_pt),
        ) else {
            continue;
        };
        bbox_min = bbox_min.min(s0).min(s1).min(s2);
        bbox_max = bbox_max.max(s0).max(s1).max(s2);
        tris.push(ScreenTriUv {
            p: [s0, s1, s2],
            uv: [wr.uv_norm[i0], wr.uv_norm[i1], wr.uv_norm[i2]],
            depth: (z0 + z1 + z2) / 3.0,
        });
    }

    if tris.is_empty() {
        return None;
    }

    let span = (bbox_max - bbox_min).max(DVec2::splat(1.0));
    let scale = (320.0 / span.x.max(span.y)).clamp(1.5, 4.0);
    let bw = ((span.x * scale).ceil() as u32).clamp(16, 420);
    let bh = ((span.y * scale).ceil() as u32).clamp(16, 420);

    let mut rgb = vec![255u8; (bw * bh * 3) as usize];
    let mut zbuf = vec![f64::INFINITY; (bw * bh) as usize];
    for tri in &tris {
        rasterize_tri_into_buf(tri, &wr.image, bbox_min, bbox_max, bw, bh, &mut rgb, &mut zbuf);
    }

    let tri_polys: Vec<Vec<[f64; 2]>> = tris.iter().filter_map(|t| ccw_tri(t.p)).collect();
    let empty: Vec<Vec<[f64; 2]>> = Vec::new();
    let union = tri_polys.overlay(&empty, OverlayRule::Union, FillRule::NonZero);
    let mut clip_rings = Vec::new();
    for shape in union {
        for ring in shape {
            if ring.len() >= 3 {
                clip_rings.push(ring.into_iter().map(|[x, y]| DVec2::new(x, y)).collect());
            }
        }
    }

    Some(ProjectedRaster2D {
        bbox_min,
        bbox_max,
        width: bw,
        height: bh,
        rgb,
        clip_rings,
    })
}

/// Projects a 3D billboard Label3D into screen-space 1:1 physical pt vector polygons.
pub fn project_label_3d(
    label: &Label3D,
    camera: &CameraSpec,
    viewport_pt: (f64, f64),
    out: &mut Vec<ProjectedPoly2D>,
) {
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
        let mut flat = Vec::with_capacity(shape.exterior.len() * 2);
        let mut holes = Vec::with_capacity(shape.holes.len());
        for &[nx, ny] in &shape.exterior {
            flat.push(origin.x + nx * label.width_pt);
            flat.push(origin.y + ny * label.height_pt);
        }
        for hr in &shape.holes {
            if hr.len() >= 3 {
                holes.push(flat.len() / 2);
                for &[nx, ny] in hr {
                    flat.push(origin.x + nx * label.width_pt);
                    flat.push(origin.y + ny * label.height_pt);
                }
            }
        }
        let Ok(idxs) = earcutr::earcut(&flat, &holes, 2) else {
            continue;
        };
        let tris: Vec<[DVec2; 3]> = idxs
            .chunks_exact(3)
            .map(|c| {
                [
                    DVec2::new(flat[c[0] * 2], flat[c[0] * 2 + 1]),
                    DVec2::new(flat[c[1] * 2], flat[c[1] * 2 + 1]),
                    DVec2::new(flat[c[2] * 2], flat[c[2] * 2 + 1]),
                ]
            })
            .collect();
        if !tris.is_empty() {
            let color = label
                .color_override
                .or(shape.fill)
                .unwrap_or_else(|| ColorRgba::rgb(0.08, 0.10, 0.14));
            out.push(ProjectedPoly2D {
                tris,
                color,
                front_facing: true,
            });
        }
    }
}
