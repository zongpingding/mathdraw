// DEFLATE can switch Huffman tables between byte planes without resetting its LZ window.
// Keep the original stream unless this single extra trial wins on the complete frame.
use super::{Compression, DeflateEncoder, Encoded, HashMap, MdvaError, Range, Replacement, Write, CAP_MIXED};

// Use full KiB blocks to bound the number of flushes and the space for boundary hints.
const MIN_BLOCK_BYTES: usize = 1024;

#[derive(Default)]
pub(in crate::mdva::writer) struct Planes {
    base: Vec<usize>,
    mixed: HashMap<usize, Vec<usize>>,
}

impl Planes {
    pub(in crate::mdva::writer) fn record(
        &mut self,
        start: usize,
        replacement_start: Option<usize>,
        coords: Range<usize>,
        indices: Range<usize>,
        colors: Range<usize>,
    ) {
        let fields = [(coords, 8), (indices, 2), (colors, 4)];
        if fields.iter().all(|(bytes, count)| bytes.len() / count < MIN_BLOCK_BYTES) {
            return;
        }
        // Base offsets are absolute. Replacement offsets start at their own opcode.
        let origin = replacement_start.unwrap_or(0);
        let cuts = if replacement_start.is_some() { self.mixed.entry(start).or_default() } else { &mut self.base };
        cuts.push(if replacement_start.is_some() { 0 } else { start });
        for (bytes, count) in fields {
            let width = bytes.len() / count;
            if width >= MIN_BLOCK_BYTES {
                cuts.extend((1..=count).map(|i| bytes.start - origin + i * width));
            }
        }
    }

    fn offsets<'a>(&self, edits: impl Iterator<Item = &'a Replacement>) -> Vec<usize> {
        let mut original = self.base.iter().copied().peekable();
        let mut cuts = Vec::with_capacity(self.base.len());
        let (mut source, mut dest) = (0, 0);
        for edit in edits {
            while let Some(pos) = original.next_if(|&p| p <= edit.range.start) {
                cuts.push(dest + (pos - source));
            }
            while original.next_if(|&p| p < edit.range.end).is_some() {}
            dest += edit.range.start - source;
            if let Some(points) = self.mixed.get(&edit.range.start).filter(|_| edit.option == CAP_MIXED) {
                cuts.extend(points.iter().map(|p| dest + p));
            }
            source = edit.range.end;
            dest += edit.bytes.len();
        }
        cuts.extend(original.map(|p| dest + (p - source)));
        cuts
    }

    pub(super) fn available(&self) -> bool {
        !self.base.is_empty() || !self.mixed.is_empty()
    }

    pub(super) fn improve<'a>(
        &self,
        best: &mut Encoded,
        raw: &[u8],
        edits: impl Iterator<Item = &'a Replacement>,
    ) -> Result<(), MdvaError> {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        let mut start = 0;
        for end in self.offsets(edits) {
            if end < start + MIN_BLOCK_BYTES || end > raw.len().saturating_sub(MIN_BLOCK_BYTES) {
                continue;
            }
            encoder.write_all(&raw[start..end])?;
            encoder.flush()?;
            if encoder.get_ref().len() >= best.bytes.len() {
                return Ok(());
            }
            start = end;
        }
        if start != 0 {
            encoder.write_all(&raw[start..])?;
            let candidate = encoder.finish()?;
            if candidate.len() < best.bytes.len() {
                best.bytes = candidate;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        crc32_ieee, deflate, Candidates, CAP_FRAME_DELTA, CAP_LOCAL_LINES, CAP_REGION, FRAME_DELTA_BIT,
    };
    use super::*;
    use flate2::read::DeflateDecoder;
    use std::io::Read;

    #[test]
    fn offsets_follow_selected_replacements_without_leaking_removed_planes() {
        let mut planes = Planes { base: vec![4, 7, 20, 31, 49, 60, 71], mixed: HashMap::new() };
        planes.mixed.insert(16, vec![0, 5, 8]);
        let edit = |range, option, n| Replacement { range, option, bytes: vec![0; n], caps: 0, extra: 0 };
        let ops = [edit(8..12, CAP_LOCAL_LINES, 2), edit(16..32, CAP_MIXED, 8), edit(48..64, CAP_REGION, 4)];
        assert_eq!(planes.offsets(ops.iter()), [4, 7, 14, 19, 22, 49]);
        let region = edit(16..32, CAP_REGION, 8);
        assert_eq!(planes.offsets([&region].into_iter()), [4, 7, 41, 52, 63]);
    }

    fn sample() -> Vec<u8> {
        let mut seed = 1234u32;
        (0..8 * 4096)
            .map(|i| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 24) as u8 & if (i / 4096) % 2 == 0 { 31 } else { 255 }
            })
            .collect()
    }

    fn candidates() -> Candidates {
        let mut c = Candidates::new(false);
        c.planes.record(0, None, 0..8 * 4096, 0..0, 0..0);
        c
    }

    #[test]
    fn plane_blocks_can_win_without_changing_the_raw_anchor_or_crc() {
        let raw = sample();
        let best = candidates().choose(0, &raw, true, &[]).unwrap();
        assert!(best.bytes.len() < deflate(&raw).unwrap().len());
        assert_eq!((best.block_id, best.raw_len, best.crc, best.caps), (0, raw.len() as u32, crc32_ieee(&raw), 0));
        let mut decoded = Vec::new();
        DeflateDecoder::new(&best.bytes[..]).read_to_end(&mut decoded).unwrap();
        assert_eq!(decoded, raw);
    }

    #[test]
    fn preserve_shorter_original_uncompressed_payload_and_winning_delta() {
        let zero = vec![0; 8 * 4096];
        assert_eq!(candidates().choose(0, &zero, true, &[]).unwrap().bytes, deflate(&zero).unwrap());
        let raw = sample();
        assert_eq!(candidates().choose(0, &raw, false, &[]).unwrap().bytes, raw);
        let delta = candidates().choose(1, &raw, true, &raw).unwrap();
        assert_eq!(delta.caps, CAP_FRAME_DELTA);
        assert_eq!(delta.block_id, 1 | FRAME_DELTA_BIT);
        assert_eq!(delta.bytes, deflate(&zero).unwrap());
    }
}
