#!/usr/bin/env python3
"""Run registered stress cases with isolated daemons and machine-readable results."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
from collections import Counter
from dataclasses import dataclass
import shutil
import signal
import statistics
import subprocess
import tempfile
import time
from xml.etree.ElementTree import ParseError

from lib.daemon import check_file, resolve_cabal_bin, wait_for_socket

ROOT = Path(__file__).resolve().parents[1]
RELEASE = ROOT / "target/release"


@dataclass(frozen=True)
class Case:
    figure: int
    profiles: frozenset[str]
    format: str
    output: str
    extras: tuple[str, ...]
    recipe: str
    params: tuple[str, ...]


def safe_name(name):
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*", name):
        raise ValueError(f"invalid catalog name {name!r}")
    return name


def catalog(binary):
    lines = subprocess.check_output([binary, "--list-cases"], text=True).splitlines()
    if not lines or lines[0] != "mathdraw-stress-catalog-v1":
        raise ValueError("unknown stress catalog format")
    entries, seen = [], set()
    for line in lines[1:]:
        figure, profiles, fmt, output, extras, recipe, *params = line.split("\t")
        profiles = frozenset(profiles.split(","))
        if int(figure) < 1 or not profiles <= {"Smoke", "Full", "Selected"} or not params:
            raise ValueError(f"invalid stress case {line!r}")
        names = tuple(map(safe_name, extras.split(","))) if extras else ()
        entry = Case(int(figure), profiles, safe_name(fmt), safe_name(output),
                     names, recipe, tuple(map(safe_name, params)))
        key = (entry.format, entry.output)
        if key in seen or len(set((entry.output, *entry.extras))) != 1 + len(entry.extras):
            raise ValueError(f"duplicate outputs for {entry.output}")
        if entry.recipe not in {"", "tex-proof"}:
            raise ValueError(f"unknown stress output recipe {entry.recipe!r}")
        seen.add(key)
        entries.append(entry)
    return entries


def cases(entries, args):
    available = {case.figure for case in entries}
    requested = set(args.figure or [])
    if unknown := requested - available:
        raise ValueError(f"unknown figure(s) {sorted(unknown)}")
    profile = "Full" if args.full else "Smoke"
    chosen = [case for case in entries
              if case.format == args.format and (not requested or case.figure in requested)
              and (profile in case.profiles or (requested and "Selected" in case.profiles))]
    if not chosen or requested - {case.figure for case in chosen}:
        raise ValueError(f"no matching cases for one or more figures in {args.format!r} format")
    return chosen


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


def render(binary, folder, case, daemon, env, timeout, row):
    folder.mkdir()
    out = folder / case.output
    cmd = [binary, folder, case.format, *case.params]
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
                key, value = pair.split("=", 1)
                if value.lstrip("-").isdigit():
                    metrics[key] += int(value)
    row["metrics"] = metrics
    check_file(out)
    for name in case.extras:
        extra = folder / name
        if not extra.is_file() or not extra.stat().st_size:
            raise RuntimeError(f"missing required artifact {extra}")
        check_file(extra)
    if case.format == "mp4":
        row["video"] = inspect_video(out, metrics)
    row.update(bytes=out.stat().st_size, sha256=hashlib.sha256(out.read_bytes()).hexdigest())
    return out


def inspect_video(path, metrics):
    info = json.loads(subprocess.check_output([
        "ffprobe", "-v", "error", "-select_streams", "v:0", "-count_frames",
        "-show_entries", "stream=codec_name,width,height,r_frame_rate,duration,nb_read_frames",
        "-of", "json", path,
    ], text=True))["streams"][0]
    if int(info["nb_read_frames"]) != metrics["video_frames"] or info["r_frame_rate"] != f'{metrics["video_fps"]}/1':
        raise ValueError(f"video frame count or rate differs from the exported sequence: {info}")
    duration = metrics["video_frames"] / metrics["video_fps"]
    if abs(float(info["duration"]) - duration) > 0.001:
        raise ValueError(f"video duration differs from the exported sequence: {info}")
    return info


def publication(folder, overlay, review):
    source = folder / "proof.tex"
    source.write_text(r"""\documentclass{article}
\usepackage{graphicx,trimclip}
\pagestyle{empty}
\begin{document}
\setbox0=\hbox{\input{""" + overlay + r"""}}%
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
    for file in [source, folder / "proof.pdf"]:
        shutil.copy2(file, review / file.name)


def collect_outputs(out, case, review):
    review.mkdir(parents=True, exist_ok=True)
    for file in (out, *(out.parent / name for name in case.extras)):
        shutil.copy2(file, review / file.name)
    if case.recipe == "tex-proof":
        overlay, = [name for name in case.extras if name.endswith(".pdf_tex")]
        publication(out.parent, overlay, review)


def series(binary, root, case, args, trial, records):
    name = Path(case.output).stem
    folder = root / f"{name}-{trial}"
    folder.mkdir()
    with tempfile.TemporaryDirectory(prefix="md-stress-") as tmp, (folder / "daemon.log").open("w") as log:
        sock = Path(tmp) / "stress.sock"
        env = dict(os.environ, MATHDRAW_SOCKET=str(sock), MATHDRAW_PROFILE="1")
        daemon = subprocess.Popen([RELEASE / "mathdraw-daemon", "--socket", sock], env=env,
                                  stdout=log, stderr=log, start_new_session=True)
        try:
            for n in range(1 + args.warm):
                row = dict(case=name, params=case.params, fmt=case.format, trial=trial,
                           session=n, cache="cold" if not n else "warm", directory=str(folder))
                records.append(row)
                wait_for_socket(sock, daemon)
                out = render(binary, folder / str(n), case, daemon, env, args.timeout, row)
                if not n and not trial:
                    profile = "full" if args.full else "smoke"
                    review = ROOT / "review/stress" / profile
                    collect_outputs(out, case, review)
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
    parser.add_argument("--figure", action="append", type=positive)
    parser.add_argument("--format", default="pdf")
    parser.add_argument("--timeout", type=positive, default=120)
    parser.add_argument("--cold", type=positive, default=1)
    parser.add_argument("--warm", type=int, default=0, help="additional sessions per daemon")
    args = parser.parse_args()
    if args.warm < 0 or (args.format == "pdf" and not shutil.which("pdfinfo")):
        parser.error("warm must be non-negative and PDF checks require pdfinfo")
    subprocess.run(["cabal", "build", "exe:mathdraw-stress"], check=True)
    binary = resolve_cabal_bin("mathdraw-stress", ROOT, os.environ)
    try:
        selected = cases(catalog(binary), args)
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        parser.error(str(exc))
    if args.format == "mp4" and not all(shutil.which(tool) for tool in ("ffmpeg", "ffprobe")):
        parser.error("MP4 cases require FFmpeg and FFprobe")
    base = ROOT / "target/stress"
    base.mkdir(exist_ok=True, parents=True)
    root = Path(tempfile.mkdtemp(dir=base, prefix=time.strftime("%Y%m%d-%H%M%S-")))
    print(root, flush=True)
    (root / "environment.json").write_text(json.dumps(metadata(), indent=2))
    subprocess.run(["cargo", "build", "--release", "--workspace", "--locked"], check=True)
    records = []
    for case in selected:
        for trial in range(args.cold):
            batch = []
            series(binary, root, case, args, trial, batch)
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
