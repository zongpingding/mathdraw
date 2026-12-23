#!/usr/bin/env python3
"""Run repository verification suites (hygiene, Rust workspace tests, Haskell DualSpec, review script tests)."""

import argparse
import os
from pathlib import Path
import shutil
import sys
from typing import List, Tuple

from lib.daemon import ghc_build, managed_daemon, run_cmd

SUITES = ("hygiene", "rust", "haskell", "review")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--only",
        choices=SUITES,
        action="append",
        help="Run only the selected test suite(s) (repeatable). Defaults to all.",
    )
    parser.add_argument("--skip-daemon-build", action="store_true", help="Skip building release daemon for Haskell live tests.")
    hs_backend = parser.add_mutually_exclusive_group()
    hs_backend.add_argument("--use-cabal", action="store_true", help="Force cabal test for Haskell suite.")
    hs_backend.add_argument("--use-ghc", action="store_true", help="Force direct ghc compilation for DualSpec.")
    args = parser.parse_args()

    selected = set(args.only or SUITES)
    repo_root = Path(__file__).resolve().parents[1]
    env = os.environ.copy()
    cargo_target = Path(env.get("CARGO_TARGET_DIR", str(repo_root / "target"))).absolute()
    release_dir = cargo_target / "release"
    summary: List[Tuple[str, float]] = []

    if "hygiene" in selected:
        print("[1/4] Running source hygiene checks...", flush=True)
        dt = run_cmd([sys.executable, "-B", "scripts/check_hygiene.py"], repo_root, env, "check_hygiene")
        summary.append(("hygiene", dt))

    if "rust" in selected:
        print("[2/4] Running Rust workspace tests...", flush=True)
        dt = run_cmd(["cargo", "test", "--workspace", "--locked"], repo_root, env, "cargo test")
        summary.append(("rust-workspace", dt))

    if "haskell" in selected:
        print("[3/4] Running Haskell test suite (with live daemon)...", flush=True)
        if not args.skip_daemon_build:
            run_cmd(
                ["cargo", "build", "--release", "--locked", "-p", "mathdraw-daemon", "-p", "mathdraw-cas-worker"],
                repo_root,
                env,
                "cargo build daemon",
            )
        use_cabal = not args.use_ghc and shutil.which("cabal") is not None
        if args.use_cabal and not use_cabal:
            raise RuntimeError("cabal is not available")
        with managed_daemon(repo_root, release_dir, env) as session:
            cmd = (
                ["cabal", "test", "mathdraw-test", "--test-show-details=direct"]
                if use_cabal
                else [str(ghc_build(repo_root, repo_root / "haskell/test/DualSpec.hs", "dual_spec", env))]
            )
            dt = run_cmd(cmd, repo_root, session, "haskell-test")
            summary.append(("haskell-test", dt))

    if "review" in selected:
        print("[4/4] Running review assembly unit tests...", flush=True)
        dt = run_cmd(
            [sys.executable, "-B", "-m", "unittest", "discover", "-s", "scripts/tests", "-p", "test_review_*.py"],
            repo_root,
            env,
            "review-tests",
        )
        summary.append(("review-tests", dt))

    print("\n=== Verification Summary ===")
    total_s = sum(dt for _, dt in summary)
    for name, dt in summary:
        print(f"  PASS  {dt:6.2f}s  {name}")
    print(f"Total: {len(summary)} suites passed in {total_s:.2f}s")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        sys.exit(1)
