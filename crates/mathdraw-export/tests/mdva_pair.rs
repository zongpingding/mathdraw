// Run explicitly with the two MDVA samples produced by the Haskell animation.
use mathdraw_export::{DecodedOp, MdvaLimits, MdvaReader};
use std::{env, fs};

#[test]
#[ignore = "requires MDVA_BASE and MDVA_CANDIDATE from the full export study"]
fn compare_frame_streams() {
    let load = |name| fs::read(env::var_os(name).unwrap()).unwrap();
    let base = load("MDVA_BASE");
    let candidate = load("MDVA_CANDIDATE");
    let a = MdvaReader::open(&base, MdvaLimits::default()).unwrap();
    let b = MdvaReader::open(&candidate, MdvaLimits::default()).unwrap();
    let count = a.metadata().footer.frame_count;
    assert_eq!(count, b.metadata().footer.frame_count);
    assert_eq!(a.metadata().styles, b.metadata().styles);
    let mut triangles = 0;
    for i in (0..count).rev() {
        let expected = a.decode_frame(i).unwrap();
        let actual = b.decode_frame(i).unwrap();
        assert!(expected == actual, "different drawing commands at frame {i}");
        for op in &actual.ops {
            if let DecodedOp::TriBatchGouraud { indices, .. } | DecodedOp::TriBatchFlat { indices, .. } = op {
                triangles += indices.len();
            }
        }
    }
    println!("{count} frames, {triangles} triangles, {} corners", triangles * 3);
}
