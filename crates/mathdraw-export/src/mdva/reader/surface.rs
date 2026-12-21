use super::*;
use std::collections::HashMap;

impl MdvaReader<'_> {
    pub(super) fn decode_mixed(&self, c: &mut ByteCursor<'_>) -> Result<DecodedOp, MdvaError> {
        let positions = usize::from(c.read_u16()?);
        let faces = c.read_u32()? as usize;
        if positions == 0 || faces == 0 || faces > self.limits.max_frame_raw_bytes / 10 {
            return Err(MdvaError::InvalidFormat("invalid mixed triangle count".into()));
        }
        let minimum = (faces * 10)
            .checked_add(positions * 8 + faces.div_ceil(8))
            .ok_or_else(|| MdvaError::BudgetExceeded("mixed triangle size".into()))?;
        if c.remaining() < minimum {
            return Err(MdvaError::InvalidFormat("truncated mixed triangle batch".into()));
        }
        let points = self.decode_coord_stream_abs(c, positions)?;
        let mut indices = Self::decode_indices::<3>(c, positions, faces)?;
        let flags = c.read_bytes(faces.div_ceil(8))?;
        if !faces.is_multiple_of(8) && flags[flags.len() - 1] >> (faces % 8) != 0 {
            return Err(MdvaError::InvalidFormat("invalid mixed triangle padding".into()));
        }
        let gradients = flags.iter().map(|f| f.count_ones() as usize).sum::<usize>();
        let count = faces + 2 * gradients;
        let bytes =
            c.read_bytes(count.checked_mul(4).ok_or_else(|| MdvaError::BudgetExceeded("mixed colours".into()))?)?;
        let mut ids = HashMap::new();
        let mut verts = Vec::new();
        let mut colors = Vec::new();
        let mut cursor = 0;
        for (i, face) in indices.iter_mut().enumerate() {
            let mixed = flags[i / 8] & (1 << (i % 8)) != 0;
            for (corner, id) in face.iter_mut().enumerate() {
                let k = if mixed { cursor + corner } else { cursor };
                let rgba: [u8; 4] = std::array::from_fn(|ch| bytes[ch * count + k]);
                let slot = ids.entry((*id, rgba)).or_insert_with(|| {
                    verts.push(points[*id as usize]);
                    colors.push(rgba);
                    verts.len() - 1
                });
                if *slot >= MAX_TRI_BATCH_VERTS {
                    return Err(MdvaError::BudgetExceeded("expanded mixed vertex count".into()));
                }
                *id = *slot as u16;
            }
            cursor += if mixed { 3 } else { 1 };
        }
        Ok(DecodedOp::TriBatchGouraud { verts, indices, colors })
    }

    pub(super) fn decode_region(&self, c: &mut ByteCursor<'_>) -> Result<DecodedOp, MdvaError> {
        use crate::mdva::region::{valid, MAX_BOUNDARY};
        let invalid = || MdvaError::InvalidFormat("invalid solid region".into());
        let rgba: [u8; 4] = c.read_bytes(4)?.try_into().unwrap();
        let count = usize::from(c.read_u16()?);
        if self.meta.header.coord_mode != CoordMode::I32PlanarDelta
            || rgba[3] != 255
            || count == 0
            || count > MAX_BOUNDARY / 3
        {
            return Err(invalid());
        }
        let mut sizes = vec![];
        let mut n = 0;
        for _ in 0..count {
            let size = usize::from(c.read_u16()?);
            n += size;
            if size < 3 || n > MAX_BOUNDARY {
                return Err(invalid());
            }
            sizes.push(size);
        }
        let xs = c.read_u32_planes(n)?;
        let ys = c.read_u32_planes(n)?;
        let mut coords = xs.into_iter().zip(ys);
        let mut rings = vec![];
        let mut p = [0i32; 2];
        for size in sizes {
            let mut ring = Vec::with_capacity(size);
            for (dx, dy) in coords.by_ref().take(size) {
                p = [
                    p[0].checked_add(zigzag_decode_u32(dx)).ok_or_else(invalid)?,
                    p[1].checked_add(zigzag_decode_u32(dy)).ok_or_else(invalid)?,
                ];
                if p.iter().any(|&v| !(-MAX_I32_QUANT_ABS..MAX_I32_QUANT_ABS).contains(&i64::from(v))) {
                    return Err(invalid());
                }
                ring.push(p);
            }
            rings.push(ring);
        }
        if !valid(&rings) {
            return Err(invalid());
        }
        let inv = 1.0 / f64::from(self.meta.header.coord_scale);
        let rings = rings.into_iter().map(|r| r.into_iter().map(|p| p.map(|x| f64::from(x) * inv)).collect()).collect();
        Ok(DecodedOp::SolidRegion { rgba, rings })
    }
}
