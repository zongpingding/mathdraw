#!/usr/bin/env python3
"""Check repository sources, including new files and excluding build outputs."""
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def main() -> int:
    listing = subprocess.check_output(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard",
         "--", "crates", "scripts", "haskell"], cwd=ROOT)
    rust = []
    errors = []
    for name in sorted(set(listing.decode().split("\0"))):
        path = ROOT / name
        if path.suffix not in (".rs", ".hs") or not path.is_file():
            continue
        src = path.read_text(encoding="utf-8")
        if path.suffix == ".rs":
            rust.append(name)
            comments = r'//[^\n]*|/\*[\s\S]*?\*/'
        else:
            if "{-# LANGUAGE" in src:
                errors.append(f"LANGUAGE pragma in {name}")
            comments = r'--[^\n]*|\{-[\s\S]*?-\}'
        for match in re.finditer(comments, src):
            if not match[0].isascii():
                errors.append(f"non-ASCII comment in {name} at byte {match.start()}")
    if re.search(r"L\d+", (ROOT / "docs/PRIMITIVES.md").read_text(encoding="utf-8")):
        errors.append("Line-number reference in PRIMITIVES.md")
    result = subprocess.run(["cargo", "run", "--quiet", "--locked", "--manifest-path",
                             "scripts/hygiene/Cargo.toml", "--", *rust], cwd=ROOT)
    if errors or result.returncode:
        print("HYGIENE CHECK FAILED", *errors, sep="\n")
        return 1
    print(f"HYGIENE CHECK PASSED ({len(rust)} Rust files, <=100 lines, depth <=3)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
