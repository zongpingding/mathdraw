#!/usr/bin/env python3
"""Merge all MathDraw demo and stress PDFs into a single review PDF."""

import argparse
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path
from typing import List, Optional, Sequence, Tuple


ROOT = Path(__file__).resolve().parents[1]
DEFAULT_OUTPUT = ROOT / "review" / "all_review.pdf"


def natural_key(text: str) -> List[object]:
    """Sort strings with embedded integers in human numeric order."""
    return [int(tok) if tok.isdigit() else tok.lower() for tok in re.split(r"(\d+)", text)]


def find_latest_stress_dir(stress_root: Path) -> Optional[Path]:
    """Return the most recent target/stress/<run> directory containing PDFs."""
    if not stress_root.is_dir():
        return None
    candidates = sorted(
        (p for p in stress_root.iterdir() if p.is_dir()),
        key=lambda p: p.name,
        reverse=True,
    )
    for run_dir in candidates:
        if any(run_dir.rglob("*.pdf")):
            return run_dir
    return None


def collect_demo_pdfs(review_dir: Path, exclude: Path, substr: str) -> List[Tuple[str, Path]]:
    """Collect demo PDFs from review/, excluding the merged output file."""
    if not review_dir.is_dir():
        return []
    excl_resolved = exclude.resolve()
    pdfs = []
    for path in sorted(review_dir.glob("*.pdf"), key=lambda p: natural_key(p.name)):
        if path.resolve() == excl_resolved:
            continue
        if substr and substr not in path.name.lower():
            continue
        if path.is_file() and path.stat().st_size > 0:
            pdfs.append(("Demos", path))
    return pdfs


def collect_stress_pdfs(stress_dir: Optional[Path], substr: str) -> List[Tuple[str, Path]]:
    """Collect stress figure PDFs from a target/stress/<run> directory."""
    if stress_dir is None or not stress_dir.is_dir():
        return []
    found = []
    for path in stress_dir.rglob("*.pdf"):
        if path.name == "proof.pdf":
            continue
        rel = path.relative_to(stress_dir).as_posix()
        if substr and substr not in rel.lower():
            continue
        if path.is_file() and path.stat().st_size > 0:
            found.append((rel, path))
    found.sort(key=lambda item: natural_key(item[0]))
    return [("Stress", path) for _, path in found]


def pdf_page_count(path: Path) -> int:
    """Return page count of a PDF using pypdf or pdfinfo."""
    try:
        from pypdf import PdfReader  # type: ignore

        return len(PdfReader(str(path)).pages)
    except Exception:
        pass
    if shutil.which("pdfinfo"):
        proc = subprocess.run(
            ["pdfinfo", str(path)],
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode == 0:
            for line in proc.stdout.splitlines():
                if line.startswith("Pages:"):
                    return int(line.split(":", 1)[1].strip())
    return 1


def merge_with_pypdf(entries: Sequence[Tuple[str, Path]], output: Path) -> List[Tuple[int, int, str, Path]]:
    """Lossless vector merge with 2-level PDF outline bookmarks via pypdf."""
    from pypdf import PdfReader, PdfWriter  # type: ignore

    writer = PdfWriter()
    index_rows: List[Tuple[int, int, str, Path]] = []
    section_parents = {}
    current_page = 0

    for category, path in entries:
        reader = PdfReader(str(path))
        n_pages = len(reader.pages)
        if n_pages == 0:
            continue
        for page in reader.pages:
            writer.add_page(page)
        if category not in section_parents:
            section_parents[category] = writer.add_outline_item(title=category, page_number=current_page)
        writer.add_outline_item(title=path.stem, page_number=current_page, parent=section_parents[category])
        index_rows.append((current_page + 1, n_pages, category, path))
        current_page += n_pages

    output.parent.mkdir(parents=True, exist_ok=True)
    with output.open("wb") as fh:
        writer.write(fh)
    return index_rows


def build_index_rows(entries: Sequence[Tuple[str, Path]]) -> List[Tuple[int, int, str, Path]]:
    """Compute 1-based start page and page count for each input PDF."""
    rows: List[Tuple[int, int, str, Path]] = []
    page = 1
    for category, path in entries:
        n_pages = pdf_page_count(path)
        rows.append((page, n_pages, category, path))
        page += n_pages
    return rows


def merge_with_cli(
    backend: str,
    entries: Sequence[Tuple[str, Path]],
    output: Path,
) -> List[Tuple[int, int, str, Path]]:
    """Lossless vector merge via external CLI tools (pdfunite, qpdf, or gs)."""
    paths = [str(p) for _, p in entries]
    output.parent.mkdir(parents=True, exist_ok=True)
    if backend == "pdfunite":
        cmd = ["pdfunite", *paths, str(output)]
    elif backend == "qpdf":
        cmd = ["qpdf", "--empty", "--pages", *paths, "--", str(output)]
    elif backend == "gs":
        cmd = [
            "gs",
            "-q",
            "-dBATCH",
            "-dNOPAUSE",
            "-sDEVICE=pdfwrite",
            f"-sOutputFile={output}",
            *paths,
        ]
    else:
        raise ValueError(f"Unsupported CLI backend: {backend}")
    subprocess.run(cmd, check=True)
    return build_index_rows(entries)


def select_backend(requested: str) -> str:
    """Pick the best available PDF merge backend."""
    if requested != "auto":
        return requested
    try:
        import pypdf  # noqa: F401

        return "pypdf"
    except ImportError:
        pass
    for tool in ("pdfunite", "qpdf", "gs"):
        if shutil.which(tool):
            return tool
    raise RuntimeError(
        "No PDF merge backend found. Install one of: python-pypdf, poppler (pdfunite), qpdf, or ghostscript (gs)."
    )


def run_generators(args: argparse.Namespace) -> Optional[Path]:
    """Optionally run build_all_demos.py and/or run_stress.py before merging."""
    py = sys.executable
    if not args.stress_only:
        cmd = [py, "-B", str(ROOT / "scripts" / "build_all_demos.py")]
        if args.filter:
            cmd.extend(["--filter", args.filter])
        print(f"[1/2] Running demos: {' '.join(cmd)}", flush=True)
        subprocess.run(cmd, cwd=str(ROOT), check=True)

    stress_dir: Optional[Path] = None
    if not args.demos_only:
        cmd = [py, "-u", "-B", str(ROOT / "scripts" / "run_stress.py"), "--format", "pdf"]
        if args.full:
            cmd.append("--full")
        for fig in args.figure or []:
            cmd.extend(["--figure", str(fig)])
        print(f"[2/2] Running stress figures: {' '.join(cmd)}", flush=True)
        env = dict(os.environ, PYTHONUNBUFFERED="1")
        proc = subprocess.Popen(
            cmd,
            cwd=str(ROOT),
            env=env,
            stdout=subprocess.PIPE,
            stderr=None,
            text=True,
            bufsize=1,
        )
        assert proc.stdout is not None
        for line in proc.stdout:
            sys.stdout.write(line)
            sys.stdout.flush()
            if stress_dir is None:
                cand = Path(line.strip())
                if cand.is_dir():
                    stress_dir = cand
        rc = proc.wait()
        if rc != 0:
            if args.strict or stress_dir is None or not any(stress_dir.rglob("*.pdf")):
                raise RuntimeError(f"run_stress.py failed with exit code {rc}")
            print(
                f"[WARN] run_stress.py exited with code {rc}; continuing to merge generated PDFs from {stress_dir}",
                file=sys.stderr,
                flush=True,
            )
    return stress_dir


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Merge all MathDraw demo and stress PDFs into a single review PDF."
    )
    parser.add_argument(
        "-o",
        "--output",
        type=Path,
        default=DEFAULT_OUTPUT,
        help="Output merged PDF path (default: review/all_review.pdf).",
    )
    parser.add_argument(
        "--stress-dir",
        type=Path,
        default=None,
        help="Specific target/stress/<run> directory (default: latest run with PDFs).",
    )
    parser.add_argument(
        "--run",
        action="store_true",
        help="Run build_all_demos.py and run_stress.py --format pdf before merging.",
    )
    parser.add_argument(
        "--full",
        action="store_true",
        help="Pass --full to run_stress.py when used with --run.",
    )
    parser.add_argument(
        "--figure",
        action="append",
        type=int,
        help="Pass --figure N to run_stress.py when used with --run (repeatable).",
    )
    scope = parser.add_mutually_exclusive_group()
    scope.add_argument("--demos-only", action="store_true", help="Include only review/*.pdf demos.")
    scope.add_argument("--stress-only", action="store_true", help="Include only stress PDFs.")
    parser.add_argument(
        "--filter",
        type=str,
        default="",
        help="Only include PDFs whose path contains this substring (case-insensitive).",
    )
    parser.add_argument(
        "--strict",
        action="store_true",
        help="Abort merging if run_stress.py exits with a non-zero status.",
    )
    parser.add_argument(
        "--backend",
        choices=["auto", "pypdf", "pdfunite", "qpdf", "gs"],
        default="auto",
        help="PDF merge backend (default: auto, prefers pypdf for bookmarks then pdfunite).",
    )
    args = parser.parse_args()

    output = args.output if args.output.is_absolute() else (ROOT / args.output)
    stress_dir = args.stress_dir
    if args.run:
        generated_dir = run_generators(args)
        if stress_dir is None:
            stress_dir = generated_dir

    if not args.demos_only and stress_dir is None:
        stress_dir = find_latest_stress_dir(ROOT / "target" / "stress")

    substr = args.filter.lower()
    entries: List[Tuple[str, Path]] = []
    if not args.stress_only:
        entries.extend(collect_demo_pdfs(ROOT / "review", output, substr))
    if not args.demos_only:
        entries.extend(collect_stress_pdfs(stress_dir, substr))

    if not entries:
        raise RuntimeError(
            "No PDF files found to merge. Run demos/stress first or pass --run."
        )

    backend = select_backend(args.backend)
    if backend == "pypdf":
        rows = merge_with_pypdf(entries, output)
    else:
        rows = merge_with_cli(backend, entries, output)

    if shutil.which("pdfinfo"):
        subprocess.run(["pdfinfo", str(output)], check=True, stdout=subprocess.DEVNULL)

    total_pages = sum(n for _, n, _, _ in rows)
    print(f"Merged {len(rows)} PDFs ({total_pages} pages) -> {output} [backend: {backend}]")
    if stress_dir is not None and not args.demos_only:
        print(f"Stress source: {stress_dir}")
    print(f"{'Page':>5s}  {'Cnt':>3s}  {'Group':<6s}  Source")
    for start, cnt, category, path in rows:
        try:
            rel = path.relative_to(ROOT).as_posix()
        except ValueError:
            rel = str(path)
        print(f"{start:5d}  {cnt:3d}  {category:<6s}  {rel}")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        raise SystemExit(1)
