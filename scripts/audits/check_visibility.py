#!/usr/bin/env python3
"""Reproducible visibility & performance audit runner for MathDraw (Stage A2)."""
import argparse
import hashlib
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from lib.daemon import resolve_cabal_bin, wait_for_socket  # noqa: E402

DEFAULT_CASES = [
    ("06", ["06"]),
    ("15-pantheon-exterior", ["15-pantheon-exterior"]),
    ("16-pantheon-cutaway", ["16-pantheon-cutaway"]),
]


def parse_profile_lines(text: str) -> dict:
    views = []
    cur = {}
    exports = []
    for line in text.splitlines():
        line = line.strip()
        if line.startswith("profile ") and "=" in line:
            kv = dict(re.findall(r"([a-z0-9_]+)=([A-Za-z0-9_.-]+)", line))
            cur.update(kv)
        elif line.startswith("profile_vis "):
            kv = dict(re.findall(r"([a-z0-9_]+)=([A-Za-z0-9_.-]+)", line))
            cur.update(kv)
            views.append(cur)
            cur = {}
        elif line.startswith("profile_export "):
            kv = dict(re.findall(r"([a-z0-9_]+)=([A-Za-z0-9_.-]+)", line))
            exports.append(kv)
    return {"views": views, "exports": exports}


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def stop_proc(proc: subprocess.Popen) -> None:
    if proc.poll() is None:
        os.killpg(proc.pid, signal.SIGTERM)
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            os.killpg(proc.pid, signal.SIGKILL)
            proc.wait()


def render_pdf_png(pdf_path: Path, png_prefix: Path, dpi: int) -> dict:
    out = {}
    if shutil.which("pdftoppm"):
        p = png_prefix.with_name(png_prefix.name + "_poppler")
        res = subprocess.run(
            ["pdftoppm", "-png", "-r", str(dpi), "-singlefile", str(pdf_path), str(p)],
            capture_output=True, text=True,
        )
        out["poppler_ok"] = res.returncode == 0
        if res.returncode == 0:
            out["poppler_png"] = str(p.with_suffix(".png"))
    if shutil.which("mutool"):
        p = png_prefix.with_name(png_prefix.name + "_mupdf.png")
        res = subprocess.run(
            ["mutool", "draw", "-r", str(dpi), "-A", "8", "-o", str(p), str(pdf_path), "1"],
            capture_output=True, text=True,
        )
        out["mupdf_ok"] = res.returncode == 0
        if res.returncode == 0:
            out["mupdf_png"] = str(p)
    return out


def run_case(stress_bin: str, daemon_bin: Path, case_name: str, params: list[str],
             case_dir: Path, timeout: int, dpi: int) -> dict:
    case_dir.mkdir(parents=True, exist_ok=True)
    sock = Path(tempfile.gettempdir()) / f"mathdraw-vis-{os.getpid()}-{case_name}.sock"
    if sock.exists():
        sock.unlink()
    dlog = case_dir / "daemon.log"
    env = os.environ.copy()
    env["MATHDRAW_PROFILE"] = "1"
    env["MATHDRAW_SOCKET"] = str(sock)
    with dlog.open("w") as df:
        daemon = subprocess.Popen(
            [str(daemon_bin), "--socket", str(sock)],
            env=env, stdout=df, stderr=df, start_new_session=True,
        )
    result = {"case": case_name, "params": params, "status": "ok"}
    try:
        wait_for_socket(sock, daemon, 15.0)
        for fmt in ("pdf", "svg"):
            out_dir = case_dir / fmt
            out_dir.mkdir()
            offset = dlog.stat().st_size
            t0 = time.monotonic()
            clog = case_dir / f"client_{fmt}.log"
            with clog.open("w") as cf:
                proc = subprocess.Popen(
                    [stress_bin, str(out_dir), fmt, *params],
                    env=env, stdout=cf, stderr=cf, start_new_session=True,
                )
                try:
                    rc = proc.wait(timeout=timeout)
                except subprocess.TimeoutExpired:
                    stop_proc(proc)
                    result[fmt] = {"status": "timeout", "wall_s": round(time.monotonic() - t0, 3)}
                    result["status"] = "timeout"
                    continue
            wall_s = round(time.monotonic() - t0, 3)
            new_log = dlog.read_text(encoding="utf-8", errors="replace")[offset:]
            out_files = sorted(out_dir.glob(f"*.{fmt}"))
            if rc != 0 or not out_files:
                result[fmt] = {"status": "error", "rc": rc, "wall_s": wall_s}
                result["status"] = "error"
                continue
            artifact = out_files[0]
            entry = {
                "status": "ok",
                "wall_s": wall_s,
                "bytes": artifact.stat().st_size,
                "sha256": sha256_file(artifact),
                "path": str(artifact),
                "profile": parse_profile_lines(new_log),
            }
            if fmt == "pdf":
                renders_dir = case_dir / "renders"
                renders_dir.mkdir(exist_ok=True)
                entry["renders"] = render_pdf_png(artifact, renders_dir / case_name, dpi)
            result[fmt] = entry
    finally:
        stop_proc(daemon)
        if sock.exists():
            sock.unlink()
    return result


def main() -> int:
    ap = argparse.ArgumentParser(description="MathDraw visibility & performance audit runner")
    ap.add_argument("--out", required=True, help="Output directory for logs, artifacts, and report.json")
    ap.add_argument("--cases", nargs="*", help="Stress case names (default: 06, 15-pantheon-exterior, 16-pantheon-cutaway)")
    ap.add_argument("--timeout", type=int, default=180, help="Per-format timeout in seconds")
    ap.add_argument("--dpi", type=int, default=144, help="Rasterization DPI for visual checks")
    args = ap.parse_args()

    out_dir = Path(args.out)
    if out_dir.exists() and any(out_dir.iterdir()):
        print(f"ERROR: output directory {out_dir} already exists and is non-empty", file=sys.stderr)
        return 2
    out_dir.mkdir(parents=True, exist_ok=True)

    daemon_bin = ROOT / "target/release/mathdraw-daemon"
    if not daemon_bin.is_file():
        print(f"ERROR: release daemon not found at {daemon_bin}; run cargo build --release first", file=sys.stderr)
        return 2
    stress_bin = resolve_cabal_bin("mathdraw-stress", ROOT, os.environ.copy())

    selected = [(c, [c]) for c in args.cases] if args.cases else DEFAULT_CASES
    report = {"out_dir": str(out_dir), "dpi": args.dpi, "timeout_s": args.timeout, "cases": []}
    failed = False
    for name, params in selected:
        print(f"[audit] running {name} ...", flush=True)
        res = run_case(stress_bin, daemon_bin, name, params, out_dir / name, args.timeout, args.dpi)
        report["cases"].append(res)
        pdf_s = res.get("pdf", {}).get("wall_s", "-")
        pdf_st = res.get("pdf", {}).get("status", "-")
        print(f"[audit] {name}: status={res['status']} pdf={pdf_st} ({pdf_s}s)", flush=True)
        if res["status"] != "ok":
            failed = True

    (out_dir / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
