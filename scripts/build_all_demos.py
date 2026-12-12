#!/usr/bin/env python3
"""One-click builder and runner for all Rust and Haskell demos in vector-math-draw."""

import argparse
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path
from typing import List, Tuple


def parse_cabal_executables(cabal_path: Path) -> List[Tuple[str, str]]:
    """Parse (executable_name, main_is_file) pairs from haskell/mathdraw.cabal."""
    results: List[Tuple[str, str]] = []
    current_exec = None
    for raw_line in cabal_path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        m_exec = re.match(r"^executable\s+(\S+)", line)
        if m_exec:
            current_exec = m_exec.group(1)
            continue
        if current_exec is not None:
            if line.startswith(("library", "test-suite", "benchmark")):
                current_exec = None
                continue
            m_main = re.match(r"^main-is:\s*(\S+)", line)
            if m_main:
                results.append((current_exec, m_main.group(1)))
                current_exec = None
    return results


def run_cmd(cmd: List[str], cwd: Path, env: dict, label: str) -> float:
    t0 = time.monotonic()
    proc = subprocess.run(cmd, cwd=str(cwd), env=env, text=True)
    dt = time.monotonic() - t0
    if proc.returncode != 0:
        raise RuntimeError(f"{label} failed with exit code {proc.returncode}: {' '.join(cmd)}")
    return dt


def resolve_cabal_bin(name: str, haskell_dir: Path, env: dict) -> Path:
    """Resolve compiled executable path via `cabal -v0 list-bin exe:<name>`."""
    cmd = ["cabal", "-v0", "list-bin", f"exe:{name}"]
    proc = subprocess.run(
        cmd,
        cwd=str(haskell_dir),
        env=env,
        text=True,
        capture_output=True,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"cabal list-bin exe:{name} failed ({proc.returncode}): {proc.stderr.strip()}"
        )
    lines = [ln.strip() for ln in proc.stdout.splitlines() if ln.strip()]
    for candidate in reversed(lines):
        p = Path(candidate)
        if p.is_file():
            return p
    if lines:
        return Path(lines[-1])
    raise RuntimeError(f"cabal list-bin returned empty path for exe:{name}")


def wait_for_socket(sock_path: Path, proc: subprocess.Popen, timeout_s: float = 10.0) -> None:
    deadline = time.monotonic() + timeout_s
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"mathdraw-daemon exited early with code {proc.returncode}")
        if sock_path.exists():
            return
        time.sleep(0.05)
    raise RuntimeError(f"Timed out waiting for mathdraw-daemon socket: {sock_path}")



def verify_fresh_outputs(src_text: str, run_cwd: Path, start_wall: float, name: str) -> None:
    """Verify every review/*.pdf or review/*.svg output referenced in the demo was freshly written."""
    targets = sorted(set(re.findall(r'"((?:\.\./)?review/[^"]+\.(?:pdf|svg))"', src_text)))
    for rel in targets:
        out_path = (run_cwd / rel).resolve()
        if not out_path.is_file():
            raise RuntimeError(f"{name}: expected output not created: {out_path}")
        st = out_path.stat()
        if st.st_size == 0:
            raise RuntimeError(f"{name}: output file is empty: {out_path}")
        if st.st_mtime < start_wall - 1.0:
            raise RuntimeError(f"{name}: output file was NOT refreshed (stale mtime): {out_path}")


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Build and run all vector-math-draw Rust & Haskell demos."
    )
    parser.add_argument("--skip-rust-build", action="store_true", help="Skip cargo release build.")
    parser.add_argument("--skip-rust-demos", action="store_true", help="Skip standalone Rust demos.")
    parser.add_argument("--skip-haskell", action="store_true", help="Skip Haskell EDSL demos.")
    parser.add_argument("--test", action="store_true", help="Run cargo test and Haskell DualSpec.")
    parser.add_argument("--filter", type=str, default="", help="Only run demos containing substring.")
    parser.add_argument(
        "--socket",
        type=str,
        default="/tmp/mathdraw-daemon.sock",
        help="Unix domain socket path for temporary mathdraw-daemon.",
    )
    hs_backend = parser.add_mutually_exclusive_group()
    hs_backend.add_argument(
        "--use-cabal",
        action="store_true",
        help="Force building Haskell demos with cabal (default when cabal is in PATH).",
    )
    hs_backend.add_argument(
        "--use-ghc",
        action="store_true",
        help="Force direct ghc compilation using globally installed packages.",
    )
    args = parser.parse_args()

    repo_root = Path(__file__).resolve().parent.parent
    haskell_dir = repo_root / "haskell"
    cabal_file = haskell_dir / "mathdraw.cabal"
    review_dir = repo_root / "review"
    review_dir.mkdir(parents=True, exist_ok=True)

    env = os.environ.copy()
    cargo_target = Path(env.get("CARGO_TARGET_DIR", str(repo_root / "target")))
    release_dir = cargo_target / "release"
    summary: List[Tuple[str, str, float]] = []

    # 1. Optional Rust tests
    if args.test:
        print("[1/4] Running Rust workspace tests...", flush=True)
        dt = run_cmd(["cargo", "test", "--workspace"], repo_root, env, "cargo test")
        summary.append(("cargo-test", "PASS", dt))

    # 2. Build Rust workspace (release)
    if not args.skip_rust_build:
        print("[2/4] Building Rust workspace (--release)...", flush=True)
        dt = run_cmd(["cargo", "build", "--release", "--workspace"], repo_root, env, "cargo build")
        summary.append(("cargo-build-release", "PASS", dt))

    # 3. Run standalone Rust demos
    if not args.skip_rust_demos:
        rust_demos = [
            ("rust-mathdraw-export", release_dir / "mathdraw-export"),
            ("rust-phase1-demo", release_dir / "phase1_demo"),
        ]
        for name, bin_path in rust_demos:
            if args.filter and args.filter.lower() not in name.lower():
                continue
            if not bin_path.exists():
                raise RuntimeError(f"Missing Rust demo binary: {bin_path}")
            print(f"[3/4] Running {name}...", flush=True)
            dt = run_cmd([str(bin_path)], repo_root, env, name)
            summary.append((name, "PASS", dt))

    # 4. Compile & run all Haskell demos against a managed mathdraw-daemon
    if not args.skip_haskell:
        hs_demos = parse_cabal_executables(cabal_file)
        if args.filter:
            hs_demos = [
                (name, main_hs)
                for (name, main_hs) in hs_demos
                if args.filter.lower() in name.lower() or args.filter.lower() in main_hs.lower()
            ]

        has_cabal = shutil.which("cabal") is not None
        if args.use_cabal and not has_cabal:
            raise RuntimeError("--use-cabal requested, but `cabal` was not found in PATH.")
        use_cabal = False if args.use_ghc else has_cabal

        build_cache = repo_root / ".build_demos_cache"
        shared_obj = build_cache / "shared_obj"
        shared_obj.mkdir(parents=True, exist_ok=True)

        if args.test:
            print("[4/4] Running Haskell DualSpec...", flush=True)
            if use_cabal:
                dt = run_cmd(["cabal", "test", "mathdraw-test"], haskell_dir, env, "cabal test")
            else:
                for leftover in (shared_obj / "Main.o", shared_obj / "Main.hi"):
                    if leftover.exists():
                        leftover.unlink()
                spec_bin = build_cache / "dual_spec"
                t0 = time.monotonic()
                run_cmd(
                    [
                        "ghc",
                        "-XHaskell2010",
                        "-Wall",
                        "-Werror",
                        f"-i{haskell_dir / 'src'}",
                        "-outputdir",
                        str(shared_obj),
                        "-o",
                        str(spec_bin),
                        str(haskell_dir / "test" / "DualSpec.hs"),
                    ],
                    repo_root,
                    env,
                    "ghc DualSpec",
                )
                run_cmd([str(spec_bin)], repo_root, env, "DualSpec")
                dt = time.monotonic() - t0
            summary.append(("haskell-dual-spec", "PASS", dt))

        if hs_demos:
            # In cabal mode, compile all selected executables in one parallel invocation.
            cabal_bins = {}
            if use_cabal:
                targets = [f"exe:{name}" for name, _ in hs_demos]
                print(
                    f"[4/4] Building {len(targets)} Haskell demo(s) with cabal...",
                    flush=True,
                )
                dt = run_cmd(
                    ["cabal", "build"] + targets,
                    haskell_dir,
                    env,
                    "cabal build",
                )
                summary.append(("cabal-build-demos", "PASS", dt))
                for name, _ in hs_demos:
                    cabal_bins[name] = resolve_cabal_bin(name, haskell_dir, env)

            daemon_bin = release_dir / "mathdraw-daemon"
            if not daemon_bin.exists():
                raise RuntimeError(f"Missing mathdraw-daemon binary: {daemon_bin}")

            sock_path = Path(args.socket)
            if sock_path.exists():
                sock_path.unlink()

            daemon_log = build_cache / "mathdraw-daemon.log"
            with daemon_log.open("w", encoding="utf-8") as log_f:
                daemon_proc = subprocess.Popen(
                    [str(daemon_bin), "--socket", str(sock_path)],
                    cwd=str(repo_root),
                    env=env,
                    stdout=log_f,
                    stderr=subprocess.STDOUT,
                )
            try:
                wait_for_socket(sock_path, daemon_proc)
                demo_env = env.copy()
                demo_env["MATHDRAW_SOCKET"] = str(sock_path)

                for idx, (name, main_hs) in enumerate(hs_demos, 1):
                    src_path = haskell_dir / "app" / main_hs
                    src_text = src_path.read_text(encoding="utf-8")
                    # Demos using "../review/..." expect cwd=haskell/; others expect cwd=repo_root.
                    run_cwd = haskell_dir if "../review/" in src_text else repo_root
                    t0 = time.monotonic()
                    start_wall = time.time()
                    if use_cabal:
                        print(f"[4/4] ({idx}/{len(hs_demos)}) Running {name} ({main_hs})...", flush=True)
                        run_cmd([str(cabal_bins[name])], run_cwd, demo_env, name)
                    else:
                        print(
                            f"[4/4] ({idx}/{len(hs_demos)}) Building & running {name} ({main_hs})...",
                            flush=True,
                        )
                        for leftover in (shared_obj / "Main.o", shared_obj / "Main.hi"):
                            if leftover.exists():
                                leftover.unlink()
                        bin_out = build_cache / name
                        run_cmd(
                            [
                                "ghc",
                                "-XHaskell2010",
                                "-Wall",
                                "-Werror",
                                f"-i{haskell_dir / 'src'}",
                                "-outputdir",
                                str(shared_obj),
                                "-o",
                                str(bin_out),
                                str(src_path),
                            ],
                            repo_root,
                            demo_env,
                            f"ghc {name}",
                        )
                        run_cmd([str(bin_out)], run_cwd, demo_env, name)
                    dt = time.monotonic() - t0
                    verify_fresh_outputs(src_text, run_cwd, start_wall, name)
                    summary.append((name, "PASS", dt))
            finally:
                daemon_proc.terminate()
                try:
                    daemon_proc.wait(timeout=3.0)
                except subprocess.TimeoutExpired:
                    daemon_proc.kill()
                    daemon_proc.wait()
                if sock_path.exists():
                    sock_path.unlink()

    print("\n=== Build & Demo Summary ===")
    total_s = 0.0
    for name, status, dt in summary:
        total_s += dt
        print(f"  {status:4s}  {dt:6.2f}s  {name}")
    print(f"Total: {len(summary)} tasks passed in {total_s:.2f}s")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        sys.exit(1)
