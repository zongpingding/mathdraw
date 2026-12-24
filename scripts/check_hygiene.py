#!/usr/bin/env python3
"""Check repository sources, including new files and excluding build outputs."""
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXCLUDE_DIRS = {"target", ".build_demos_cache", "dist-newstyle", ".git", "__pycache__"}
RUST_TOLERANCE = "crates/mathdraw-core/src/geometry/tolerance.rs"
HS_TOLERANCE = "haskell/src/MathDraw/Core/Tolerance.hs"


def is_repository_root() -> bool:
    try:
        probe = subprocess.run(
            ["git", "rev-parse", "--show-toplevel"], cwd=ROOT,
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
        )
    except FileNotFoundError:
        return False
    return probe.returncode == 0 and Path(probe.stdout.rstrip("\n")).resolve() == ROOT


def list_source_files() -> list[str]:
    if is_repository_root():
        listing = subprocess.check_output(
            ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard",
             "--", "crates", "scripts", "haskell", "examples"],
            cwd=ROOT,
        )
        return sorted(set(os.fsdecode(listing).split("\0")) - {""})
    found: list[str] = []
    for base in ("crates", "scripts", "haskell", "examples"):
        base_dir = ROOT / base
        if not base_dir.is_dir():
            continue
        for root, dirs, files in os.walk(base_dir):
            dirs[:] = sorted(d for d in dirs if d not in EXCLUDE_DIRS)
            for fname in sorted(files):
                rel = (Path(root) / fname).relative_to(ROOT).as_posix()
                found.append(rel)
    return found


def core_rpc_errors(root: Path = ROOT) -> list[str]:
    patterns = {
        "crates/mathdraw-daemon/src/lib.rs": r"pub const CORE_RPC_VERSION: u32 = (\d+);",
        "haskell/src/MathDraw/Core/Session.hs": r'"RequireProtocol".*?"version", MpUInt (\d+)',
        "scripts/text_audit/session.py": r"^CORE_RPC_VERSION = (\d+)$",
    }
    versions = {path: re.findall(pattern, (root / path).read_text(encoding="utf-8"), re.MULTILINE)
                for path, pattern in patterns.items()}
    if any(len(v) != 1 for v in versions.values()) or len({v[0] for v in versions.values()}) != 1:
        return [f"Missing or inconsistent Core RPC versions: {versions}"]
    return []


def cas_protocol_errors(root: Path = ROOT) -> list[str]:
    patterns = {
        "crates/mathdraw-cas-worker/src/protocol.rs": r"pub const VERSION: u8 = (\d+);",
        "scripts/text_audit/session.py": r"^CAS_PROTOCOL_VERSION = (\d+)$",
        "docs/CAS_ADAPTER.md": r"CAS (\d+)\)",
    }
    versions = {path: re.findall(pattern, (root / path).read_text(encoding="utf-8"), re.MULTILINE)
                for path, pattern in patterns.items()}
    errs = []
    if any(len(v) != 1 for v in versions.values()) or len({v[0] for v in versions.values()}) != 1:
        errs.append(f"Missing or inconsistent CAS protocol versions: {versions}")
    cli_src = (root / "crates/mathdraw-daemon/src/bin/mathdraw/main.rs").read_text(encoding="utf-8")
    if "const CAS_PROTOCOL_VERSION: u8 = mathdraw_cas_worker::VERSION;" not in cli_src:
        errs.append("CLI main.rs does not bind CAS_PROTOCOL_VERSION to mathdraw_cas_worker::VERSION")
    rel_src = (root / "scripts/tests/test_release.py").read_text(encoding="utf-8")
    if 'parsed_manifest["cas"] == CAS_PROTOCOL_VERSION' not in rel_src:
        errs.append("scripts/tests/test_release.py does not assert CAS_PROTOCOL_VERSION")
    return errs


def shared_tolerance_errors() -> list[str]:
    # Only values with identical physical meaning and defaults are shared.
    pairs = {
        "strokeMiterDefault": "STROKE_MITER_DEFAULT",
        "cutPlaneDefault": "LIGHTCUT_PLANE_EPS",
        "sweepClosureDefault": "SWEEP_CLOSURE_EPS",
        "hlrPierceDefault": "HLR_PIERCE_DEFAULT",
        "arcLengthMin": "ARC_LENGTH_MIN",
        "directionLengthMin": "DIRECTION_LEN_MIN",
        "parallelDotEps": "PARALLEL_DOT_EPS",
        "safeUpCosMax": "SAFE_UP_COS_MAX",
        "fitOrthoHalfHeightMin": "ORTHO_HALF_HEIGHT_MIN",
    }
    rs = (ROOT / RUST_TOLERANCE).read_text(encoding="utf-8")
    hs = (ROOT / HS_TOLERANCE).read_text(encoding="utf-8")
    rust = dict(re.findall(r"const (\w+): f64 = ([\d.eE+-]+);", rs))
    haskell = dict(re.findall(r"(?m)^(\w+) = ([\d.eE+-]+)$", hs))
    return [f"Missing or inconsistent tolerance: {key} / {name}"
            for key, name in pairs.items()
            if key not in haskell or name not in rust or float(haskell[key]) != float(rust[name])]


def haskell_tolerance_errors(name: str, src: str) -> list[str]:
    if not name.startswith("haskell/src/") or name == HS_TOLERANCE:
        return []
    code = re.sub(r'--[^\n]*|\{-[\s\S]*?-\}|"(?:\\.|[^"\\])*"', lambda m: "\n" * m[0].count("\n"), src)
    return [f"{name}:{i} move tolerance to {HS_TOLERANCE}"
            for i, line in enumerate(code.splitlines(), 1) if re.search(r"\b1(?:\.0+)?[eE]-\d+", line)]


def main() -> int:
    rust = []
    errors = []
    for name in list_source_files():
        path = ROOT / name
        if path.suffix not in (".rs", ".hs") or not path.is_file():
            continue
        src = path.read_text(encoding="utf-8")
        if path.suffix == ".rs":
            rust.append(name)
            comments = r'//[^\n]*|/\*[\s\S]*?\*/'
        else:
            errors.extend(haskell_tolerance_errors(name, src))
            if "{-# LANGUAGE" in src:
                errors.append(f"LANGUAGE pragma in {name}")
            comments = r'--[^\n]*|\{-[\s\S]*?-\}'
        for match in re.finditer(comments, src):
            if not match[0].isascii():
                errors.append(f"non-ASCII comment in {name} at byte {match.start()}")
    if not any(re.match(r"crates/[^/]+/src/", path) for path in rust):
        print("HYGIENE CHECK FAILED: no Rust production sources found")
        return 1
    errors.extend(shared_tolerance_errors())
    errors.extend(core_rpc_errors())
    errors.extend(cas_protocol_errors())
    if re.search(r"L\d+", (ROOT / "docs/PRIMITIVES.md").read_text(encoding="utf-8")):
        errors.append("Line-number reference in PRIMITIVES.md")
    result = subprocess.run(
        ["cargo", "run", "--quiet", "--locked", "--manifest-path",
         "scripts/hygiene/Cargo.toml", "--", *rust],
        cwd=ROOT,
    )
    if errors or result.returncode:
        print("HYGIENE CHECK FAILED", *errors, sep="\n")
        return 1
    print(f"HYGIENE CHECK PASSED ({len(rust)} Rust files, <=100 lines, depth <=3)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
