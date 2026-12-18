from pathlib import Path
d=Path(__file__).parent
p=d/'crates/mathdraw-core/src/scene/order.rs'
s=p.read_text()
for a,b,name in [('let cover = mask(f, tree);','let cover = mask(f, tree);','MASK'),('layers = split_layers(layers, &cover, opaque);','layers = split_layers(layers, &cover, opaque);','BOOL'),('append_region(dst.entry(rank).or_default(), &tri, f, r);','append_region(dst.entry(rank).or_default(), &tri, f, r);','EAR')]:
 s='static '+name+': std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);\n'+s if False else s
 s=s.replace('fn split_face(', 'static '+name+': std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);\nfn split_face(')
 s=s.replace(a,'let mark=std::time::Instant::now();'+b+name+'.fetch_add(mark.elapsed().as_nanos() as u64,std::sync::atomic::Ordering::Relaxed);')
s=s.replace('layers.sort_by_key(|x| (x.0, x.1));','eprintln!("TIMES ns mask={MASK:?} bool={BOOL:?} ear={EAR:?}"); layers.sort_by_key(|x| (x.0, x.1));')
p.write_text(s)
