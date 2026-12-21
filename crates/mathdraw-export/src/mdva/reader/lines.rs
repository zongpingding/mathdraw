use super::*;

#[derive(Default)]
pub(super) struct Tables {
    pub shared: Option<Vec<[f64; 2]>>,
    points: usize,
}

impl MdvaReader<'_> {
    pub(super) fn dictionary_lines(
        &self,
        c: &mut ByteCursor<'_>,
        opcode: u8,
        tables: &mut Tables,
    ) -> Result<DecodedOp, MdvaError> {
        let required = if opcode == OP_LOCAL_LINES { CAP_LOCAL_LINES } else { CAP_SHARED_LINES };
        let invalid = || MdvaError::InvalidFormat("invalid polyline dictionary".into());
        if self.meta.header.req_caps & required == 0 {
            return Err(invalid());
        }
        let style_id = c.read_u16()?;
        let dash_offset_pt = c.read_f32()?;
        let count = c.read_u32()? as usize;
        if style_id as usize >= self.meta.styles.len() || count == 0 || count > c.remaining() / 6 {
            return Err(invalid());
        }
        let mut sizes = Vec::with_capacity(count.min(4096));
        let mut points = 0usize;
        for _ in 0..count {
            let n = usize::from(c.read_u16()?);
            if n < 2 {
                return Err(invalid());
            }
            points = points.checked_add(n).ok_or_else(invalid)?;
            sizes.push(n);
        }
        tables.points = tables.points.checked_add(points).ok_or_else(invalid)?;
        if tables.points > self.limits.max_frame_raw_bytes / 8 || points > c.remaining() / 2 {
            return Err(invalid());
        }
        let mut local = None;
        if opcode != OP_REUSE_LINES {
            let n = usize::from(c.read_u16()?);
            if n == 0 || n > c.remaining().saturating_sub(points * 2) / 8 {
                return Err(invalid());
            }
            let positions = self.decode_coord_stream_abs(c, n)?;
            if opcode == OP_SHARED_LINES {
                tables.shared = Some(positions);
            } else {
                local = Some(positions);
            }
        }
        let table = local.as_ref().or(tables.shared.as_ref()).ok_or_else(invalid)?;
        let ids = Self::decode_indices::<1>(c, table.len(), points)?;
        let mut ids = ids.into_iter();
        let lines = sizes.into_iter().map(|n| ids.by_ref().take(n).map(|[i]| table[i as usize]).collect()).collect();
        Ok(DecodedOp::PolylineBatch { style_id, dash_offset_pt, lines })
    }
}
