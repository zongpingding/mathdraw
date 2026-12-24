//! PDF Type 4 Free-Form Gouraud-Shaded Triangle Mesh encoder (ISO 32000-1 8.7.4.5.5).
//! Computes bounds, normalization, and quantization in `f64` against the exact
//! `/Decode` values that will be serialized into the PDF dictionary.
use mathdraw_core::scene::ProjectedTri2D;
use mathdraw_core::{ColorRgba, ScreenTolerancePt};

/// Coordinate quantization precision for PDF Type 4 shading streams.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoordBits {
    Bits16 = 16,
    Bits24 = 24,
    Bits32 = 32,
}

impl CoordBits {
    pub const DEFAULT: Self = Self::Bits24;

    pub const fn bits(self) -> u8 {
        self as u8
    }

    pub const fn bytes_per_coord(self) -> usize {
        (self as usize) / 8
    }

    pub const fn max_quant(self) -> u64 {
        (1u64 << (self as u32)) - 1
    }
}

/// Encoded PDF Type 4 Free-Form Gouraud-Shaded Triangle Mesh payload.
pub(super) struct MeshShadingStream {
    pub(super) bits_per_coord: u8,
    pub(super) decode_f32: [f32; 4],
    pub(super) bytes: Vec<u8>,
}

/// Exact `f32` values written by `pdf-writer` (which formats `f32` via `ryu` / decimal).
/// Returns `(decode_min_f64, decode_max_f64, write_min_f32, write_max_f32)` such that
/// the written decimal text parses back to `decode_min_f64..=decode_max_f64` and encloses
/// `[min_v, max_v]`.
fn serializable_axis_bounds(min_v: f64, max_v: f64) -> (f64, f64, f32, f32) {
    let min_span = ScreenTolerancePt::PDF_SHADING_MIN_PT as f64;
    let hi_raw = if (max_v - min_v) < min_span { min_v + 1.0 } else { max_v };
    let span = hi_raw - min_v;

    // On ordinary spans, exact outward integers serialize verbatim with zero drift.
    let fl = min_v.floor();
    let ce = hi_raw.ceil();
    let exact_int_limit = 16_777_216.0_f64;
    if span >= 1.0 && fl.abs() <= exact_int_limit && ce.abs() <= exact_int_limit && (ce - fl) <= 2.0 * span {
        return (fl, ce, fl as f32, ce as f32);
    }

    // Otherwise snap outward to f32 and read back the exact decimal text pdf-writer emits.
    let mut lo_f = min_v as f32;
    while (lo_f as f64) > min_v {
        lo_f = lo_f.next_down();
    }
    let mut hi_f = hi_raw as f32;
    while (hi_f as f64) < hi_raw {
        hi_f = hi_f.next_up();
    }
    let lo_dec = pdf_f32_roundtrip(lo_f, min_v, false);
    let hi_dec = pdf_f32_roundtrip(hi_f, hi_raw, true);
    (lo_dec.0, hi_dec.0, lo_dec.1, hi_dec.1)
}

/// Formats `val` using `pdf-writer`'s f32 serialization and parses the decimal text back to f64,
/// stepping one f32 ULP outward if decimal formatting rounded inward past `target`.
fn pdf_f32_roundtrip(mut val: f32, target: f64, upward: bool) -> (f64, f32) {
    for _ in 0..4 {
        let parsed = format_pdf_f32(val).parse::<f64>().unwrap_or(val as f64);
        let ok = if upward { parsed >= target } else { parsed <= target };
        if ok {
            return (parsed, val);
        }
        val = if upward { val.next_up() } else { val.next_down() };
    }
    (val as f64, val)
}

fn format_pdf_f32(v: f32) -> String {
    let mut pdf = pdf_writer::Pdf::new();
    let mut arr = pdf.indirect(pdf_writer::Ref::new(1)).array();
    arr.item(v);
    drop(arr);
    let bytes = pdf.finish();
    let s = String::from_utf8_lossy(&bytes);
    if let (Some(a), Some(b)) = (s.find('['), s.find(']')) {
        return s[a + 1..b].trim().to_string();
    }
    format!("{v}")
}

fn compute_bounds_f64(tris: &[ProjectedTri2D], ox: f64, oy: f64) -> ([f64; 4], [f32; 4]) {
    let mut xmin = f64::INFINITY;
    let mut xmax = f64::NEG_INFINITY;
    let mut ymin = f64::INFINITY;
    let mut ymax = f64::NEG_INFINITY;

    for tri in tris {
        for p in &tri.p {
            let x = ox + p.x;
            let y = oy + p.y;
            xmin = xmin.min(x);
            xmax = xmax.max(x);
            ymin = ymin.min(y);
            ymax = ymax.max(y);
        }
    }

    let (x0, x1, x0_f, x1_f) = serializable_axis_bounds(xmin, xmax);
    let (y0, y1, y0_f, y1_f) = serializable_axis_bounds(ymin, ymax);
    ([x0, x1, y0, y1], [x0_f, x1_f, y0_f, y1_f])
}

fn quantize_coord_f64(val: f64, min_v: f64, max_v: f64, bits: CoordBits) -> u64 {
    let span = (max_v - min_v).max(ScreenTolerancePt::PDF_SHADING_MIN_PT as f64);
    let t = ((val - min_v) / span).clamp(0.0, 1.0);
    let max_q = bits.max_quant() as f64;
    (t * max_q).round().clamp(0.0, max_q) as u64
}

fn push_coord_be(dst: &mut Vec<u8>, q: u64, bits: CoordBits) {
    match bits {
        CoordBits::Bits16 => dst.extend_from_slice(&(q as u16).to_be_bytes()),
        CoordBits::Bits24 => {
            let b = (q as u32).to_be_bytes();
            dst.extend_from_slice(&b[1..4]);
        }
        CoordBits::Bits32 => dst.extend_from_slice(&(q as u32).to_be_bytes()),
    }
}

fn quantize_color(c: f32) -> u8 {
    (c.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Packs all triangles into a single Type 4 Gouraud stream at the given bit depth.
pub(super) fn encode_gouraud_stream_bits(
    tris: &[ProjectedTri2D],
    ox: f64,
    oy: f64,
    bits: CoordBits,
) -> MeshShadingStream {
    encode_mesh(tris, ox, oy, bits, |tri, i| tri.vertex_colors[i])
}

/// A flat mesh keeps the same color at all three corners of each facet.
pub(super) fn encode_flat_stream_bits(tris: &[ProjectedTri2D], ox: f64, oy: f64, bits: CoordBits) -> MeshShadingStream {
    encode_mesh(tris, ox, oy, bits, |tri, _| tri.color)
}

fn encode_mesh(
    tris: &[ProjectedTri2D],
    ox: f64,
    oy: f64,
    bits: CoordBits,
    color: impl Fn(&ProjectedTri2D, usize) -> ColorRgba,
) -> MeshShadingStream {
    let ([xmin, xmax, ymin, ymax], decode_f32) = compute_bounds_f64(tris, ox, oy);
    let rec_bytes = 1 + 2 * bits.bytes_per_coord() + 3;
    let mut bytes = Vec::with_capacity(tris.len() * 3 * rec_bytes);

    for tri in tris {
        for i in 0..3 {
            let x = quantize_coord_f64(ox + tri.p[i].x, xmin, xmax, bits);
            let y = quantize_coord_f64(oy + tri.p[i].y, ymin, ymax, bits);
            let c = color(tri, i);
            // Edge flag 0 starts a free-form 3-vertex triangle (ISO 32000-1 8.7.4.5.5).
            bytes.push(0u8);
            push_coord_be(&mut bytes, x, bits);
            push_coord_be(&mut bytes, y, bits);
            bytes.push(quantize_color(c.r));
            bytes.push(quantize_color(c.g));
            bytes.push(quantize_color(c.b));
        }
    }

    MeshShadingStream { bits_per_coord: bits.bits(), decode_f32, bytes }
}
