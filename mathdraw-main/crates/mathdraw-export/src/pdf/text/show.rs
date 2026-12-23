use super::embed::{Code, Encoding};
use super::{source, GlyphRun, PdfError};
use mathdraw_core::text::{Placement, PositionedGlyph, IDENTITY};
use pdf_writer::{Content, Name, Ref, Str, TextStr};
use std::collections::BTreeMap;

fn matrix(g: &PositionedGlyph, place: Placement, ox: f32, oy: f32) -> Result<[f32; 6], PdfError> {
    let [a, b, c, d] = g.transform;
    let [x, y] = place.point(g.origin);
    let [sx, sy] = place.scale;
    let m = [sx * a, sy * b, sx * c, sy * d, x + f64::from(ox), y + f64::from(oy)].map(|v| v as f32);
    if !m.iter().all(|v| v.is_finite()) || (m[0] * m[3] - m[1] * m[2]) == 0. {
        return Err(PdfError("PDF_POSITION", "unrepresentable text matrix".into()));
    }
    Ok(m)
}

fn segment(content: &mut Content, glyphs: &[PositionedGlyph], codes: &[&Code], size: f64) {
    if let [one] = codes {
        content.show(Str(&one.cid.to_be_bytes()));
        return;
    }
    let mut batch = content.show_positioned();
    let mut items = batch.items();
    for (i, code) in codes.iter().enumerate() {
        items.show(Str(&code.cid.to_be_bytes()));
        if let Some(next) = glyphs.get(i + 1) {
            let movement = (next.origin[0] - glyphs[i].origin[0]) * 1000. / size;
            let adjustment = code.width - movement as f32;
            if adjustment != 0. {
                items.adjust(adjustment);
            }
        }
    }
}

fn span(run: &GlyphRun) -> Option<&str> {
    let s = run.text.as_deref()?;
    let mut expected = 0;
    for g in &run.items {
        let [a, b] = g.cluster?;
        if a != expected || b - a > 128 {
            return Some(s);
        }
        expected = b;
    }
    None
}

pub(super) fn draw(
    content: &mut Content,
    run: &GlyphRun,
    enc: &Encoding,
    place: Placement,
    offset: [f32; 2],
    fonts: &mut BTreeMap<String, Ref>,
) -> Result<(), PdfError> {
    let size = run.size_pt as f32;
    if !size.is_finite() || size <= 0. {
        return Err(PdfError("PDF_POSITION", "unrepresentable font size".into()));
    }
    let codes = run
        .items
        .iter()
        .enumerate()
        .map(|(i, g)| {
            enc.codes
                .get(&g.gid)
                .and_then(|table| table.get(&source(run, i).map(str::to_owned)))
                .ok_or_else(|| PdfError("PDF_ENCODING", format!("missing code at glyph {i}")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let original = span(run);
    if let Some(s) = original {
        content.begin_marked_content_with_properties(Name(b"Span")).properties().actual_text(TextStr(s));
    }
    content.begin_text();
    let mut i = 0;
    while i < codes.len() {
        let start = &run.items[i];
        let (name, id) = &enc.aliases[codes[i].alias];
        fonts.insert(name.clone(), *id);
        content.set_font(Name(name.as_bytes()), size);
        content.set_text_matrix(matrix(start, place, offset[0], offset[1])?);
        let mut end = i + 1;
        while end < codes.len()
            && start.transform == IDENTITY
            && run.items[end].transform == IDENTITY
            && codes[end].alias == codes[i].alias
            && start.origin[1] == run.items[end].origin[1]
        {
            end += 1;
        }
        segment(content, &run.items[i..end], &codes[i..end], run.size_pt);
        i = end;
    }
    content.end_text();
    if original.is_some() {
        content.end_marked_content();
    }
    Ok(())
}
