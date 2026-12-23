"""Discover review sources and run their existing generators."""

import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

from build_all_demos import managed_daemon
from animation_demos import ANIMATIONS

ROOT = Path(__file__).resolve().parents[1]
REVIEW = ROOT / "review"
GROUPS = {
    "demo": "Plain & Core", "rust": "Rust", "stress": "Stress", "lab": "Lab",
    "text": "Text & Formula", "stroke": "Stroke", "animation": "Animation keyframes",
}


NATIVE = ("native", "outlines", "latin", "han", "mark", "nonbmp", "collection", "variable", "rtl",
          "aliases", "axes", "billboard", "transformed", "mixed", "samples")
FORMULA = {
    "live": ("backends", "rtex", "rtex-outlines", "delimiters", "whole", "interleaved", "recovered"),
    "replay": ("rtex-replay", "rtex-replay-outlines"),
    "off": (),
}


def copy_proofs(folder, names):
    dest = REVIEW / "text" / folder
    dest.mkdir(parents=True, exist_ok=True)
    for stem in names:
        source = ROOT / "target/text-audit" / folder / (stem + ".pdf")
        shutil.copyfile(source, dest / source.name)


def run_lab():
    sys.path.insert(0, str(ROOT / "lab/scripts"))
    from check_lab import review_jobs, run_cli_figure, verify_pdf_svg

    folder = REVIEW / "lab"
    folder.mkdir(parents=True, exist_ok=True)
    with managed_daemon(ROOT, ROOT / "target/release", os.environ, None) as env:
        for name, source, target in review_jobs():
            pdf = folder / f"{name}.pdf"
            run_cli_figure(Path(env["MATHDRAW_SOCKET"]), source, pdf, target)
            verify_pdf_svg(pdf, pdf.with_suffix(".svg"), name)


def formula_mode(args):
    if args.formula != "auto":
        return args.formula
    return "live" if shutil.which("rtex") and shutil.which("typst") else "replay"


def run_generators(args, groups):
    def run(script, *flags, check=True):
        env = dict(os.environ, MATHDRAW_DAEMON=str(ROOT / "target/release/mathdraw-daemon"))
        return subprocess.run([sys.executable, "-u", "-B", script, *flags], cwd=ROOT, env=env, check=check)

    if groups & {"demo", "rust", "animation"}:
        flags = ["--animations", args.animations if "animation" in groups else "off"]
        if not groups & {"demo", "rust"}:
            flags.append("--animations-only")
        if "rust" not in groups and "animation" not in groups:
            flags.append("--skip-rust-demos")
        if "demo" not in groups and "animation" not in groups:
            flags.append("--skip-haskell")
        run("scripts/build_all_demos.py", *flags)
    elif groups - {"stress"}:
        subprocess.run(["cargo", "build", "--release", "--locked", "--workspace"], cwd=ROOT, check=True)
    if "stress" in groups:
        flags = ["--full"] if args.full else []
        for figure in args.figure or []:
            flags.extend(["--figure", str(figure)])
        proc = run("scripts/run_stress.py", "--format", "pdf", *flags, check=args.strict)
        if proc.returncode:
            print("WARNING: stress failed, including only fresh PDFs", file=sys.stderr)
    if "lab" in groups:
        run_lab()
    if "text" in groups:
        run("scripts/check_text_exports.py")
        copy_proofs("after", NATIVE)
        run("lab/scripts/check_text_studies.py")
        mode = formula_mode(args)
        if mode != "off":
            run("lab/scripts/check_formula_backends.py", "--" + mode)
            copy_proofs("positioned", FORMULA[mode])
    if "stroke" in groups:
        run("scripts/check_stroke_exports.py", "--proofs-only")


def stress_folder(args):
    if args.stress_dir:
        return args.stress_dir.resolve()
    folder = REVIEW / "stress" / ("full" if args.full else "smoke")
    if args.run or any(folder.glob("*.pdf")):
        return folder
    runs = sorted((ROOT / "target/stress").glob("*"), reverse=True)
    return next((d for d in runs if any(d.rglob("*.pdf"))), folder)


def sources(args):
    rust = {name for src in (ROOT / "examples/rust/src/bin").glob("*.rs")
            for name in re.findall(r'"review/([^"]+\.pdf)"', src.read_text())}
    for path in REVIEW.glob("*.pdf"):
        yield "rust" if path.name in rust else "demo", path
    for path in stress_folder(args).rglob("*.pdf"):
        number = re.match(r"\d+", path.name)
        if not args.figure or (number and int(number.group()) in args.figure) or (path.name == "proof.pdf" and 4 in args.figure):
            yield "stress", path
    for group in ("lab", "text"):
        for path in (REVIEW / group).glob("*.pdf"):
            yield group, path
    if not args.run and not any((REVIEW / "lab").glob("*.pdf")):
        for pattern in ("*.pdf", "group*/*.pdf"):
            for path in (ROOT / "lab/out").glob(pattern):
                yield "lab", path
    mode = formula_mode(args)
    if not args.run and args.formula == "auto":
        formula = REVIEW / "text/positioned"
        if not formula.exists():
            formula = ROOT / "target/text-audit/positioned"
        mode = "live" if (formula / "rtex.pdf").exists() else "replay"
    for folder, names in [("after", NATIVE), ("positioned", FORMULA[mode])]:
        for stem in names:
            path = REVIEW / "text" / folder / (stem + ".pdf")
            if not args.run and not path.exists():
                path = ROOT / "target/text-audit" / folder / path.name
            yield "text", path
    for stem in ("opacity", "assets", "frames"):
        yield "stroke", REVIEW / "stroke" / (stem + ".pdf")
    for job in ANIMATIONS:
        for path in (REVIEW / "animations" / args.animations / job.name).glob("*.pdf"):
            yield "animation", path


def snapshot(args, groups):
    return {(key, path.resolve()): path.stat().st_mtime_ns for key, path in sources(args)
            if key in groups and path.is_file()}


def entries(args, groups, output):
    before = {}
    if args.run:
        before = snapshot(args, groups)
        run_generators(args, groups)
    result = []
    seen = set()
    for (key, path), modified in snapshot(args, groups).items():
        if path in seen or before.get((key, path)) == modified:
            continue
        if (path.name == "mathdraw_demos.pdf" or path.stem.startswith("all_review")
                or path.stem.endswith(("-review", "-pending")) or path.with_suffix(".index.tsv").is_file()):
            continue
        if path == output.resolve():
            raise ValueError(f"Refusing to overwrite a source PDF: {path}. Use -o for a new name.")
        if args.filter.lower() not in str(path.relative_to(ROOT) if ROOT in path.parents else path).lower():
            continue
        if not path.stat().st_size:
            raise ValueError(f"Empty PDF: {path}")
        result.append((GROUPS[key], path))
        seen.add(path)
    for group in groups:
        if not any(title == GROUPS[group] for title, _ in result):
            msg = f"No matching PDFs for {group}"
            if args.strict and not args.filter:
                raise RuntimeError(msg)
            print(msg, file=sys.stderr)
    return sorted(result, key=source_order)


def source_order(row):
    title, path = row
    name = "04-publication-proof" if path.name == "proof.pdf" else path.stem
    # Animation labels encode fractional stages without a decimal point
    # (s35 and s375 are between s2 and s5).
    key = [name.lower()] if title == GROUPS["animation"] else [
        int(p) if p.isdigit() else p.lower() for p in re.split(r"(\d+)", name)
    ]
    return list(GROUPS.values()).index(title), key, str(path)
