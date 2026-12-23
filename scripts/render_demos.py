#!/usr/bin/env python3
"""Build and render static Rust and Haskell demos from examples/ into review/."""

import argparse
import os
from pathlib import Path
import re
import shutil
import sys
from typing import List, Tuple

from lib.daemon import (
    check_file,
    ghc_build,
    managed_daemon,
    parse_cabal_executables,
    resolve_cabal_bin,
    run_cmd,
)


def output_state(src: str, cwd: Path) -> dict:
    names = set(re.findall(r'"(review/[^"]+\.(?:pdf|svg|glb))"', src))
    if not names:
        raise RuntimeError(f"No expected output paths found in demo source for {cwd}")
    return {
        cwd / name: (cwd / name).stat().st_mtime_ns if (cwd / name).exists() else None
        for name in names
    }


def run_demo(binary: Path, name: str, source: str, cwd: Path, env: dict, summary: list, verify: bool) -> None:
    before = output_state(source, cwd)
    dt = run_cmd([str(binary)], cwd, env, name)
    for path, old in before.items():
        if not path.is_file() or not path.stat().st_size or old == path.stat().st_mtime_ns:
            raise RuntimeError(f"{name} did not refresh {path}")
        if verify:
            check_file(path)
    summary.append((name, "PASS", dt))


def discover_haskell_demos(root: Path, substr: str) -> List[Tuple[str, Path]]:
    plain_dir = root / "examples/plain/haskell"
    core_dir = root / "examples/core/haskell"
    plain_demos = parse_cabal_executables(plain_dir / "mathdraw-examples.cabal")
    plain_srcs = {src for _, src in plain_demos}
    core_only = [
        (name, src)
        for name, src in parse_cabal_executables(core_dir / "mathdraw-core-examples.cabal")
        if src not in plain_srcs
    ]
    all_demos = [(name, plain_dir / src) for name, src in plain_demos] + [
        (name, core_dir / src) for name, src in core_only
    ]
    needle = substr.lower()
    return [(name, path) for name, path in all_demos if needle in (name + " " + path.name).lower()]


def run_rust_demos(args, root: Path, release: Path, env: dict, summary: list) -> None:
    for target in ("mathdraw-export", "phase1_demo", "boundary_demo"):
        name = "rust-" + target.replace("_", "-")
        if args.filter and args.filter.lower() not in name.lower():
            continue
        binary = release / target
        if not binary.is_file():
            raise RuntimeError(f"Missing Rust demo binary: {binary}")
        source = (root / "examples/rust/src/bin" / f"{target}.rs").read_text(encoding="utf-8")
        print(f"Running {name}...", flush=True)
        run_demo(binary, name, source, root, env, summary, args.verify_outputs)


def run_haskell_demos(args, root: Path, release: Path, env: dict, summary: list) -> None:
    use_cabal = not args.use_ghc and shutil.which("cabal") is not None
    if args.use_cabal and not use_cabal:
        raise RuntimeError("cabal is not available")
    demos = discover_haskell_demos(root, args.filter)
    if not demos:
        return
    if use_cabal:
        cmd = ["cabal", "build"] + ["exe:" + name for name, _ in demos]
        summary.append(("cabal-build", "PASS", run_cmd(cmd, root, env, "cabal build")))
    with managed_daemon(root, release, env, args.socket) as session:
        for name, path in demos:
            text = path.read_text(encoding="utf-8")
            binary = resolve_cabal_bin(name, root, env) if use_cabal else ghc_build(root, path, name, env)
            print(f"Running {name}...", flush=True)
            run_demo(binary, name, text, root, session, summary, args.verify_outputs)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--skip-rust-build", action="store_true", help="Skip cargo release build.")
    parser.add_argument("--skip-rust", action="store_true", help="Skip standalone Rust demos.")
    parser.add_argument("--skip-haskell", action="store_true", help="Skip Haskell EDSL demos.")
    parser.add_argument("--filter", type=str, default="", help="Only render demos matching substring.")
    parser.add_argument("--socket", type=str, default=None, help="Unix socket path for temporary mathdraw-daemon.")
    parser.add_argument("--verify-outputs", action="store_true", help="Check generated PDF/SVG/GLB readability.")
    hs_backend = parser.add_mutually_exclusive_group()
    hs_backend.add_argument("--use-cabal", action="store_true", help="Force cabal build for Haskell demos.")
    hs_backend.add_argument("--use-ghc", action="store_true", help="Force direct ghc compilation.")
    args = parser.parse_args()

    repo_root = Path(__file__).resolve().parents[1]
    (repo_root / "review").mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    cargo_target = Path(env.get("CARGO_TARGET_DIR", str(repo_root / "target"))).absolute()
    release_dir = cargo_target / "release"
    summary: List[Tuple[str, str, float]] = []

    if not args.skip_rust_build:
        print("Building Rust workspace (--release)...", flush=True)
        dt = run_cmd(["cargo", "build", "--release", "--workspace", "--locked"], repo_root, env, "cargo build")
        summary.append(("cargo-build-release", "PASS", dt))

    if not args.skip_rust:
        run_rust_demos(args, repo_root, release_dir, env, summary)
    if not args.skip_haskell:
        run_haskell_demos(args, repo_root, release_dir, env, summary)

    print("\n=== Static Demo Render Summary ===")
    total_s = sum(dt for _, _, dt in summary)
    for name, status, dt in summary:
        print(f"  {status:4s}  {dt:6.2f}s  {name}")
    print(f"Total: {len(summary)} tasks completed in {total_s:.2f}s")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        sys.exit(1)
