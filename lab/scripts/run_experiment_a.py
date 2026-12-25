import shutil
#!/usr/bin/env python3
"""Run Experiment A: compare repeated negative control vs shared-draw vs local-ast."""
import hashlib
import importlib.machinery
import importlib.util
import json
import os
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
LAB_ROOT = Path(__file__).resolve().parents[1]
CLI_PATH = LAB_ROOT / "scripts" / "mathdraw-lab"
PROXY_PATH = LAB_ROOT / "scripts" / "op_counter_proxy.py"


def load_cli():
    loader = importlib.machinery.SourceFileLoader("mathdraw_lab_cli", str(CLI_PATH))
    spec = importlib.util.spec_from_loader("mathdraw_lab_cli", loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


def build_experiment_a() -> Path:
    cli = load_cli()
    build_dir = LAB_ROOT / ".cache" / "experiment_a_build"
    build_dir.mkdir(parents=True, exist_ok=True)
    exe = build_dir / "experiment_a"
    t0 = time.perf_counter()
    if shutil.which("cabal") is not None:
        cli.ensure_cabal_lib_built(REPO_ROOT, LAB_ROOT)
        cmd = [
            "cabal", "exec", "--", "ghc", "--make", "-O0", "-Wall", "-Werror",
            "-package", "mathdraw-lab",
            "-package", "mathdraw",
            "-package", "directory",
            "-i" + str(LAB_ROOT / "sandbox"),
            "-odir", str(build_dir),
            "-hidir", str(build_dir),
            "-o", str(exe),
            str(LAB_ROOT / "sandbox" / "ExperimentA.hs"),
        ]
        run_cwd = str(LAB_ROOT)
    else:
        db_dir = cli.ensure_ghc_pkg_db(REPO_ROOT, LAB_ROOT)
        cmd = [
            "ghc", "--make", "-O0", "-Wall", "-Werror",
            "-package-db", str(db_dir / "package.db"),
            "-package", "mathdraw-lab-0.1.0.0",
            "-package", "mathdraw-0.1.0.0",
            "-i" + str(LAB_ROOT / "sandbox"),
            "-odir", str(build_dir),
            "-hidir", str(build_dir),
            "-o", str(exe),
            str(LAB_ROOT / "sandbox" / "ExperimentA.hs"),
        ]
        run_cwd = str(REPO_ROOT)
    subprocess.run(cmd, cwd=run_cwd, check=True)
    compile_ms = (time.perf_counter() - t0) * 1000.0
    print(f"Built ExperimentA in {compile_ms:.1f} ms")
    return exe


def run_one(exe: Path, daemon_sock: Path, work: str, mode: str, tag: str, out_dir: Path):
    proxy_sock = Path(f"/tmp/mdlab-proxy-{work}-{mode}-{tag}-{os.getpid()}.sock")
    report_json = out_dir / f"ops_{work}_{mode}_{tag}.json"
    proxy = subprocess.Popen(
        [sys.executable, str(PROXY_PATH), "--listen", str(proxy_sock), "--upstream", str(daemon_sock), "--report", str(report_json)],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    deadline = time.time() + 5.0
    while time.time() < deadline and not proxy_sock.exists():
        time.sleep(0.02)

    pdf = out_dir / f"expA_{work}_{mode}_{tag}.pdf"
    svg = out_dir / f"expA_{work}_{mode}_{tag}.svg"
    env = os.environ.copy()
    env["MATHDRAW_SOCKET"] = str(proxy_sock)
    env["MATHDRAW_PROFILE"] = "1"
    t0 = time.perf_counter()
    res = subprocess.run([str(exe), work, mode, str(pdf), str(svg)], env=env, capture_output=True, text=True, check=True)
    wall_ms = (time.perf_counter() - t0) * 1000.0

    proxy.terminate()
    proxy.wait(timeout=5)

    ops = json.loads(report_json.read_text(encoding="utf-8"))
    rt_us = sum(int(m) for m in re.findall(r"roundtrip_us=(\d+)", res.stderr))
    frame_bytes = sum(int(m) for m in re.findall(r"frame_bytes=(\d+)", res.stderr))
    root = ET.fromstring(svg.read_text(encoding="utf-8"))
    geom = sum(1 for el in root.iter() if el.tag.split("}")[-1] in ("path", "line", "polygon", "polyline", "rect", "circle"))
    svg_sha = hashlib.sha256(svg.read_bytes()).hexdigest()[:12]
    pdf_sha = hashlib.sha256(pdf.read_bytes()).hexdigest()[:12]
    return {
        "work": work,
        "mode": mode,
        "tag": tag,
        "wall_ms": round(wall_ms, 2),
        "client_roundtrip_ms": round(rt_us / 1000.0, 2),
        "client_frame_bytes": frame_bytes,
        "ops": ops,
        "svg_geom": geom,
        "svg_sha": svg_sha,
        "pdf_sha": pdf_sha,
    }


def main():
    exe = build_experiment_a()
    out_dir = LAB_ROOT / "out" / "experiment_a"
    out_dir.mkdir(parents=True, exist_ok=True)
    cli = load_cli()
    cmd_prefix = cli.resolve_daemon_cmd(REPO_ROOT)

    results = []
    # Cold run (fresh daemon per mode) and warm run (second run on same daemon)
    for work in ("04", "05"):
        for mode in ("repeated", "shared-draw", "local-ast"):
            daemon_sock = Path(f"/tmp/mdlab-expA-d-{work}-{mode}-{os.getpid()}.sock")
            if daemon_sock.exists():
                daemon_sock.unlink()
            denv = os.environ.copy()
            denv["MATHDRAW_PROFILE"] = "1"
            dproc = subprocess.Popen([*cmd_prefix, str(daemon_sock)], env=denv, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            deadline = time.time() + 10.0
            while time.time() < deadline and not cli.can_connect_socket(str(daemon_sock)):
                time.sleep(0.05)
            try:
                cold = run_one(exe, daemon_sock, work, mode, "cold", out_dir)
                warm = run_one(exe, daemon_sock, work, mode, "warm", out_dir)
                results.extend([cold, warm])
            finally:
                dproc.terminate()
                dproc.wait(timeout=5)
                if daemon_sock.exists():
                    daemon_sock.unlink()

    summary_path = out_dir / "summary.json"
    summary_path.write_text(json.dumps(results, indent=2), encoding="utf-8")

    # Assertions required by Section 4.3
    by_key = {(r["work"], r["mode"], r["tag"]): r for r in results}
    for work in ("04", "05"):
        rep = by_key[(work, "repeated", "cold")]
        shd = by_key[(work, "shared-draw", "cold")]
        ast = by_key[(work, "local-ast", "cold")]
        assert shd["ops"].get("Split", 0) == 1, f"Work {work} shared-draw split != 1: {shd['ops']}"
        assert ast["ops"].get("Split", 0) == 1, f"Work {work} local-ast split != 1: {ast['ops']}"
        assert rep["ops"].get("Split", 0) > 1, f"Work {work} repeated split not > 1: {rep['ops']}"
        assert shd["svg_geom"] == ast["svg_geom"] == rep["svg_geom"], (
            f"Work {work} SVG geometry mismatch: {shd['svg_geom']} vs {ast['svg_geom']} vs {rep['svg_geom']}"
        )
        print(
            f"Work {work}: repeated MeshSplit={rep['ops'].get('MeshSplit')} ({rep['wall_ms']}ms cold), "
            f"shared-draw MeshSplit={shd['ops'].get('MeshSplit')} ({shd['wall_ms']}ms cold), "
            f"local-ast MeshSplit={ast['ops'].get('MeshSplit')} ({ast['wall_ms']}ms cold), "
            f"svg_geom={shd['svg_geom']} (identical across all 3)"
        )
    print("EXPERIMENT A PASSED.")


if __name__ == "__main__":
    main()
