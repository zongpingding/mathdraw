"""Validate all review files, then print a SHA-256 inventory."""
import hashlib
from pathlib import Path
import sys
import subprocess

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'scripts'))
from build_all_demos import check_file

for path in sorted(Path('review').rglob('*')):
    if path.suffix not in {'.pdf', '.svg', '.glb'}:
        continue
    assert path.is_file() and path.stat().st_size > 0
    check_file(path)
    print(hashlib.sha256(path.read_bytes()).hexdigest(), '  ', path, sep='')
subprocess.run(['pdfinfo', 'review/all_review.pdf'], stdout=sys.stderr, check=True)
