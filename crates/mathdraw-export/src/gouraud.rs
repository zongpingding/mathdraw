use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use mathdraw_core::scene::ProjectedTri2D;
use pdf_writer::{Filter, Name, Pdf, Ref};

/// Encoded PDF Type 4 Free-Form Gouraud-Shaded Triangle Mesh payload.
pub struct GouraudShadingStream {
    pub bounds: [f32; 4],
    pub bytes: Vec<u8>,
}

fn compute_bounds(tris: &[ProjectedTri2D], ox: f32, oy: f32) -> [f32; 4] {
    let mut xmin = f32::INFINITY;
    let mut xmax = f32::NEG_INFINITY;
    let mut ymin = f32::INFINITY;
    let mut ymax = f32::NEG_INFINITY;

    for tri in tris {
        for p in &tri.p {
            let x = ox + p.x as f32;
            let y = oy + p.y as f32;
            xmin = xmin.min(x);
            xmax = xmax.max(x);
            ymin = ymin.min(y);
            ymax = ymax.max(y);
        }
    }

    if (xmax - xmin).abs() < 1e-3 {
        xmax = xmin + 1.0;
    }
    if (ymax - ymin).abs() < 1e-3 {
        ymax = ymin + 1.0;
    }
    [xmin, xmax, ymin, ymax]
}

fn quantize_coord(val: f32, min_v: f32, max_v: f32) -> u16 {
    let t = ((val - min_v) / (max_v - min_v)).clamp(0.0, 1.0);
    (t * 65535.0).round() as u16
}

fn quantize_color(c: f32) -> u8 {
    (c.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Packs all triangles of one visible sheet into a single Type 4 Gouraud stream.
pub fn encode_gouraud_stream(tris: &[ProjectedTri2D], ox: f32, oy: f32) -> GouraudShadingStream {
    encode_mesh(tris, ox, oy, |tri, i| tri.vertex_colors[i])
}

/// A flat mesh keeps the same color at all three corners of each facet.
pub fn encode_flat_stream(tris: &[ProjectedTri2D], ox: f32, oy: f32) -> GouraudShadingStream {
    encode_mesh(tris, ox, oy, |tri, _| tri.color)
}

fn encode_mesh(
    tris: &[ProjectedTri2D],
    ox: f32,
    oy: f32,
    color: impl Fn(&ProjectedTri2D, usize) -> mathdraw_core::ColorRgba,
) -> GouraudShadingStream {
    let bounds = compute_bounds(tris, ox, oy);
    let [xmin, xmax, ymin, ymax] = bounds;
    let mut bytes = Vec::with_capacity(tris.len() * 24);

    for tri in tris {
        for i in 0..3 {
            let x = quantize_coord(ox + tri.p[i].x as f32, xmin, xmax);
            let y = quantize_coord(oy + tri.p[i].y as f32, ymin, ymax);
            let c = color(tri, i);
            // Edge flag 0 starts a free-form 3-vertex triangle (ISO 32000-1 8.7.4.5.5).
            bytes.push(0u8);
            bytes.extend_from_slice(&x.to_be_bytes());
            bytes.extend_from_slice(&y.to_be_bytes());
            bytes.push(quantize_color(c.r));
            bytes.push(quantize_color(c.g));
            bytes.push(quantize_color(c.b));
        }
    }

    GouraudShadingStream { bounds, bytes }
}

/// Writes a PDF Shading Type 4 stream object into `pdf`.
pub fn compress_zlib(raw: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    let _ = enc.write_all(raw);
    enc.finish().unwrap_or_else(|_| raw.to_vec())
}

pub fn write_gouraud_object(pdf: &mut Pdf, shading_ref: Ref, data: &GouraudShadingStream) {
    let compressed = compress_zlib(&data.bytes);
    let mut stream = pdf.stream(shading_ref, &compressed);
    stream.filter(Filter::FlateDecode);
    stream.pair(Name(b"ShadingType"), 4i32);
    stream.pair(Name(b"ColorSpace"), Name(b"DeviceRGB"));
    stream.pair(Name(b"BitsPerCoordinate"), 16i32);
    stream.pair(Name(b"BitsPerComponent"), 8i32);
    stream.pair(Name(b"BitsPerFlag"), 8i32);

    let [xmin, xmax, ymin, ymax] = data.bounds;
    let decode_vals = [xmin, xmax, ymin, ymax, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
    let mut decode = stream.insert(Name(b"Decode")).array();
    for v in decode_vals {
        decode.item(v);
    }
}
