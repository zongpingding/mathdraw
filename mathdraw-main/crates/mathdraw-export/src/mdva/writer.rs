//! Streaming MDVA v1.1 binary writer with atomic file publishing and abort cleanup.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufWriter, Cursor, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use flate2::write::DeflateEncoder;
use flate2::Compression;
use image::{ImageFormat, RgbaImage};
use mathdraw_core::{ColorRgba, LineCap, LineJoin};

use crate::display_list::{
    lower_page_to_sink, DisplayFillRule, DisplayPathCmd, DisplayRaster, DisplaySink, DisplayStroke, DisplayTri,
    ResolvedPage,
};
use crate::mdva::types::*;
use crate::mdva::{color_to_rgba8, crc32_ieee, gcd_u32, quantize_coord_i32, zigzag_encode_i16, zigzag_encode_i32};

#[derive(Clone, PartialEq, Eq, Hash)]
struct StyleKey {
    rgba: [u8; 4],
    width_bits: u32,
    miter_bits: u32,
    cap: u8,
    join: u8,
    flags: u8,
    dash_bits: Vec<u32>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct RasterKey {
    width: u32,
    height: u32,
    interpolate: bool,
    rgb_len: usize,
    alpha_len: usize,
    crc_rgb: u32,
    crc_alpha: u32,
}

fn line_cap_u8(c: LineCap) -> u8 {
    match c {
        LineCap::Butt => 0,
        LineCap::Round => 1,
        LineCap::Square => 2,
    }
}

fn line_join_u8(j: LineJoin) -> u8 {
    match j {
        LineJoin::Miter => 0,
        LineJoin::Round => 1,
        LineJoin::Bevel => 2,
    }
}

fn write_f32_planes(out: &mut Vec<u8>, vals: &[f32]) {
    let n = vals.len();
    for shift in 0..4 {
        out.reserve(n);
        for &v in vals {
            out.push(v.to_le_bytes()[shift]);
        }
    }
}

fn write_u32_planes(out: &mut Vec<u8>, vals: &[u32]) {
    let n = vals.len();
    for shift in 0..4 {
        out.reserve(n);
        for &v in vals {
            out.push(v.to_le_bytes()[shift]);
        }
    }
}

fn write_u16_planes(out: &mut Vec<u8>, vals: &[u16]) {
    let n = vals.len();
    for shift in 0..2 {
        out.reserve(n);
        for &v in vals {
            out.push(v.to_le_bytes()[shift]);
        }
    }
}

fn check_finite_f32(v: f64, frame_idx: u32) -> Result<f32, MdvaError> {
    if !v.is_finite() || (v as f32).is_infinite() {
        return Err(MdvaError::CoordinateOverflow { frame_idx, value: v });
    }
    Ok(v as f32)
}

fn deflate(payload: &[u8]) -> Result<Vec<u8>, MdvaError> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(payload)?;
    Ok(encoder.finish()?)
}

fn deflate_best(payload: &[u8]) -> Result<Vec<u8>, MdvaError> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(payload)?;
    Ok(encoder.finish()?)
}

fn write_leb128_u32(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push(((v & 0x7f) as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn pack_cmds_2bit(out: &mut Vec<u8>, cmds: &[u8]) {
    let start = out.len();
    out.resize(start + cmds.len().div_ceil(4), 0);
    for (idx, &cmd) in cmds.iter().enumerate() {
        out[start + (idx >> 2)] |= (cmd & 3) << ((idx & 3) * 2);
    }
}

/// Streaming MDVA v1.1 encoder writing sequentially into any seekable writer `W`.
pub struct MdvaWriter<W: Write + Seek> {
    out: W,
    spec: MdvaSpec,
    fps_num: u32,
    fps_den: u32,
    locked_size: Option<(f32, f32)>,
    next_frame_idx: u32,
    index: Vec<FrameIndexEntry>,
    styles: Vec<StyleEntry>,
    style_map: HashMap<StyleKey, u16>,
    rasters: Vec<RasterEntry>,
    raster_map: HashMap<RasterKey, u16>,
    raster_sources: Vec<String>,
    warnings: Vec<String>,
    total_comp_bytes: u64,
    total_raw_bytes: u64,
    heaviest_idx: u32,
    heaviest_comp: u32,
    anchor: Vec<u8>,
    gop_buf: Vec<(u32, u32, Vec<u8>)>,
    required_caps: u32,
    finished: bool,
}

impl<W: Write + Seek> MdvaWriter<W> {
    /// Validate spec and create a streaming writer. Header bytes are reserved until frame 0 locks canvas size.
    pub fn new(mut out: W, spec: MdvaSpec) -> Result<Self, MdvaError> {
        if spec.expected_frames == 0 {
            return Err(MdvaError::InvalidSpec("expected_frames must be >= 1".into()));
        }
        if spec.fps_num == 0 || spec.fps_den == 0 {
            return Err(MdvaError::InvalidSpec("fps_num and fps_den must be > 0".into()));
        }
        let g = gcd_u32(spec.fps_num, spec.fps_den);
        let fps_num = spec.fps_num / g;
        let fps_den = spec.fps_den / g;
        if fps_den > MAX_FPS_DEN {
            return Err(MdvaError::InvalidSpec(format!("reduced fps_den {fps_den} exceeds limit {MAX_FPS_DEN}")));
        }
        if spec.coord_mode == CoordMode::I32PlanarDelta && (!spec.coord_scale.is_finite() || spec.coord_scale <= 0.0) {
            return Err(MdvaError::InvalidSpec("coord_scale must be finite and > 0 for I32PlanarDelta".into()));
        }
        // Reserve 40 bytes for header (written once frame 0 locks canvas dimensions).
        out.write_all(&[0u8; MDVA_HEADER_BYTES])?;
        Ok(Self {
            out,
            spec,
            fps_num,
            fps_den,
            locked_size: None,
            next_frame_idx: 0,
            index: Vec::new(),
            styles: Vec::new(),
            style_map: HashMap::new(),
            rasters: Vec::new(),
            raster_map: HashMap::new(),
            raster_sources: Vec::new(),
            warnings: Vec::new(),
            total_comp_bytes: 0,
            total_raw_bytes: 0,
            heaviest_idx: 0,
            heaviest_comp: 0,
            anchor: Vec::new(),
            gop_buf: Vec::new(),
            required_caps: 0,
            finished: false,
        })
    }

    /// Encode and stream one resolved page at `frame_idx`.
    pub fn push_frame(&mut self, frame_idx: u32, page: &ResolvedPage<'_>) -> Result<(), MdvaError> {
        if self.finished {
            return Err(MdvaError::InvalidFormat("writer already finished".into()));
        }
        if frame_idx != self.next_frame_idx {
            return Err(MdvaError::FrameIndexMismatch { expected: self.next_frame_idx, actual: frame_idx });
        }
        if frame_idx >= self.spec.expected_frames {
            return Err(MdvaError::FrameCountMismatch { expected: self.spec.expected_frames, actual: frame_idx + 1 });
        }
        if !page.width_pt.is_finite() || !page.height_pt.is_finite() || page.width_pt <= 0.0 || page.height_pt <= 0.0 {
            return Err(MdvaError::InvalidFormat(format!(
                "invalid page dimensions {}x{} at frame {frame_idx}",
                page.width_pt, page.height_pt
            )));
        }

        match self.locked_size {
            None => {
                self.locked_size = Some((page.width_pt, page.height_pt));
            }
            Some((ew, eh)) => {
                if (page.width_pt - ew).abs() > 0.0001 || (page.height_pt - eh).abs() > 0.0001 {
                    return Err(MdvaError::CanvasSizeMismatch {
                        frame_idx,
                        expected: (ew, eh),
                        actual: (page.width_pt, page.height_pt),
                    });
                }
            }
        }

        let mut raw_payload = Vec::with_capacity(8192);
        raw_payload.extend_from_slice(&0u32.to_le_bytes());
        let mut frame = FrameEncoder {
            writer: self,
            frame_idx,
            op_count: 0,
            raw_ops: raw_payload,
            stack_depth: 0,
            last_batch: None,
        };
        lower_page_to_sink(page, &mut frame)?;
        if frame.stack_depth != 0 {
            return Err(MdvaError::InvalidFormat(format!(
                "unclosed clip/group stack (depth {}) at end of frame {frame_idx}",
                frame.stack_depth
            )));
        }
        frame.raw_ops[..4].copy_from_slice(&frame.op_count.to_le_bytes());
        let raw_payload = frame.raw_ops;
        let raw_len = u32::try_from(raw_payload.len())
            .map_err(|_| MdvaError::BudgetExceeded("frame raw payload exceeds u32".into()))?;
        let crc = crc32_ieee(&raw_payload);

        if self.spec.compress_frames && self.spec.gop_size > 1 && self.spec.expected_frames > 1 {
            self.total_raw_bytes += u64::from(raw_len);
            self.gop_buf.push((frame_idx, crc, raw_payload));
            if self.gop_buf.len() >= self.spec.gop_size as usize {
                self.flush_gop()?;
            }
            self.next_frame_idx += 1;
            return Ok(());
        }

        let (block_id, compressed) = self.encode_frame(frame_idx, raw_payload)?;
        let comp_len = u32::try_from(compressed.len())
            .map_err(|_| MdvaError::BudgetExceeded("compressed frame payload exceeds u32".into()))?;
        let block_offset = self.out.stream_position()?;

        // The CRC covers the reconstructed frame, including its operation count.
        self.out.write_all(&block_id.to_le_bytes())?;
        self.out.write_all(&crc.to_le_bytes())?;
        self.out.write_all(&compressed)?;

        self.index.push(FrameIndexEntry { block_offset, comp_len, raw_len });
        self.total_comp_bytes += u64::from(comp_len);
        self.total_raw_bytes += u64::from(raw_len);
        if comp_len > self.heaviest_comp || frame_idx == 0 {
            self.heaviest_comp = comp_len;
            self.heaviest_idx = frame_idx;
        }
        self.next_frame_idx += 1;
        Ok(())
    }

    fn encode_frame(&mut self, index: u32, mut raw: Vec<u8>) -> Result<(u32, Vec<u8>), MdvaError> {
        if !self.spec.compress_frames {
            return Ok((index, raw));
        }
        let independent = deflate(&raw)?;
        if self.spec.expected_frames > FRAME_DELTA_BIT {
            return Ok((index, independent));
        }
        if index.is_multiple_of(ANCHOR_INTERVAL) {
            self.anchor = raw;
            return Ok((index, independent));
        }
        if self.anchor.len() == raw.len() {
            for (value, base) in raw.iter_mut().zip(&self.anchor) {
                *value = value.wrapping_sub(*base);
            }
            let delta = deflate(&raw)?;
            if delta.len() < independent.len() {
                self.required_caps |= CAP_FRAME_DELTA;
                return Ok((index | FRAME_DELTA_BIT, delta));
            }
        }
        Ok((index, independent))
    }

    fn flush_gop(&mut self) -> Result<(), MdvaError> {
        if self.gop_buf.is_empty() {
            return Ok(());
        }
        let first_idx = self.gop_buf[0].0;
        let count = self.gop_buf.len() as u32;
        let est: usize = self.gop_buf.iter().map(|(_, _, b)| 8 + b.len()).sum();
        let mut gop_raw = Vec::with_capacity(est);
        for (_, crc, raw) in &self.gop_buf {
            gop_raw.extend_from_slice(&(raw.len() as u32).to_le_bytes());
            gop_raw.extend_from_slice(&crc.to_le_bytes());
            gop_raw.extend_from_slice(raw);
        }
        let gop_raw_len = u32::try_from(gop_raw.len())
            .map_err(|_| MdvaError::BudgetExceeded("GOP raw payload exceeds u32".into()))?;
        let compressed = deflate_best(&gop_raw)?;
        let comp_len = u32::try_from(compressed.len())
            .map_err(|_| MdvaError::BudgetExceeded("compressed GOP payload exceeds u32".into()))?;
        let block_offset = self.out.stream_position()?;

        self.out.write_all(&first_idx.to_le_bytes())?;
        self.out.write_all(&count.to_le_bytes())?;
        self.out.write_all(&compressed)?;

        for _ in 0..count {
            self.index.push(FrameIndexEntry { block_offset, comp_len, raw_len: gop_raw_len });
        }
        self.required_caps |= CAP_GOP_DEFLATE;
        self.total_comp_bytes += u64::from(comp_len);
        let avg_comp = comp_len.div_ceil(count);
        if avg_comp > self.heaviest_comp || first_idx == 0 {
            self.heaviest_comp = avg_comp;
            self.heaviest_idx = first_idx;
        }
        self.gop_buf.clear();
        Ok(())
    }

    /// Finalize the MDVA stream: write Global Tables, Frame Index Table, Footer, and patch Header.
    pub fn finish(mut self) -> Result<(W, AnimReport), MdvaError> {
        if self.next_frame_idx != self.spec.expected_frames {
            return Err(MdvaError::FrameCountMismatch {
                expected: self.spec.expected_frames,
                actual: self.next_frame_idx,
            });
        }
        let (width_pt, height_pt) =
            self.locked_size.ok_or_else(|| MdvaError::InvalidFormat("cannot finish MDVA with 0 frames".into()))?;

        self.flush_gop()?;

        // 1. Write Global Tables (STYL + RAST tagged chunks)
        let tables_offset = self.out.stream_position()?;
        self.write_style_chunk()?;
        self.write_raster_chunk()?;

        // 2. Write Frame Index Table (N x 16 bytes)
        let index_offset = self.out.stream_position()?;
        for entry in &self.index {
            self.out.write_all(&entry.block_offset.to_le_bytes())?;
            self.out.write_all(&entry.comp_len.to_le_bytes())?;
            self.out.write_all(&entry.raw_len.to_le_bytes())?;
        }

        // 3. Write Footer (24 bytes)
        self.out.write_all(&tables_offset.to_le_bytes())?;
        self.out.write_all(&index_offset.to_le_bytes())?;
        self.out.write_all(&self.next_frame_idx.to_le_bytes())?;
        self.out.write_all(&MDVA_FOOTER_MAGIC)?;
        let total_file_bytes = self.out.stream_position()?;

        // 4. Patch Header at offset 0 (40 bytes)
        let flags = if self.spec.compress_frames { FLAG_COMPRESSED_DEFLATE_RAW } else { 0 };
        let coord_scale = match self.spec.coord_mode {
            CoordMode::F32Planar => 0.0f32,
            CoordMode::I32PlanarDelta => self.spec.coord_scale,
        };
        let bg_rgba = color_to_rgba8(self.spec.page_background);

        self.out.seek(SeekFrom::Start(0))?;
        self.out.write_all(&MDVA_MAGIC)?;
        self.out.write_all(&MDVA_WIRE_VERSION.to_le_bytes())?;
        self.out.write_all(&flags.to_le_bytes())?;
        self.out.write_all(&self.required_caps.to_le_bytes())?;
        self.out.write_all(&width_pt.to_le_bytes())?;
        self.out.write_all(&height_pt.to_le_bytes())?;
        self.out.write_all(&self.fps_num.to_le_bytes())?;
        self.out.write_all(&self.fps_den.to_le_bytes())?;
        self.out.write_all(&[
            self.spec.coord_mode as u8,
            self.spec.playback_mode as u8,
            self.spec.export_policy as u8,
            0u8,
        ])?;
        self.out.write_all(&coord_scale.to_le_bytes())?;
        self.out.write_all(&bg_rgba)?;
        self.out.flush()?;
        self.finished = true;

        if total_file_bytes > 10 * 1024 * 1024 {
            self.warnings.push(format!(
                "MDVA size ({:.2} MB) exceeds 10 MB; consider external .mdva delivery instead of single-file Base64 HTML",
                total_file_bytes as f64 / 1_000_000.0
            ));
        }

        let report = AnimReport {
            width_pt,
            height_pt,
            frame_count: self.next_frame_idx,
            fps_num: self.fps_num,
            fps_den: self.fps_den,
            coord_mode: self.spec.coord_mode,
            coord_scale,
            playback_mode: self.spec.playback_mode,
            export_policy: self.spec.export_policy,
            total_compressed_frame_bytes: self.total_comp_bytes,
            total_raw_frame_bytes: self.total_raw_bytes,
            total_file_bytes,
            heaviest_frame_idx: self.heaviest_idx,
            heaviest_frame_comp_bytes: self.heaviest_comp,
            unique_styles: self.styles.len() as u32,
            unique_rasters: self.rasters.len() as u32,
            raster_sources: self.raster_sources,
            warnings: self.warnings,
        };
        Ok((self.out, report))
    }

    fn write_style_chunk(&mut self) -> Result<(), MdvaError> {
        let mut body = Vec::new();
        body.extend_from_slice(&(self.styles.len() as u32).to_le_bytes());
        for st in &self.styles {
            body.extend_from_slice(&st.rgba);
            body.extend_from_slice(&st.width_pt.to_le_bytes());
            body.extend_from_slice(&st.miter_limit.to_le_bytes());
            body.push(st.cap);
            body.push(st.join);
            body.push(st.flags);
            body.push(st.dashes_pt.len() as u8);
            for &d in &st.dashes_pt {
                body.extend_from_slice(&d.to_le_bytes());
            }
        }
        self.write_tagged_chunk(CHUNK_STYL, CHUNK_FLAG_REQUIRED, &body)
    }

    fn write_raster_chunk(&mut self) -> Result<(), MdvaError> {
        let mut body = Vec::new();
        body.extend_from_slice(&(self.rasters.len() as u32).to_le_bytes());
        for r in &self.rasters {
            body.push(r.codec);
            body.push(u8::from(r.interpolate));
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&r.width_px.to_le_bytes());
            body.extend_from_slice(&r.height_px.to_le_bytes());
            body.extend_from_slice(&(r.bytes.len() as u32).to_le_bytes());
            body.extend_from_slice(&r.bytes);
        }
        self.write_tagged_chunk(CHUNK_RAST, CHUNK_FLAG_REQUIRED, &body)
    }

    fn write_tagged_chunk(&mut self, tag: [u8; 4], flags: u8, body: &[u8]) -> Result<(), MdvaError> {
        self.out.write_all(&tag)?;
        self.out.write_all(&[flags, 0, 0, 0])?;
        self.out.write_all(&(body.len() as u64).to_le_bytes())?;
        self.out.write_all(body)?;
        Ok(())
    }

    fn intern_style(&mut self, st: &DisplayStroke) -> Result<u16, MdvaError> {
        if st.dash_pt.len() > MAX_DASH_LEN {
            return Err(MdvaError::BudgetExceeded(format!(
                "stroke dash array length {} exceeds max {MAX_DASH_LEN}",
                st.dash_pt.len()
            )));
        }
        if !st.width_pt.is_finite() || st.width_pt < 0.0 || !st.miter_limit.is_finite() || st.miter_limit <= 0.0 {
            return Err(MdvaError::InvalidFormat("non-finite or negative stroke width/miter_limit".into()));
        }
        for &d in &st.dash_pt {
            if !d.is_finite() || d < 0.0 {
                return Err(MdvaError::InvalidFormat("non-finite or negative dash length".into()));
            }
        }
        let rgba = color_to_rgba8(st.color);
        let flags = if st.hairline { STYLE_FLAG_HAIRLINE } else { 0 };
        let cap = line_cap_u8(st.line_cap);
        let join = line_join_u8(st.line_join);
        let key = StyleKey {
            rgba,
            width_bits: st.width_pt.to_bits(),
            miter_bits: st.miter_limit.to_bits(),
            cap,
            join,
            flags,
            dash_bits: st.dash_pt.iter().map(|d| d.to_bits()).collect(),
        };
        if let Some(&id) = self.style_map.get(&key) {
            return Ok(id);
        }
        if self.styles.len() >= MAX_STYLES {
            return Err(MdvaError::BudgetExceeded(format!("unique style count exceeds max {MAX_STYLES}")));
        }
        let id = self.styles.len() as u16;
        self.styles.push(StyleEntry {
            rgba,
            width_pt: st.width_pt,
            miter_limit: st.miter_limit,
            cap,
            join,
            flags,
            dashes_pt: st.dash_pt.clone(),
        });
        self.style_map.insert(key, id);
        Ok(id)
    }

    fn intern_raster(&mut self, r: &DisplayRaster<'_>, frame_idx: u32) -> Result<u16, MdvaError> {
        if self.spec.export_policy == ExportPolicy::VectorOnly {
            return Err(MdvaError::DisallowedRaster { frame_idx, source: r.source_label });
        }
        let wr = r.raster;
        let key = RasterKey {
            width: wr.width,
            height: wr.height,
            interpolate: wr.interpolate,
            rgb_len: wr.rgb.len(),
            alpha_len: wr.alpha.len(),
            crc_rgb: crc32_ieee(&wr.rgb),
            crc_alpha: crc32_ieee(&wr.alpha),
        };
        if let Some(&id) = self.raster_map.get(&key) {
            return Ok(id);
        }
        if self.rasters.len() >= MAX_RASTERS {
            return Err(MdvaError::BudgetExceeded(format!("unique raster count exceeds max {MAX_RASTERS}")));
        }
        let rgba: Vec<u8> =
            wr.rgb.as_chunks::<3>().0.iter().zip(wr.alpha.iter()).flat_map(|(c, &a)| [c[0], c[1], c[2], a]).collect();
        let img = RgbaImage::from_raw(wr.width, wr.height, rgba)
            .ok_or_else(|| MdvaError::InvalidFormat("invalid raster buffer dimensions".into()))?;
        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .map_err(|e| MdvaError::InvalidFormat(format!("PNG encode error: {e}")))?;

        let id = self.rasters.len() as u16;
        self.rasters.push(RasterEntry {
            codec: 0, // PNG
            interpolate: wr.interpolate,
            width_px: wr.width,
            height_px: wr.height,
            bytes: png_bytes,
        });
        self.raster_map.insert(key, id);
        let desc = format!("frame {frame_idx}: {} ({}x{})", r.source_label, wr.width, wr.height);
        self.raster_sources.push(desc);
        Ok(id)
    }
}

struct FrameEncoder<'a, W: Write + Seek> {
    writer: &'a mut MdvaWriter<W>,
    frame_idx: u32,
    op_count: u32,
    raw_ops: Vec<u8>,
    stack_depth: usize,
    // The operation count prevents references across a clip, group or paint operation.
    last_batch: Option<(u32, Vec<[f64; 2]>)>,
}

impl<W: Write + Seek> FrameEncoder<'_, W> {
    fn position_key(&self, point: [f64; 2]) -> Result<[u32; 2], MdvaError> {
        let encode = |value| match self.writer.spec.coord_mode {
            CoordMode::F32Planar => check_finite_f32(value, self.frame_idx).map(f32::to_bits),
            CoordMode::I32PlanarDelta => {
                quantize_coord_i32(value, self.writer.spec.coord_scale, self.frame_idx).map(|v| v as u32)
            }
        };
        Ok([encode(point[0])?, encode(point[1])?])
    }

    fn indexed_lines(&mut self, lines: &[&Vec<[f64; 2]>]) -> Result<Option<Vec<u16>>, MdvaError> {
        let Some((op, vertices)) = self.last_batch.take() else { return Ok(None) };
        if op != self.op_count || lines.iter().any(|line| line.len() != 2) {
            return Ok(None);
        }
        let mut ids = HashMap::with_capacity(vertices.len());
        for (i, point) in vertices.into_iter().enumerate() {
            ids.insert(self.position_key(point)?, i as u16);
        }
        let mut encoded = Vec::with_capacity(2 * lines.len());
        let mut previous = 0;
        for &point in lines.iter().flat_map(|line| line.iter()) {
            let Some(&id) = ids.get(&self.position_key(point)?) else { return Ok(None) };
            encoded.push(zigzag_encode_i16(id.wrapping_sub(previous) as i16));
            previous = id;
        }
        Ok(Some(encoded))
    }

    fn encode_coord_stream_abs(&mut self, pts: &[[f64; 2]]) -> Result<(), MdvaError> {
        match self.writer.spec.coord_mode {
            CoordMode::F32Planar => {
                let mut xs = Vec::with_capacity(pts.len());
                let mut ys = Vec::with_capacity(pts.len());
                for &[x, y] in pts {
                    xs.push(check_finite_f32(x, self.frame_idx)?);
                    ys.push(check_finite_f32(y, self.frame_idx)?);
                }
                write_f32_planes(&mut self.raw_ops, &xs);
                write_f32_planes(&mut self.raw_ops, &ys);
            }
            CoordMode::I32PlanarDelta => {
                let scale = self.writer.spec.coord_scale;
                let mut dxs = Vec::with_capacity(pts.len());
                let mut dys = Vec::with_capacity(pts.len());
                let (mut px, mut py) = (0i32, 0i32);
                for &[x, y] in pts {
                    let qx = quantize_coord_i32(x, scale, self.frame_idx)?;
                    let qy = quantize_coord_i32(y, scale, self.frame_idx)?;
                    dxs.push(zigzag_encode_i32(qx - px));
                    dys.push(zigzag_encode_i32(qy - py));
                    px = qx;
                    py = qy;
                }
                write_u32_planes(&mut self.raw_ops, &dxs);
                write_u32_planes(&mut self.raw_ops, &dys);
            }
        }
        Ok(())
    }

    fn encode_compact_path_predictive(&mut self, path: &[DisplayPathCmd]) -> Result<(), MdvaError> {
        self.writer.required_caps |= CAP_PATH_PREDICTIVE;
        let scale = self.writer.spec.coord_scale;
        let mut cmds = Vec::with_capacity(path.len());
        let mut rx = Vec::with_capacity(path.len());
        let mut ry = Vec::with_capacity(path.len());
        let (mut cx, mut cy, mut sx, mut sy) = (0i32, 0i32, 0i32, 0i32);
        let (mut last_mx, mut last_my) = (0i32, 0i32);
        let (mut pdx, mut pdy) = (0i32, 0i32);
        for &c in path {
            match c {
                DisplayPathCmd::MoveTo(x, y) => {
                    let qx = quantize_coord_i32(x, scale, self.frame_idx)?;
                    let qy = quantize_coord_i32(y, scale, self.frame_idx)?;
                    cmds.push(PATH_CMD_MOVE_TO);
                    rx.push(zigzag_encode_i32(qx.wrapping_sub(last_mx)));
                    ry.push(zigzag_encode_i32(qy.wrapping_sub(last_my)));
                    last_mx = qx;
                    last_my = qy;
                    cx = qx;
                    cy = qy;
                    sx = qx;
                    sy = qy;
                    pdx = 0;
                    pdy = 0;
                }
                DisplayPathCmd::LineTo(x, y) => {
                    let qx = quantize_coord_i32(x, scale, self.frame_idx)?;
                    let qy = quantize_coord_i32(y, scale, self.frame_idx)?;
                    cmds.push(PATH_CMD_LINE_TO);
                    let dx = qx.wrapping_sub(cx);
                    let dy = qy.wrapping_sub(cy);
                    rx.push(zigzag_encode_i32(dx.wrapping_sub(pdx)));
                    ry.push(zigzag_encode_i32(dy.wrapping_sub(pdy)));
                    pdx = dx;
                    pdy = dy;
                    cx = qx;
                    cy = qy;
                }
                DisplayPathCmd::CubicTo(x1, y1, x2, y2, x, y) => {
                    let q1x = quantize_coord_i32(x1, scale, self.frame_idx)?;
                    let q1y = quantize_coord_i32(y1, scale, self.frame_idx)?;
                    let q2x = quantize_coord_i32(x2, scale, self.frame_idx)?;
                    let q2y = quantize_coord_i32(y2, scale, self.frame_idx)?;
                    let q3x = quantize_coord_i32(x, scale, self.frame_idx)?;
                    let q3y = quantize_coord_i32(y, scale, self.frame_idx)?;
                    cmds.push(PATH_CMD_CUBIC_TO);
                    let (c1x, c1y) = (q1x.wrapping_sub(cx), q1y.wrapping_sub(cy));
                    let (c2x, c2y) = (q2x.wrapping_sub(q1x), q2y.wrapping_sub(q1y));
                    let (c3x, c3y) = (q3x.wrapping_sub(q2x), q3y.wrapping_sub(q2y));
                    rx.push(zigzag_encode_i32(c1x.wrapping_sub(pdx)));
                    rx.push(zigzag_encode_i32(c2x.wrapping_sub(c1x)));
                    rx.push(zigzag_encode_i32(c3x.wrapping_sub(c2x)));
                    ry.push(zigzag_encode_i32(c1y.wrapping_sub(pdy)));
                    ry.push(zigzag_encode_i32(c2y.wrapping_sub(c1y)));
                    ry.push(zigzag_encode_i32(c3y.wrapping_sub(c2y)));
                    pdx = c3x;
                    pdy = c3y;
                    cx = q3x;
                    cy = q3y;
                }
                DisplayPathCmd::Close => {
                    cmds.push(PATH_CMD_CLOSE);
                    cx = sx;
                    cy = sy;
                    pdx = 0;
                    pdy = 0;
                }
            }
        }
        self.raw_ops.extend_from_slice(&(cmds.len() as u32).to_le_bytes());
        pack_cmds_2bit(&mut self.raw_ops, &cmds);
        self.raw_ops.extend_from_slice(&(rx.len() as u32).to_le_bytes());
        for v in rx {
            write_leb128_u32(&mut self.raw_ops, v);
        }
        for v in ry {
            write_leb128_u32(&mut self.raw_ops, v);
        }
        Ok(())
    }

    fn encode_compact_path_f32(&mut self, path: &[DisplayPathCmd]) -> Result<(), MdvaError> {
        let mut cmds = Vec::with_capacity(path.len());
        let mut xs = Vec::with_capacity(path.len());
        let mut ys = Vec::with_capacity(path.len());
        for &c in path {
            match c {
                DisplayPathCmd::MoveTo(x, y) => {
                    cmds.push(PATH_CMD_MOVE_TO);
                    xs.push(check_finite_f32(x, self.frame_idx)?);
                    ys.push(check_finite_f32(y, self.frame_idx)?);
                }
                DisplayPathCmd::LineTo(x, y) => {
                    cmds.push(PATH_CMD_LINE_TO);
                    xs.push(check_finite_f32(x, self.frame_idx)?);
                    ys.push(check_finite_f32(y, self.frame_idx)?);
                }
                DisplayPathCmd::CubicTo(x1, y1, x2, y2, x, y) => {
                    cmds.push(PATH_CMD_CUBIC_TO);
                    xs.push(check_finite_f32(x1, self.frame_idx)?);
                    ys.push(check_finite_f32(y1, self.frame_idx)?);
                    xs.push(check_finite_f32(x2, self.frame_idx)?);
                    ys.push(check_finite_f32(y2, self.frame_idx)?);
                    xs.push(check_finite_f32(x, self.frame_idx)?);
                    ys.push(check_finite_f32(y, self.frame_idx)?);
                }
                DisplayPathCmd::Close => cmds.push(PATH_CMD_CLOSE),
            }
        }
        self.raw_ops.extend_from_slice(&(cmds.len() as u32).to_le_bytes());
        self.raw_ops.extend_from_slice(&cmds);
        self.raw_ops.extend_from_slice(&(xs.len() as u32).to_le_bytes());
        write_f32_planes(&mut self.raw_ops, &xs);
        write_f32_planes(&mut self.raw_ops, &ys);
        Ok(())
    }

    fn encode_compact_path(&mut self, path: &[DisplayPathCmd]) -> Result<(), MdvaError> {
        if self.writer.spec.predictive_paths && self.writer.spec.coord_mode == CoordMode::I32PlanarDelta {
            return self.encode_compact_path_predictive(path);
        }
        if self.writer.spec.coord_mode == CoordMode::F32Planar {
            return self.encode_compact_path_f32(path);
        }
        let scale = self.writer.spec.coord_scale;
        let mut cmds = Vec::with_capacity(path.len());
        let mut dxs = Vec::with_capacity(path.len());
        let mut dys = Vec::with_capacity(path.len());
        let (mut cx, mut cy) = (0i32, 0i32);
        let (mut sx, mut sy) = (0i32, 0i32);
        for &c in path {
            match c {
                DisplayPathCmd::MoveTo(x, y) => {
                    let qx = quantize_coord_i32(x, scale, self.frame_idx)?;
                    let qy = quantize_coord_i32(y, scale, self.frame_idx)?;
                    cmds.push(PATH_CMD_MOVE_TO);
                    dxs.push(zigzag_encode_i32(qx));
                    dys.push(zigzag_encode_i32(qy));
                    cx = qx;
                    cy = qy;
                    sx = qx;
                    sy = qy;
                }
                DisplayPathCmd::LineTo(x, y) => {
                    let qx = quantize_coord_i32(x, scale, self.frame_idx)?;
                    let qy = quantize_coord_i32(y, scale, self.frame_idx)?;
                    cmds.push(PATH_CMD_LINE_TO);
                    dxs.push(zigzag_encode_i32(qx - cx));
                    dys.push(zigzag_encode_i32(qy - cy));
                    cx = qx;
                    cy = qy;
                }
                DisplayPathCmd::CubicTo(x1, y1, x2, y2, x, y) => {
                    let q1x = quantize_coord_i32(x1, scale, self.frame_idx)?;
                    let q1y = quantize_coord_i32(y1, scale, self.frame_idx)?;
                    let q2x = quantize_coord_i32(x2, scale, self.frame_idx)?;
                    let q2y = quantize_coord_i32(y2, scale, self.frame_idx)?;
                    let q3x = quantize_coord_i32(x, scale, self.frame_idx)?;
                    let q3y = quantize_coord_i32(y, scale, self.frame_idx)?;
                    cmds.push(PATH_CMD_CUBIC_TO);
                    dxs.push(zigzag_encode_i32(q1x - cx));
                    dys.push(zigzag_encode_i32(q1y - cy));
                    dxs.push(zigzag_encode_i32(q2x - cx));
                    dys.push(zigzag_encode_i32(q2y - cy));
                    dxs.push(zigzag_encode_i32(q3x - cx));
                    dys.push(zigzag_encode_i32(q3y - cy));
                    cx = q3x;
                    cy = q3y;
                }
                DisplayPathCmd::Close => {
                    cmds.push(PATH_CMD_CLOSE);
                    cx = sx;
                    cy = sy;
                }
            }
        }
        self.raw_ops.extend_from_slice(&(cmds.len() as u32).to_le_bytes());
        self.raw_ops.extend_from_slice(&cmds);
        self.raw_ops.extend_from_slice(&(dxs.len() as u32).to_le_bytes());
        write_u32_planes(&mut self.raw_ops, &dxs);
        write_u32_planes(&mut self.raw_ops, &dys);
        Ok(())
    }

    fn emit_tri_chunk(
        &mut self,
        gouraud: bool,
        verts: &[[f64; 2]],
        indices: &[[u16; 3]],
        colors: &[[u8; 4]],
    ) -> Result<(), MdvaError> {
        if indices.is_empty() {
            return Ok(());
        }
        self.op_count += 1;
        if gouraud {
            self.writer.required_caps |= CAP_GOURAUD;
            self.raw_ops.push(OP_TRI_BATCH_GOURAUD);
        } else {
            self.raw_ops.push(OP_TRI_BATCH_FLAT);
        }
        self.raw_ops.extend_from_slice(&(verts.len() as u16).to_le_bytes());
        self.encode_coord_stream_abs(verts)?;
        self.raw_ops.extend_from_slice(&(indices.len() as u32).to_le_bytes());

        // Flattened u16 triangle indices: bijective wrapping delta -> ZigZag u16 -> 2 byte planes
        let mut zz_idx = Vec::with_capacity(indices.len() * 3);
        let mut prev = 0u16;
        for &[i0, i1, i2] in indices {
            for cur in [i0, i1, i2] {
                let d = cur.wrapping_sub(prev) as i16;
                zz_idx.push(zigzag_encode_i16(d));
                prev = cur;
            }
        }
        write_u16_planes(&mut self.raw_ops, &zz_idx);

        // Separate RGBA8 color planes (R||G||B||A)
        let n = colors.len();
        for ch in 0..4 {
            self.raw_ops.reserve(n);
            for c in colors {
                self.raw_ops.push(c[ch]);
            }
        }
        Ok(())
    }
}

impl<W: Write + Seek> DisplaySink for FrameEncoder<'_, W> {
    type Error = MdvaError;

    fn push_clip(&mut self, rule: DisplayFillRule, path: &[DisplayPathCmd]) -> Result<(), Self::Error> {
        if self.stack_depth >= MAX_STACK_DEPTH {
            return Err(MdvaError::BudgetExceeded(format!("clip/group stack depth exceeds {MAX_STACK_DEPTH}")));
        }
        self.stack_depth += 1;
        self.op_count += 1;
        self.raw_ops.push(OP_PUSH_CLIP);
        self.raw_ops.push(rule as u8);
        self.encode_compact_path(path)
    }

    fn pop_clip(&mut self) -> Result<(), Self::Error> {
        if self.stack_depth == 0 {
            return Err(MdvaError::InvalidFormat("pop_clip underflow".into()));
        }
        self.stack_depth -= 1;
        self.op_count += 1;
        self.raw_ops.push(OP_POP_CLIP);
        Ok(())
    }

    fn push_group(&mut self, opacity: f32) -> Result<(), Self::Error> {
        if self.stack_depth >= MAX_STACK_DEPTH {
            return Err(MdvaError::BudgetExceeded(format!("clip/group stack depth exceeds {MAX_STACK_DEPTH}")));
        }
        self.stack_depth += 1;
        self.op_count += 1;
        let op_u8 = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.raw_ops.push(OP_PUSH_GROUP);
        self.raw_ops.push(op_u8);
        Ok(())
    }

    fn pop_group(&mut self) -> Result<(), Self::Error> {
        if self.stack_depth == 0 {
            return Err(MdvaError::InvalidFormat("pop_group underflow".into()));
        }
        self.stack_depth -= 1;
        self.op_count += 1;
        self.raw_ops.push(OP_POP_GROUP);
        Ok(())
    }

    fn tri_batch(&mut self, tris: &[DisplayTri]) -> Result<(), Self::Error> {
        if tris.is_empty() {
            return Ok(());
        }
        // Keep discontinuous normals/colours distinct at coincident positions.
        let gouraud = tris.iter().any(|tri| {
            let [a, b, c] = tri.colors.map(color_to_rgba8);
            a != b || b != c
        });
        // Split chunks above 65,535 vertices
        // strictly in draw order without closing any enclosing clip or transparency group.
        let mut verts: Vec<[f64; 2]> = Vec::new();
        let mut vmap: HashMap<([u32; 2], [u8; 4]), u16> = HashMap::new();
        let mut indices: Vec<[u16; 3]> = Vec::new();
        let mut colors: Vec<[u8; 4]> = Vec::new();

        for tri in tris {
            let mut keys = [([0u32; 2], [0; 4]); 3];
            for (k, &point) in tri.p.iter().enumerate() {
                keys[k].1 = if gouraud { color_to_rgba8(tri.colors[k]) } else { [0; 4] };
                keys[k].0 = self.position_key(point)?;
            }
            let new_needed = keys.iter().filter(|k| !vmap.contains_key(k)).count();
            if verts.len() + new_needed > MAX_TRI_BATCH_VERTS {
                self.emit_tri_chunk(gouraud, &verts, &indices, &colors)?;
                verts.clear();
                vmap.clear();
                indices.clear();
                colors.clear();
            }
            let mut tri_idx = [0u16; 3];
            for k in 0..3 {
                tri_idx[k] = *vmap.entry(keys[k]).or_insert_with(|| {
                    let id = verts.len() as u16;
                    verts.push(tri.p[k]);
                    if gouraud {
                        colors.push(keys[k].1);
                    }
                    id
                });
            }
            indices.push(tri_idx);
            if !gouraud {
                colors.push(color_to_rgba8(tri.colors[0]));
            }
        }

        self.emit_tri_chunk(gouraud, &verts, &indices, &colors)?;
        self.last_batch = Some((self.op_count, verts));
        Ok(())
    }

    fn path_fill(
        &mut self,
        rule: DisplayFillRule,
        color: ColorRgba,
        path: &[DisplayPathCmd],
    ) -> Result<(), Self::Error> {
        if path.is_empty() {
            return Ok(());
        }
        self.op_count += 1;
        self.raw_ops.push(OP_PATH_FILL);
        self.raw_ops.push(rule as u8);
        self.raw_ops.extend_from_slice(&color_to_rgba8(color));
        self.encode_compact_path(path)
    }

    fn path_stroke(
        &mut self,
        style: &DisplayStroke,
        dash_offset_pt: f32,
        path: &[DisplayPathCmd],
    ) -> Result<(), Self::Error> {
        if path.is_empty() {
            return Ok(());
        }
        if !dash_offset_pt.is_finite() {
            return Err(MdvaError::InvalidFormat("non-finite dash_offset_pt".into()));
        }
        let style_id = self.writer.intern_style(style)?;
        self.op_count += 1;
        self.raw_ops.push(OP_PATH_STROKE);
        self.raw_ops.extend_from_slice(&style_id.to_le_bytes());
        self.raw_ops.extend_from_slice(&dash_offset_pt.to_le_bytes());
        self.encode_compact_path(path)
    }

    fn polyline_batch(
        &mut self,
        style: &DisplayStroke,
        dash_offset_pt: f32,
        lines: &[Vec<[f64; 2]>],
    ) -> Result<(), Self::Error> {
        let non_empty: Vec<&Vec<[f64; 2]>> = lines.iter().filter(|l| l.len() >= 2).collect();
        if non_empty.is_empty() {
            return Ok(());
        }
        if !dash_offset_pt.is_finite() {
            return Err(MdvaError::InvalidFormat("non-finite dash_offset_pt".into()));
        }
        let style_id = self.writer.intern_style(style)?;
        let indices = self.indexed_lines(&non_empty)?;
        self.op_count += 1;
        self.raw_ops.push(if indices.is_some() { OP_INDEXED_LINES } else { OP_POLYLINE_BATCH });
        self.raw_ops.extend_from_slice(&style_id.to_le_bytes());
        self.raw_ops.extend_from_slice(&dash_offset_pt.to_le_bytes());
        self.raw_ops.extend_from_slice(&(non_empty.len() as u32).to_le_bytes());
        if let Some(indices) = indices {
            self.writer.required_caps |= CAP_INDEXED_LINES;
            write_u16_planes(&mut self.raw_ops, &indices);
            return Ok(());
        }
        let mut total_pts = 0usize;
        for line in &non_empty {
            let cnt = u16::try_from(line.len())
                .map_err(|_| MdvaError::BudgetExceeded("polyline point count exceeds u16".into()))?;
            self.raw_ops.extend_from_slice(&cnt.to_le_bytes());
            total_pts += line.len();
        }
        encode_polyline_coords(
            &mut self.raw_ops,
            &non_empty,
            total_pts,
            self.writer.spec.coord_mode,
            self.writer.spec.coord_scale,
            self.frame_idx,
        )?;
        Ok(())
    }

    fn draw_raster(&mut self, raster: DisplayRaster<'_>) -> Result<(), Self::Error> {
        for &v in &raster.affine {
            if !v.is_finite() {
                return Err(MdvaError::InvalidFormat("non-finite raster affine transform".into()));
            }
        }
        let asset_id = self.writer.intern_raster(&raster, self.frame_idx)?;
        self.op_count += 1;
        self.raw_ops.push(OP_DRAW_RASTER);
        self.raw_ops.extend_from_slice(&asset_id.to_le_bytes());
        for &v in &raster.affine {
            self.raw_ops.extend_from_slice(&v.to_le_bytes());
        }
        let op_u8 = (raster.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.raw_ops.push(op_u8);
        match &raster.clip_path {
            Some(cp) if !cp.is_empty() => {
                self.raw_ops.push(1);
                self.encode_compact_path(cp)?;
            }
            _ => {
                self.raw_ops.push(0);
            }
        }
        Ok(())
    }
}

/// Atomic file-backed MDVA writer that writes to a same-directory temp file and only
/// publishes via `fs::rename` on `finish()`. Dropping or calling `abort()` removes the
/// temp file without ever touching any pre-existing target file.
pub struct MdvaFileWriter {
    target_path: PathBuf,
    temp_path: PathBuf,
    inner: Option<MdvaWriter<BufWriter<File>>>,
}

impl MdvaFileWriter {
    pub fn create(target_path: impl AsRef<Path>, spec: MdvaSpec) -> Result<Self, MdvaError> {
        let target_path = target_path.as_ref().to_path_buf();
        if let Some(parent) = target_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        use std::sync::atomic::{AtomicU64, Ordering};
        static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
        let pid = std::process::id();
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let file_name = target_path.file_name().and_then(|n| n.to_str()).unwrap_or("anim.mdva");
        let temp_path = target_path.with_file_name(format!(".{file_name}.{pid}.{seq}.mdva.tmp"));
        let file = File::create(&temp_path)?;
        let inner = MdvaWriter::new(BufWriter::new(file), spec)?;
        Ok(Self { target_path, temp_path, inner: Some(inner) })
    }

    pub fn push_frame(&mut self, frame_idx: u32, page: &ResolvedPage<'_>) -> Result<(), MdvaError> {
        let inner =
            self.inner.as_mut().ok_or_else(|| MdvaError::InvalidFormat("MdvaFileWriter already closed".into()))?;
        inner.push_frame(frame_idx, page)
    }

    pub fn finish(mut self) -> Result<AnimReport, MdvaError> {
        let inner =
            self.inner.take().ok_or_else(|| MdvaError::InvalidFormat("MdvaFileWriter already closed".into()))?;
        let (mut bw, report) = inner.finish()?;
        bw.flush()?;
        let file = bw.into_inner().map_err(|e| MdvaError::Io(e.into_error()))?;
        file.sync_all()?;
        drop(file);
        fs::rename(&self.temp_path, &self.target_path)?;
        Ok(report)
    }

    pub fn abort(mut self) {
        self.inner = None;
        let _ = fs::remove_file(&self.temp_path);
    }
}

impl Drop for MdvaFileWriter {
    fn drop(&mut self) {
        if self.inner.take().is_some() {
            let _ = fs::remove_file(&self.temp_path);
        }
    }
}

fn encode_polyline_coords(
    out: &mut Vec<u8>,
    non_empty: &[&Vec<[f64; 2]>],
    total_pts: usize,
    coord_mode: CoordMode,
    scale: f32,
    frame_idx: u32,
) -> Result<(), MdvaError> {
    match coord_mode {
        CoordMode::F32Planar => encode_polyline_f32(out, non_empty, total_pts, frame_idx),
        CoordMode::I32PlanarDelta => encode_polyline_i32_delta(out, non_empty, total_pts, scale, frame_idx),
    }
}

fn encode_polyline_f32(
    out: &mut Vec<u8>,
    non_empty: &[&Vec<[f64; 2]>],
    total_pts: usize,
    frame_idx: u32,
) -> Result<(), MdvaError> {
    let mut xs = Vec::with_capacity(total_pts);
    let mut ys = Vec::with_capacity(total_pts);
    for line in non_empty {
        for &[x, y] in *line {
            xs.push(check_finite_f32(x, frame_idx)?);
            ys.push(check_finite_f32(y, frame_idx)?);
        }
    }
    write_f32_planes(out, &xs);
    write_f32_planes(out, &ys);
    Ok(())
}

fn encode_polyline_i32_delta(
    out: &mut Vec<u8>,
    non_empty: &[&Vec<[f64; 2]>],
    total_pts: usize,
    scale: f32,
    frame_idx: u32,
) -> Result<(), MdvaError> {
    let mut dxs = Vec::with_capacity(total_pts);
    let mut dys = Vec::with_capacity(total_pts);
    for line in non_empty {
        let (mut px, mut py) = (0i32, 0i32);
        for (idx, &[x, y]) in line.iter().enumerate() {
            let qx = quantize_coord_i32(x, scale, frame_idx)?;
            let qy = quantize_coord_i32(y, scale, frame_idx)?;
            let (dx, dy) = if idx == 0 { (qx, qy) } else { (qx - px, qy - py) };
            dxs.push(zigzag_encode_i32(dx));
            dys.push(zigzag_encode_i32(dy));
            px = qx;
            py = qy;
        }
    }
    write_u32_planes(out, &dxs);
    write_u32_planes(out, &dys);
    Ok(())
}
