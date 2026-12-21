// Offline measurements on the original release encoder's frames. Keep this out of production.
use super::*;
use crate::mdva::{region, MdvaReader};
use std::{collections::HashSet, env, time::Instant};

#[derive(Default)]
struct Counts {
    triangles: usize,
    solid: usize,
    in_runs: usize,
    planar: usize,
    rings: usize,
    boundary: usize,
    skipped: usize,
    lines: usize,
    points: usize,
    repeated: usize,
    indexed: usize,
}

type Frame<'a> = FrameEncoder<'a, Cursor<Vec<u8>>>;

fn measure_faces(
    frame: &Frame<'_>,
    counts: &mut Counts,
    verts: &[[f64; 2]],
    faces: &[[u16; 3]],
    colors: &[[u8; 4]],
    gouraud: bool,
) {
    let points: Vec<_> = verts.iter().map(|&p| frame.position_key(p).unwrap().map(|x| x as i32)).collect();
    let color = |i: usize| {
        let [a, b, c] = if gouraud { faces[i].map(|id| colors[id as usize]) } else { [colors[i]; 3] };
        (a == b && b == c && a[3] == 255).then_some(a)
    };
    counts.triangles += faces.len();
    let mut end = 0;
    while end < faces.len() {
        let first = end;
        end += 1;
        let Some(rgba) = color(first) else { continue };
        while end < faces.len() && color(end) == Some(rgba) {
            end += 1;
        }
        counts.solid += end - first;
        if end - first < 2 {
            continue;
        }
        counts.in_runs += end - first;
        if frame.writer.spec.coord_mode != CoordMode::I32PlanarDelta {
            continue;
        }
        if let Some(rings) = region::boundary(&points, &faces[first..end]) {
            counts.planar += end - first;
            counts.rings += rings.len();
            counts.boundary += rings.iter().map(Vec::len).sum::<usize>();
        } else {
            counts.skipped += 1;
        }
    }
}

fn restore_explicit(frame: &mut Frame<'_>, start: usize, raw: &[u8], refs: &[&Vec<[f64; 2]>]) {
    if !frame.candidates.follows_region(start) {
        return;
    }
    let mut bytes = raw[..11].to_vec();
    bytes[0] = OP_POLYLINE_BATCH;
    for l in refs {
        bytes.extend((l.len() as u16).to_le_bytes());
    }
    let spec = &frame.writer.spec;
    encode_polyline_coords(&mut bytes, refs, refs.len() * 2, spec.coord_mode, spec.coord_scale, frame.frame_idx)
        .unwrap();
    frame.candidates.add(start..start + raw.len(), CAP_REGION, bytes, 0, 0);
}

fn replay(frame: &mut Frame<'_>, counts: &mut Counts, raw: &[u8], op: DecodedOp) -> u128 {
    let start = frame.raw_ops.len();
    let time = Instant::now();
    frame.raw_ops.extend_from_slice(raw);
    match op {
        DecodedOp::TriBatchFlat { verts, indices, colors } | DecodedOp::TriBatchGouraud { verts, indices, colors } => {
            let gouraud = raw[0] == OP_TRI_BATCH_GOURAUD;
            if gouraud {
                frame.candidates.record(start, CAP_GOURAUD);
            }
            frame.region_candidate(start, gouraud, &verts, &indices, &colors).unwrap();
            if gouraud {
                frame.mixed_candidate(start, &verts, &indices, &colors).unwrap();
            }
            let elapsed = time.elapsed().as_micros();
            measure_faces(frame, counts, &verts, &indices, &colors, gouraud);
            return elapsed;
        }
        DecodedOp::PolylineBatch { lines, .. } => {
            let refs: Vec<_> = lines.iter().collect();
            if raw[0] == OP_INDEXED_LINES {
                counts.indexed += 1;
                frame.candidates.record(start, CAP_INDEXED_LINES);
                restore_explicit(frame, start, raw, &refs);
            }
            frame.line_candidates(start, &refs).unwrap();
            let elapsed = time.elapsed().as_micros();
            let unique: HashSet<_> = lines.iter().flatten().map(|&p| frame.position_key(p).unwrap()).collect();
            let n = lines.iter().map(Vec::len).sum::<usize>();
            counts.lines += lines.len();
            counts.points += n;
            counts.repeated += n - unique.len();
            return elapsed;
        }
        _ => {}
    }
    0
}

fn costs(mut options: Candidates, raw: &[u8], i: u32, reference: &[u8]) -> (Vec<usize>, u32, usize, u128) {
    let time = Instant::now();
    let mut costs = vec![];
    let mut best = Encoded::encode(i, raw, 0, true, reference).unwrap();
    let mut selected = 0;
    let mut out = Vec::new();
    options.edits.sort_by_key(|e| (e.range.start, std::cmp::Reverse(e.option)));
    let mut tried = HashMap::new();
    let surfaces = CAP_MIXED | CAP_REGION;
    for mask in [
        0,
        CAP_MIXED,
        CAP_REGION,
        surfaces,
        CAP_LOCAL_LINES,
        CAP_SHARED_LINES,
        surfaces | CAP_LOCAL_LINES,
        surfaces | CAP_LOCAL_LINES | CAP_SHARED_LINES,
        CAP_MIXED | CAP_LOCAL_LINES,
        CAP_MIXED | CAP_LOCAL_LINES | CAP_SHARED_LINES,
    ] {
        let chosen = options.select(mask);
        if chosen.is_empty() {
            costs.push(costs.first().copied().unwrap_or(best.bytes.len()));
            continue;
        }
        if let Some(&len) = tried.get(&chosen) {
            costs.push(len);
            continue;
        }
        let required = options.assemble(raw, &chosen, &mut out).unwrap();
        let encoded = Encoded::encode(i, &out, required, true, reference).unwrap();
        costs.push(encoded.bytes.len());
        tried.insert(chosen, encoded.bytes.len());
        if encoded.bytes.len() < best.bytes.len() {
            selected = required;
            best = encoded;
        }
    }
    (costs, selected, best.raw_len as usize, time.elapsed().as_micros())
}

#[test]
#[ignore = "offline baseline MDVA files via MDVA_STUDY and MDVA_CSV"]
fn profile_candidates() {
    let input = fs::read(env::var_os("MDVA_STUDY").unwrap()).unwrap();
    let doc = MdvaReader::open(&input, MdvaLimits::default()).unwrap();
    let meta = doc.metadata();
    let mut out = BufWriter::new(File::create(env::var_os("MDVA_CSV").unwrap()).unwrap());
    writeln!(out,"frame,triangles,opaque,runFaces,verifiedFaces,rings,boundary,rejectedRuns,lines,points,repeated,indexedBatches,raw,base,mixed,region,surfaces,local,shared,surfacesLocal,all,mixedLocal,mixedLines,chosenCaps,chosenRaw,buildUs,compressUs").unwrap();
    let mut anchor = vec![];
    let mut total = 0;
    let spec =
        MdvaSpec { coord_mode: meta.header.coord_mode, coord_scale: meta.header.coord_scale, ..Default::default() };
    let mut writer = MdvaWriter::new(Cursor::new(vec![]), spec).unwrap();
    for i in 0..meta.footer.frame_count {
        let head = i.is_multiple_of(ANCHOR_INTERVAL);
        let mut frame = FrameEncoder {
            writer: &mut writer,
            frame_idx: i,
            op_count: 0,
            raw_ops: vec![0; 4],
            stack_depth: 0,
            candidates: Candidates::new(!head),
            lines: lines::Lines::default(),
            last_batch: None,
        };
        let mut c = Counts::default();
        let mut us = 0;
        let raw = doc.wire_ops(i, |start, wire, op| {
            assert_eq!(start, frame.raw_ops.len());
            us += replay(&mut frame, &mut c, wire, op);
        });
        let time = Instant::now();
        frame.finish_lines();
        us += time.elapsed().as_micros();
        assert!(frame.raw_ops[4..] == raw[4..]);
        if head {
            frame.candidates.edits.clear();
        }
        let (sizes, caps, len, compress) = costs(frame.candidates, &raw, i, if head { &[] } else { &anchor });
        assert_eq!(sizes[0], meta.index[i as usize].comp_len as usize);
        total += sizes.iter().min().unwrap();
        let entries = sizes.iter().map(usize::to_string).collect::<Vec<_>>().join(",");
        writeln!(
            out,
            "{i},{},{},{},{},{},{},{},{},{},{},{},{},{entries},{caps},{len},{us},{compress}",
            c.triangles,
            c.solid,
            c.in_runs,
            c.planar,
            c.rings,
            c.boundary,
            c.skipped,
            c.lines,
            c.points,
            c.repeated,
            c.indexed,
            raw.len()
        )
        .unwrap();
        if head {
            anchor = raw;
        }
    }
    println!("selected payload bytes: {total}");
}
