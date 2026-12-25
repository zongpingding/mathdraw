#!/usr/bin/env python3
"""Unified verification harness for MathDraw Lab (--smoke, --all, --bench)."""
import argparse
import hashlib
import importlib.machinery
import importlib.util
import math
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
LAB_ROOT = Path(__file__).resolve().parents[1]
CLI_PATH = LAB_ROOT / "scripts" / "mathdraw-lab"


def load_cli_module():
    loader = importlib.machinery.SourceFileLoader("mathdraw_lab_cli", str(CLI_PATH))
    spec = importlib.util.spec_from_loader("mathdraw_lab_cli", loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


def check_static_hygiene():
    print("[Static] Checking import hygiene, Internal hiding, English comments, complexity & root isolation...")
    plain_re = re.compile(r"\bMathDraw\.Plain\b")
    cjk_re = re.compile(r"[\u4e00-\u9fff]")
    for p in sorted(LAB_ROOT.rglob("*.hs")):
        if any(part in p.parts for part in (".cache", ".ghc-pkg-db", "out", "dist-newstyle")):
            continue
        text = p.read_text(encoding="utf-8")
        if plain_re.search(text):
            raise AssertionError(f"Forbidden MathDraw.Plain import/reference in {p}")
        if cjk_re.search(text):
            raise AssertionError(f"Non-English CJK text found in Haskell source {p}")

    # Check cabal file hides MathDraw.Lab.Internal.*
    cabal_txt = (LAB_ROOT / "mathdraw-lab.cabal").read_text(encoding="utf-8")
    exposed_m = re.search(r"exposed-modules:(.*?)(?:other-modules:|build-depends:)", cabal_txt, re.S)
    if not exposed_m or "MathDraw.Lab.Internal" in exposed_m.group(1):
        raise AssertionError("MathDraw.Lab.Internal must NOT appear in exposed-modules!")
    if "MathDraw.Lab.Internal" not in cabal_txt:
        raise AssertionError("Expected MathDraw.Lab.Internal in other-modules of mathdraw-lab.cabal")

    # Check root cabal.project has no lab reference
    root_proj = REPO_ROOT / "cabal.project"
    if root_proj.exists():
        proj_txt = root_proj.read_text(encoding="utf-8")
        if re.search(r"\blab\b", proj_txt):
            raise AssertionError("Root cabal.project must not reference lab/")

    # Check top-level function length <= 100 lines in lab/src/**/*.hs
    for p in sorted((LAB_ROOT / "src").rglob("*.hs")):
        lines = p.read_text(encoding="utf-8").splitlines()
        cur_fn = None
        cur_start = 0
        for idx, line in enumerate(lines, 1):
            # A signature can start on the line following the function name.
            next_line = lines[idx] if idx < len(lines) else ""
            if re.match(r"^[a-z][A-Za-z0-9_']*\s*::", line + "\n" + next_line):
                if cur_fn and (idx - cur_start) > 100:
                    raise AssertionError(f"Function {cur_fn} in {p.name} exceeds 100 lines ({idx - cur_start}L)")
                cur_fn = line.split("::")[0].strip()
                cur_start = idx
        if cur_fn and (len(lines) - cur_start + 1) > 100:
            raise AssertionError(f"Function {cur_fn} in {p.name} exceeds 100 lines ({len(lines) - cur_start + 1}L)")

    print("  PASS: 0 MathDraw.Plain, Internal hidden, English-only HS, all src functions <= 100L, root cabal.project clean.")


def start_test_daemon(sock_path: Path):
    cli = load_cli_module()
    cmd_prefix = cli.resolve_daemon_cmd(REPO_ROOT)
    if not cmd_prefix:
        raise RuntimeError("No mathdraw-daemon binary available.")
    if sock_path.exists():
        sock_path.unlink()
    proc = subprocess.Popen([*cmd_prefix, str(sock_path)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    deadline = time.time() + 10.0
    while time.time() < deadline:
        if cli.can_connect_socket(str(sock_path)):
            return proc
        time.sleep(0.05)
    proc.terminate()
    raise RuntimeError("Timed out starting test daemon.")


def run_labspec(sock_path: Path) -> int:
    print("[Tests] Running LabSpec unit & live-daemon suite...")
    env = os.environ.copy()
    env["MATHDRAW_SOCKET"] = str(sock_path)
    if shutil.which("cabal"):
        res = subprocess.run(
            ["cabal", "test", "lab-test", "--test-show-details=direct"],
            cwd=str(LAB_ROOT), env=env, capture_output=True, text=True, check=True,
        )
        out = res.stdout + res.stderr
    else:
        cli = load_cli_module()
        db_dir = cli.ensure_ghc_pkg_db(REPO_ROOT, LAB_ROOT)
        test_dir = LAB_ROOT / ".cache" / "labspec_build"
        test_dir.mkdir(parents=True, exist_ok=True)
        exe = test_dir / "labspec"
        subprocess.run(
            [
                "ghc", "--make", "-O0", "-Wall", "-Werror",
                "-package-db", str(db_dir / "package.db"),
                "-package", "mathdraw-0.3.0.0",
                "-i" + str(LAB_ROOT / "src"),
                "-i" + str(LAB_ROOT / "test"),
                "-odir", str(test_dir),
                "-hidir", str(test_dir),
                "-o", str(exe),
                str(LAB_ROOT / "test" / "LabSpec.hs"),
            ],
            cwd=str(REPO_ROOT),
            check=True,
        )
        res = subprocess.run([str(exe)], env=env, capture_output=True, text=True, check=True)
        out = res.stdout + res.stderr
    passed = out.count("[PASS]")
    if "ALL LABSPEC TESTS PASSED." not in out or passed < 38:
        raise AssertionError(f"LabSpec expected >=38 [PASS] checks, got {passed}:\n{out}")
    print(f"  PASS: LabSpec {passed}/{passed} checks passed.")
    return passed


def verify_pdf_svg(pdf_path: Path, svg_path: Path, label: str):
    if not pdf_path.exists() or pdf_path.stat().st_size < 1000:
        raise AssertionError(f"{label}: PDF missing or too small: {pdf_path}")
    if not svg_path.exists() or svg_path.stat().st_size < 500:
        raise AssertionError(f"{label}: SVG missing or too small: {svg_path}")
    info = subprocess.check_output(["pdfinfo", str(pdf_path)], text=True)
    pages_m = re.search(r"Pages:\s+(\d+)", info)
    size_m = re.search(r"Page size:\s+([0-9.]+)\s+x\s+([0-9.]+)\s+pts", info)
    if not pages_m or int(pages_m.group(1)) != 1:
        raise AssertionError(f"{label}: expected 1 PDF page, got:\n{info}")
    w_pt, h_pt = float(size_m.group(1)), float(size_m.group(2))
    if not (math.isfinite(w_pt) and math.isfinite(h_pt) and w_pt > 10 and h_pt > 10):
        raise AssertionError(f"{label}: invalid PDF page size {w_pt}x{h_pt}")

    svg_txt = svg_path.read_text(encoding="utf-8")
    if re.search(r"\b(NaN|Infinity|-Infinity)\b", svg_txt):
        raise AssertionError(f"{label}: non-finite coordinate token in SVG!")
    root = ET.fromstring(svg_txt)
    if not root.tag.endswith("svg"):
        raise AssertionError(f"{label}: SVG root element is {root.tag}, expected svg")
    vb = root.attrib.get("viewBox", "")
    vb_parts = [float(x) for x in vb.split()] if vb else []
    if len(vb_parts) != 4 or not all(math.isfinite(x) for x in vb_parts) or vb_parts[2] <= 0 or vb_parts[3] <= 0:
        raise AssertionError(f"{label}: invalid SVG viewBox '{vb}'")
    ids = {el.attrib["id"] for el in root.iter() if "id" in el.attrib}
    for ref in re.findall(r"url\(#([^)]+)\)", svg_txt):
        if ref not in ids:
            raise AssertionError(f"{label}: dangling SVG ref url(#{ref})")
    geom = sum(1 for el in root.iter() if el.tag.split("}")[-1] in ("path", "line", "polygon", "polyline", "rect", "circle"))
    if geom < 5:
        raise AssertionError(f"{label}: SVG geometry too sparse ({geom})")
    sha = hashlib.sha256(pdf_path.read_bytes()).hexdigest()[:12]
    print(f"  PASS {label:28s}: PDF 1p {w_pt:5.0f}x{h_pt:<4.0f}pt sha={sha} | SVG geom={geom}")
    return {"pages": 1, "w": w_pt, "h": h_pt, "sha": sha, "viewBox": vb, "geom": geom}


def run_cli_figure(sock_path: Path, hs_path: Path, out_pdf: Path, target: str = "figure"):
    env = os.environ.copy()
    env["MATHDRAW_SOCKET"] = str(sock_path)
    cmd = [sys.executable, str(CLI_PATH), str(hs_path), "--target", target, "-o", str(out_pdf), "--both"]
    subprocess.run(cmd, env=env, check=True)


def run_negative_cli_tests(sock_path: Path, tmp_dir: Path):
    print("[Negatives] Running CLI & runtime negative tests (bad target, bad format, bad socket, preserve-on-error)...")
    env = os.environ.copy()
    env["MATHDRAW_SOCKET"] = str(sock_path)

    # 1. Invalid sigma preserves existing PDF
    sentinel = tmp_dir / "sentinel.pdf"
    sentinel.write_bytes(b"%PDF-1.4 SENTINEL\n")
    res = subprocess.run(
        [sys.executable, str(CLI_PATH), str(LAB_ROOT / "demos" / "MultiPanelGaussian.hs"),
         "--target", "invalidSigma", "-o", str(sentinel)],
        env=env, capture_output=True, text=True,
    )
    if res.returncode == 0 or "INVALID_SIGMA" not in res.stderr:
        raise AssertionError(f"Expected INVALID_SIGMA failure, got rc={res.returncode}, stderr={res.stderr}")
    if sentinel.read_bytes() != b"%PDF-1.4 SENTINEL\n":
        raise AssertionError("Failure overwrote existing PDF output!")

    # 2. Invalid target identifier (shell injection / bad syntax)
    res_tgt = subprocess.run(
        [sys.executable, str(CLI_PATH), str(LAB_ROOT / "demos" / "MultiPanelGaussian.hs"),
         "--target", "figure; echo pwn", "-o", str(tmp_dir / "bad_tgt.pdf")],
        env=env, capture_output=True, text=True,
    )
    if res_tgt.returncode == 0:
        raise AssertionError("Expected invalid --target identifier to fail!")

    # 3. Invalid output format (.xyz)
    res_fmt = subprocess.run(
        [sys.executable, str(CLI_PATH), str(LAB_ROOT / "demos" / "MultiPanelGaussian.hs"),
         "-o", str(tmp_dir / "bad_fmt.xyz")],
        env=env, capture_output=True, text=True,
    )
    if res_fmt.returncode == 0:
        raise AssertionError("Expected unsupported .xyz output format to fail!")

    # 4. Explicit bad socket path
    bad_env = os.environ.copy()
    bad_env["MATHDRAW_SOCKET"] = str(tmp_dir / "no-such-daemon.sock")
    res_sock = subprocess.run(
        [sys.executable, str(CLI_PATH), str(LAB_ROOT / "demos" / "MultiPanelGaussian.hs"),
         "-o", str(tmp_dir / "bad_sock.pdf")],
        env=bad_env, capture_output=True, text=True,
    )
    if res_sock.returncode == 0:
        raise AssertionError("Expected explicit nonexistent MATHDRAW_SOCKET to fail!")

    print("  PASS: All 4 negative CLI/socket/format/preservation checks passed.")


def run_space_path_and_watch_test(sock_path: Path, tmp_dir: Path):
    print("[SpacePath & Watch] Testing directory with spaces + live --watch edit & error recovery...")
    space_dir = tmp_dir / "dir with spaces"
    space_dir.mkdir(parents=True, exist_ok=True)
    src = space_dir / "SpaceFigure.hs"
    out_pdf = space_dir / "out fig.pdf"
    good_v1 = """import MathDraw.Lab
figure :: Figure
figure =
  plotWith (strokeOf steelBlue 1.4) Nothing (\\x -> sin x) (-3.14, 3.14)
    |> withAxes |> withTitle "V1" |> withViewport 180 120 |> render2d
"""
    bad_v2 = """import MathDraw.Lab
figure :: Figure
figure = brokenSyntaxHere (
"""
    good_v3 = good_v1.replace('"V1"', '"V3"')
    src.write_text(good_v1, encoding="utf-8")

    # Single-shot in directory with spaces
    run_cli_figure(sock_path, src, out_pdf, "figure")
    verify_pdf_svg(out_pdf, out_pdf.with_suffix(".svg"), "space_path_single")
    sha_v1 = hashlib.sha256(out_pdf.read_bytes()).hexdigest()

    # Live --watch: error preserves V1, fix produces V3
    env = os.environ.copy()
    env["MATHDRAW_SOCKET"] = str(sock_path)
    watch_proc = subprocess.Popen(
        [sys.executable, str(CLI_PATH), str(src), "--watch", "--poll-ms", "80", "--debounce-ms", "80", "-o", str(out_pdf)],
        env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
    )
    try:
        time.sleep(1.5)
        src.write_text(bad_v2, encoding="utf-8")
        time.sleep(1.2)
        if hashlib.sha256(out_pdf.read_bytes()).hexdigest() != sha_v1:
            raise AssertionError("Watch mode corrupted last good PDF on syntax error!")
        src.write_text(good_v3, encoding="utf-8")
        deadline = time.time() + 12.0
        recovered = False
        while time.time() < deadline:
            if out_pdf.exists() and hashlib.sha256(out_pdf.read_bytes()).hexdigest() != sha_v1:
                recovered = True
                break
            time.sleep(0.15)
        if not recovered:
            raise AssertionError("Watch mode did not recover and publish V3 after syntax fix!")
    finally:
        watch_proc.terminate()
        try:
            watch_proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            watch_proc.kill()
    print("  PASS: Space-in-path render + live --watch error preservation & recovery passed.")


def run_smoke():
    check_static_hygiene()
    sock = Path(f"/tmp/mathdraw-lab-smoke-{os.getpid()}.sock")
    daemon = start_test_daemon(sock)
    tmp_dir = Path(tempfile.mkdtemp(prefix="mathdraw_lab_smoke_"))
    try:
        run_labspec(sock)
        print("[Smoke] Rendering smoke figures 01, 02, 02b, 03, 04 (PDF + SVG)...")
        jobs = [
            ("01_multi_panel_gaussian", LAB_ROOT / "demos" / "MultiPanelGaussian.hs", "figure"),
            ("02_quick_plot_2d", LAB_ROOT / "demos" / "QuickPlot2D.hs", "figure"),
            ("02b_envelope", LAB_ROOT / "demos" / "QuickPlot2D.hs", "envelope"),
            ("03_discontinuous_plot", LAB_ROOT / "demos" / "DiscontinuousPlot.hs", "figure"),
            ("04_helix_section_3d", LAB_ROOT / "demos" / "HelixSection3D.hs", "figure"),
        ]
        for name, hs, tgt in jobs:
            pdf = tmp_dir / f"{name}.pdf"
            run_cli_figure(sock, hs, pdf, tgt)
            verify_pdf_svg(pdf, pdf.with_suffix(".svg"), name)
        run_negative_cli_tests(sock, tmp_dir)
        print("SMOKE CHECK PASSED.")
    finally:
        shutil.rmtree(tmp_dir, ignore_errors=True)
        daemon.terminate()
        try:
            daemon.wait(timeout=3)
        except subprocess.TimeoutExpired:
            daemon.kill()
        if sock.exists():
            sock.unlink()


def review_jobs():
    return [
        ("01_multi_panel_gaussian", LAB_ROOT / "demos" / "MultiPanelGaussian.hs", "figure"),
        ("02_quick_plot_2d", LAB_ROOT / "demos" / "QuickPlot2D.hs", "figure"),
        ("02b_envelope", LAB_ROOT / "demos" / "QuickPlot2D.hs", "envelope"),
        ("03_discontinuous_plot", LAB_ROOT / "demos" / "DiscontinuousPlot.hs", "figure"),
        ("04_helix_section_3d", LAB_ROOT / "demos" / "HelixSection3D.hs", "figure"),
        ("05_oblique_section", LAB_ROOT / "demos" / "ObliqueSection.hs", "figure"),
        ("06_cylinder_decal", LAB_ROOT / "demos" / "CylinderDecal.hs", "figure"),
        ("07_tangent_integral", LAB_ROOT / "demos" / "TangentIntegral.hs", "figure"),
        ("08_taylor_family", LAB_ROOT / "demos" / "TaylorFamily.hs", "figure"),
        ("09_geometry_marks", LAB_ROOT / "demos" / "GeometryMarks.hs", "figure"),
        ("10_phase_portrait", LAB_ROOT / "demos" / "PhasePortrait.hs", "figure"),
        ("11_gradient_contours", LAB_ROOT / "demos" / "GradientContours.hs", "figure"),
        ("12_normal_section", LAB_ROOT / "demos" / "NormalSection.hs", "figure"),
        ("12_normal_section_paper", LAB_ROOT / "demos" / "NormalSection.hs", "paper"),
        ("13_wave_split", LAB_ROOT / "demos" / "WaveSplit.hs", "figure"),
        ("14_torus_knot", LAB_ROOT / "demos" / "TorusKnot.hs", "figure"),
        ("15_net_study", LAB_ROOT / "demos" / "NetStudy.hs", "figure"),
        ("16_orbit_triptych", LAB_ROOT / "demos" / "OrbitMotion.hs", "figure"),
        ("16b_orbit_storyboard", LAB_ROOT / "demos" / "OrbitMotion.hs", "storyboard"),
        ("17_transform_comparison", LAB_ROOT / "demos" / "TransformComparison.hs", "figure"),
        ("18_theme_showcase", LAB_ROOT / "demos" / "ThemeShowcase.hs", "figure"),
        ("19_euclid_showcase", LAB_ROOT / "demos" / "EuclidShowcase.hs", "figure"),
        ("20_advanced_euclid", LAB_ROOT / "demos" / "AdvancedEuclid.hs", "figure"),
        ("21_geometric_scene", LAB_ROOT / "demos" / "GeometricSceneShowcase.hs", "figure"),
        ("22_auto_label_showcase", LAB_ROOT / "demos" / "AutoLabelShowcase.hs", "figure"),
        ("23_coaxial_pencils_showcase", LAB_ROOT / "demos" / "CoaxialPencilsShowcase.hs", "figure"),
        ("style_01_paper", LAB_ROOT / "demos" / "StyleReplications.hs", "gauss01Paper"),
        ("style_07_textbook", LAB_ROOT / "demos" / "StyleReplications.hs", "work07Textbook"),
    ]


def run_all():
    check_static_hygiene()
    sock = Path(f"/tmp/mathdraw-lab-all-{os.getpid()}.sock")
    daemon = start_test_daemon(sock)
    tmp_dir = Path(tempfile.mkdtemp(prefix="mathdraw_lab_all_"))
    try:
        run_labspec(sock)
        print("[All 16 Works] Rendering all 16 works + variants + style replications + experiments...")
        jobs = review_jobs()
        for name, hs, tgt in jobs:
            pdf = tmp_dir / f"{name}.pdf"
            run_cli_figure(sock, hs, pdf, tgt)
            verify_pdf_svg(pdf, pdf.with_suffix(".svg"), name)

        print("[Experiments] Verifying competing Experiment A (RecipeAst) & Experiment B (StyleFunc)...")
        cli = load_cli_module()
        use_cabal = shutil.which("cabal") is not None
        if use_cabal:
            cli.ensure_cabal_lib_built(REPO_ROOT, LAB_ROOT)
        else:
            db_dir = cli.ensure_ghc_pkg_db(REPO_ROOT, LAB_ROOT)
        for sb_name, sb_file in [("ExperimentA", "ExperimentA.hs"), ("ExperimentB", "ExperimentB.hs")]:
            build_dir = tmp_dir / f"sb_{sb_name}"
            build_dir.mkdir(parents=True, exist_ok=True)
            if use_cabal:
                cmd = [
                    "cabal", "exec", "--", "ghc", "--make", "-no-link", "-O0", "-Wall", "-Werror",
                    "-package", "mathdraw",
                    "-package", "mathdraw-lab",
                    "-package", "directory",
                    "-i" + str(LAB_ROOT / "sandbox"),
                    "-odir", str(build_dir),
                    "-hidir", str(build_dir),
                    str(LAB_ROOT / "sandbox" / sb_file),
                ]
                run_cwd = str(LAB_ROOT)
            else:
                cmd = [
                    "ghc", "--make", "-no-link", "-O0", "-Wall", "-Werror",
                    "-package-db", str(db_dir / "package.db"),
                    "-package", "mathdraw-0.3.0.0",
                    "-package", "mathdraw-lab-0.1.0.0",
                    "-i" + str(LAB_ROOT / "sandbox"),
                    "-odir", str(build_dir),
                    "-hidir", str(build_dir),
                    str(LAB_ROOT / "sandbox" / sb_file),
                ]
                run_cwd = str(REPO_ROOT)
            subprocess.run(cmd, cwd=run_cwd, check=True)
            print(f"  PASS: {sb_name} compiled cleanly with -Wall -Werror.")

        run_negative_cli_tests(sock, tmp_dir)
        run_space_path_and_watch_test(sock, tmp_dir)
        print("ALL CHECKS PASSED (16 works + variants + experiments + negatives + space-path + watch).")
    finally:
        shutil.rmtree(tmp_dir, ignore_errors=True)
        daemon.terminate()
        try:
            daemon.wait(timeout=3)
        except subprocess.TimeoutExpired:
            daemon.kill()
        if sock.exists():
            sock.unlink()


def run_bench():
    print(f"=== MathDraw Lab Benchmark Suite ({platform.system()} {platform.machine()}, Python {platform.python_version()}) ===")
    ghc_v = subprocess.check_output(["ghc", "--version"], text=True).strip()
    print(f"Toolchain: {ghc_v}")
    for label, script in [
        ("Experiment A (Shared vs Non-Shared Split RPCs)", LAB_ROOT / "scripts" / "run_experiment_a.py"),
        ("Watch & Hot-Reload Benchmarks", LAB_ROOT / "scripts" / "bench_watch.py"),
        ("300-Frame Animation Long Run", LAB_ROOT / "scripts" / "bench_anim.py"),
    ]:
        print(f"\n--- Running: {label} ---")
        subprocess.run([sys.executable, str(script)], cwd=str(REPO_ROOT), check=True)
    print("\nALL BENCHMARKS COMPLETED.")


def main():
    parser = argparse.ArgumentParser(description="MathDraw Lab verification harness")
    parser.add_argument("--smoke", action="store_true", help="Fast smoke verification")
    parser.add_argument("--all", action="store_true", help="Full 16-work + negative + watch verification")
    parser.add_argument("--bench", action="store_true", help="Run benchmark suite (Exp A, Watch, 300-frame Anim)")
    args = parser.parse_args()
    if args.smoke:
        run_smoke()
    elif args.all:
        run_all()
    elif args.bench:
        run_bench()
    else:
        parser.print_help()
        sys.exit(2)


if __name__ == "__main__":
    main()
