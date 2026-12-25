#!/usr/bin/env python3
"""Facade: optionally run selected render/audit scripts and assemble a bookmarked review PDF."""

import argparse
import csv
import json
import math
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from lib.review_pdf import prepare_review
from lib.review_sources import GROUPS, REVIEW, ROOT, entries

DEFAULT_OUTPUT = REVIEW / "mathdraw_demos.pdf"


def inspect_input(path: Path, work: Path, number: int):
    # TeX animate uses widget annotations, including ones outside AcroForm.
    # Keep the original interactive file and merge its visible appearance.
    cmd = ["qpdf", "--json=2", "--json-key=pages", "--json-key=acroform", path]
    result = subprocess.run(cmd, capture_output=True, text=True)
    warnings = [line for line in result.stderr.splitlines() if line.startswith("WARNING:")]
    widget_warning = warnings and all("this widget annotation is not reachable" in w for w in warnings)
    if result.returncode and not (result.returncode == 3 and widget_warning):
        raise RuntimeError(f"Cannot read {path}: {result.stderr}")
    info = json.loads(result.stdout)
    if not info["pages"]:
        raise ValueError(f"No pages in {path}")
    if info["acroform"]["hasacroform"] or widget_warning:
        print(f"Using static on-screen appearance of interactive PDF: {path}", file=sys.stderr)
        poster = work / f"poster-{number}.pdf"
        cmd = ["qpdf", path, "--flatten-annotations=screen", poster]
        if widget_warning:
            cmd.append("--warning-exit-0")
        subprocess.run(cmd, check=True)
        subprocess.run(["qpdf", "--check", poster], check=True, stdout=subprocess.DEVNULL)
        path = poster
    return len(info["pages"]), path


def build_index_rows(inputs, work: Path):
    rows, paths = [], []
    start = 1
    for category, path, bookmark in inputs:
        count, source = inspect_input(path, work, start)
        rows.append((start, count, category, path, bookmark))
        paths.append(source)
        start += count
    return rows, paths


def concatenate(backend: str, paths, output: Path) -> None:
    if backend == "pypdf":
        from pypdf import PdfWriter
        writer = PdfWriter()
        for path in paths:
            writer.append(str(path), import_outline=False)
        writer.write(str(output))
        writer.close()
        return
    if backend == "pdfunite":
        cmd = ["pdfunite", *paths, output]
    elif backend == "gs":
        cmd = ["gs", "-q", "-dBATCH", "-dNOPAUSE", "-sDEVICE=pdfwrite", f"-sOutputFile={output}", *paths]
    else:
        cmd = ["qpdf", "--empty", "--pages", *paths, "--", output]
    subprocess.run(cmd, check=True)


def merge(inputs, output: Path, width, backend: str) -> None:
    if not inputs:
        raise RuntimeError("No matching PDF files. Generate the samples with --run first.")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as folder:
        raw = Path(folder) / "raw.pdf"
        book = Path(folder) / "book.pdf"
        index = Path(folder) / "index.tsv"
        rows, paths = build_index_rows(inputs, Path(folder))
        concatenate(backend, paths, raw)
        prepare_review(raw, book, rows, width)
        with index.open("w", encoding="utf-8", newline="") as stream:
            writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
            writer.writerow(["page", "count", "group", "bookmark", "source"])
            for start, count, category, path, bookmark in rows:
                rel = path.relative_to(ROOT) if ROOT in path.parents else path
                writer.writerow([start, count, category, bookmark, rel])
                print(f"{start:4d}  {count:3d}  {category:20s}  {bookmark:34s}  {rel}")
        book.replace(output)
        index.replace(output.with_suffix(".index.tsv"))
    print(f"Merged {len(rows)} PDFs ({sum(row[1] for row in rows)} pages) -> {output}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "-o", "--output", type=Path, default=DEFAULT_OUTPUT,
        help="Output path relative to repository root (default: review/mathdraw_demos.pdf)",
    )
    size = parser.add_mutually_exclusive_group()
    size.add_argument("--width", type=float, default=600, help="Visible page width in PDF points (default: 600)")
    size.add_argument("--original-width", action="store_true", help="Keep original page sizes")
    scope = parser.add_mutually_exclusive_group()
    scope.add_argument("--only", choices=GROUPS, action="append", help="Include a category (repeatable)")
    scope.add_argument("--demos-only", action="store_true", help="Only Plain/Core and Rust static demos")
    scope.add_argument("--stress-only", action="store_true", help="Only stress figures")
    parser.add_argument("--run", action="store_true", help="Regenerate selected categories, ignoring stale outputs")
    parser.add_argument("--stress-dir", type=Path, help="Use existing stress PDFs from this directory")
    parser.add_argument("--full", action="store_true", help="Use full stress cases instead of smoke")
    parser.add_argument("--figure", action="append", type=int, help="Stress figure number (repeatable)")
    parser.add_argument("--animations", choices=("sample", "full", "off"), default="sample")
    parser.add_argument("--formula", choices=("auto", "live", "replay", "off"), default="auto")
    parser.add_argument("--filter", default="", help="Filter the final list of PDF paths, case-insensitive")
    parser.add_argument("--strict", action="store_true", help="Fail on stress errors or a missing category")
    parser.add_argument(
        "--backend", choices=("auto", "qpdf", "pypdf", "pdfunite", "gs"), default="auto",
        help="Initial merge backend (auto uses qpdf). Bookmarks and scaling require qpdf JSON v2.",
    )
    args = parser.parse_args()
    if not shutil.which("qpdf"):
        parser.error("Install qpdf with JSON v2 support for bookmarks and page transformations")
    if not math.isfinite(args.width) or args.width <= 0:
        parser.error("--width must be finite and positive")
    if args.run and args.stress_dir:
        parser.error("--stress-dir selects existing outputs and cannot be used with --run")
    output = ROOT / args.output
    if output.suffix.lower() != ".pdf":
        parser.error("--output must have a .pdf extension")
    groups = set(args.only or GROUPS)
    if args.demos_only:
        groups = {"demo", "rust"}
    if args.stress_only:
        groups = {"stress"}
    if args.animations == "off":
        groups.discard("animation")
    if not groups:
        parser.error("Animation category disabled by --animations off")
    merge(entries(args, groups, output), output, None if args.original_width else args.width, args.backend)


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:
        sys.exit(f"ERROR: {exc}")
