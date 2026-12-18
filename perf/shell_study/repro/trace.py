import pathlib,subprocess
d=pathlib.Path(__file__).parent
src='crates/mathdraw-core/src/scene/order.rs'
s=subprocess.check_output(['git','show','d993898:'+src],text=True)
s=s.replace('let mut layers = Vec::new();\n    for &i in group {','''let mut layers = Vec::new();
    eprintln!("trace scc={group:?}");
    let start = std::time::Instant::now();
    for &i in group {''').replace('for (tri, face) in tris.zip(&indexes[i].faces) {','''for (j,(tri, face)) in tris.zip(&indexes[i].faces).enumerate() {
            if j%500==0 {eprintln!("trace mesh={i} tri={j} elapsed={:?}",start.elapsed());}''').replace('buckets.entry(0).or_default();','''eprintln!("trace mesh={i} buckets={:?} elapsed={:?}",buckets.values().map(Vec::len).collect::<Vec<_>>(),start.elapsed());
        buckets.entry(0).or_default();''')
(d/src).write_text(s)
