#!/usr/bin/env python3
"""One-click builder and runner for all Rust and Haskell demos in vector-math-draw."""

import argparse
import json
import struct
import xml.etree.ElementTree as ET
import tempfile
from contextlib import contextmanager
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



def output_state(src: str, cwd: Path) -> dict:
    names = set(re.findall(r'"((?:\.\./)?review/[^"]+\.(?:pdf|svg|glb))"', src))
    if not names:
        raise RuntimeError(f"No expected output paths found in demo source for {cwd}")
    return {cwd / name: (cwd / name).stat().st_mtime_ns if (cwd / name).exists() else None
            for name in names}


def check_glb(path):
    data = path.read_bytes()
    magic, version, size = struct.unpack_from("<4sII", data)
    if (magic, version, size) != (b"glTF", 2, len(data)):
        raise ValueError(f"Invalid GLB header in {path}")
    offset = 12
    for expected in (b"JSON", b"BIN\0"):
        count, kind = struct.unpack_from("<I4s", data, offset)
        offset += 8 + count
        if kind != expected or not count or count % 4 or offset > size:
            raise ValueError(f"Invalid GLB chunk in {path}")
        if kind == b"JSON":
            json.loads(data[20:offset])
    if offset != size:
        raise ValueError(f"Unexpected GLB trailer in {path}")


def check_file(path):
    if path.suffix == ".pdf" and shutil.which("pdfinfo"):
        subprocess.run(["pdfinfo", path], check=True, stdout=subprocess.DEVNULL)
    elif path.suffix == ".svg":
        if ET.parse(path).getroot().tag.split("}")[-1] != "svg":
            raise ValueError(f"Expected SVG root in {path}")
    elif path.suffix == ".glb":
        check_glb(path)


def run_demo(binary, name, source, cwd, env, summary, test):
    before = output_state(source, cwd)
    dt = run_cmd([str(binary)], cwd, env, name)
    for path, old in before.items():
        if not path.is_file() or not path.stat().st_size or old == path.stat().st_mtime_ns:
            raise RuntimeError(f"{name} did not refresh {path}")
        if test:
            check_file(path)
    summary.append((name, "PASS", dt))


def ghc_build(root, src, name, env):
    cache = root / ".build_demos_cache"
    objects = cache / "objects" / name
    objects.mkdir(parents=True, exist_ok=True)
    binary = cache / name
    run_cmd(["ghc", "-XHaskell2010", "-Wall", "-Werror", f"-i{root / 'haskell/src'}",
             "-outputdir", str(objects), "-o", str(binary), str(src)], root, env, name)
    return binary


@contextmanager
def managed_daemon(root, release, env, requested):
    with tempfile.TemporaryDirectory(prefix="mathdraw-") as tmp:
        sock = Path(requested).absolute() if requested else Path(tmp) / "demo.sock"
        if os.path.lexists(sock):
            raise RuntimeError(f"Already in use: {sock}")
        log = root / ".build_demos_cache/mathdraw-daemon.log"
        log.parent.mkdir(exist_ok=True)
        with log.open("w") as stream:
            proc = subprocess.Popen([str(release / "mathdraw-daemon"), "--socket", str(sock)],
                                    cwd=root, env=env, stdout=stream, stderr=subprocess.STDOUT)
        inode = None
        try:
            wait_for_socket(sock, proc)
            inode = sock.lstat().st_ino
            yield dict(env, MATHDRAW_SOCKET=str(sock))
        finally:
            stop_daemon(proc, sock, inode)


def stop_daemon(proc, sock, inode):
    proc.terminate()
    try:
        proc.wait(timeout=3)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()
    if sock.is_socket() and sock.lstat().st_ino == inode:
        sock.unlink()


def run_haskell(args, root, release, env, summary):
    hs = root / "haskell"
    use_cabal = not args.use_ghc and shutil.which("cabal") is not None
    if args.use_cabal and not use_cabal:
        raise RuntimeError("cabal is not available")
    demos = [(name, src) for name, src in parse_cabal_executables(hs / "mathdraw.cabal")
             if args.filter.lower() in (name + " " + src).lower()]
    if args.test:
        cmd = (["cabal", "test", "mathdraw-test"] if use_cabal else
               [str(ghc_build(root, hs / "test/DualSpec.hs", "dual_spec", env))])
        summary.append(("dual-spec", "PASS", run_cmd(cmd, hs, env, "dual-spec")))
    if not demos and not args.test:
        return
    if use_cabal and demos:
        cmd = ["cabal", "build"] + ["exe:" + name for name, _ in demos]
        summary.append(("cabal-build", "PASS", run_cmd(cmd, hs, env, "cabal build")))
    with managed_daemon(root, release, env, args.socket) as session:
        if args.test:
            cmd = (["cabal", "exec", "--", "runghc", "-package=mathdraw", "test/SessionSpec.hs"]
                   if use_cabal else [str(ghc_build(root, hs / "test/SessionSpec.hs", "session_spec", env))])
            summary.append(("session-spec", "PASS", run_cmd(cmd, hs, session, "session-spec")))
        for name, src in demos:
            path = hs / "app" / src
            text = path.read_text()
            binary = resolve_cabal_bin(name, hs, env) if use_cabal else ghc_build(root, path, name, env)
            print(f"Running {name}...", flush=True)
            run_demo(binary, name, text, hs if "../review/" in text else root, session, summary, args.test)


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Build and run all vector-math-draw Rust & Haskell demos."
    )
    parser.add_argument("--skip-rust-build", action="store_true", help="Skip cargo release build.")
    parser.add_argument("--skip-rust-demos", action="store_true", help="Skip standalone Rust demos.")
    parser.add_argument("--skip-haskell", action="store_true", help="Skip Haskell EDSL demos.")
    parser.add_argument("--test", action="store_true", help="Run cargo test, DualSpec, SessionSpec and output checks.")
    parser.add_argument("--filter", type=str, default="", help="Only run demos containing substring.")
    parser.add_argument(
        "--socket",
        type=str,
        default=None,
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

    if args.test and not shutil.which("pdfinfo"):
        print("[WARN] Missing pdfinfo, skipping PDF readability checks", file=sys.stderr)
    repo_root = Path(__file__).resolve().parent.parent
    review_dir = repo_root / "review"
    review_dir.mkdir(parents=True, exist_ok=True)

    env = os.environ.copy()
    cargo_target = Path(env.get("CARGO_TARGET_DIR", str(repo_root / "target"))).absolute()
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
            ("rust-mathdraw-export", release_dir / "mathdraw-export", "main.rs"),
            ("rust-phase1-demo", release_dir / "phase1_demo", "bin/phase1_demo.rs"),
            ("rust-boundary-demo", release_dir / "boundary_demo", "bin/boundary_demo.rs"),
        ]
        for name, bin_path, src in rust_demos:
            if args.filter and args.filter.lower() not in name.lower():
                continue
            if not bin_path.exists():
                raise RuntimeError(f"Missing Rust demo binary: {bin_path}")
            print(f"[3/4] Running {name}...", flush=True)
            text = (repo_root / "crates/mathdraw-export/src" / src).read_text()
            run_demo(bin_path, name, text, repo_root, env, summary, args.test)

    if not args.skip_haskell:
        run_haskell(args, repo_root, release_dir, env, summary)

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
