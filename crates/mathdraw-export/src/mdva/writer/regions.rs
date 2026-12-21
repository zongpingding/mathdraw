use super::compact::{write_colours, write_indices};
use super::*;
use crate::mdva::region::{boundary, Point};
use std::ops::Range;

struct Batch<'a> {
    points: Vec<Point>,
    faces: &'a [[u16; 3]],
    colors: &'a [[u8; 4]],
    gouraud: bool,
}

impl Batch<'_> {
    fn solid(&self, i: usize) -> Option<[u8; 4]> {
        if !self.gouraud {
            return Some(self.colors[i]).filter(|c| c[3] == 255);
        }
        let [a, b, c] = self.faces[i].map(|v| self.colors[v as usize]);
        (a == b && b == c && a[3] == 255).then_some(a)
    }

    // Preserve every corner of all intervening, unmerged faces.
    fn copy(&self, out: &mut Vec<u8>, range: Range<usize>) {
        let mut map = HashMap::new();
        let mut points = vec![];
        let mut colors = vec![];
        let mut ids = Vec::with_capacity(3 * range.len());
        for &id in self.faces[range.clone()].iter().flatten() {
            let slot = map.entry(id).or_insert_with(|| {
                points.push(self.points[id as usize]);
                if self.gouraud {
                    colors.push(self.colors[id as usize]);
                }
                (points.len() - 1) as u16
            });
            ids.push(*slot);
        }
        out.push(if self.gouraud { OP_TRI_BATCH_GOURAUD } else { OP_TRI_BATCH_FLAT });
        out.extend((points.len() as u16).to_le_bytes());
        write_points(out, points.into_iter());
        out.extend((range.len() as u32).to_le_bytes());
        write_indices(out, ids.into_iter());
        write_colours(out, if self.gouraud { &colors } else { &self.colors[range] });
    }

    fn encode(&self) -> Option<(Vec<u8>, u32, u32)> {
        let mut out = vec![];
        let mut count = 0;
        let mut caps = CAP_REGION;
        let mut cursor = 0;
        let mut end = 0;
        while end < self.faces.len() {
            let start = end;
            end += 1;
            let Some(color) = self.solid(start) else { continue };
            while end < self.faces.len() && self.solid(end) == Some(color) {
                end += 1;
            }
            if end - start < 2 {
                continue;
            }
            let Some(rings) = boundary(&self.points, &self.faces[start..end]) else { continue };
            if cursor < start {
                self.copy(&mut out, cursor..start);
                if self.gouraud {
                    caps |= CAP_GOURAUD;
                }
                count += 1;
            }
            out.push(OP_REGION);
            out.extend(color);
            out.extend((rings.len() as u16).to_le_bytes());
            for ring in &rings {
                out.extend((ring.len() as u16).to_le_bytes());
            }
            write_points(&mut out, rings.into_iter().flatten());
            count += 1;
            cursor = end;
        }
        if count == 0 {
            return None;
        }
        if cursor < end {
            self.copy(&mut out, cursor..end);
            if self.gouraud {
                caps |= CAP_GOURAUD;
            }
            count += 1;
        }
        Some((out, caps, count - 1))
    }
}

fn write_points(out: &mut Vec<u8>, points: impl Iterator<Item = Point>) {
    let mut prev = [0, 0];
    let mut xs = vec![];
    let mut ys = vec![];
    for p in points {
        xs.push(zigzag_encode_i32(p[0] - prev[0]));
        ys.push(zigzag_encode_i32(p[1] - prev[1]));
        prev = p;
    }
    write_u32_planes(out, &xs);
    write_u32_planes(out, &ys);
}

impl<W: Write + Seek> FrameEncoder<'_, W> {
    pub(super) fn region_candidate(
        &mut self,
        start: usize,
        gouraud: bool,
        verts: &[[f64; 2]],
        faces: &[[u16; 3]],
        colors: &[[u8; 4]],
    ) -> Result<(), MdvaError> {
        if self.writer.spec.coord_mode != CoordMode::I32PlanarDelta {
            return Ok(());
        }
        let points =
            verts.iter().map(|&p| self.position_key(p).map(|v| v.map(|x| x as i32))).collect::<Result<_, _>>()?;
        let batch = Batch { points, faces, colors, gouraud };
        if let Some((bytes, caps, extra)) = batch.encode() {
            self.candidates.add(start..self.raw_ops.len(), CAP_REGION, bytes, caps, extra);
        }
        Ok(())
    }
}
