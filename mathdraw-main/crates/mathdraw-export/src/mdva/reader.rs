//! Independent strict MDVA v1.1 reader/decoder with O(1) random access and full security budgets.

use std::cell::RefCell;
use std::io::Read;

use flate2::read::DeflateDecoder;

use crate::display_list::{DisplayFillRule, DisplayPathCmd};
use crate::mdva::types::*;
use crate::mdva::{crc32_ieee, zigzag_decode_u16, zigzag_decode_u32};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StackKind {
    Clip,
    Group,
}

struct ByteCursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> ByteCursor<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], MdvaError> {
        let end = self.pos.checked_add(n).ok_or_else(|| MdvaError::InvalidFormat("cursor offset overflow".into()))?;
        if end > self.buf.len() {
            return Err(MdvaError::InvalidFormat(format!(
                "unexpected EOF: needed {n} bytes at offset {}, len {}",
                self.pos,
                self.buf.len()
            )));
        }
        let slice = &self.buf[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, MdvaError> {
        Ok(self.read_bytes(1)?[0])
    }

    fn read_u16(&mut self) -> Result<u16, MdvaError> {
        let b = self.read_bytes(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn read_u32(&mut self) -> Result<u32, MdvaError> {
        let b = self.read_bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_u64(&mut self) -> Result<u64, MdvaError> {
        let b = self.read_bytes(8)?;
        Ok(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }

    fn read_f32(&mut self) -> Result<f32, MdvaError> {
        let v = f32::from_bits(self.read_u32()?);
        if !v.is_finite() {
            return Err(MdvaError::InvalidFormat(format!("non-finite f32 value: {v}")));
        }
        Ok(v)
    }

    fn read_f32_planes(&mut self, count: usize) -> Result<Vec<f32>, MdvaError> {
        let byte_len =
            count.checked_mul(4).ok_or_else(|| MdvaError::BudgetExceeded("f32 plane byte count overflow".into()))?;
        let raw = self.read_bytes(byte_len)?;
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let v = f32::from_le_bytes([raw[i], raw[count + i], raw[2 * count + i], raw[3 * count + i]]);
            if !v.is_finite() {
                return Err(MdvaError::InvalidFormat(format!("non-finite f32 coordinate: {v}")));
            }
            out.push(v);
        }
        Ok(out)
    }

    fn read_u32_planes(&mut self, count: usize) -> Result<Vec<u32>, MdvaError> {
        let byte_len =
            count.checked_mul(4).ok_or_else(|| MdvaError::BudgetExceeded("u32 plane byte count overflow".into()))?;
        let raw = self.read_bytes(byte_len)?;
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let v = u32::from_le_bytes([raw[i], raw[count + i], raw[2 * count + i], raw[3 * count + i]]);
            out.push(v);
        }
        Ok(out)
    }

    fn read_leb128_u32(&mut self) -> Result<u32, MdvaError> {
        let mut out = 0u32;
        let mut shift = 0u32;
        loop {
            let b = self.read_u8()?;
            out |= u32::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Ok(out);
            }
            shift += 7;
            if shift >= 35 {
                return Err(MdvaError::InvalidFormat("LEB128 u32 overflow".into()));
            }
        }
    }

    fn read_u16_planes(&mut self, count: usize) -> Result<Vec<u16>, MdvaError> {
        let byte_len =
            count.checked_mul(2).ok_or_else(|| MdvaError::BudgetExceeded("u16 plane byte count overflow".into()))?;
        let raw = self.read_bytes(byte_len)?;
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let v = u16::from_le_bytes([raw[i], raw[count + i]]);
            out.push(v);
        }
        Ok(out)
    }
}

fn fill_rule_from_u8(v: u8) -> Result<DisplayFillRule, MdvaError> {
    match v {
        0 => Ok(DisplayFillRule::NonZero),
        1 => Ok(DisplayFillRule::EvenOdd),
        _ => Err(MdvaError::InvalidFormat(format!("invalid fill_rule: {v}"))),
    }
}

/// Independent strict MDVA v1.1 reader holding a borrowed byte buffer and parsed directory.
struct CachedGop {
    block_offset: u64,
    first_frame: u32,
    frames: Vec<Vec<u8>>,
}

pub struct MdvaReader<'a> {
    data: &'a [u8],
    limits: MdvaLimits,
    meta: DecodedMdva,
    gop_cache: RefCell<Option<CachedGop>>,
}

impl<'a> MdvaReader<'a> {
    /// Parse and validate header, footer, tagged global tables, and frame index table.
    pub fn open(data: &'a [u8], limits: MdvaLimits) -> Result<Self, MdvaError> {
        if data.len() < MDVA_HEADER_BYTES + MDVA_FOOTER_BYTES {
            return Err(MdvaError::InvalidFormat(format!("file too small ({} bytes)", data.len())));
        }
        let header = Self::parse_header(&data[..MDVA_HEADER_BYTES])?;
        let footer_start = data.len() - MDVA_FOOTER_BYTES;
        let footer = Self::parse_footer(data, footer_start)?;
        if header.req_caps & CAP_FRAME_DELTA != 0
            && (footer.frame_count > FRAME_DELTA_BIT || header.flags & FLAG_COMPRESSED_DEFLATE_RAW == 0)
        {
            return Err(MdvaError::InvalidFormat("invalid frame delta stream".into()));
        }
        let tables_slice = &data[footer.tables_offset as usize..footer.index_offset as usize];
        let (styles, rasters) = Self::parse_global_tables(tables_slice, &limits)?;
        let index_slice = &data[footer.index_offset as usize..footer_start];
        let index = Self::parse_frame_index(index_slice, &footer, &limits)?;
        if header.req_caps & CAP_GOP_DEFLATE != 0
            && (header.flags & FLAG_COMPRESSED_DEFLATE_RAW == 0 || header.req_caps & CAP_FRAME_DELTA != 0)
        {
            return Err(MdvaError::InvalidFormat("invalid GOP deflate stream".into()));
        }
        let meta = DecodedMdva { header, footer, styles, rasters, index };
        Ok(Self { data, limits, meta, gop_cache: RefCell::new(None) })
    }

    fn parse_header(slice: &[u8]) -> Result<MdvaHeader, MdvaError> {
        let mut hc = ByteCursor::new(slice);
        if hc.read_bytes(4)? != MDVA_MAGIC {
            return Err(MdvaError::InvalidFormat("invalid MDVA header magic".into()));
        }
        let version = hc.read_u16()?;
        if version != MDVA_WIRE_VERSION {
            return Err(MdvaError::InvalidFormat(format!("unsupported MDVA version: {version}")));
        }
        let flags = hc.read_u16()?;
        if (flags & !FLAG_COMPRESSED_DEFLATE_RAW) != 0 {
            return Err(MdvaError::InvalidFormat(format!("unknown MDVA header flags: 0x{flags:04x}")));
        }
        let req_caps = hc.read_u32()?;
        if req_caps & !SUPPORTED_CAPS != 0 {
            return Err(MdvaError::UnsupportedCapability(req_caps));
        }
        let width_pt = hc.read_f32()?;
        let height_pt = hc.read_f32()?;
        if width_pt <= 0.0 || height_pt <= 0.0 {
            return Err(MdvaError::InvalidFormat(format!("invalid canvas dimensions {width_pt}x{height_pt}")));
        }
        let fps_num = hc.read_u32()?;
        let fps_den = hc.read_u32()?;
        if fps_num == 0 || fps_den == 0 || fps_den > MAX_FPS_DEN {
            return Err(MdvaError::InvalidFormat(format!("invalid fps {fps_num}/{fps_den}")));
        }
        let coord_mode = CoordMode::from_u8(hc.read_u8()?)?;
        let playback_mode = PlaybackMode::from_u8(hc.read_u8()?)?;
        let export_policy = ExportPolicy::from_u8(hc.read_u8()?)?;
        let reserved = hc.read_u8()?;
        if reserved != 0 {
            return Err(MdvaError::InvalidFormat(format!("non-zero header reserved byte: {reserved}")));
        }
        let coord_scale = hc.read_f32()?;
        if coord_mode == CoordMode::I32PlanarDelta && coord_scale <= 0.0 {
            return Err(MdvaError::InvalidFormat(format!("invalid coord_scale {coord_scale} for I32PlanarDelta")));
        }
        let bg = hc.read_bytes(4)?;
        Ok(MdvaHeader {
            version,
            flags,
            req_caps,
            width_pt,
            height_pt,
            fps_num,
            fps_den,
            coord_mode,
            playback_mode,
            export_policy,
            coord_scale,
            bg_rgba: [bg[0], bg[1], bg[2], bg[3]],
        })
    }

    fn parse_footer(data: &[u8], footer_start: usize) -> Result<MdvaFooter, MdvaError> {
        let mut fc = ByteCursor::new(&data[footer_start..]);
        let tables_offset = fc.read_u64()?;
        let index_offset = fc.read_u64()?;
        let frame_count = fc.read_u32()?;
        if fc.read_bytes(4)? != MDVA_FOOTER_MAGIC {
            return Err(MdvaError::InvalidFormat("invalid MDVA footer magic".into()));
        }
        if frame_count == 0 {
            return Err(MdvaError::InvalidFormat("frame_count must be >= 1".into()));
        }
        let file_len = data.len() as u64;
        if tables_offset < MDVA_HEADER_BYTES as u64
            || index_offset < tables_offset
            || index_offset > footer_start as u64
        {
            return Err(MdvaError::InvalidFormat("invalid footer table/index offsets".into()));
        }
        let expected_index_bytes = u64::from(frame_count)
            .checked_mul(MDVA_FRAME_INDEX_ENTRY_BYTES as u64)
            .ok_or_else(|| MdvaError::BudgetExceeded("frame index size overflow".into()))?;
        if index_offset
            .checked_add(expected_index_bytes)
            .ok_or_else(|| MdvaError::InvalidFormat("index end overflow".into()))?
            != footer_start as u64
        {
            return Err(MdvaError::InvalidFormat(format!(
                "frame index table size mismatch (file_len={file_len}, index_offset={index_offset}, frames={frame_count})"
            )));
        }
        Ok(MdvaFooter { tables_offset, index_offset, frame_count })
    }

    fn parse_global_tables(
        slice: &[u8],
        limits: &MdvaLimits,
    ) -> Result<(Vec<StyleEntry>, Vec<RasterEntry>), MdvaError> {
        let mut styles: Option<Vec<StyleEntry>> = None;
        let mut rasters: Option<Vec<RasterEntry>> = None;
        let mut tc = ByteCursor::new(slice);
        while tc.remaining() > 0 {
            if tc.remaining() < MDVA_CHUNK_HEADER_BYTES {
                return Err(MdvaError::InvalidFormat("truncated global chunk header".into()));
            }
            let tag_slice = tc.read_bytes(4)?;
            let tag = [tag_slice[0], tag_slice[1], tag_slice[2], tag_slice[3]];
            let chunk_flags = tc.read_u8()?;
            let _reserved = tc.read_bytes(3)?;
            let body_len = tc.read_u64()?;
            let body_len_usize = usize::try_from(body_len)
                .map_err(|_| MdvaError::BudgetExceeded("chunk body_len exceeds usize".into()))?;
            let body = tc.read_bytes(body_len_usize)?;
            Self::dispatch_global_chunk(tag, chunk_flags, body, limits, &mut styles, &mut rasters)?;
        }
        let styles = styles.ok_or_else(|| MdvaError::InvalidFormat("missing required STYL chunk".into()))?;
        let rasters = rasters.ok_or_else(|| MdvaError::InvalidFormat("missing required RAST chunk".into()))?;
        Ok((styles, rasters))
    }

    fn dispatch_global_chunk(
        tag: [u8; 4],
        chunk_flags: u8,
        body: &[u8],
        limits: &MdvaLimits,
        styles: &mut Option<Vec<StyleEntry>>,
        rasters: &mut Option<Vec<RasterEntry>>,
    ) -> Result<(), MdvaError> {
        match tag {
            CHUNK_STYL => {
                if styles.is_some() {
                    return Err(MdvaError::InvalidFormat("duplicate STYL chunk".into()));
                }
                *styles = Some(Self::parse_styles(body, limits)?);
            }
            CHUNK_RAST => {
                if rasters.is_some() {
                    return Err(MdvaError::InvalidFormat("duplicate RAST chunk".into()));
                }
                *rasters = Some(Self::parse_rasters(body, limits)?);
            }
            _ => {
                if (chunk_flags & CHUNK_FLAG_REQUIRED) != 0 {
                    return Err(MdvaError::InvalidFormat(format!(
                        "unknown required global chunk: {:?}",
                        String::from_utf8_lossy(&tag)
                    )));
                }
            }
        }
        Ok(())
    }

    fn parse_frame_index(
        slice: &[u8],
        footer: &MdvaFooter,
        limits: &MdvaLimits,
    ) -> Result<Vec<FrameIndexEntry>, MdvaError> {
        let mut ic = ByteCursor::new(slice);
        let mut index = Vec::with_capacity(footer.frame_count as usize);
        for i in 0..footer.frame_count {
            let block_offset = ic.read_u64()?;
            let comp_len = ic.read_u32()?;
            let raw_len = ic.read_u32()?;
            if block_offset < MDVA_HEADER_BYTES as u64 {
                return Err(MdvaError::InvalidFormat(format!("frame {i} block_offset inside header")));
            }
            let block_end = block_offset
                .checked_add(MDVA_FRAME_BLOCK_HEADER_BYTES as u64)
                .and_then(|v| v.checked_add(u64::from(comp_len)))
                .ok_or_else(|| MdvaError::InvalidFormat(format!("frame {i} block offset overflow")))?;
            if block_end > footer.tables_offset {
                return Err(MdvaError::InvalidFormat(format!("frame {i} block extends past tables_offset")));
            }
            if raw_len as usize > limits.max_frame_raw_bytes {
                return Err(MdvaError::BudgetExceeded(format!(
                    "frame {i} raw_len ({raw_len}) exceeds max_frame_raw_bytes ({})",
                    limits.max_frame_raw_bytes
                )));
            }
            index.push(FrameIndexEntry { block_offset, comp_len, raw_len });
        }
        Ok(index)
    }

    pub fn metadata(&self) -> &DecodedMdva {
        &self.meta
    }

    /// Decode a single frame by index in O(1) seek time, validating CRC-32, budgets, and stack balance.
    pub fn decode_frame(&self, frame_idx: u32) -> Result<DecodedFrame, MdvaError> {
        let raw_payload = self.decompress_frame_payload(frame_idx)?;
        let mut c = ByteCursor::new(&raw_payload);
        let op_count = c.read_u32()? as usize;
        let mut ops = Vec::with_capacity(op_count.min(4096));
        let mut stack: Vec<StackKind> = Vec::new();
        for _ in 0..op_count {
            ops.push(self.decode_op(&mut c, &mut stack, ops.last())?);
        }
        if !stack.is_empty() {
            return Err(MdvaError::InvalidFormat(format!(
                "unclosed clip/group stack ({} entries remaining) at end of frame {frame_idx}",
                stack.len()
            )));
        }
        if c.remaining() != 0 {
            return Err(MdvaError::InvalidFormat(format!(
                "{} trailing unparsed bytes in frame {frame_idx}",
                c.remaining()
            )));
        }
        Ok(DecodedFrame { frame_idx, ops })
    }

    fn decompress_gop_frame(&self, frame_idx: u32, entry: &FrameIndexEntry) -> Result<Vec<u8>, MdvaError> {
        if let Some(ref cached) = *self.gop_cache.borrow() {
            if cached.block_offset == entry.block_offset {
                let slot = frame_idx.checked_sub(cached.first_frame).and_then(|s| cached.frames.get(s as usize));
                if let Some(raw) = slot {
                    return Ok(raw.clone());
                }
            }
        }
        let blk_start = entry.block_offset as usize;
        let payload_start = blk_start + MDVA_FRAME_BLOCK_HEADER_BYTES;
        let payload_end = payload_start + entry.comp_len as usize;
        let mut bh = ByteCursor::new(&self.data[blk_start..payload_start]);
        let first_frame = bh.read_u32()?;
        let gop_count = bh.read_u32()?;
        if gop_count == 0 || frame_idx < first_frame || frame_idx >= first_frame.saturating_add(gop_count) {
            return Err(MdvaError::FrameIndexMismatch { expected: frame_idx, actual: first_frame });
        }
        let expected_raw = entry.raw_len as usize;
        let cap = expected_raw.min(self.limits.max_frame_raw_bytes);
        let mut decoder = DeflateDecoder::new(&self.data[payload_start..payload_end]).take(cap as u64 + 1);
        let mut gop_raw = Vec::with_capacity(cap.min(1024 * 1024));
        decoder.read_to_end(&mut gop_raw)?;
        if gop_raw.len() != expected_raw {
            return Err(MdvaError::InvalidFormat(format!(
                "GOP decompressed size {} != index raw_len {expected_raw}",
                gop_raw.len()
            )));
        }
        let mut gc = ByteCursor::new(&gop_raw);
        let mut frames = Vec::with_capacity(gop_count as usize);
        for i in 0..gop_count {
            let f_len = gc.read_u32()? as usize;
            let f_crc = gc.read_u32()?;
            let f_bytes = gc.read_bytes(f_len)?;
            let crc_actual = crc32_ieee(f_bytes);
            if crc_actual != f_crc {
                return Err(MdvaError::CrcMismatch { frame_idx: first_frame + i, expected: f_crc, actual: crc_actual });
            }
            frames.push(f_bytes.to_vec());
        }
        if gc.remaining() != 0 {
            return Err(MdvaError::InvalidFormat("trailing bytes in GOP block".into()));
        }
        let out = frames[(frame_idx - first_frame) as usize].clone();
        *self.gop_cache.borrow_mut() = Some(CachedGop { block_offset: entry.block_offset, first_frame, frames });
        Ok(out)
    }

    fn decompress_frame_payload(&self, frame_idx: u32) -> Result<Vec<u8>, MdvaError> {
        let entry = self.meta.index.get(frame_idx as usize).ok_or_else(|| {
            MdvaError::InvalidFormat(format!(
                "frame_idx {frame_idx} out of range (frame_count={})",
                self.meta.footer.frame_count
            ))
        })?;
        if self.meta.header.req_caps & CAP_GOP_DEFLATE != 0 {
            return self.decompress_gop_frame(frame_idx, entry);
        }
        let blk_start = entry.block_offset as usize;
        let payload_start = blk_start + MDVA_FRAME_BLOCK_HEADER_BYTES;
        let payload_end = payload_start + entry.comp_len as usize;

        let mut bh = ByteCursor::new(&self.data[blk_start..payload_start]);
        let hdr_frame_idx = bh.read_u32()?;
        let crc_expected = bh.read_u32()?;
        let delta = self.meta.header.req_caps & CAP_FRAME_DELTA != 0 && hdr_frame_idx & FRAME_DELTA_BIT != 0;
        let actual = if delta { hdr_frame_idx & !FRAME_DELTA_BIT } else { hdr_frame_idx };
        if actual != frame_idx {
            return Err(MdvaError::FrameIndexMismatch { expected: frame_idx, actual });
        }

        let comp_slice = &self.data[payload_start..payload_end];
        let mut raw_payload = if (self.meta.header.flags & FLAG_COMPRESSED_DEFLATE_RAW) != 0 {
            let expected_raw = entry.raw_len as usize;
            let cap = expected_raw.min(self.limits.max_frame_raw_bytes);
            let mut decoder = DeflateDecoder::new(comp_slice).take(cap as u64 + 1);
            let mut out = Vec::with_capacity(cap.min(1024 * 1024));
            decoder.read_to_end(&mut out)?;
            if out.len() > self.limits.max_frame_raw_bytes {
                return Err(MdvaError::BudgetExceeded(format!(
                    "decompressed frame {frame_idx} exceeds max_frame_raw_bytes ({})",
                    self.limits.max_frame_raw_bytes
                )));
            }
            if out.len() != expected_raw {
                return Err(MdvaError::InvalidFormat(format!(
                    "frame {frame_idx} decompressed size {} != index raw_len {expected_raw}",
                    out.len()
                )));
            }
            out
        } else {
            if entry.comp_len != entry.raw_len {
                return Err(MdvaError::InvalidFormat(format!(
                    "uncompressed frame {frame_idx} comp_len {} != raw_len {}",
                    entry.comp_len, entry.raw_len
                )));
            }
            comp_slice.to_vec()
        };

        if delta {
            let anchor_idx = frame_idx - frame_idx % ANCHOR_INTERVAL;
            if anchor_idx == frame_idx || self.meta.index[anchor_idx as usize].raw_len != entry.raw_len {
                return Err(MdvaError::InvalidFormat("invalid MDVA delta reference".into()));
            }
            // The group head cannot itself be a delta, bounding recursion at one hop.
            let anchor = self.decompress_frame_payload(anchor_idx)?;
            for (byte, base) in raw_payload.iter_mut().zip(anchor) {
                *byte = byte.wrapping_add(base);
            }
        }
        let crc_actual = crc32_ieee(&raw_payload);
        if crc_actual != crc_expected {
            return Err(MdvaError::CrcMismatch { frame_idx, expected: crc_expected, actual: crc_actual });
        }
        Ok(raw_payload)
    }

    fn decode_op(
        &self,
        c: &mut ByteCursor<'_>,
        stack: &mut Vec<StackKind>,
        previous: Option<&DecodedOp>,
    ) -> Result<DecodedOp, MdvaError> {
        let opcode = c.read_u8()?;
        match opcode {
            OP_PUSH_CLIP => self.decode_push_clip(c, stack),
            OP_POP_CLIP => Self::decode_pop_stack(stack, StackKind::Clip, DecodedOp::PopClip, "POP_CLIP"),
            OP_PUSH_GROUP => self.decode_push_group(c, stack),
            OP_POP_GROUP => Self::decode_pop_stack(stack, StackKind::Group, DecodedOp::PopGroup, "POP_GROUP"),
            OP_TRI_BATCH_FLAT => self.decode_tri_batch(c, false),
            OP_TRI_BATCH_GOURAUD if self.meta.header.req_caps & CAP_GOURAUD != 0 => self.decode_tri_batch(c, true),
            OP_PATH_FILL => self.decode_path_fill(c),
            OP_PATH_STROKE => self.decode_path_stroke(c),
            OP_POLYLINE_BATCH => self.decode_polyline_batch(c, None),
            OP_INDEXED_LINES if self.meta.header.req_caps & CAP_INDEXED_LINES != 0 => {
                let verts = match previous {
                    Some(DecodedOp::TriBatchFlat { verts, .. } | DecodedOp::TriBatchGouraud { verts, .. }) => verts,
                    _ => return Err(MdvaError::InvalidFormat("indexed lines must follow a triangle batch".into())),
                };
                self.decode_polyline_batch(c, Some(verts))
            }
            OP_DRAW_RASTER => self.decode_draw_raster(c),
            _ => Err(MdvaError::InvalidFormat(format!("unknown frame opcode: 0x{opcode:02x}"))),
        }
    }

    fn decode_push_clip(&self, c: &mut ByteCursor<'_>, stack: &mut Vec<StackKind>) -> Result<DecodedOp, MdvaError> {
        if stack.len() >= self.limits.max_stack_depth {
            return Err(MdvaError::BudgetExceeded(format!(
                "clip/group stack depth exceeds {}",
                self.limits.max_stack_depth
            )));
        }
        let fill_rule = fill_rule_from_u8(c.read_u8()?)?;
        let path = self.decode_compact_path(c)?;
        stack.push(StackKind::Clip);
        Ok(DecodedOp::PushClip { fill_rule, path })
    }

    fn decode_push_group(&self, c: &mut ByteCursor<'_>, stack: &mut Vec<StackKind>) -> Result<DecodedOp, MdvaError> {
        if stack.len() >= self.limits.max_stack_depth {
            return Err(MdvaError::BudgetExceeded(format!(
                "clip/group stack depth exceeds {}",
                self.limits.max_stack_depth
            )));
        }
        let opacity = c.read_u8()?;
        stack.push(StackKind::Group);
        Ok(DecodedOp::PushGroup { opacity })
    }

    fn decode_pop_stack(
        stack: &mut Vec<StackKind>,
        expected: StackKind,
        op: DecodedOp,
        name: &str,
    ) -> Result<DecodedOp, MdvaError> {
        match stack.pop() {
            Some(k) if k == expected => Ok(op),
            Some(_) => Err(MdvaError::InvalidFormat(format!("mismatched {name} on stack frame"))),
            None => Err(MdvaError::InvalidFormat(format!("{name} on empty stack"))),
        }
    }

    fn decode_tri_batch(&self, c: &mut ByteCursor<'_>, gouraud: bool) -> Result<DecodedOp, MdvaError> {
        let v_cnt = c.read_u16()? as usize;
        let verts = self.decode_coord_stream_abs(c, v_cnt)?;
        let t_cnt = c.read_u32()? as usize;
        let indices = Self::decode_indices::<3>(c, v_cnt, t_cnt)?;
        let count = if gouraud { v_cnt } else { t_cnt };
        let color_bytes = c.read_bytes(
            count.checked_mul(4).ok_or_else(|| MdvaError::BudgetExceeded("triangle color count overflow".into()))?,
        )?;
        let mut colors = Vec::with_capacity(count);
        for i in 0..count {
            colors.push([
                color_bytes[i],
                color_bytes[count + i],
                color_bytes[2 * count + i],
                color_bytes[3 * count + i],
            ]);
        }
        if gouraud {
            return Ok(DecodedOp::TriBatchGouraud { verts, indices, colors });
        }
        Ok(DecodedOp::TriBatchFlat { verts, indices, colors })
    }

    fn decode_indices<const N: usize>(
        c: &mut ByteCursor<'_>,
        v_cnt: usize,
        count: usize,
    ) -> Result<Vec<[u16; N]>, MdvaError> {
        let total =
            count.checked_mul(N).ok_or_else(|| MdvaError::BudgetExceeded("vertex index count overflow".into()))?;
        let zz_idx = c.read_u16_planes(total)?;
        let mut indices = Vec::with_capacity(count);
        let mut prev = 0u16;
        for group in zz_idx.as_chunks::<N>().0 {
            let mut decoded = [0u16; N];
            for (k, &zz) in group.iter().enumerate() {
                let d = zigzag_decode_u16(zz) as u16;
                let cur = prev.wrapping_add(d);
                if usize::from(cur) >= v_cnt {
                    return Err(MdvaError::InvalidFormat(format!("vertex index {cur} >= v_cnt {v_cnt}")));
                }
                decoded[k] = cur;
                prev = cur;
            }
            indices.push(decoded);
        }
        Ok(indices)
    }

    fn decode_path_fill(&self, c: &mut ByteCursor<'_>) -> Result<DecodedOp, MdvaError> {
        let fill_rule = fill_rule_from_u8(c.read_u8()?)?;
        let col = c.read_bytes(4)?;
        let path = self.decode_compact_path(c)?;
        Ok(DecodedOp::PathFill { fill_rule, rgba: [col[0], col[1], col[2], col[3]], path })
    }

    fn decode_path_stroke(&self, c: &mut ByteCursor<'_>) -> Result<DecodedOp, MdvaError> {
        let style_id = c.read_u16()?;
        if usize::from(style_id) >= self.meta.styles.len() {
            return Err(MdvaError::InvalidFormat(format!(
                "style_id {style_id} out of range ({})",
                self.meta.styles.len()
            )));
        }
        let dash_offset_pt = c.read_f32()?;
        let path = self.decode_compact_path(c)?;
        Ok(DecodedOp::PathStroke { style_id, dash_offset_pt, path })
    }

    fn decode_polyline_batch(
        &self,
        c: &mut ByteCursor<'_>,
        vertices: Option<&[[f64; 2]]>,
    ) -> Result<DecodedOp, MdvaError> {
        let style_id = c.read_u16()?;
        if usize::from(style_id) >= self.meta.styles.len() {
            return Err(MdvaError::InvalidFormat(format!(
                "style_id {style_id} out of range ({})",
                self.meta.styles.len()
            )));
        }
        let dash_offset_pt = c.read_f32()?;
        let line_cnt = c.read_u32()? as usize;
        if let Some(verts) = vertices {
            let indices = Self::decode_indices::<2>(c, verts.len(), line_cnt)?;
            let lines = indices.into_iter().map(|[a, b]| vec![verts[a as usize], verts[b as usize]]).collect();
            return Ok(DecodedOp::PolylineBatch { style_id, dash_offset_pt, lines });
        }
        let mut counts = Vec::with_capacity(line_cnt.min(4096));
        let mut total_pts = 0usize;
        for _ in 0..line_cnt {
            let n = c.read_u16()? as usize;
            if n < 2 {
                return Err(MdvaError::InvalidFormat(format!("polyline with {n} < 2 points")));
            }
            total_pts = total_pts
                .checked_add(n)
                .ok_or_else(|| MdvaError::BudgetExceeded("polyline point count overflow".into()))?;
            counts.push(n);
        }
        let lines = match self.meta.header.coord_mode {
            CoordMode::F32Planar => self.decode_polylines_f32(c, &counts, total_pts)?,
            CoordMode::I32PlanarDelta => self.decode_polylines_i32_delta(c, &counts, total_pts)?,
        };
        Ok(DecodedOp::PolylineBatch { style_id, dash_offset_pt, lines })
    }

    fn decode_polylines_f32(
        &self,
        c: &mut ByteCursor<'_>,
        counts: &[usize],
        total_pts: usize,
    ) -> Result<Vec<Vec<[f64; 2]>>, MdvaError> {
        let xs = c.read_f32_planes(total_pts)?;
        let ys = c.read_f32_planes(total_pts)?;
        let mut out = Vec::with_capacity(counts.len());
        let mut cursor = 0usize;
        for &n in counts {
            let mut pts = Vec::with_capacity(n);
            for _ in 0..n {
                pts.push([f64::from(xs[cursor]), f64::from(ys[cursor])]);
                cursor += 1;
            }
            out.push(pts);
        }
        Ok(out)
    }

    fn decode_polylines_i32_delta(
        &self,
        c: &mut ByteCursor<'_>,
        counts: &[usize],
        total_pts: usize,
    ) -> Result<Vec<Vec<[f64; 2]>>, MdvaError> {
        let inv = 1.0 / f64::from(self.meta.header.coord_scale);
        let dxs = c.read_u32_planes(total_pts)?;
        let dys = c.read_u32_planes(total_pts)?;
        let mut out = Vec::with_capacity(counts.len());
        let mut cursor = 0usize;
        for &n in counts {
            let mut pts = Vec::with_capacity(n);
            let (mut px, mut py) = (0i64, 0i64);
            for j in 0..n {
                let dx = i64::from(zigzag_decode_u32(dxs[cursor]));
                let dy = i64::from(zigzag_decode_u32(dys[cursor]));
                if j == 0 {
                    px = dx;
                    py = dy;
                } else {
                    px += dx;
                    py += dy;
                }
                pts.push([px as f64 * inv, py as f64 * inv]);
                cursor += 1;
            }
            out.push(pts);
        }
        Ok(out)
    }

    fn decode_draw_raster(&self, c: &mut ByteCursor<'_>) -> Result<DecodedOp, MdvaError> {
        let asset_id = c.read_u16()?;
        if usize::from(asset_id) >= self.meta.rasters.len() {
            return Err(MdvaError::InvalidFormat(format!(
                "raster asset_id {asset_id} out of range ({})",
                self.meta.rasters.len()
            )));
        }
        let affine = [c.read_f32()?, c.read_f32()?, c.read_f32()?, c.read_f32()?, c.read_f32()?, c.read_f32()?];
        let opacity = c.read_u8()?;
        let has_clip = c.read_u8()?;
        let clip_path = match has_clip {
            0 => None,
            1 => Some(self.decode_compact_path(c)?),
            _ => return Err(MdvaError::InvalidFormat(format!("invalid raster has_clip: {has_clip}"))),
        };
        Ok(DecodedOp::DrawRaster { asset_id, affine, opacity, clip_path })
    }

    fn decode_coord_stream_abs(&self, c: &mut ByteCursor<'_>, count: usize) -> Result<Vec<[f64; 2]>, MdvaError> {
        match self.meta.header.coord_mode {
            CoordMode::F32Planar => {
                let xs = c.read_f32_planes(count)?;
                let ys = c.read_f32_planes(count)?;
                Ok(xs.into_iter().zip(ys).map(|(x, y)| [f64::from(x), f64::from(y)]).collect())
            }
            CoordMode::I32PlanarDelta => {
                let inv = 1.0 / f64::from(self.meta.header.coord_scale);
                let dxs = c.read_u32_planes(count)?;
                let dys = c.read_u32_planes(count)?;
                let mut out = Vec::with_capacity(count);
                let (mut px, mut py) = (0i64, 0i64);
                for i in 0..count {
                    px += i64::from(zigzag_decode_u32(dxs[i]));
                    py += i64::from(zigzag_decode_u32(dys[i]));
                    out.push([px as f64 * inv, py as f64 * inv]);
                }
                Ok(out)
            }
        }
    }

    fn decode_path_predictive(&self, c: &mut ByteCursor<'_>) -> Result<Vec<DisplayPathCmd>, MdvaError> {
        let cmd_cnt = c.read_u32()? as usize;
        let packed = c.read_bytes(cmd_cnt.div_ceil(4))?;
        let mut cmds = Vec::with_capacity(cmd_cnt);
        let mut expected_pts = 0usize;
        for i in 0..cmd_cnt {
            let cmd = (packed[i >> 2] >> ((i & 3) * 2)) & 3;
            cmds.push(cmd);
            let add = match cmd {
                PATH_CMD_MOVE_TO | PATH_CMD_LINE_TO => 1,
                PATH_CMD_CUBIC_TO => 3,
                PATH_CMD_CLOSE => 0,
                _ => unreachable!(),
            };
            expected_pts = expected_pts
                .checked_add(add)
                .ok_or_else(|| MdvaError::BudgetExceeded("path point count overflow".into()))?;
        }
        let pt_cnt = c.read_u32()? as usize;
        if expected_pts != pt_cnt {
            return Err(MdvaError::InvalidFormat(format!(
                "CompactPath pt_cnt ({pt_cnt}) does not match commands ({expected_pts})"
            )));
        }
        let mut rx = Vec::with_capacity(pt_cnt);
        let mut ry = Vec::with_capacity(pt_cnt);
        for _ in 0..pt_cnt {
            rx.push(zigzag_decode_u32(c.read_leb128_u32()?));
        }
        for _ in 0..pt_cnt {
            ry.push(zigzag_decode_u32(c.read_leb128_u32()?));
        }
        let inv = 1.0 / f64::from(self.meta.header.coord_scale);
        let mut out = Vec::with_capacity(cmd_cnt);
        let (mut cx, mut cy, mut sx, mut sy) = (0i32, 0i32, 0i32, 0i32);
        let (mut last_mx, mut last_my) = (0i32, 0i32);
        let (mut pdx, mut pdy) = (0i32, 0i32);
        let mut p = 0usize;
        for cmd in cmds {
            match cmd {
                PATH_CMD_MOVE_TO => {
                    let qx = last_mx.wrapping_add(rx[p]);
                    let qy = last_my.wrapping_add(ry[p]);
                    last_mx = qx;
                    last_my = qy;
                    cx = qx;
                    cy = qy;
                    sx = qx;
                    sy = qy;
                    pdx = 0;
                    pdy = 0;
                    out.push(DisplayPathCmd::MoveTo(f64::from(qx) * inv, f64::from(qy) * inv));
                    p += 1;
                }
                PATH_CMD_LINE_TO => {
                    let dx = pdx.wrapping_add(rx[p]);
                    let dy = pdy.wrapping_add(ry[p]);
                    pdx = dx;
                    pdy = dy;
                    cx = cx.wrapping_add(dx);
                    cy = cy.wrapping_add(dy);
                    out.push(DisplayPathCmd::LineTo(f64::from(cx) * inv, f64::from(cy) * inv));
                    p += 1;
                }
                PATH_CMD_CUBIC_TO => {
                    let (c1x, c1y) = (pdx.wrapping_add(rx[p]), pdy.wrapping_add(ry[p]));
                    let (c2x, c2y) = (c1x.wrapping_add(rx[p + 1]), c1y.wrapping_add(ry[p + 1]));
                    let (c3x, c3y) = (c2x.wrapping_add(rx[p + 2]), c2y.wrapping_add(ry[p + 2]));
                    let (q1x, q1y) = (cx.wrapping_add(c1x), cy.wrapping_add(c1y));
                    let (q2x, q2y) = (q1x.wrapping_add(c2x), q1y.wrapping_add(c2y));
                    let (q3x, q3y) = (q2x.wrapping_add(c3x), q2y.wrapping_add(c3y));
                    cx = q3x;
                    cy = q3y;
                    pdx = c3x;
                    pdy = c3y;
                    out.push(DisplayPathCmd::CubicTo(
                        f64::from(q1x) * inv,
                        f64::from(q1y) * inv,
                        f64::from(q2x) * inv,
                        f64::from(q2y) * inv,
                        f64::from(q3x) * inv,
                        f64::from(q3y) * inv,
                    ));
                    p += 3;
                }
                PATH_CMD_CLOSE => {
                    cx = sx;
                    cy = sy;
                    pdx = 0;
                    pdy = 0;
                    out.push(DisplayPathCmd::Close);
                }
                _ => unreachable!(),
            }
        }
        Ok(out)
    }

    fn decode_compact_path(&self, c: &mut ByteCursor<'_>) -> Result<Vec<DisplayPathCmd>, MdvaError> {
        if self.meta.header.req_caps & CAP_PATH_PREDICTIVE != 0
            && self.meta.header.coord_mode == CoordMode::I32PlanarDelta
        {
            return self.decode_path_predictive(c);
        }
        let cmd_cnt = c.read_u32()? as usize;
        let cmds = c.read_bytes(cmd_cnt)?;
        let pt_cnt = c.read_u32()? as usize;
        let mut expected_pts = 0usize;
        for &cmd in cmds {
            let add = match cmd {
                PATH_CMD_MOVE_TO | PATH_CMD_LINE_TO => 1,
                PATH_CMD_CUBIC_TO => 3,
                PATH_CMD_CLOSE => 0,
                _ => return Err(MdvaError::InvalidFormat(format!("invalid path command: {cmd}"))),
            };
            expected_pts = expected_pts
                .checked_add(add)
                .ok_or_else(|| MdvaError::BudgetExceeded("path point count overflow".into()))?;
        }
        if expected_pts != pt_cnt {
            return Err(MdvaError::InvalidFormat(format!(
                "CompactPath pt_cnt ({pt_cnt}) does not match commands ({expected_pts})"
            )));
        }
        match self.meta.header.coord_mode {
            CoordMode::F32Planar => self.decode_path_f32(c, cmds, pt_cnt),
            CoordMode::I32PlanarDelta => self.decode_path_i32_delta(c, cmds, pt_cnt),
        }
    }

    fn decode_path_f32(
        &self,
        c: &mut ByteCursor<'_>,
        cmds: &[u8],
        pt_cnt: usize,
    ) -> Result<Vec<DisplayPathCmd>, MdvaError> {
        let xs = c.read_f32_planes(pt_cnt)?;
        let ys = c.read_f32_planes(pt_cnt)?;
        let mut out = Vec::with_capacity(cmds.len());
        let mut p = 0usize;
        for &cmd in cmds {
            match cmd {
                PATH_CMD_MOVE_TO => {
                    out.push(DisplayPathCmd::MoveTo(f64::from(xs[p]), f64::from(ys[p])));
                    p += 1;
                }
                PATH_CMD_LINE_TO => {
                    out.push(DisplayPathCmd::LineTo(f64::from(xs[p]), f64::from(ys[p])));
                    p += 1;
                }
                PATH_CMD_CUBIC_TO => {
                    out.push(DisplayPathCmd::CubicTo(
                        f64::from(xs[p]),
                        f64::from(ys[p]),
                        f64::from(xs[p + 1]),
                        f64::from(ys[p + 1]),
                        f64::from(xs[p + 2]),
                        f64::from(ys[p + 2]),
                    ));
                    p += 3;
                }
                PATH_CMD_CLOSE => out.push(DisplayPathCmd::Close),
                _ => unreachable!(),
            }
        }
        Ok(out)
    }

    fn decode_path_i32_delta(
        &self,
        c: &mut ByteCursor<'_>,
        cmds: &[u8],
        pt_cnt: usize,
    ) -> Result<Vec<DisplayPathCmd>, MdvaError> {
        let inv = 1.0 / f64::from(self.meta.header.coord_scale);
        let dxs = c.read_u32_planes(pt_cnt)?;
        let dys = c.read_u32_planes(pt_cnt)?;
        let mut out = Vec::with_capacity(cmds.len());
        let mut p = 0usize;
        let (mut cx, mut cy) = (0i64, 0i64);
        let (mut sx, mut sy) = (0i64, 0i64);
        for &cmd in cmds {
            match cmd {
                PATH_CMD_MOVE_TO => {
                    cx = i64::from(zigzag_decode_u32(dxs[p]));
                    cy = i64::from(zigzag_decode_u32(dys[p]));
                    sx = cx;
                    sy = cy;
                    out.push(DisplayPathCmd::MoveTo(cx as f64 * inv, cy as f64 * inv));
                    p += 1;
                }
                PATH_CMD_LINE_TO => {
                    cx += i64::from(zigzag_decode_u32(dxs[p]));
                    cy += i64::from(zigzag_decode_u32(dys[p]));
                    out.push(DisplayPathCmd::LineTo(cx as f64 * inv, cy as f64 * inv));
                    p += 1;
                }
                PATH_CMD_CUBIC_TO => {
                    let x1 = cx + i64::from(zigzag_decode_u32(dxs[p]));
                    let y1 = cy + i64::from(zigzag_decode_u32(dys[p]));
                    let x2 = cx + i64::from(zigzag_decode_u32(dxs[p + 1]));
                    let y2 = cy + i64::from(zigzag_decode_u32(dys[p + 1]));
                    let x3 = cx + i64::from(zigzag_decode_u32(dxs[p + 2]));
                    let y3 = cy + i64::from(zigzag_decode_u32(dys[p + 2]));
                    cx = x3;
                    cy = y3;
                    out.push(DisplayPathCmd::CubicTo(
                        x1 as f64 * inv,
                        y1 as f64 * inv,
                        x2 as f64 * inv,
                        y2 as f64 * inv,
                        x3 as f64 * inv,
                        y3 as f64 * inv,
                    ));
                    p += 3;
                }
                PATH_CMD_CLOSE => {
                    cx = sx;
                    cy = sy;
                    out.push(DisplayPathCmd::Close);
                }
                _ => unreachable!(),
            }
        }
        Ok(out)
    }

    fn parse_styles(body: &[u8], limits: &MdvaLimits) -> Result<Vec<StyleEntry>, MdvaError> {
        let mut c = ByteCursor::new(body);
        let count = c.read_u32()? as usize;
        if count > limits.max_styles {
            return Err(MdvaError::BudgetExceeded(format!("STYL count {count} exceeds limit {}", limits.max_styles)));
        }
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            let col = c.read_bytes(4)?;
            let rgba = [col[0], col[1], col[2], col[3]];
            let width_pt = c.read_f32()?;
            let miter_limit = c.read_f32()?;
            if width_pt < 0.0 || miter_limit <= 0.0 {
                return Err(MdvaError::InvalidFormat("invalid style width_pt or miter_limit".into()));
            }
            let cap = c.read_u8()?;
            let join = c.read_u8()?;
            let flags = c.read_u8()?;
            if cap > 2 || join > 2 || (flags & !STYLE_FLAG_HAIRLINE) != 0 {
                return Err(MdvaError::InvalidFormat("invalid style cap/join/flags".into()));
            }
            let dash_len = c.read_u8()? as usize;
            if dash_len > MAX_DASH_LEN {
                return Err(MdvaError::BudgetExceeded(format!("dash_len {dash_len} exceeds {MAX_DASH_LEN}")));
            }
            let mut dashes_pt = Vec::with_capacity(dash_len);
            for _ in 0..dash_len {
                let d = c.read_f32()?;
                if d < 0.0 {
                    return Err(MdvaError::InvalidFormat("negative dash length".into()));
                }
                dashes_pt.push(d);
            }
            out.push(StyleEntry { rgba, width_pt, miter_limit, cap, join, flags, dashes_pt });
        }
        if c.remaining() != 0 {
            return Err(MdvaError::InvalidFormat(format!("{} trailing bytes in STYL chunk", c.remaining())));
        }
        Ok(out)
    }

    fn parse_rasters(body: &[u8], limits: &MdvaLimits) -> Result<Vec<RasterEntry>, MdvaError> {
        let mut c = ByteCursor::new(body);
        let count = c.read_u32()? as usize;
        if count > limits.max_rasters {
            return Err(MdvaError::BudgetExceeded(format!("RAST count {count} exceeds limit {}", limits.max_rasters)));
        }
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            let codec = c.read_u8()?;
            let interp_raw = c.read_u8()?;
            let _reserved = c.read_u16()?;
            if codec != 0 || interp_raw > 1 {
                return Err(MdvaError::InvalidFormat(format!("invalid raster codec={codec} interp={interp_raw}")));
            }
            let width_px = c.read_u32()?;
            let height_px = c.read_u32()?;
            let pixels = u64::from(width_px) * u64::from(height_px);
            if width_px == 0 || height_px == 0 || pixels > limits.max_raster_pixels {
                return Err(MdvaError::BudgetExceeded(format!(
                    "raster dimensions {width_px}x{height_px} exceed limit {}",
                    limits.max_raster_pixels
                )));
            }
            let data_len = c.read_u32()? as usize;
            let bytes = c.read_bytes(data_len)?.to_vec();
            out.push(RasterEntry { codec, interpolate: interp_raw == 1, width_px, height_px, bytes });
        }
        if c.remaining() != 0 {
            return Err(MdvaError::InvalidFormat(format!("{} trailing bytes in RAST chunk", c.remaining())));
        }
        Ok(out)
    }
}
