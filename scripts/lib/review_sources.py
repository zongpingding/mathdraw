"""Discover review PDF sources, resolve source-based bookmark titles, and dispatch generators."""

import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

from lib.animations import ANIMATIONS

ROOT = Path(__file__).resolve().parents[2]
REVIEW = ROOT / "review"
GROUPS = {
    "demo": "Plain & Core",
    "rust": "Rust",
    "stress": "Stress",
    "lab": "Lab",
    "text": "Text & Formula",
    "stroke": "Stroke",
    "animation": "Animation keyframes",
}

TEXT_KEPT = {
    "RegionTypesettingDemo.pdf": "text.RegionTypesettingDemo.hs",
    "positioned.pdf": "text.PositionedProof.hs",
    "TypographyDemo.pdf": "text.TypographyDemo.hs",
    "BidiParagraphDemo.pdf": "text.BidiParagraphDemo.hs",
}

FORMULA = {
    "live": ("backends",),
    "replay": (),
    "off": (),
}


def copy_proofs(folder: str, names) -> None:
    dest = REVIEW / "text" / folder
    dest.mkdir(parents=True, exist_ok=True)
    for stem in names:
        source = ROOT / "target/text-audit" / folder / (stem + ".pdf")
        if source.is_file():
            shutil.copyfile(source, dest / source.name)


def formula_mode(args) -> str:
    if args.formula != "auto":
        return args.formula
    return "live" if shutil.which("rtex") and shutil.which("typst") else "replay"


def _build_source_maps():
    plain_map = {}
    for src in sorted((ROOT / "examples/plain/haskell").glob("*.hs")):
        txt = src.read_text(encoding="utf-8")
        for m in re.findall(r'"(?:review/)?([^"/]+\.pdf)"', txt):
            plain_map[m] = f"plain.{src.name}"

    core_map = {}
    for src in sorted((ROOT / "examples/core/haskell").glob("*.hs")):
        txt = src.read_text(encoding="utf-8")
        for m in re.findall(r'"(?:review/)?([^"/]+\.pdf)"', txt):
            core_map[m] = f"core.{src.name}"

    rust_map = {}
    for src in sorted((ROOT / "examples/rust/src/bin").glob("*.rs")):
        txt = src.read_text(encoding="utf-8")
        for m in re.findall(r'"review/([^"]+\.pdf)"', txt):
            rust_map[m] = f"rust.{src.name}"

    lab_map = {}
    check_lab = ROOT / "lab/scripts/check_lab.py"
    if check_lab.is_file():
        txt = check_lab.read_text(encoding="utf-8")
        for stem, hs in re.findall(r'\("([^"]+)",\s*LAB_ROOT\s*/\s*"demos"\s*/\s*"([^"]+\.hs)"', txt):
            lab_map[stem + ".pdf"] = f"lab.{hs}"

    stress_map = {}
    stress_main = ROOT / "examples/plain/stress/Main.hs"
    if stress_main.is_file():
        txt = stress_main.read_text(encoding="utf-8")
        for num, mod in re.findall(r'figureCase\s+(\d+)\s+"[^"]+"\s+\((\w+)\.', txt):
            stress_map[int(num)] = f"stress.{mod}.hs"
        for num, mod in [
            (9, "MandelbrotDemo"),
            (10, "DodecaNetDemo"),
            (11, "Region2Demo"),
            (12, "ChainedBoolDemo"),
            (13, "ObservatoryBuildDemo"),
            (14, "StrokeExtremesDemo"),
            (15, "PantheonStage1Demo"),
            (16, "PantheonStage2Demo"),
            (17, "GridOccludersDemo"),
            (18, "CylinderGeodesicsDemo"),
            (19, "BorromeanSeifertDemo"),
            (20, "GyroidHeatExchangerDemo"),
            (21, "SixHundredCellDemo"),
            (22, "GothicRoseWindowDemo"),
        ]:
            stress_map.setdefault(num, f"stress.{mod}.hs")

    anim_map = {job.name: f"anim.{Path(job.source).name}" for job in ANIMATIONS}
    return plain_map, core_map, rust_map, lab_map, stress_map, anim_map


def bookmark_title(key: str, path: Path, maps) -> str:
    plain_map, core_map, rust_map, lab_map, stress_map, anim_map = maps
    name = path.name
    if key == "rust":
        return rust_map.get(name, f"rust.{path.stem}")
    if key == "demo":
        if name in plain_map:
            return plain_map[name]
        if name in core_map:
            return core_map[name]
        return f"plain.{path.stem}"
    if key == "stress":
        if name == "proof.pdf":
            return stress_map.get(4, "stress.SignpostDemo.hs")
        m = re.match(r"(\d+)", name)
        if m and int(m.group(1)) in stress_map:
            return stress_map[int(m.group(1))]
        return f"stress.{path.stem}"
    if key == "lab":
        return lab_map.get(name, f"lab.{path.stem}")
    if key == "text":
        if name == "backends.pdf":
            return "text.FormulaProof.hs"
        return TEXT_KEPT.get(name, f"text.{path.stem}")
    if key == "stroke":
        return "stroke.check_stroke_exports.py"
    if key == "animation":
        return anim_map.get(path.parent.name, f"anim.{path.parent.name}")
    return path.stem


def run_generators(args, groups: set) -> None:
    def run(script: str, *flags: str, check: bool = True):
        env = dict(os.environ, MATHDRAW_DAEMON=str(ROOT / "target/release/mathdraw-daemon"))
        return subprocess.run([sys.executable, "-u", "-B", script, *flags], cwd=ROOT, env=env, check=check)

    built_rust = False
    if groups & {"demo", "rust"}:
        flags = []
        if "rust" not in groups:
            flags.append("--skip-rust")
        if "demo" not in groups:
            flags.append("--skip-haskell")
        run("scripts/render_demos.py", *flags)
        built_rust = True
    elif groups - {"stress"}:
        subprocess.run(["cargo", "build", "--release", "--locked", "--workspace"], cwd=ROOT, check=True)
        built_rust = True

    if "animation" in groups:
        flags = ["--profile", args.animations]
        if built_rust:
            flags.append("--skip-rust-build")
        run("scripts/render_animations.py", *flags)

    if "stress" in groups:
        flags = ["--full"] if args.full else []
        for figure in args.figure or []:
            flags.extend(["--figure", str(figure)])
        proc = run("scripts/render_stress.py", "--format", "pdf", *flags, check=args.strict)
        if proc.returncode:
            print("WARNING: stress failed, including only fresh PDFs", file=sys.stderr)

    if "lab" in groups:
        flags = ["--skip-rust-build"] if built_rust else []
        run("scripts/render_lab.py", *flags)

    if "text" in groups:
        run("lab/scripts/check_text_studies.py")
        mode = formula_mode(args)
        if mode != "off" and FORMULA[mode]:
            run("lab/scripts/check_formula_backends.py", "--" + mode)
            copy_proofs("positioned", FORMULA[mode])

    if "stroke" in groups:
        run("scripts/audits/check_stroke_exports.py", "--proofs-only")


def stress_folder(args) -> Path:
    if args.stress_dir:
        return args.stress_dir.resolve()
    folder = REVIEW / "stress" / ("full" if args.full else "smoke")
    if args.run or any(folder.glob("*.pdf")):
        return folder
    runs = sorted((ROOT / "target/stress").glob("*"), reverse=True)
    return next((d for d in runs if any(d.rglob("*.pdf"))), folder)


def sources(args):
    rust = {
        name
        for src in (ROOT / "examples/rust/src/bin").glob("*.rs")
        for name in re.findall(r'"review/([^"]+\.pdf)"', src.read_text(encoding="utf-8"))
    }
    for path in REVIEW.glob("*.pdf"):
        yield "rust" if path.name in rust else "demo", path
    for path in stress_folder(args).rglob("*.pdf"):
        number = re.match(r"\d+", path.name)
        if (
            not args.figure
            or (number and int(number.group()) in args.figure)
            or (path.name == "proof.pdf" and 4 in args.figure)
        ):
            yield "stress", path
    for path in (REVIEW / "lab").glob("*.pdf"):
        if path.name != "02b_envelope.pdf":
            yield "lab", path
    for fname in TEXT_KEPT:
        path = REVIEW / "text" / fname
        if path.is_file():
            yield "text", path
    backends = REVIEW / "text" / "positioned" / "backends.pdf"
    if not args.run and not backends.exists():
        backends = ROOT / "target/text-audit/positioned/backends.pdf"
    if backends.is_file():
        yield "text", backends
    for stem in ("opacity", "assets", "frames"):
        yield "stroke", REVIEW / "stroke" / (stem + ".pdf")
    for job in ANIMATIONS:
        for path in sorted((REVIEW / "animations" / args.animations / job.name).glob("*.pdf")):
            yield "animation", path


def snapshot(args, groups: set) -> dict:
    return {
        (key, path.resolve()): path.stat().st_mtime_ns
        for key, path in sources(args)
        if key in groups and path.is_file()
    }


def entries(args, groups: set, output: Path):
    before = {}
    if args.run:
        before = snapshot(args, groups)
        run_generators(args, groups)
    maps = _build_source_maps()
    result = []
    seen = set()
    for (key, path), modified in snapshot(args, groups).items():
        if path in seen or before.get((key, path)) == modified:
            continue
        if (
            path.name == "mathdraw_demos.pdf"
            or path.stem.startswith("all_review")
            or path.stem.endswith(("-review", "-pending"))
            or path.with_suffix(".index.tsv").is_file()
        ):
            continue
        if path == output.resolve():
            raise ValueError(f"Refusing to overwrite a source PDF: {path}. Use -o for a new name.")
        rel_str = str(path.relative_to(ROOT) if ROOT in path.parents else path)
        if args.filter.lower() not in rel_str.lower():
            continue
        if not path.stat().st_size:
            raise ValueError(f"Empty PDF: {path}")
        result.append((GROUPS[key], path, bookmark_title(key, path, maps)))
        seen.add(path)
    for group in groups:
        if not any(title == GROUPS[group] for title, _, _ in result):
            msg = f"No matching PDFs for {group}"
            if args.strict and not args.filter:
                raise RuntimeError(msg)
            print(msg, file=sys.stderr)
    return sorted(result, key=source_order)


def source_order(row):
    title, path, _ = row
    name = "04-publication-proof" if path.name == "proof.pdf" else path.stem
    key = (
        [name.lower()]
        if title == GROUPS["animation"]
        else [int(p) if p.isdigit() else p.lower() for p in re.split(r"(\d+)", name)]
    )
    return list(GROUPS.values()).index(title), key, str(path)
