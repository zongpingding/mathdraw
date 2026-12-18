"""Instrument a disposable copy without bypassing any production check."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

parts = {
    'contact': ['verify'],
    'source_edges': ['trace'],
    'boundary': ['common_patch', 'extract_seam_vertices', 'condition_patch', 'build_manifold_edge_table'],
    'boolean': ['closed_links', 'restore_corner_uv'],
    'lightcut': ['inherit_edges'],
}
target = Path('target/final')
target.mkdir(exist_ok=True, parents=True)
with tempfile.TemporaryDirectory(dir=target) as temp:
    root = Path(temp)
    for item in ('Cargo.toml', 'Cargo.lock'):
        shutil.copy(item, root)
    for folder in ('crates', 'examples/rust'):
        shutil.copytree(folder, root / folder)
    src = root / 'crates/mathdraw-core/src/operations'
    with (src / 'mod.rs').open('a') as file:
        file.write('''
struct Clock(&'static str, std::time::Instant);
impl Drop for Clock {
    fn drop(&mut self) {eprintln!("stage {} {}", self.0, self.1.elapsed().as_nanos());}
}
''')
    for module, names in parts.items():
        file = src / (module + '.rs')
        text = file.read_text()
        for name in names:
            pos = text.index('{', text.index('fn ' + name + '(')) + 1
            text = text[:pos] + f'\nlet _clock = super::Clock("{name}",std::time::Instant::now());\n' + text[pos:]
        file.write_text(text)
    out = Path(os.environ.get('STAGE_TARGET', root / 'target'))
    subprocess.run(['cargo', 'build', '--release', '--locked', '--manifest-path', root / 'Cargo.toml',
                    '--target-dir', out, '-p', 'mathdraw-core', '--example', 'kernel_bench'], check=True)
    for i in range(6):
        print(f'iteration {i}', flush=True)
        subprocess.run([out / 'release/examples/kernel_bench'], check=True, stderr=subprocess.STDOUT)
