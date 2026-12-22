// Candidate encodings replace byte ranges of one already validated baseline frame.
// Resources and style IDs are interned exactly once, before any trial compression.
mod planes;

use super::*;
use std::ops::Range;

pub(super) struct Encoded {
    pub block_id: u32,
    pub bytes: Vec<u8>,
    pub raw_len: u32,
    pub crc: u32,
    pub caps: u32,
}

impl Encoded {
    fn encode(index: u32, raw: &[u8], caps: u32, compress: bool, anchor: &[u8]) -> Result<Self, MdvaError> {
        let raw_len =
            u32::try_from(raw.len()).map_err(|_| MdvaError::BudgetExceeded("frame raw payload exceeds u32".into()))?;
        let mut bytes = if compress { deflate(raw)? } else { raw.to_vec() };
        let mut block_id = index;
        let mut caps = caps;
        if compress && anchor.len() == raw.len() {
            let diff: Vec<_> = raw.iter().zip(anchor).map(|(v, base)| v.wrapping_sub(*base)).collect();
            let delta = deflate(&diff)?;
            if delta.len() < bytes.len() {
                bytes = delta;
                block_id |= FRAME_DELTA_BIT;
                caps |= CAP_FRAME_DELTA;
            }
        }
        Ok(Self { block_id, bytes, raw_len, crc: crc32_ieee(raw), caps })
    }
}

struct Replacement {
    range: Range<usize>,
    bytes: Vec<u8>,
    option: u32,
    caps: u32,
    extra: u32,
}

pub(super) struct Candidates {
    pub enabled: bool,
    edits: Vec<Replacement>,
    original: Vec<(usize, u32)>,
    pub(super) planes: planes::Planes,
}

impl Candidates {
    pub fn new(enabled: bool) -> Self {
        Self { enabled, edits: Vec::new(), original: vec![], planes: planes::Planes::default() }
    }

    pub fn record(&mut self, start: usize, cap: u32) {
        self.original.push((start, cap));
    }

    pub fn add(&mut self, range: Range<usize>, option: u32, bytes: Vec<u8>, caps: u32, extra: u32) {
        self.edits.push(Replacement { range, option, bytes, caps, extra });
    }

    pub fn follows_region(&self, start: usize) -> bool {
        self.edits.iter().rev().take_while(|e| e.range.end == start).any(|e| e.option == CAP_REGION)
    }

    fn select(&self, mask: u32) -> Vec<usize> {
        let mut chosen = vec![];
        let mut end = 0;
        for (i, entry) in self.edits.iter().enumerate() {
            if mask & entry.option != 0 && entry.range.start >= end {
                chosen.push(i);
                end = entry.range.end;
            }
        }
        chosen
    }

    fn assemble(&self, raw: &[u8], chosen: &[usize], out: &mut Vec<u8>) -> Option<u32> {
        out.clear();
        let mut cursor = 0;
        let mut required = 0;
        let mut count = u32::from_le_bytes(raw[..4].try_into().unwrap());
        let mut original = self.original.iter().copied().peekable();
        for &idx in chosen {
            let edit = &self.edits[idx];
            while let Some((offset, cap)) = original.next_if(|(offset, _)| *offset < edit.range.end) {
                if offset < edit.range.start {
                    required |= cap;
                }
            }
            out.extend_from_slice(&raw[cursor..edit.range.start]);
            out.extend_from_slice(&edit.bytes);
            cursor = edit.range.end;
            required |= edit.caps;
            count = count.checked_add(edit.extra)?;
        }
        out.extend_from_slice(&raw[cursor..]);
        out[..4].copy_from_slice(&count.to_le_bytes());
        Some(original.fold(required, |all, (_, cap)| all | cap))
    }

    pub fn choose(mut self, index: u32, raw: &[u8], compress: bool, anchor: &[u8]) -> Result<Encoded, MdvaError> {
        let caps = self.original.iter().fold(0, |all, (_, cap)| all | cap);
        let mut best = Encoded::encode(index, raw, caps, compress, anchor)?;
        let mut winner = None;
        self.edits.sort_by_key(|e| (e.range.start, std::cmp::Reverse(e.option)));
        let mut tried = vec![];
        let mut out = Vec::new();
        let surfaces = CAP_MIXED | CAP_REGION;
        for mask in [
            CAP_MIXED,
            CAP_REGION,
            surfaces,
            CAP_LOCAL_LINES,
            CAP_SHARED_LINES,
            surfaces | CAP_LOCAL_LINES,
            surfaces | CAP_LOCAL_LINES | CAP_SHARED_LINES,
            CAP_MIXED | CAP_LOCAL_LINES,
            CAP_MIXED | CAP_LOCAL_LINES | CAP_SHARED_LINES,
        ] {
            let chosen = self.select(mask);
            if chosen.is_empty() || tried.contains(&chosen) {
                continue;
            }
            let Some(required) = self.assemble(raw, &chosen, &mut out) else { continue };
            tried.push(chosen);
            if out.len() > MdvaLimits::default().max_frame_raw_bytes {
                continue;
            }
            let candidate = Encoded::encode(index, &out, required, compress, anchor)?;
            if candidate.bytes.len() < best.bytes.len() {
                best = candidate;
                winner = Some(tried.len() - 1);
            }
        }
        if compress && self.planes.available() && best.block_id == index {
            let chosen = winner.map_or(&[][..], |i| tried[i].as_slice());
            let payload = if chosen.is_empty() {
                raw
            } else {
                self.assemble(raw, chosen, &mut out).expect("winning candidate already validated");
                &out
            };
            self.planes.improve(&mut best, payload, chosen.iter().map(|&i| &self.edits[i]))?;
        }
        Ok(best)
    }
}
pub(super) fn write_indices(out: &mut Vec<u8>, indices: impl Iterator<Item = u16>) {
    let mut previous = 0;
    let deltas: Vec<_> = indices
        .map(|id| {
            let delta = zigzag_encode_i16(id.wrapping_sub(previous) as i16);
            previous = id;
            delta
        })
        .collect();
    write_u16_planes(out, &deltas);
}

pub(super) fn write_colours(out: &mut Vec<u8>, colors: &[[u8; 4]]) {
    for ch in 0..4 {
        out.extend(colors.iter().map(|c| c[ch]));
    }
}

impl<W: Write + Seek> FrameEncoder<'_, W> {
    pub(super) fn mixed_candidate(
        &mut self,
        start: usize,
        verts: &[[f64; 2]],
        indices: &[[u16; 3]],
        colors: &[[u8; 4]],
    ) -> Result<(), MdvaError> {
        let mut unique = Vec::new();
        let mut map = HashMap::with_capacity(verts.len());
        let mut ids = Vec::with_capacity(verts.len());
        for &p in verts {
            ids.push(*map.entry(self.position_key(p)?).or_insert_with(|| {
                unique.push(p);
                (unique.len() - 1) as u16
            }));
        }
        let mut flags = vec![0u8; indices.len().div_ceil(8)];
        let mut values = Vec::with_capacity(indices.len());
        for (i, face) in indices.iter().enumerate() {
            let [a, b, c] = face.map(|id| colors[id as usize]);
            values.push(a);
            if a != b || b != c {
                flags[i / 8] |= 1 << (i % 8);
                values.extend([b, c]);
            }
        }
        let end = self.raw_ops.len();
        self.raw_ops.push(OP_TRI_BATCH_MIXED);
        self.raw_ops.extend_from_slice(&(unique.len() as u16).to_le_bytes());
        self.raw_ops.extend_from_slice(&(indices.len() as u32).to_le_bytes());
        let coords = self.raw_ops.len();
        self.encode_coord_stream_abs(&unique)?;
        let index = self.raw_ops.len();
        write_indices(&mut self.raw_ops, indices.iter().flatten().map(|id| ids[*id as usize]));
        let index_range = index..self.raw_ops.len();
        self.raw_ops.extend_from_slice(&flags);
        let color = self.raw_ops.len();
        write_colours(&mut self.raw_ops, &values);
        if self.writer.spec.compress_frames {
            self.candidates.planes.record(start, Some(end), coords..index, index_range, color..self.raw_ops.len());
        }
        self.candidates.add(start..end, CAP_MIXED, self.raw_ops.split_off(end), CAP_MIXED | CAP_GOURAUD, 0);
        Ok(())
    }
}

#[cfg(test)]
mod study;
