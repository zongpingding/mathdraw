use super::*;
use std::ops::Range;

const LINE_HEADER: usize = 11;
const MAX_GROUP_POINTS: usize = 262144;
type Key = [u32; 2];

struct Batch {
    range: Range<usize>,
    counts: Vec<u16>,
    keys: Vec<Key>,
}

#[derive(Default)]
pub(super) struct Lines {
    batches: Vec<Batch>,
    total: usize,
    frame_points: usize,
}

fn dictionary(keys: impl Iterator<Item = Key>) -> Option<(Vec<Key>, Vec<u16>)> {
    let mut map = HashMap::new();
    let mut table = vec![];
    let mut indices = vec![];
    for key in keys {
        let next = map.len();
        let index = *map.entry(key).or_insert_with(|| {
            table.push(key);
            next
        });
        if index >= usize::from(u16::MAX) {
            return None;
        }
        indices.push(index as u16);
    }
    Some((table, indices))
}

fn write_table(out: &mut Vec<u8>, keys: &[Key], mode: CoordMode) {
    out.extend((keys.len() as u16).to_le_bytes());
    for axis in 0..2 {
        let mut previous = 0;
        let plane: Vec<_> = keys
            .iter()
            .map(|p| {
                let value = p[axis];
                if mode == CoordMode::F32Planar {
                    return value;
                }
                let delta = zigzag_encode_i32(value.wrapping_sub(previous) as i32);
                previous = value;
                delta
            })
            .collect();
        write_u32_planes(out, &plane);
    }
}

impl<W: Write + Seek> FrameEncoder<'_, W> {
    fn line_option(&mut self, batches: &[Batch], option: u32) {
        let Some((keys, indices)) = dictionary(batches.iter().flat_map(|b| b.keys.iter().copied())) else { return };
        if keys.len() == indices.len() {
            return;
        }
        let mut out = vec![];
        let mut cursor = 0;
        for (i, batch) in batches.iter().enumerate() {
            let opcode = match (option, i) {
                (CAP_LOCAL_LINES, _) => OP_LOCAL_LINES,
                (_, 0) => OP_SHARED_LINES,
                _ => OP_REUSE_LINES,
            };
            out.push(opcode);
            let start = batch.range.start;
            out.extend_from_slice(&self.raw_ops[start + 1..start + LINE_HEADER]);
            for size in &batch.counts {
                out.extend(size.to_le_bytes());
            }
            if i == 0 {
                write_table(&mut out, &keys, self.writer.spec.coord_mode);
            }
            let end = cursor + batch.keys.len();
            compact::write_indices(&mut out, indices[cursor..end].iter().copied());
            cursor = end;
        }
        let range = batches[0].range.start..batches.last().unwrap().range.end;
        self.candidates.add(range, option, out, option, 0);
    }

    pub(super) fn finish_lines(&mut self) {
        let batches = std::mem::take(&mut self.lines.batches);
        self.lines.total = 0;
        if batches.len() > 1 {
            self.line_option(&batches, CAP_SHARED_LINES);
        }
    }

    pub(super) fn line_candidates(&mut self, start: usize, lines: &[&Vec<[f64; 2]>]) -> Result<(), MdvaError> {
        if !self.candidates.enabled {
            return Ok(());
        }
        let n = lines.iter().map(|l| l.len()).sum::<usize>();
        if self.lines.total + n > MAX_GROUP_POINTS || self.lines.batches.last().is_some_and(|b| b.range.end != start) {
            self.finish_lines();
        }
        if n > MAX_GROUP_POINTS || self.lines.frame_points + n > MdvaLimits::default().max_frame_raw_bytes / 8 {
            return Ok(());
        }
        let keys = lines.iter().flat_map(|l| l.iter()).map(|&p| self.position_key(p)).collect::<Result<_, _>>()?;
        let counts = lines.iter().map(|l| l.len() as u16).collect();
        let batch = Batch { range: start..self.raw_ops.len(), counts, keys };
        self.line_option(std::slice::from_ref(&batch), CAP_LOCAL_LINES);
        self.lines.batches.push(batch);
        self.lines.total += n;
        self.lines.frame_points += n;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_position_budget_is_not_an_index_wrap() {
        let points = (0..65535).map(|i| [i, 0]);
        let (table, indices) = dictionary(points.clone().chain([[0, 0]])).unwrap();
        assert_eq!(table.len(), 65535);
        assert_eq!(indices.last(), Some(&0));
        assert!(dictionary(points.chain([[65535, 0]])).is_none());
        assert!(dictionary([[0, 0], [(-0.0f32).to_bits(), 0]].into_iter()).unwrap().0.len() == 2);
    }
}
