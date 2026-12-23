// Compile against the locked release libraries, without enabling profiling in production.
use mathdraw_core::text::{FontInstance, FontSpec, ShapingSpec};
use std::{hint::black_box, sync::Arc, time::Instant};
use subsetter::{subset_with_variations, GlyphRemapper};

fn main() {
    println!("font,iteration,load_us,verify_us,shape_and_bounds_us,curves_us,subset_us");
    for (file, text) in
        [("assets/text/Latin.ttf", "AV To office"), ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", "中文")]
    {
        let spec = FontSpec { path: Some(file.into()), ..Default::default() };
        for i in 0..36 {
            let start = Instant::now();
            let first = FontInstance::load(&spec).unwrap();
            let loaded = Instant::now();
            let font = Arc::new(FontInstance::load_reusing(&spec, Some(&first)).unwrap());
            assert!(Arc::ptr_eq(first.bytes(), font.bytes()));
            let verified = Instant::now();
            let run = font.shape(&ShapingSpec::default(), 12., text).unwrap();
            let shaped = Instant::now();
            black_box(run.outlines().unwrap());
            let curved = Instant::now();
            let ids = run.items.iter().map(|item| item.gid).collect::<Vec<_>>();
            let remap = GlyphRemapper::new_from_glyphs(&ids);
            black_box(subset_with_variations(font.bytes(), 0, &[], &remap).unwrap());
            let end = Instant::now();
            print!("{file},{i}");
            for pair in [start, loaded, verified, shaped, curved, end].windows(2) {
                print!(",{}", pair[1].duration_since(pair[0]).as_nanos() as f64 / 1000.);
            }
            println!();
        }
    }
}
