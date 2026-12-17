from pathlib import Path
import subprocess
b=Path(__file__).parent
s=Path('crates/mathdraw-core/src/operations/boolean.rs').read_text().split('/// Splits a watertight mesh by plane')[0].replace('use serde::{Deserialize, Serialize};','').replace(', Serialize, Deserialize','').replace('crate::','mathdraw_core::')
(b/'rings_driver.rs').write_text(s+(b/'rings.rs').read_text())
p=Path('target/release/build')
for glam in p.glob('glam/*/out/libglam-*.rlib'):
    cmd=['rustc','-Awarnings','--edition=2021','-O',str(b/'rings_driver.rs'),'-o',str(b/'rings'),'--extern','mathdraw_core=target/release/libmathdraw_core.rlib','--extern','glam='+str(glam),'--extern','manifold_rust='+str(next(p.glob('manifold-rust/*/out/libmanifold_rust-*.rlib')))]+['-Ldependency='+str(d) for d in p.glob('*/*/out')]
    r=subprocess.run(cmd,capture_output=True)
    if r.returncode==0:break
    print(r.stderr.decode()[:650])
else:exit(1)
