#!/usr/bin/env python3
"""Build and render standalone MDVA vector animation and stress demos into review/animations/."""

import argparse
import os
from pathlib import Path
import shutil
import sys
from typing import List, Tuple

from lib.animations import build_haskell_animation, render_animation, selected
from lib.daemon import check_file, managed_daemon, run_cmd


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--profile",
        choices=("sample", "full"),
        default="sample",
        help="Render short sample animations (default) or full frame-count animations.",
    )
    parser.add_argument("--filter", type=str, default="", help="Only render animations matching substring.")
    parser.add_argument("--skip-rust-build", action="store_true", help="Skip cargo release build.")
    parser.add_argument("--skip-rust", action="store_true", help="Skip Rust animations.")
    parser.add_argument("--skip-haskell", action="store_true", help="Skip Haskell animations.")
    parser.add_argument("--verify-player", action="store_true", help="Verify MDVA decoding via Node.js check script.")
    parser.add_argument("--socket", type=str, default=None, help="Unix socket path for temporary mathdraw-daemon.")
    hs_backend = parser.add_mutually_exclusive_group()
    hs_backend.add_argument("--use-cabal", action="store_true", help="Force cabal build for Haskell animations.")
    hs_backend.add_argument("--use-ghc", action="store_true", help="Force direct ghc compilation.")
    args = parser.parse_args()

    rust_jobs = [] if args.skip_rust else selected(args, True)
    hs_jobs = [] if args.skip_haskell else selected(args, False)
    if not rust_jobs and not hs_jobs:
        parser.error("No animation matches the requested filter and language selection.")

    repo_root = Path(__file__).resolve().parents[1]
    env = os.environ.copy()
    cargo_target = Path(env.get("CARGO_TARGET_DIR", str(repo_root / "target"))).absolute()
    release_dir = cargo_target / "release"
    summary: List[Tuple[str, str, float]] = []

    needs_daemon = any(job.kind == "mdva" for job in hs_jobs)
    if not args.skip_rust_build and needs_daemon:
        dt = run_cmd(
            ["cargo", "build", "--release", "--locked", "-p", "mathdraw-daemon"],
            repo_root,
            env,
            "cargo build daemon",
        )
        summary.append(("cargo-build-daemon", "PASS", dt))

    for job in rust_jobs:
        target = Path(job.source).parent.name
        if not args.skip_rust_build:
            run_cmd(
                ["cargo", "build", "--release", "--locked", "-p", "mathdraw-examples", "--example", target],
                repo_root,
                env,
                job.name,
            )
        cmd = [release_dir / "examples" / target, str(getattr(job, args.profile)[1])]
        dt = render_animation(repo_root, job, args.profile, cmd, env, run_cmd, check_file, args.verify_player)
        summary.append((job.name, "PASS", dt))

    if hs_jobs:
        use_cabal = not args.use_ghc and shutil.which("cabal") is not None
        if args.use_cabal and not use_cabal:
            raise RuntimeError("cabal is not available")
        if use_cabal:
            run_cmd(["cabal", "build", "--offline", "lib:mathdraw-lab"], repo_root / "lab", env, "lab build")
        mdva_jobs = [job for job in hs_jobs if job.kind == "mdva"]
        mp4_jobs = [job for job in hs_jobs if job.kind == "mp4"]
        if mdva_jobs:
            with managed_daemon(repo_root, release_dir, env, args.socket) as session:
                for job in mdva_jobs:
                    binary = build_haskell_animation(repo_root, job, env, run_cmd, not use_cabal)
                    profile_args = ["sample"] if args.profile == "sample" else list(job.full_args)
                    cmd = [binary, *profile_args, "+RTS", "-N2", "-RTS"]
                    runtime = dict(session, MATHDRAW_BIN=str(release_dir / "mathdraw"))
                    dt = render_animation(
                        repo_root, job, args.profile, cmd, runtime, run_cmd, check_file, args.verify_player
                    )
                    summary.append((job.name, "PASS", dt))
        for job in mp4_jobs:
            if shutil.which("ffmpeg") is None:
                raise RuntimeError(f"{job.name} requires ffmpeg in PATH")
            binary = build_haskell_animation(repo_root, job, env, run_cmd, not use_cabal)
            profile_args = ["sample"] if args.profile == "sample" else list(job.full_args)
            cmd = [binary, *profile_args, "+RTS", "-N2", "-RTS"]
            dt = render_animation(
                repo_root, job, args.profile, cmd, env, run_cmd, check_file, args.verify_player
            )
            summary.append((job.name, "PASS", dt))

    print("\n=== Animation Render Summary ===")
    total_s = sum(dt for _, _, dt in summary)
    for name, status, dt in summary:
        print(f"  {status:4s}  {dt:6.2f}s  {name}")
    print(f"Total: {len(summary)} animations completed in {total_s:.2f}s")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        sys.exit(1)
