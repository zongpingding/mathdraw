"""Shared daemon lifecycle, build, and output-sanity helpers for MathDraw scripts."""

from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import time
from typing import List, Tuple
import xml.etree.ElementTree as ET


def parse_cabal_executables(cabal_path: Path) -> List[Tuple[str, str]]:
    """Parse (executable_name, main_is_file) pairs from a .cabal file."""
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


def resolve_cabal_bin(name: str, root: Path, env: dict) -> Path:
    """Resolve compiled executable path via `cabal -v0 list-bin exe:<name>`."""
    cmd = ["cabal", "-v0", "list-bin", f"exe:{name}"]
    proc = subprocess.run(cmd, cwd=str(root), env=env, text=True, capture_output=True)
    if proc.returncode != 0:
        raise RuntimeError(f"cabal list-bin exe:{name} failed ({proc.returncode}): {proc.stderr.strip()}")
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


def stop_daemon(proc: subprocess.Popen, sock: Path, inode) -> None:
    proc.terminate()
    try:
        proc.wait(timeout=3)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()
    if sock.is_socket() and sock.lstat().st_ino == inode:
        sock.unlink()


@contextmanager
def managed_daemon(root: Path, release: Path, env: dict, requested=None):
    daemon_bin = release / "mathdraw-daemon"
    if not daemon_bin.is_file():
        raise RuntimeError(f"Missing mathdraw-daemon binary: {daemon_bin}")
    with tempfile.TemporaryDirectory(prefix="mathdraw-") as tmp:
        sock = Path(requested).absolute() if requested else Path(tmp) / "demo.sock"
        if os.path.lexists(sock):
            raise RuntimeError(f"Already in use: {sock}")
        log = root / ".build_demos_cache/mathdraw-daemon.log"
        log.parent.mkdir(exist_ok=True)
        print(f"Starting mathdraw-daemon on {sock}...", flush=True)
        with log.open("w") as stream:
            proc = subprocess.Popen(
                [str(daemon_bin), "--socket", str(sock)],
                cwd=root,
                env=env,
                stdout=stream,
                stderr=subprocess.STDOUT,
            )
        inode = None
        try:
            try:
                wait_for_socket(sock, proc)
            except Exception as exc:
                tail = log.read_text(encoding="utf-8", errors="replace")[-1000:].strip()
                raise RuntimeError(f"{exc}\n--- mathdraw-daemon log ---\n{tail}") from exc
            inode = sock.lstat().st_ino
            test_out = Path(tmp) / "dual_spec_out"
            test_out.mkdir(exist_ok=True)
            yield dict(
                env,
                MATHDRAW_SOCKET=str(sock),
                MATHDRAW_TEST_SOCKET=str(sock),
                MATHDRAW_TEST_OUTDIR=str(test_out),
            )
        finally:
            stop_daemon(proc, sock, inode)


def ghc_build(root: Path, src: Path, name: str, env: dict) -> Path:
    cache = root / ".build_demos_cache"
    objects = cache / "objects" / name
    objects.mkdir(parents=True, exist_ok=True)
    binary = cache / name
    run_cmd(
        [
            "ghc", "-XHaskell2010", "-Wall", "-Werror", f"-i{root / 'haskell/src'}",
            "-outputdir", str(objects), "-o", str(binary), str(src),
        ],
        root,
        env,
        name,
    )
    return binary


def check_glb(path: Path) -> None:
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


def check_file(path: Path) -> None:
    if path.suffix == ".pdf" and shutil.which("pdfinfo"):
        subprocess.run(["pdfinfo", path], check=True, stdout=subprocess.DEVNULL)
    elif path.suffix == ".svg":
        if ET.parse(path).getroot().tag.split("}")[-1] != "svg":
            raise ValueError(f"Expected SVG root in {path}")
    elif path.suffix == ".glb":
        check_glb(path)
