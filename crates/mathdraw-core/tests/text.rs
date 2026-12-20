use mathdraw_core::text::*;
use mathdraw_core::PathCmd;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{path::Path, sync::Arc};

#[derive(Deserialize)]
struct Reference {
    font: String,
    sha256: String,
    face: u32,
    axis: String,
    feature: String,
    script: String,
    language: String,
    direction: String,
    text: String,
    upem: u16,
    items: Vec<[i32; 6]>,
    advance_pt: f64,
}

fn spec(path: &str) -> FontSpec {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    FontSpec { path: Some(root.join(path).to_str().unwrap().into()), ..Default::default() }
}

fn check_reference(r: Reference) {
    let mut f = spec(&r.font);
    f.face_index = r.face;
    if let Some((t, v)) = r.axis.split_once('=') {
        f.variations.push((t.into(), v.parse().unwrap()));
    }
    let mut shaping = ShapingSpec {
        script: Some(r.script),
        language: Some(r.language),
        direction: Some(if r.direction == "rtl" { TextDirection::RightToLeft } else { TextDirection::LeftToRight }),
        ..Default::default()
    };
    if let Some((t, v)) = r.feature.split_once('=') {
        shaping.features.push((t.into(), v.parse().unwrap()));
    }
    let run = shape_text(&TextSpec { font: f, shaping, size_pt: 12. }, &r.text).unwrap();
    assert_eq!(format!("{:x}", Sha256::digest(run.font.bytes())), r.sha256);
    assert_eq!(run.items.len(), r.items.len());
    let mut pen = [0., 0.];
    for (item, row) in run.items.iter().zip(&r.items) {
        assert_eq!(i32::from(item.gid), row[0]);
        let [start, stop] = item.cluster.unwrap();
        assert_eq!(start, row[1] as usize);
        let end = r.items.iter().map(|g| g[1] as usize).filter(|&i| i > start).min().unwrap_or(r.text.len());
        assert_eq!(stop, end);
        assert!(r.text.get(start..end).is_some());
        let p = row.map(|n| f64::from(n) * 12. / f64::from(r.upem));
        for i in 0..2 {
            assert!((item.advance[i] - p[i + 2]).abs() < 1e-10, "{} {} {item:?} {row:?}", r.font, r.axis);
            assert!((item.offset[i] - p[i + 4]).abs() < 1e-10);
            assert!((item.origin[i] - pen[i] - p[i + 4]).abs() < 1e-10);
            pen[i] += p[i + 2];
        }
    }
    assert!((run.metrics.advance[0] - r.advance_pt).abs() < 1e-10);
    assert_eq!(run.metrics.advance[1], pen[1]);
    assert!(run.metrics.ascent > 0. && run.metrics.descent <= 0.);
}

#[test]
fn independent_harfbuzz() {
    let rows: Vec<Reference> = serde_json::from_str(include_str!("../../../assets/text/golden.json")).unwrap();
    assert_eq!(rows.len(), 22);
    for row in rows {
        check_reference(row);
    }
}

#[test]
fn ink_and_advance() {
    let font = Arc::new(FontInstance::load(&FontSpec::default()).unwrap());
    let shape = |size, text| font.shape(&ShapingSpec::default(), size, text).unwrap();
    assert_eq!(shape(12., "").metrics.advance, [0.; 2]);
    for text in ["", "   "] {
        let run = shape(12., text);
        assert_eq!(run.metrics.ink, None);
        assert!(run.outlines().unwrap().iter().all(Vec::is_empty));
    }
    assert!(shape(12., " ").metrics.advance[0] > 0.);
    let av = shape(12., "AV");
    assert_eq!(av.metrics.advance[0], 15.1171875);
    let [x, _, r, _] = av.metrics.ink.unwrap();
    let [sx, _, sr, _] = shape(12., " AV ").metrics.ink.unwrap();
    assert!(sx > x);
    assert_eq!(sr - sx, r - x);
    assert_eq!(shape(0.5, "AV").metrics.advance[0] * 24., av.metrics.advance[0]);
    assert_eq!(shape(12., "B").outlines().unwrap()[0].iter().filter(|c| matches!(c, PathCmd::Close)).count(), 3);
}

#[test]
fn invalid_inputs_are_diagnostic() {
    let mut f = spec("assets/text/Variable.ttf");
    let font = Arc::new(FontInstance::load(&f).unwrap());
    for size in [0., -1., f64::NAN, f64::INFINITY] {
        assert_eq!(font.shape(&ShapingSpec::default(), size, "A").unwrap_err().code, "INVALID_TEXT_SIZE");
    }
    for text in ["\t", "A\nB", "\r"] {
        assert_eq!(font.shape(&ShapingSpec::default(), 12., text).unwrap_err().code, "INVALID_TEXT");
    }
    let err = font.shape(&ShapingSpec::default(), 12., "A中").unwrap_err();
    assert_eq!(err.code, "MISSING_GLYPH");
    assert!(err.message.contains("1..4"));
    assert_eq!(font.glyph_outline(u16::MAX).unwrap_err().code, "INVALID_GLYPH");
    for (name, val) in [("oops", 1.), ("wght", 901.), ("wght", f64::NAN), ("wt", 1.)] {
        f.variations = vec![(name.into(), val)];
        assert_eq!(FontInstance::load(&f).unwrap_err().code, "INVALID_FONT_AXIS");
    }
    f.variations = vec![("wght".into(), 400.); 2];
    assert!(FontInstance::load(&f).is_err());
    f.variations.pop();
    assert_eq!(font.key(), FontInstance::load(&f).unwrap().key());
    f.face_index = 1;
    assert_eq!(FontInstance::load(&f).unwrap_err().code, "INVALID_FONT_FACE");
    f = spec("assets/text/Faces.ttc");
    f.face_index = 2;
    assert_eq!(FontInstance::load(&f).unwrap_err().code, "INVALID_FONT_FACE");
    let invalid = ShapingSpec { features: vec![("abc".into(), 1)], ..Default::default() };
    assert_eq!(font.shape(&invalid, 12., "A").unwrap_err().code, "INVALID_FEATURE");
    assert!(font.shape(&ShapingSpec::default(), 12., &"A".repeat(MAX_GLYPHS + 1)).is_err());
}

#[test]
fn positioned_validation_and_mapping() {
    let font = Arc::new(FontInstance::load(&spec("assets/text/Latin.ttf")).unwrap());
    for s in ["ffi", "ﬃ", "q\u{301}", "\u{10780}", " ", ""] {
        let run = font.shape(&ShapingSpec::default(), 12., s).unwrap();
        let copy = font.positioned(12., run.metrics.advance, Some(s.into()), run.items.clone()).unwrap();
        assert_eq!(run.metrics, copy.metrics);
        assert_eq!(run.items, copy.items);
    }
    let run = font.shape(&ShapingSpec::default(), 12., "éA").unwrap();
    let invalid = |items| font.positioned(12., [0.; 2], run.text.clone(), items).unwrap_err().code;
    for range in [None, Some([0, 1]), Some([0, 4]), Some([0, 3]), Some([0, 0])] {
        let mut items = run.items.clone();
        items[0].cluster = range;
        assert_eq!(invalid(items), "INVALID_CLUSTER");
    }
    let other = Arc::new(FontInstance::load(&FontSpec::default()).unwrap());
    assert_eq!(other.positioned(12., [0.; 2], run.text.clone(), run.items.clone()).unwrap_err().code, "FONT_MISMATCH");
    let mut items = run.items.clone();
    items[1].gid = u16::MAX;
    assert_eq!(invalid(items), "INVALID_GLYPH");
    let mut items = run.items.clone();
    items[1].origin[0] = f64::NAN;
    assert_eq!(invalid(items), "INVALID_POSITION");
    let mut items = run.items.clone();
    items[1].transform = [2., 1., 4., 2.];
    assert_eq!(invalid(items), "INVALID_POSITION");
    assert_eq!(invalid(vec![run.items[0].clone(); MAX_GLYPHS + 1]), "TEXT_LIMIT");
    assert!(font.positioned(12., [0.; 2], None, run.items).is_err());
    let empty = font.positioned(12., [42., 0.], None, vec![]).unwrap();
    assert_eq!(empty.metrics.ink, None);
    assert_eq!(empty.metrics.advance, [42., 0.]);
}

#[test]
fn transformed_ink_and_explicit_gid_zero() {
    let font = Arc::new(FontInstance::load(&FontSpec::default()).unwrap());
    let native = font.shape(&ShapingSpec::default(), 12., "O").unwrap();
    let [x0, y0, x1, y1] = native.metrics.ink.unwrap();
    let mut item = native.items[0].clone();
    item.cluster = None;
    item.transform = [-2., 0., 0., 3.];
    let pure = |g| font.positioned(12., [0.; 2], None, vec![g]).unwrap();
    assert_eq!(pure(item.clone()).metrics.ink, Some([-2. * x1, 3. * y0, -2. * x0, 3. * y1]));
    item.transform = [0., 1., -1., 0.];
    assert_eq!(pure(item.clone()).metrics.ink, Some([-y1, x0, -y0, x1]));
    item.transform = [1., 0., 1., 1.];
    let [left, _, right, _] = pure(item.clone()).metrics.ink.unwrap();
    assert!(left > x0 + y0 && right < x1 + y1);
    item.gid = 0;
    let notdef = pure(item);
    assert_eq!(notdef.items[0].gid, 0);
    assert!(notdef.text.is_none());
}

#[test]
fn flattening_is_local_to_geometry() {
    use mathdraw_core::{region_from_path, AssetFlattenSpec, FillRule};
    let font = Arc::new(FontInstance::load(&spec("assets/text/Latin.ttf")).unwrap());
    let run = font.shape(&ShapingSpec::default(), 36., "B").unwrap();
    let paths = run.outlines().unwrap();
    let sample = |curve_steps| {
        let flatten = AssetFlattenSpec { curve_steps, ..Default::default() };
        let region = region_from_path(FillRule::NonZero, flatten, &paths[0]).unwrap();
        assert_eq!(region.components.len(), 1);
        assert_eq!(region.components[0].holes.len(), 2);
        region.components[0].outer.len()
    };
    assert!(sample(24) > sample(3));
    assert_eq!(format!("{:?}", run.outlines().unwrap()), format!("{paths:?}"));
    assert_eq!(run.metrics, font.shape(&ShapingSpec::default(), 36., "B").unwrap().metrics);
}
