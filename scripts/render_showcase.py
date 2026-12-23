#!/usr/bin/env python3
"""Generate and compact the pure-vector SMIL SVG showcase animations in assets/animations/."""

from __future__ import annotations

import argparse
import os
import shutil
import sys
import tempfile
import time
import zipfile
from dataclasses import dataclass
from pathlib import Path
from typing import Dict, List, Tuple

from lib.animations import Animation, build_haskell_animation
from lib.daemon import managed_daemon, run_cmd
from lib.showcase_svg import compact_smil_svg, pack_frames_to_smil_svg


@dataclass(frozen=True)
class ShowcaseSpec:
    name: str
    output_rel: str
    kind: str  # "haskell_anim" or "stress_dodeca"
    source: str
    frames: int
    fps: float
    decimals: int
    ping_pong: bool = False
    end_hold: int = 1


SHOWCASES: Tuple[ShowcaseSpec, ...] = (
    ShowcaseSpec(
        name="sphere-eversion",
        output_rel="assets/animations/sphere-eversion.svg",
        kind="haskell_anim",
        source="examples/plain/haskell/SphereEversionAnim.hs",
        frames=21,
        fps=10.0,
        decimals=1,
        ping_pong=True,
        end_hold=2,
    ),
    ShowcaseSpec(
        name="genus-morph",
        output_rel="assets/animations/genus-morph.svg",
        kind="haskell_anim",
        source="examples/plain/haskell/GenusMorphAnim.hs",
        frames=36,
        fps=9.0,
        decimals=1,
        ping_pong=False,
    ),
    ShowcaseSpec(
        name="dodecahedron-unfolding",
        output_rel="assets/animations/dodecahedron-unfolding.svg",
        kind="stress_dodeca",
        source="examples/plain/stress/DodecaNetDemo.hs",
        frames=70,
        fps=20.0,
        decimals=1,
        ping_pong=False,
    ),
)


def _deflate_size(path: Path) -> int:
    with tempfile.NamedTemporaryFile(suffix=".zip", delete=True) as tmp:
        with zipfile.ZipFile(tmp.name, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
            zf.write(path, path.name)
        return Path(tmp.name).stat().st_size


def _render_haskell_showcase(
    repo_root: Path,
    spec: ShowcaseSpec,
    env: Dict[str, str],
    session: Dict[str, str],
    use_ghc: bool,
) -> float:
    t0 = time.monotonic()
    job = Animation(
        name=spec.name,
        source=spec.source,
        sample=(spec.frames, int(spec.fps), 0, 0),
        full=(spec.frames, int(spec.fps), 0, 0),
    )
    binary = build_haskell_animation(repo_root, job, env, run_cmd, use_ghc)
    with tempfile.TemporaryDirectory(prefix=f"mathdraw-showcase-{spec.name}-") as tmp_dir:
        tmp_path = Path(tmp_dir)
        run_cmd(
            [binary, "showcase", str(tmp_path), str(spec.frames)],
            repo_root,
            session,
            f"render {spec.name} ({spec.frames} frames)",
        )
        frame_files = sorted(tmp_path.glob("frame-*.svg"))
        if len(frame_files) != spec.frames:
            raise RuntimeError(f"{spec.name}: expected {spec.frames} frames, got {len(frame_files)}")
        out_path = repo_root / spec.output_rel
        pack_frames_to_smil_svg(
            frame_files,
            out_path,
            fps=spec.fps,
            decimals=spec.decimals,
            ping_pong=spec.ping_pong,
            end_hold=spec.end_hold,
        )
    return time.monotonic() - t0


def _render_dodeca_showcase(
    repo_root: Path,
    spec: ShowcaseSpec,
    env: Dict[str, str],
    skip_rust_build: bool,
) -> float:
    t0 = time.monotonic()
    _ = skip_rust_build
    cargo_target = Path(env.get("CARGO_TARGET_DIR", str(repo_root / "target"))).absolute()
    stress_root = cargo_target / "stress"
    before = set(stress_root.glob("**/10-anim.svg")) if stress_root.is_dir() else set()
    cmd = [sys.executable, "-B", "scripts/render_stress.py", "--figure", "10", "--format", "svg"]
    run_cmd(cmd, repo_root, env, "render dodecahedron-unfolding")
    after = sorted(
        (set(stress_root.glob("**/10-anim.svg")) - before) or set(stress_root.glob("**/10-anim.svg")),
        key=lambda x: x.stat().st_mtime,
    )
    if not after:
        raise RuntimeError(f"Expected stress animation SVG under {stress_root}/*/10-anim.svg")
    raw_svg = after[-1]
    out_path = repo_root / spec.output_rel
    compact_smil_svg(raw_svg, out_path, fps=spec.fps, decimals=spec.decimals)
    return time.monotonic() - t0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--filter", type=str, default="", help="Only render showcase animations matching substring.")
    parser.add_argument("--skip-rust-build", action="store_true", help="Skip cargo release build of mathdraw-daemon.")
    parser.add_argument("--socket", type=str, default=None, help="Unix socket path for temporary mathdraw-daemon.")
    hs_backend = parser.add_mutually_exclusive_group()
    hs_backend.add_argument("--use-cabal", action="store_true", help="Force cabal build for Haskell animations.")
    hs_backend.add_argument("--use-ghc", action="store_true", help="Force direct ghc compilation.")
    args = parser.parse_args()

    selected = [s for s in SHOWCASES if not args.filter or args.filter in s.name]
    if not selected:
        parser.error(f"No showcase animation matches --filter {args.filter!r}.")

    repo_root = Path(__file__).resolve().parents[1]
    env = os.environ.copy()
    cargo_target = Path(env.get("CARGO_TARGET_DIR", str(repo_root / "target"))).absolute()
    release_dir = cargo_target / "release"

    if not args.skip_rust_build:
        run_cmd(
            ["cargo", "build", "--release", "--locked", "-p", "mathdraw-daemon"],
            repo_root,
            env,
            "cargo build daemon",
        )

    hs_specs = [s for s in selected if s.kind == "haskell_anim"]
    dodeca_specs = [s for s in selected if s.kind == "stress_dodeca"]
    summary: List[Tuple[str, Path, float]] = []

    if hs_specs:
        use_cabal = not args.use_ghc and shutil.which("cabal") is not None
        if args.use_cabal and not use_cabal:
            raise RuntimeError("cabal is not available")
        if use_cabal:
            run_cmd(["cabal", "build", "--offline", "lib:mathdraw-lab"], repo_root / "lab", env, "lab build")
        with managed_daemon(repo_root, release_dir, env, args.socket) as session:
            for spec in hs_specs:
                dt = _render_haskell_showcase(repo_root, spec, env, session, not use_cabal)
                summary.append((spec.name, repo_root / spec.output_rel, dt))

    for spec in dodeca_specs:
        dt = _render_dodeca_showcase(repo_root, spec, env, skip_rust_build=True)
        summary.append((spec.name, repo_root / spec.output_rel, dt))

    print("\n=== README Showcase Summary ===")
    total_raw = 0
    total_zip = 0
    for name, path, dt in summary:
        raw_sz = path.stat().st_size
        zip_sz = _deflate_size(path)
        total_raw += raw_sz
        total_zip += zip_sz
        print(f"  PASS  {dt:6.2f}s  {raw_sz/1024:7.1f} KiB raw  ({zip_sz/1024:6.1f} KiB zip)  {path.relative_to(repo_root)}")
    print(f"Total showcase assets: {total_raw/1024:.1f} KiB raw ({total_zip/1024:.1f} KiB deflated)")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        sys.exit(1)
