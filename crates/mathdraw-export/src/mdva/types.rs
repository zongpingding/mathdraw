//! Data types, wire constants, budgets, reports, and error definitions for MDVA v1.1.

use std::fmt;

use mathdraw_core::ColorRgba;

use crate::display_list::{DisplayFillRule, DisplayPathCmd};

pub const MDVA_MAGIC: [u8; 4] = *b"MDVA";
pub const MDVA_FOOTER_MAGIC: [u8; 4] = *b"AVDM";
pub const MDVA_WIRE_VERSION: u16 = 1;
pub const MDVA_HEADER_BYTES: usize = 40;
pub const MDVA_FOOTER_BYTES: usize = 24;
pub const MDVA_FRAME_BLOCK_HEADER_BYTES: usize = 8;
pub const MDVA_FRAME_INDEX_ENTRY_BYTES: usize = 16;
pub const MDVA_CHUNK_HEADER_BYTES: usize = 16;

pub const FLAG_COMPRESSED_DEFLATE_RAW: u16 = 1 << 0;
pub const CHUNK_FLAG_REQUIRED: u8 = 1 << 0;
pub const STYLE_FLAG_HAIRLINE: u8 = 1 << 0;

pub const CHUNK_STYL: [u8; 4] = *b"STYL";
pub const CHUNK_RAST: [u8; 4] = *b"RAST";

pub const OP_PUSH_CLIP: u8 = 0x01;
pub const OP_POP_CLIP: u8 = 0x02;
pub const OP_PUSH_GROUP: u8 = 0x03;
pub const OP_POP_GROUP: u8 = 0x04;
pub const CAP_GOURAUD: u32 = 1 << 0;
pub const CAP_FRAME_DELTA: u32 = 1 << 1;
pub const CAP_INDEXED_LINES: u32 = 1 << 2;
pub const CAP_MIXED: u32 = 1 << 3;
pub const OP_TRI_BATCH_MIXED: u8 = 0x12;
pub const CAP_REGION: u32 = 1 << 4;
pub const OP_REGION: u8 = 0x13;
pub const CAP_LOCAL_LINES: u32 = 1 << 5;
pub const CAP_SHARED_LINES: u32 = 1 << 6;
pub const OP_LOCAL_LINES: u8 = 0x24;
pub const OP_SHARED_LINES: u8 = 0x25;
pub const OP_REUSE_LINES: u8 = 0x26;
pub const SUPPORTED_CAPS: u32 =
    CAP_LOCAL_LINES | CAP_SHARED_LINES | CAP_REGION | CAP_MIXED | CAP_GOURAUD | CAP_FRAME_DELTA | CAP_INDEXED_LINES;
/// With CAP_FRAME_DELTA, bit 31 in the block frame number selects a byte delta.
/// The first frame of each group is always independent.
pub const FRAME_DELTA_BIT: u32 = 1 << 31;
pub const ANCHOR_INTERVAL: u32 = 15;
pub const OP_TRI_BATCH_GOURAUD: u8 = 0x11;
pub const OP_TRI_BATCH_FLAT: u8 = 0x10;
pub const OP_PATH_FILL: u8 = 0x20;
pub const OP_PATH_STROKE: u8 = 0x21;
pub const OP_POLYLINE_BATCH: u8 = 0x22;
pub const OP_INDEXED_LINES: u8 = 0x23;
pub const OP_DRAW_RASTER: u8 = 0x30;

pub const PATH_CMD_MOVE_TO: u8 = 0;
pub const PATH_CMD_LINE_TO: u8 = 1;
pub const PATH_CMD_CUBIC_TO: u8 = 2;
pub const PATH_CMD_CLOSE: u8 = 3;

pub const MAX_TRI_BATCH_VERTS: usize = 65_535;
pub const MAX_STYLES: usize = 65_535;
pub const MAX_RASTERS: usize = 4_096;
pub const MAX_DASH_LEN: usize = 32;
pub const MAX_FPS_DEN: u32 = 10_000;
pub const MAX_STACK_DEPTH: usize = 64;
pub const MAX_I32_QUANT_ABS: i64 = 1 << 30;

/// Coordinate encoding mode (v1.1 supports only f32 planar and i32 planar delta; no i16 mode).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CoordMode {
    F32Planar = 0,
    I32PlanarDelta = 1,
}

impl CoordMode {
    pub fn from_u8(v: u8) -> Result<Self, MdvaError> {
        match v {
            0 => Ok(Self::F32Planar),
            1 => Ok(Self::I32PlanarDelta),
            _ => Err(MdvaError::InvalidFormat(format!("unknown coord_mode: {v}"))),
        }
    }
}

/// Player playback loop mode (decoupled from sampling endpoints).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PlaybackMode {
    Once = 0,
    Loop = 1,
    PingPong = 2,
}

impl PlaybackMode {
    pub fn from_u8(v: u8) -> Result<Self, MdvaError> {
        match v {
            0 => Ok(Self::Once),
            1 => Ok(Self::Loop),
            2 => Ok(Self::PingPong),
            _ => Err(MdvaError::InvalidFormat(format!("unknown playback_mode: {v}"))),
        }
    }
}

/// Export policy controlling how existing raster assets in input scenes are handled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ExportPolicy {
    /// Reject any visible raster asset with frame index and source label.
    VectorOnly = 0,
    /// Preserve existing input raster assets and record them in `AnimReport`.
    PreserveAssets = 1,
}

impl ExportPolicy {
    pub fn from_u8(v: u8) -> Result<Self, MdvaError> {
        match v {
            0 => Ok(Self::VectorOnly),
            1 => Ok(Self::PreserveAssets),
            _ => Err(MdvaError::InvalidFormat(format!("unknown export_policy: {v}"))),
        }
    }
}

/// Configuration for encoding an MDVA v1.1 animation stream.
#[derive(Clone, Debug)]
pub struct MdvaSpec {
    pub expected_frames: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub coord_mode: CoordMode,
    /// Quantization scale for `CoordMode::I32PlanarDelta` (default `128.0`); ignored for `F32Planar`.
    pub coord_scale: f32,
    pub playback_mode: PlaybackMode,
    pub export_policy: ExportPolicy,
    pub compress_frames: bool,
    pub page_background: ColorRgba,
}

impl Default for MdvaSpec {
    fn default() -> Self {
        Self {
            expected_frames: 1,
            fps_num: 60,
            fps_den: 1,
            coord_mode: CoordMode::I32PlanarDelta,
            coord_scale: 128.0,
            playback_mode: PlaybackMode::Loop,
            export_policy: ExportPolicy::VectorOnly,
            compress_frames: true,
            page_background: ColorRgba { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
        }
    }
}

/// Decoder safety and resource limits.
#[derive(Clone, Copy, Debug)]
pub struct MdvaLimits {
    pub max_frame_raw_bytes: usize,
    pub max_stack_depth: usize,
    pub max_raster_pixels: u64,
    pub max_styles: usize,
    pub max_rasters: usize,
}

impl Default for MdvaLimits {
    fn default() -> Self {
        Self {
            max_frame_raw_bytes: 64 * 1024 * 1024,
            max_stack_depth: MAX_STACK_DEPTH,
            max_raster_pixels: 16_777_216,
            max_styles: MAX_STYLES,
            max_rasters: MAX_RASTERS,
        }
    }
}

/// Summary report returned on successful `MdvaWriter::finish`.
#[derive(Clone, Debug)]
pub struct AnimReport {
    pub width_pt: f32,
    pub height_pt: f32,
    pub frame_count: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub coord_mode: CoordMode,
    pub coord_scale: f32,
    pub playback_mode: PlaybackMode,
    pub export_policy: ExportPolicy,
    pub total_compressed_frame_bytes: u64,
    pub total_raw_frame_bytes: u64,
    pub total_file_bytes: u64,
    pub heaviest_frame_idx: u32,
    pub heaviest_frame_comp_bytes: u32,
    pub unique_styles: u32,
    pub unique_rasters: u32,
    pub raster_sources: Vec<String>,
    pub warnings: Vec<String>,
}

/// Structured error type for MDVA encoding, decoding, and validation.
#[derive(Debug)]
pub enum MdvaError {
    Io(std::io::Error),
    InvalidSpec(String),
    InvalidFormat(String),
    FrameCountMismatch { expected: u32, actual: u32 },
    FrameIndexMismatch { expected: u32, actual: u32 },
    CanvasSizeMismatch { frame_idx: u32, expected: (f32, f32), actual: (f32, f32) },
    DisallowedRaster { frame_idx: u32, source: &'static str },
    CoordinateOverflow { frame_idx: u32, value: f64 },
    BudgetExceeded(String),
    CrcMismatch { frame_idx: u32, expected: u32, actual: u32 },
    UnsupportedCapability(u32),
}

impl fmt::Display for MdvaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "I/O error: {e}"),
            Self::InvalidSpec(s) => write!(f, "invalid MDVA spec: {s}"),
            Self::InvalidFormat(s) => write!(f, "invalid MDVA format: {s}"),
            Self::FrameCountMismatch { expected, actual } => {
                write!(f, "frame count mismatch: expected {expected}, got {actual}")
            }
            Self::FrameIndexMismatch { expected, actual } => {
                write!(f, "frame index mismatch: expected {expected}, got {actual}")
            }
            Self::CanvasSizeMismatch { frame_idx, expected, actual } => write!(
                f,
                "canvas size mismatch at frame {frame_idx}: expected {}x{} pt, got {}x{} pt",
                expected.0, expected.1, actual.0, actual.1
            ),
            Self::DisallowedRaster { frame_idx, source } => {
                write!(f, "visible raster ({source}) disallowed by VectorOnly policy at frame {frame_idx}")
            }
            Self::CoordinateOverflow { frame_idx, value } => {
                write!(f, "coordinate overflow/non-finite value {value} at frame {frame_idx}")
            }
            Self::BudgetExceeded(s) => write!(f, "MDVA resource budget exceeded: {s}"),
            Self::CrcMismatch { frame_idx, expected, actual } => {
                write!(f, "CRC-32 mismatch at frame {frame_idx}: expected 0x{expected:08x}, got 0x{actual:08x}")
            }
            Self::UnsupportedCapability(bits) => write!(f, "unsupported required MDVA capability bits: 0x{bits:08x}"),
        }
    }
}

impl std::error::Error for MdvaError {}

impl From<std::io::Error> for MdvaError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MdvaHeader {
    pub version: u16,
    pub flags: u16,
    pub req_caps: u32,
    pub width_pt: f32,
    pub height_pt: f32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub coord_mode: CoordMode,
    pub playback_mode: PlaybackMode,
    pub export_policy: ExportPolicy,
    pub coord_scale: f32,
    pub bg_rgba: [u8; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MdvaFooter {
    pub tables_offset: u64,
    pub index_offset: u64,
    pub frame_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameIndexEntry {
    pub block_offset: u64,
    pub comp_len: u32,
    pub raw_len: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StyleEntry {
    pub rgba: [u8; 4],
    pub width_pt: f32,
    pub miter_limit: f32,
    pub cap: u8,
    pub join: u8,
    pub flags: u8,
    pub dashes_pt: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RasterEntry {
    pub codec: u8,
    pub interpolate: bool,
    pub width_px: u32,
    pub height_px: u32,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecodedMdva {
    pub header: MdvaHeader,
    pub footer: MdvaFooter,
    pub styles: Vec<StyleEntry>,
    pub rasters: Vec<RasterEntry>,
    pub index: Vec<FrameIndexEntry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecodedFrame {
    pub frame_idx: u32,
    pub ops: Vec<DecodedOp>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DecodedOp {
    PushClip {
        fill_rule: DisplayFillRule,
        path: Vec<DisplayPathCmd>,
    },
    PopClip,
    PushGroup {
        opacity: u8,
    },
    PopGroup,
    /// One straight RGBA8 colour per indexed vertex.
    TriBatchGouraud {
        verts: Vec<[f64; 2]>,
        indices: Vec<[u16; 3]>,
        colors: Vec<[u8; 4]>,
    },
    /// One straight RGBA8 colour per face.
    TriBatchFlat {
        verts: Vec<[f64; 2]>,
        indices: Vec<[u16; 3]>,
        colors: Vec<[u8; 4]>,
    },
    /// Non-intersecting opaque contours sharing the triangle sample buffer.
    SolidRegion {
        rgba: [u8; 4],
        rings: Vec<Vec<[f64; 2]>>,
    },
    PathFill {
        fill_rule: DisplayFillRule,
        rgba: [u8; 4],
        path: Vec<DisplayPathCmd>,
    },
    PathStroke {
        style_id: u16,
        dash_offset_pt: f32,
        path: Vec<DisplayPathCmd>,
    },
    PolylineBatch {
        style_id: u16,
        dash_offset_pt: f32,
        lines: Vec<Vec<[f64; 2]>>,
    },
    DrawRaster {
        asset_id: u16,
        affine: [f32; 6],
        opacity: u8,
        clip_path: Option<Vec<DisplayPathCmd>>,
    },
}
