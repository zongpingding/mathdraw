#!/usr/bin/env python3
"""Run the nine stress figures with isolated daemons and machine-readable results."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
from collections import Counter
import shutil
import signal
import statistics
import subprocess
import tempfile
import time
from xml.etree.ElementTree import ParseError

from build_all_demos import check_file, resolve_cabal_bin, wait_for_socket

ROOT = Path(__file__).resolve().parents[1]
RELEASE = ROOT / "target/release"


def cases(args):
    for i in range(1, 9):
        if not args.figure or i in args.figure:
            yield [f"{i:02}"]
            variants = {2: ["gouraud"], 3: ["grid"], 4: ["default", "markers"],
                        5: ["reverse", "relief"], 6: ["clear", "premix"], 7: ["single", "double"], 8: ["double"]}
            for variant in variants.get(i, []):
                yield [f"{i:02}-{variant}"]
    if not args.figure or 9 in args.figure:
        for grid in ([300, 500, 800] if args.full else [32]):
            for mode in ["overlay", "gouraud", "raster"]:
                if grid < 800 or mode != "overlay":
                    yield ["09", mode, str(grid), "2048" if args.full else "64"]
        if not args.full:
            yield ["09", "gouraud", "300", "512"]
            yield ["09", "raster", "1024", "512"]
    if not args.figure or 10 in args.figure:
        yield ["10"]
        if args.full or (args.figure and 10 in args.figure):
            yield ["10-anim"]
    if not args.figure or 11 in args.figure:
        yield ["11"]
    if not args.figure or 12 in args.figure:
        yield ["12"]


def metadata():
    def version(*cmd):
        return subprocess.getoutput(" ".join(cmd)).splitlines()[0] if shutil.which(cmd[0]) else None
    return dict(commit=version("git", "rev-parse", "HEAD"), platform=platform.platform(),
                cpu=version("grep", "-m1", "'model name'", "/proc/cpuinfo"), threads=os.cpu_count(),
                memory=version("head", "-1", "/proc/meminfo"), rust=version("rustc", "-V"),
                ghc=version("ghc", "-V"), latex=version("latex", "--version"),
                fonts=version("fc-list", "|", "sort", "|", "sha256sum"), build="cargo release, cabal")


def stop(proc):
    if proc.poll() is None:
        os.killpg(proc.pid, signal.SIGTERM)
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            os.killpg(proc.pid, signal.SIGKILL)
            proc.wait()


def peak(pid):
    try:
        for line in Path(f"/proc/{pid}/status").read_text().splitlines():
            if line.startswith("VmHWM:"):
                return int(line.split()[1])
    except (OSError, ValueError):
        pass
    return 0


def render(binary, folder, params, fmt, daemon, env, timeout, row):
    folder.mkdir()
    out = folder / ("-".join(params) + "." + fmt)
    cmd = [binary, folder, fmt, *params]
    server_log = folder.parent / "daemon.log"
    offset = server_log.stat().st_size
    start = time.monotonic()
    with (folder / "client.log").open("w") as log:
        proc = subprocess.Popen(cmd, env=env, stdout=log, stderr=log, start_new_session=True)
        try:
            while proc.poll() is None:
                row["client_peak_kib"] = max(row.get("client_peak_kib", 0), peak(proc.pid))
                if time.monotonic() - start > timeout:
                    raise TimeoutError(f"exceeded {timeout}s")
                time.sleep(0.005)
        finally:
            stop(proc)
            row.update(seconds=time.monotonic() - start, code=proc.returncode, daemon_peak_kib=peak(daemon.pid))
    if proc.returncode or not out.is_file() or not out.stat().st_size:
        raise RuntimeError(f"client failed or output missing, see {folder}")
    metrics = Counter()
    with server_log.open("rb") as source:
        source.seek(offset)
        messages = source.read().decode(errors="replace") + (folder / "client.log").read_text()
    for line in messages.splitlines():
        if line.startswith("profile "):
            for pair in line.split()[1:]:
                key, value = pair.split("=")
                metrics[key] += int(value)
    row["metrics"] = metrics
    check_file(out)
    row.update(bytes=out.stat().st_size, sha256=hashlib.sha256(out.read_bytes()).hexdigest())
    return out


def publication(folder, review):
    pdf = folder / "04-publication.pdf"
    tex = pdf.with_suffix(".pdf_tex")
    check_file(pdf)
    if not tex.is_file() or not tex.stat().st_size:
        raise RuntimeError("missing TeX overlay")
    source = folder / "proof.tex"
    source.write_text(r"""\documentclass{article}
\usepackage{graphicx,trimclip}
\pagestyle{empty}
\begin{document}
\setbox0=\hbox{\input{04-publication.pdf_tex}}%
\pdfpagewidth=\wd0
\pdfpageheight=\ht0
\pdfhorigin=0pt
\pdfvorigin=0pt
\shipout\box0
\end{document}
""")
    with (folder / "latex.log").open("w") as log:
        subprocess.run(["pdflatex", "-no-shell-escape", "-halt-on-error", "proof.tex"],
                       cwd=folder, check=True, timeout=30, stdout=log, stderr=log)
    check_file(folder / "proof.pdf")
    for file in [pdf, tex, source, folder / "proof.pdf"]:
        shutil.copy2(file, review / file.name)


def series(binary, root, params, args, trial, records):
    name = "-".join(params)
    folder = root / f"{name}-{trial}"
    folder.mkdir()
    with tempfile.TemporaryDirectory(prefix="md-stress-") as tmp, (folder / "daemon.log").open("w") as log:
        sock = Path(tmp) / "stress.sock"
        env = dict(os.environ, MATHDRAW_SOCKET=str(sock), MATHDRAW_PROFILE="1")
        daemon = subprocess.Popen([RELEASE / "mathdraw-daemon", "--socket", sock], env=env,
                                  stdout=log, stderr=log, start_new_session=True)
        try:
            for n in range(1 + args.warm):
                row = dict(case=name, params=params, fmt=args.format, trial=trial,
                           session=n, cache="cold" if not n else "warm", directory=str(folder))
                records.append(row)
                wait_for_socket(sock, daemon)
                out = render(binary, folder / str(n), params, args.format, daemon, env, args.timeout, row)
                if not n and not trial:
                    review = ROOT / "review/stress" / ("full" if args.full else "smoke")
                    review.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(out, review)
                    if params == ["04"] and args.format == "pdf":
                        publication(out.parent, review)
                    if params == ["05-relief"] and args.format == "pdf":
                        model = out.with_suffix(".glb")
                        check_file(model)
                        shutil.copy2(model, review)
                print(f"{name} {row['cache']} {row['seconds']:.3f}s {row['bytes']} bytes", flush=True)
        except (OSError, RuntimeError, ValueError, ParseError, subprocess.SubprocessError) as exc:
            row["error"] = str(exc)
            print(name, exc, flush=True)
        finally:
            stop(daemon)


def positive(value):
    n = int(value)
    if n < 1:
        raise argparse.ArgumentTypeError("expected a positive integer")
    return n


def main():
    os.chdir(ROOT)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--full", action="store_true")
    parser.add_argument("--figure", action="append", type=int, choices=range(1, 13))
    parser.add_argument("--format", choices=["pdf", "svg"], default="pdf")
    parser.add_argument("--timeout", type=positive, default=120)
    parser.add_argument("--cold", type=positive, default=1)
    parser.add_argument("--warm", type=int, default=0, help="additional sessions per daemon")
    args = parser.parse_args()
    if args.warm < 0 or (args.format == "pdf" and not shutil.which("pdfinfo")):
        parser.error("warm must be non-negative and PDF checks require pdfinfo")
    base = ROOT / "target/stress"
    base.mkdir(exist_ok=True, parents=True)
    root = Path(tempfile.mkdtemp(dir=base, prefix=time.strftime("%Y%m%d-%H%M%S-")))
    print(root, flush=True)
    (root / "environment.json").write_text(json.dumps(metadata(), indent=2))
    subprocess.run(["cargo", "build", "--release", "--workspace", "--locked"], check=True)
    subprocess.run(["cabal", "build", "exe:mathdraw-stress"], check=True)
    binary = resolve_cabal_bin("mathdraw-stress", ROOT, os.environ)
    records = []
    for params in cases(args):
        for trial in range(args.cold):
            batch = []
            series(binary, root, params, args, trial, batch)
            with (root / "runs.jsonl").open("a") as f:
                f.writelines(json.dumps(r) + "\n" for r in batch)
            records.extend(batch)
    for key in sorted({(r["case"], r["cache"]) for r in records}):
        times = [r["seconds"] for r in records if (r["case"], r["cache"]) == key and "error" not in r]
        if times:
            print(*key, "seconds min/median/max", min(times), statistics.median(times), max(times))
    return int(any("error" in r for r in records))


if __name__ == "__main__":
    raise SystemExit(main())
