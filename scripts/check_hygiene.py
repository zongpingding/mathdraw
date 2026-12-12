#!/usr/bin/env python3
"""Automated hygiene and AGENTS.md compliance checker for vector-math-draw."""

import os
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def check_ascii() -> list:
    errors = []
    for base in ("crates", "haskell"):
        for p in sorted((ROOT / base).rglob("*")):
            if p.suffix not in (".rs", ".hs") or not p.is_file():
                continue
            data = p.read_bytes()
            non_ascii = [b for b in data if b >= 128]
            if non_ascii:
                errors.append(f"non-ASCII bytes ({len(non_ascii)}) in {p.relative_to(ROOT)}")
    return errors


def check_haskell_pragmas() -> list:
    errors = []
    for p in sorted((ROOT / "haskell").rglob("*.hs")):
        txt = p.read_text(encoding="utf-8")
        if "{-# LANGUAGE" in txt:
            errors.append(f"LANGUAGE pragma forbidden in {p.relative_to(ROOT)}")
    return errors


def check_rust_function_lengths(limit: int = 100) -> list:
    errors = []
    for p in sorted((ROOT / "crates").rglob("*.rs")):
        lines = p.read_text(encoding="utf-8").splitlines()
        i = 0
        while i < len(lines):
            m = re.match(r"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)", lines[i])
            if m:
                start = i
                depth = 0
                started = False
                j = i
                while j < len(lines):
                    for ch in lines[j]:
                        if ch == "{":
                            depth += 1
                            started = True
                        elif ch == "}":
                            depth -= 1
                    if started and depth == 0:
                        break
                    j += 1
                length = j - start + 1
                if length > limit:
                    errors.append(
                        f"fn {m.group(2)} in {p.relative_to(ROOT)}:{start + 1} has {length} lines (> {limit})"
                    )
                i = j + 1
            else:
                i += 1
    return errors


def check_primitives_doc() -> list:
    p = ROOT / "docs" / "PRIMITIVES.md"
    if not p.exists():
        return []
    txt = p.read_text(encoding="utf-8")
    refs = re.findall(r"L\d+", txt)
    if refs:
        return [f"docs/PRIMITIVES.md contains line-number refs: {refs[:5]}"]
    return []


def main() -> int:
    all_errors = []
    all_errors.extend(check_ascii())
    all_errors.extend(check_haskell_pragmas())
    all_errors.extend(check_rust_function_lengths(100))
    all_errors.extend(check_primitives_doc())

    if all_errors:
        print("HYGIENE CHECK FAILED:")
        for e in all_errors:
            print(f"  - {e}")
        return 1

    print("HYGIENE CHECK PASSED: 0 non-ASCII, 0 LANGUAGE pragmas, 0 Rust fns > 100 lines, 0 L-refs.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
