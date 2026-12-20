use subsetter::{subset_with_variations, GlyphRemapper};
use ttf_parser::{Face, GlyphId, Tag};
#[test]
fn static_subsets_match_original_widths_and_keep_composites() {
    for (file, index, ch, weight) in [
        ("Latin.ttf", 0, 'é', None),
        ("Han.otf", 0, '中', None),
        ("Faces.ttc", 1, 'O', None),
        ("Variable.ttf", 0, 'A', Some(700.)),
    ] {
        let data = std::fs::read(format!("{}/../../assets/text/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let mut face = Face::parse(&data, index).unwrap();
        let mut axes = vec![];
        if let Some(w) = weight {
            face.set_variation(Tag::from_bytes(b"wght"), w).unwrap();
            axes.push((subsetter::Tag::new(b"wght"), w));
        }
        let gid = face.glyph_index(ch).unwrap();
        let mut mapper = GlyphRemapper::new();
        let cid = GlyphId(mapper.remap(gid.0));
        let bytes = subset_with_variations(&data, index, &axes, &mapper).unwrap();
        let sub = Face::parse(&bytes, 0).unwrap();
        let w = face.glyph_hor_advance(gid).unwrap();
        let got = sub.glyph_hor_advance(cid).unwrap();
        assert_eq!(sub.tables().cff.is_some(), file == "Han.otf");
        println!(
            "{file} face={index} {weight:?} gid={} cid={} count={} CFF={} adv={w}/{got} bytes={}/{} bounds={:?}/{:?}",
            gid.0,
            cid.0,
            sub.number_of_glyphs(),
            sub.tables().cff.is_some(),
            data.len(),
            bytes.len(),
            face.glyph_bounding_box(gid),
            sub.glyph_bounding_box(cid)
        );
        assert!(sub.glyph_bounding_box(cid).is_some());
        assert!(
            w.abs_diff(got) <= 1 && sub.number_of_glyphs() < face.number_of_glyphs() && sub.tables().fvar.is_none()
        );
    }
}
