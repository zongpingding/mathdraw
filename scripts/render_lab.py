#!/usr/bin/env python3
"""Compile and render Lab demos (lab/demos/) directly into review/lab/ (and optionally review/text/)."""

import argparse
import os
from pathlib import Path
import subprocess
import sys
import time

from lib.daemon import managed_daemon, run_cmd


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--filter", type=str, default="", help="Only render Lab jobs matching substring.")
    parser.add_argument("--skip-rust-build", action="store_true", help="Skip building mathdraw-daemon (--release).")
    parser.add_argument(
        "--with-text-studies",
        action="store_true",
        help="Also render the 9 Lab typography/region studies into review/text/ via lab/scripts/check_text_studies.py.",
    )
    parser.add_argument("--socket", type=str, default=None, help="Unix socket path for temporary mathdraw-daemon.")
    args = parser.parse_args()

    repo_root = Path(__file__).resolve().parents[1]
    env = os.environ.copy()
    cargo_target = Path(env.get("CARGO_TARGET_DIR", str(repo_root / "target"))).absolute()
    release_dir = cargo_target / "release"

    if not args.skip_rust_build:
        run_cmd(["cargo", "build", "--release", "--locked", "-p", "mathdraw-daemon"], repo_root, env, "cargo build daemon")

    sys.path.insert(0, str(repo_root / "lab/scripts"))
    from check_lab import review_jobs, run_cli_figure, verify_pdf_svg

    needle = args.filter.lower()
    jobs = [
        (name, source, target)
        for name, source, target in review_jobs()
        if needle in (name + " " + source.name + " " + target).lower()
    ]
    if not jobs and not args.with_text_studies:
        raise RuntimeError(f"No Lab review jobs match filter: {args.filter!r}")

    out_dir = repo_root / "review/lab"
    out_dir.mkdir(parents=True, exist_ok=True)
    rendered = []
    if jobs:
        with managed_daemon(repo_root, release_dir, env, args.socket) as session:
            sock = Path(session["MATHDRAW_SOCKET"])
            for name, source, target in jobs:
                t0 = time.monotonic()
                pdf = out_dir / f"{name}.pdf"
                print(f"Rendering lab/{name} ({source.name} --target {target})...", flush=True)
                run_cli_figure(sock, source, pdf, target)
                verify_pdf_svg(pdf, pdf.with_suffix(".svg"), name)
                rendered.append((name, time.monotonic() - t0))

    if args.with_text_studies:
        print("Rendering Lab typography/region studies into review/text/...", flush=True)
        run_env = dict(env, MATHDRAW_DAEMON=str(release_dir / "mathdraw-daemon"))
        subprocess.run(
            [sys.executable, "-u", "-B", str(repo_root / "lab/scripts/check_text_studies.py")],
            cwd=repo_root,
            env=run_env,
            check=True,
        )

    print(f"\nRendered {len(rendered)} Lab figures into {out_dir.relative_to(repo_root)}")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        sys.exit(1)
