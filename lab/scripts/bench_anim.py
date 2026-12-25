#!/usr/bin/env python3
"""Group 5 Animation Verification & 300-Frame Long-Run Profiler for Work 16 (OrbitMotion).

Verifies:
  1. Out-of-order and repeat frame consistency (0->150->299->0 vs 299->150->0) on SVG SHA-256 & PDF geometry.
  2. Negative contract checks (duplicate node update, unknown node, non-finite transform).
  3. 12-frame smoke + resumable manifest.tsv (delete 2 frames -> re-render only those 2).
  4. Single-session 300-frame PreparedScene long run with dual PDF+SVG output (600 files),
     external /proc/<pid>/status RSS/VmHWM sampling, and MATHDRAW_PROFILE=1 daemon metrics.
Writes lab/evidence/animation.md.
"""
import hashlib
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
LAB_ROOT = REPO_ROOT / "lab"
CLI = LAB_ROOT / "scripts" / "mathdraw-lab"


def sha256_file(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()[:12]


def pdf_page_size(p: Path) -> str:
    out = subprocess.check_output(["pdfinfo", str(p)], text=True)
    for line in out.splitlines():
        if line.startswith("Page size:"):
            return line.split(":", 1)[1].strip()
    return "unknown"


def read_proc_rss_kb(pid: int):
    rss = None
    hwm = None
    try:
        for line in Path(f"/proc/{pid}/status").read_text(encoding="utf-8").splitlines():
            if line.startswith("VmRSS:"):
                rss = int(line.split()[1])
            elif line.startswith("VmHWM:"):
                hwm = int(line.split()[1])
    except OSError:
        pass
    return rss, hwm


def load_cli():
    import importlib.machinery, importlib.util
    cli_path = LAB_ROOT / "scripts" / "mathdraw-lab"
    loader = importlib.machinery.SourceFileLoader("mathdraw_lab_cli", str(cli_path))
    spec = importlib.util.spec_from_loader("mathdraw_lab_cli", loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


def compile_runner() -> Path:
    cli = load_cli()
    build_dir = LAB_ROOT / ".cache" / "orbit_anim_runner"
    build_dir.mkdir(parents=True, exist_ok=True)
    exe = build_dir / "orbit-anim-runner"
    if shutil.which("cabal") is not None:
        cli.ensure_cabal_lib_built(REPO_ROOT, LAB_ROOT)
        cmd = [
            "cabal", "exec", "--", "ghc", "--make", "-O0", "-Wall", "-Werror",
            "-package", "mathdraw-lab",
            "-package", "mathdraw",
            "-package", "directory",
            "-i" + str(LAB_ROOT / "demos"),
            "-odir", str(build_dir),
            "-hidir", str(build_dir),
            "-o", str(exe),
            str(LAB_ROOT / "scripts" / "OrbitAnimRunner.hs"),
        ]
        run_cwd = str(LAB_ROOT)
    else:
        db_dir = cli.ensure_ghc_pkg_db(REPO_ROOT, LAB_ROOT)
        cmd = [
            "ghc", "--make", "-O0", "-Wall", "-Werror",
            "-package-db", str(db_dir / "package.db"),
            "-package", "mathdraw-lab-0.1.0.0",
            "-package", "mathdraw-0.1.0.0",
            "-package", "directory",
            "-i" + str(LAB_ROOT / "demos"),
            "-odir", str(build_dir),
            "-hidir", str(build_dir),
            "-o", str(exe),
            str(LAB_ROOT / "scripts" / "OrbitAnimRunner.hs"),
        ]
        run_cwd = str(REPO_ROOT)
    subprocess.run(cmd, cwd=run_cwd, check=True)
    return exe


def write_manifest(out_dir: Path, config_ver: str, total: int):
    lines = ["frame\tconfig_ver\tpdf_path\tsvg_path\tpdf_sha\tsvg_sha\tstatus\n"]
    for i in range(total):
        pdf = out_dir / f"frame_{i:03d}.pdf"
        svg = out_dir / f"frame_{i:03d}.svg"
        if pdf.exists() and svg.exists() and pdf.stat().st_size > 100 and svg.stat().st_size > 100:
            lines.append(f"{i}\t{config_ver}\t{pdf.name}\t{svg.name}\t{sha256_file(pdf)}\t{sha256_file(svg)}\tOK\n")
        else:
            lines.append(f"{i}\t{config_ver}\t{pdf.name}\t{svg.name}\t-\t-\tMISSING\n")
    (out_dir / "manifest.tsv").write_text("".join(lines), encoding="utf-8")


def missing_from_manifest(out_dir: Path, config_ver: str, total: int):
    mpath = out_dir / "manifest.tsv"
    if not mpath.exists():
        return list(range(total))
    rows = {}
    for line in mpath.read_text(encoding="utf-8").splitlines()[1:]:
        parts = line.split("\t")
        if len(parts) >= 7:
            rows[int(parts[0])] = parts
    todo = []
    for i in range(total):
        r = rows.get(i)
        pdf = out_dir / f"frame_{i:03d}.pdf"
        svg = out_dir / f"frame_{i:03d}.svg"
        if (
            r is None
            or r[1] != config_ver
            or r[6] != "OK"
            or not pdf.exists()
            or not svg.exists()
            or sha256_file(pdf) != r[4]
            or sha256_file(svg) != r[5]
        ):
            todo.append(i)
    return todo


def main():
    exe = compile_runner()
    sock = f"/tmp/mathdraw-anim-{os.getpid()}.sock"
    if os.path.exists(sock):
        os.unlink(sock)

    daemon_env = os.environ.copy()
    daemon_env["MATHDRAW_PROFILE"] = "1"
    profile_log = Path(f"/tmp/mathdraw-anim-profile-{os.getpid()}.log")
    prof_fh = profile_log.open("w", encoding="utf-8")
    daemon = subprocess.Popen(
        [str(REPO_ROOT / "target" / "release" / "mathdraw-daemon"), "--socket", sock],
        env=daemon_env,
        stdout=prof_fh,
        stderr=prof_fh,
    )
    for _ in range(50):
        if os.path.exists(sock):
            break
        time.sleep(0.1)

    work_dir = Path(tempfile.mkdtemp(prefix="mdlab_anim_"))
    env = os.environ.copy()
    env["MATHDRAW_SOCKET"] = sock

    try:
        # 1. Verify out-of-order, repeat consistency, measurePreparedFrame, and negative contracts
        vdir = work_dir / "verify"
        out_v = subprocess.check_output([str(exe), "verify", str(vdir)], env=env, text=True)
        print(out_v.strip())

        consistency_rows = []
        for idx in (0, 150, 299):
            s_svg = sha256_file(vdir / "seq" / f"frame_{idx:03d}.svg")
            o_svg = sha256_file(vdir / "ooo" / f"frame_{idx:03d}.svg")
            s_sz = pdf_page_size(vdir / "seq" / f"frame_{idx:03d}.pdf")
            o_sz = pdf_page_size(vdir / "ooo" / f"frame_{idx:03d}.pdf")
            assert s_svg == o_svg, f"Out-of-order SVG mismatch on frame {idx}: {s_svg} vs {o_svg}"
            assert s_sz == o_sz, f"Out-of-order PDF size mismatch on frame {idx}: {s_sz} vs {o_sz}"
            consistency_rows.append((idx, s_svg, o_svg, s_sz))
        rep0_svg = sha256_file(vdir / "rep" / "frame_000.svg")
        seq0_svg = sha256_file(vdir / "seq" / "frame_000.svg")
        assert rep0_svg == seq0_svg, f"Repeat frame 0 SVG mismatch: {rep0_svg} vs {seq0_svg}"
        print(f"[PASS] Out-of-order & repeat frame 0 SVG SHA-256 identical ({seq0_svg})")

        # 2. 12-frame smoke + resumable manifest test
        smoke_dir = work_dir / "smoke12"
        cfg_ver = "orbit_v1_n12"
        todo1 = missing_from_manifest(smoke_dir, cfg_ver, 12)
        assert len(todo1) == 12
        subprocess.run([str(exe), "sequence", str(smoke_dir), "12", *[str(i) for i in todo1]], env=env, check=True, stdout=subprocess.DEVNULL)
        write_manifest(smoke_dir, cfg_ver, 12)
        assert missing_from_manifest(smoke_dir, cfg_ver, 12) == []

        # Delete 2 frames and verify only those 2 are re-rendered
        (smoke_dir / "frame_004.pdf").unlink()
        (smoke_dir / "frame_009.svg").unlink()
        todo2 = missing_from_manifest(smoke_dir, cfg_ver, 12)
        assert todo2 == [4, 9], f"Expected missing [4, 9], got {todo2}"
        out_resume = subprocess.check_output(
            [str(exe), "sequence", str(smoke_dir), "12", *[str(i) for i in todo2]], env=env, text=True
        ).strip()
        assert "RENDERED_FRAMES=2" in out_resume
        write_manifest(smoke_dir, cfg_ver, 12)
        assert missing_from_manifest(smoke_dir, cfg_ver, 12) == []
        print("[PASS] 12-frame smoke & resumable manifest (re-rendered only missing [4, 9])")

        # 3. Single-session 300-frame long run with dual PDF+SVG output & live RSS sampling
        long_dir = LAB_ROOT / "out" / "group5" / "frames_300"
        if long_dir.exists():
            shutil.rmtree(long_dir)
        long_dir.mkdir(parents=True, exist_ok=True)

        rss_before, _ = read_proc_rss_kb(daemon.pid)
        rss_samples = []
        stop_poll = threading.Event()

        def poll_rss():
            while not stop_poll.is_set():
                r, h = read_proc_rss_kb(daemon.pid)
                if r is not None:
                    rss_samples.append((time.perf_counter(), r, h))
                time.sleep(0.15)

        poller = threading.Thread(target=poll_rss, daemon=True)
        poller.start()
        t0 = time.perf_counter()
        subprocess.run(
            [str(exe), "sequence", str(long_dir), "300", *[str(i) for i in range(300)]],
            env=env,
            check=True,
            stdout=subprocess.DEVNULL,
        )
        total_300_s = time.perf_counter() - t0
        stop_poll.set()
        poller.join(timeout=2)
        rss_after, hwm_after = read_proc_rss_kb(daemon.pid)
        write_manifest(long_dir, "orbit_v1_n300", 300)

        # Compute per-frame timing from file mtimes & output sizes
        pdf_files = sorted(long_dir.glob("frame_*.pdf"))
        svg_files = sorted(long_dir.glob("frame_*.svg"))
        assert len(pdf_files) == 300 and len(svg_files) == 300
        mtimes = [p.stat().st_mtime_ns for p in svg_files]
        frame_dts_ms = [(mtimes[i] - mtimes[i - 1]) / 1e6 for i in range(1, len(mtimes)) if mtimes[i] >= mtimes[i - 1]]
        frame_dts_ms_sorted = sorted(frame_dts_ms)
        p50 = statistics.median(frame_dts_ms_sorted)
        p95 = frame_dts_ms_sorted[int(0.95 * (len(frame_dts_ms_sorted) - 1))]
        avg_ms = (total_300_s * 1000.0) / 300.0
        total_pdf_kb = sum(p.stat().st_size for p in pdf_files) / 1024.0
        total_svg_kb = sum(p.stat().st_size for p in svg_files) / 1024.0

        # Copy 3 representative frames + render triptych & storyboard PDFs
        g5_out = LAB_ROOT / "out" / "group5"
        g5_out.mkdir(parents=True, exist_ok=True)
        shutil.copy2(long_dir / "frame_000.pdf", g5_out / "16_orbit_frame_000.pdf")
        shutil.copy2(long_dir / "frame_150.pdf", g5_out / "16_orbit_frame_150.pdf")
        shutil.copy2(long_dir / "frame_299.pdf", g5_out / "16_orbit_frame_299.pdf")

        subprocess.run(
            ["python3", str(CLI), str(LAB_ROOT / "demos" / "OrbitMotion.hs"), "-o", str(g5_out / "16_orbit_motion_triptych.pdf"), "--both"],
            env=env, check=True,
        )
        subprocess.run(
            ["python3", str(CLI), str(LAB_ROOT / "demos" / "OrbitMotion.hs"), "--target", "storyboard", "-o", str(g5_out / "16_orbit_motion_storyboard.pdf"), "--both"],
            env=env, check=True,
        )

        # Render PNG previews for visual inspection
        for name in ("16_orbit_motion_triptych", "16_orbit_motion_storyboard"):
            subprocess.run(["pdftoppm", "-png", "-r", "150", "-singlefile", str(g5_out / f"{name}.pdf"), str(g5_out / name)], check=True)

        # Capture daemon profile tail
        prof_fh.flush()
        prof_lines = profile_log.read_text(encoding="utf-8").splitlines()
        prof_summary = [ln for ln in prof_lines if "profile" in ln.lower() or "scope" in ln.lower() or "panel" in ln.lower() or "prepare" in ln.lower()][-8:]

        max_rss_kb = max([r for _, r, _ in rss_samples] + [rss_after or 0])
        peak_hwm_kb = max([h for _, _, h in rss_samples if h] + [hwm_after or 0])

        md = f"""# Animation & 300-Frame Long-Run Evidence (`lab/evidence/animation.md`)

Date: 2026-12-20  
Work: `16 OrbitMotion` (`lab/demos/OrbitMotion.hs` + `MathDraw.Lab.Animation`)  
Session model: Single `prepareRig` (`TransferToParent preparedResource`), per-frame `C.withScope C.ReleaseAll`, dual `.pdf` + `.svg` shipout.

## 1. Out-of-Order & Repeat Frame Consistency

| Frame Index | Sequential `[0,150,299]` SVG SHA | Out-of-Order `[299,150,0]` SVG SHA | PDF Page Size | Match |
|---|---|---|---|---|
| 0 | `{consistency_rows[0][1]}` | `{consistency_rows[0][2]}` | {consistency_rows[0][3]} | EXACT |
| 150 | `{consistency_rows[1][1]}` | `{consistency_rows[1][2]}` | {consistency_rows[1][3]} | EXACT |
| 299 | `{consistency_rows[2][1]}` | `{consistency_rows[2][2]}` | {consistency_rows[2][3]} | EXACT |
| 0 (repeat after 299) | `{seq0_svg}` | `{rep0_svg}` | {consistency_rows[0][3]} | EXACT |

## 2. Contract & Resumable Manifest Checks

- `measurePreparedFrame` across representative frames `[0, 150, 299]`: **PASS** (valid non-empty ink bounds).
- Duplicate `FrameUpdate` on `"planet"` in same frame: **PASS** (`LAB_DUPLICATE_NODE_UPDATE`).
- Unknown prepared node `"comet"`: **PASS** (`LAB_UNKNOWN_NODE_NAME`).
- Non-finite `Transform3D` (`NaN`): **PASS** (`LAB_INVALID_TRANSFORM`).
- 12-frame smoke + `manifest.tsv` resume: deleted `frame_004.pdf` and `frame_009.svg` -> reconciled and re-rendered **only 2 frames (`[4, 9]`)**, skipping the 10 intact frames.

## 3. 300-Frame Single-Session Long Run (600 Files: 300 PDF + 300 SVG)

### External OS & Wall-Clock Measurements
- **Total wall time (300 frames, dual PDF+SVG)**: **{total_300_s:.2f} s** (mean **{avg_ms:.1f} ms/frame**)
- **Per-frame delta distribution**: median **{p50:.1f} ms**, p95 **{p95:.1f} ms**, min **{min(frame_dts_ms_sorted):.1f} ms**, max **{max(frame_dts_ms_sorted):.1f} ms**
- **Daemon RSS (`VmRSS`)**: before = **{(rss_before or 0)/1024:.1f} MB**, after 300 frames = **{(rss_after or 0)/1024:.1f} MB**, max sampled = **{max_rss_kb/1024:.1f} MB**, OS peak (`VmHWM`) = **{peak_hwm_kb/1024:.1f} MB**
- **Output footprint**: 300 PDFs = **{total_pdf_kb:.1f} KB** ({total_pdf_kb/300:.1f} KB/frame), 300 SVGs = **{total_svg_kb:.1f} KB** ({total_svg_kb/300:.1f} KB/frame)

### Daemon `MATHDRAW_PROFILE=1` Excerpt
```text
{chr(10).join(prof_summary) if prof_summary else "(no profile lines emitted on stderr)"}
```

## 4. Supported vs Rebuild-Required Capabilities

- **In-place `NodeUpdate` (zero rebuild)**: absolute rigid `Mat4` pose (`translate3d`, `rotate3d`, `rotateAxis3d`, composed via `Motion`) and whole `MaterialSpec` replacement (unset inherits prepared state).
- **Requires scene rebuild**: non-rigid scaling, topology changes, dynamic curves, and visibility toggling.
"""
        (LAB_ROOT / "evidence" / "animation.md").write_text(md, encoding="utf-8")
        print(f"[PASS] 300-frame long run completed in {total_300_s:.2f}s (mean {avg_ms:.1f}ms/frame, RSS {rss_before/1024:.1f}->{rss_after/1024:.1f} MB, peak {peak_hwm_kb/1024:.1f} MB)")
        print("Wrote lab/evidence/animation.md")
    finally:
        shutil.rmtree(work_dir, ignore_errors=True)
        daemon.terminate()
        try:
            daemon.wait(timeout=3)
        except subprocess.TimeoutExpired:
            daemon.kill()
        prof_fh.close()
        if profile_log.exists():
            profile_log.unlink()
        if os.path.exists(sock):
            os.unlink(sock)


if __name__ == "__main__":
    main()
