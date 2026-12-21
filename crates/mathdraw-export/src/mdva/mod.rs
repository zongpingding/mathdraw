//! MDVA v1.1 (MathDraw Vector Animation) binary frame-stream encoder and decoder.
//!
//! Pure-Rust, zero-C++ implementation of the MDVA v1.1 RFC:
//! - Random-access raw-DEFLATE blocks (at most one reference frame) with IEEE CRC-32 integrity checks.
//! - Two unambiguous coordinate encodings: `F32Planar` (reference) and `I32PlanarDelta` (compact).
//! - Tail-placed tagged Global Tables (`STYL`, `RAST`) and 16-byte Frame Index Table for
//!   strictly streaming writes and O(1) random-access seeking.

pub mod reader;
mod region;
pub mod types;
pub mod writer;

pub use reader::MdvaReader;
pub use types::{
    AnimReport, CoordMode, DecodedFrame, DecodedMdva, DecodedOp, ExportPolicy, FrameIndexEntry, MdvaError, MdvaFooter,
    MdvaHeader, MdvaLimits, MdvaSpec, PlaybackMode, RasterEntry, StyleEntry,
};
pub use writer::{MdvaFileWriter, MdvaWriter};

/// Standard IEEE 802.3 CRC-32 (polynomial 0xEDB88320).
pub fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Greatest common divisor for positive u32 rational frame rates.
pub fn gcd_u32(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// ZigZag encode signed 32-bit delta into unsigned 32-bit integer.
#[inline]
pub fn zigzag_encode_i32(v: i32) -> u32 {
    ((v << 1) ^ (v >> 31)) as u32
}

/// ZigZag decode unsigned 32-bit integer back into signed 32-bit delta.
#[inline]
pub fn zigzag_decode_u32(v: u32) -> i32 {
    ((v >> 1) as i32) ^ -((v & 1) as i32)
}

/// ZigZag encode signed 16-bit delta into unsigned 16-bit integer (for u16 triangle indices).
#[inline]
pub fn zigzag_encode_i16(v: i16) -> u16 {
    ((v << 1) ^ (v >> 15)) as u16
}

/// ZigZag decode unsigned 16-bit integer back into signed 16-bit delta.
#[inline]
pub fn zigzag_decode_u16(v: u16) -> i16 {
    ((v >> 1) as i16) ^ -((v & 1) as i16)
}

/// Quantize a float coordinate with round-half-away-from-zero and strict overflow check.
#[inline]
pub fn quantize_coord_i32(value: f64, scale: f32, frame_idx: u32) -> Result<i32, MdvaError> {
    if !value.is_finite() {
        return Err(MdvaError::CoordinateOverflow { frame_idx, value });
    }
    let scaled = value * f64::from(scale);
    if !scaled.is_finite() {
        return Err(MdvaError::CoordinateOverflow { frame_idx, value });
    }
    let rounded = scaled.round();
    let max_abs = types::MAX_I32_QUANT_ABS as f64;
    if rounded < -max_abs || rounded > (max_abs - 1.0) {
        return Err(MdvaError::CoordinateOverflow { frame_idx, value });
    }
    Ok(rounded as i32)
}

/// Convert `ColorRgba` float channels into sRGB straight RGBA8 bytes.
#[inline]
pub fn color_to_rgba8(c: mathdraw_core::ColorRgba) -> [u8; 4] {
    [
        (c.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.b.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.a.clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}
