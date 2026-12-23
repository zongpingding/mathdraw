use super::{PdfFont, PdfRenderCtx, Usage, MAX_SUBSET_BYTES};
use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap};
use pdf_writer::{Filter, Name, Pdf, Rect, Ref, Str};
use std::collections::BTreeMap;
use subsetter::{subset_with_variations, GlyphRemapper};
use ttf_parser::{Face, GlyphId, Tag};

pub(super) struct Code {
    pub cid: u16,
    pub width: f32,
    pub alias: usize,
}

pub(super) struct Encoding {
    pub aliases: Vec<(String, Ref)>,
    pub codes: BTreeMap<u16, BTreeMap<Option<String>, Code>>,
}

const INFO: SystemInfo = SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 };

fn name(mut index: usize) -> String {
    let mut prefix = String::new();
    for _ in 0..6 {
        prefix.push((b'A' + (index % 26) as u8) as char);
        index /= 26;
    }
    format!("{prefix}+MathDraw")
}

fn subset(usage: &Usage<'_>, mapper: &GlyphRemapper) -> Result<Vec<u8>, String> {
    let font = usage.font;
    let face = font.face().map_err(|e| e.to_string())?;
    let t = face.tables();
    if t.cff2.is_some() || t.colr.is_some() || t.svg.is_some() || (t.cff.is_none() && t.glyf.is_none()) {
        return Err("unsupported CFF2, color or bitmap-only font".into());
    }
    let key = font.key();
    let axes: Vec<_> = key.axes.iter().map(|(tag, v)| (subsetter::Tag::new(tag), f32::from_bits(*v))).collect();
    let bytes = subset_with_variations(font.bytes(), key.face_index, &axes, mapper)
        .map_err(|e| format!("subsetting: {e:?}"))?;
    if bytes.len() > MAX_SUBSET_BYTES {
        return Err("subset exceeds 64 MiB".into());
    }
    let sub = Face::parse(&bytes, 0).map_err(|_| "invalid subset")?;
    if sub.tables().fvar.is_some()
        || sub.tables().cff.is_some() != t.cff.is_some()
        || sub.number_of_glyphs() < mapper.num_gids()
    {
        return Err("unexpected subset format or glyph count".into());
    }
    for (cid, gid) in mapper.remapped_gids().enumerate() {
        let a = face.glyph_hor_advance(GlyphId(gid)).ok_or("missing glyph width")?;
        let b = sub.glyph_hor_advance(GlyphId(cid as u16)).ok_or("missing subset width")?;
        if a.abs_diff(b) > 1 {
            return Err(format!("width mismatch for GID {gid}"));
        }
    }
    Ok(bytes)
}

fn descriptor(pdf: &mut Pdf, id: Ref, file: Ref, name: Name, face: &Face<'_>, cff: bool) {
    let scale = 1000. / f32::from(face.units_per_em());
    let units = |v: i16| f32::from(v) * scale;
    let b = face.global_bounding_box();
    let mut desc = pdf.font_descriptor(id);
    desc.name(name)
        .flags(FontFlags::SYMBOLIC)
        .bbox(Rect::new(units(b.x_min), units(b.y_min), units(b.x_max), units(b.y_max)))
        .italic_angle(face.italic_angle())
        .ascent(units(face.ascender()))
        .descent(units(face.descender()))
        .cap_height(units(face.capital_height().unwrap_or(face.ascender())))
        .stem_v(80.);
    if cff {
        desc.font_file3(file);
    } else {
        desc.font_file2(file);
    }
}

fn descendant(pdf: &mut Pdf, ctx: &mut PdfRenderCtx, name: Name, face: &Face<'_>, data: &[u8], widths: &[f32]) -> Ref {
    let cff = face.tables().cff.is_some();
    let (cid, desc, file) = (ctx.alloc_ref(), ctx.alloc_ref(), ctx.alloc_ref());
    descriptor(pdf, desc, file, name, face, cff);
    let compressed = super::super::resources::compress_zlib(data);
    let mut stream = pdf.stream(file, &compressed);
    stream.filter(Filter::FlateDecode);
    if cff {
        stream.pair(Name(b"Subtype"), Name(b"CIDFontType0C"));
    } else {
        stream.pair(Name(b"Length1"), data.len() as i32);
    }
    drop(stream);
    let mut child = pdf.cid_font(cid);
    child.base_font(name).system_info(INFO).font_descriptor(desc);
    if cff {
        child.subtype(CidFontType::Type0);
    } else {
        child.subtype(CidFontType::Type2).cid_to_gid_map_predefined(Name(b"Identity"));
    }
    child.widths().consecutive(0, widths.iter().copied());
    cid
}

fn alias(pdf: &mut Pdf, ctx: &mut PdfRenderCtx, base: Name, child: Ref, pairs: &[(u16, &str)]) -> Ref {
    let id = ctx.alloc_ref();
    let unicode = if pairs.is_empty() {
        None
    } else {
        let mut cmap = UnicodeCmap::<u16>::new(Name(b"MathDraw-UCS"), SystemInfo { ordering: Str(b"UCS"), ..INFO });
        for &(cid, s) in pairs {
            cmap.pair_with_multiple(cid, s.chars());
        }
        let map = ctx.alloc_ref();
        pdf.stream(map, &cmap.finish());
        Some(map)
    };
    let mut font = pdf.type0_font(id);
    font.base_font(base).encoding_predefined(Name(b"Identity-H")).descendant_font(child);
    if let Some(map) = unicode {
        font.to_unicode(map);
    }
    id
}

pub(super) fn write(
    usage: &Usage<'_>,
    index: usize,
    pdf: &mut Pdf,
    ctx: &mut PdfRenderCtx,
) -> Result<(Encoding, PdfFont), String> {
    let font = usage.font;
    let face = font.face().map_err(|e| e.to_string())?;
    let mapper = GlyphRemapper::new_from_glyphs(&usage.mappings.keys().copied().collect::<Vec<_>>());
    let subset = subset(usage, &mapper)?;
    let cff = face.tables().cff.is_some();
    let data = if cff {
        Face::parse(&subset, 0)
            .map_err(|_| "bad CFF subset")?
            .raw_face()
            .table(Tag::from_bytes(b"CFF "))
            .ok_or("no CFF data")?
    } else {
        &subset
    };
    let scale = 1000. / f32::from(face.units_per_em());
    let widths: Vec<_> = mapper
        .remapped_gids()
        .map(|g| f32::from(face.glyph_hor_advance(GlyphId(g)).unwrap_or_default()) * scale)
        .collect();
    let mut codes = BTreeMap::new();
    let mut lists: Vec<Vec<(u16, &str)>> = vec![];
    let unmapped = usage.mappings.values().any(|m| m.contains(&None));
    if unmapped {
        lists.push(vec![]);
    }
    for (&gid, mappings) in &usage.mappings {
        let cid = mapper.get(gid).ok_or("unmapped subset GID")?;
        let mut code_map = BTreeMap::new();
        let mut slot = usize::from(unmapped);
        for &source in mappings {
            let alias = source.map_or(0, |s| {
                lists.resize_with(lists.len().max(slot + 1), Vec::new);
                lists[slot].push((cid, s));
                slot += 1;
                slot - 1
            });
            code_map.insert(source.map(str::to_owned), Code { cid, width: widths[usize::from(cid)], alias });
        }
        codes.insert(gid, code_map);
    }
    let name = name(index);
    let base = Name(name.as_bytes());
    let child = descendant(pdf, ctx, base, &face, data, &widths);
    let aliases = lists
        .iter()
        .enumerate()
        .map(|(i, pairs)| (format!("F{index}_{i}"), alias(pdf, ctx, base, child, pairs)))
        .collect();
    let report = PdfFont {
        instance: font.short_id(),
        name,
        glyphs: usage.mappings.len(),
        bytes: data.len(),
        format: if cff { "CFF" } else { "TrueType" }.into(),
        permission: usage.permission.into(),
    };
    Ok((Encoding { aliases, codes }, report))
}
