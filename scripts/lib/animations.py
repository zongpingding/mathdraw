"""Standalone MDVA animation and boundary-stress registry and validation helpers."""

from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
from typing import NamedTuple


class Animation(NamedTuple):
    name: str
    source: str
    sample: tuple
    full: tuple
    full_args: tuple = ()
    kind: str = "mdva"
    opt_level: str = "-O1"


# Parameters per profile: frames, fps, PDF keyframes, SVG keyframes.
ANIMATIONS = (
    Animation("rust-mug", "examples/rust/examples/mug_to_torus/main.rs", (20, 1, 0, 6), (1200, 60, 0, 6)),
    Animation("haskell-mug", "examples/plain/haskell/mug_to_torus/MugToTorus.hs", (20, 1, 1, 1), (1200, 60, 0, 0), ("full",)),
    Animation("genus-morph", "examples/plain/haskell/GenusMorphAnim.hs", (12, 2, 3, 3), (600, 30, 3, 3)),
    Animation("sphere-eversion", "examples/plain/haskell/SphereEversionAnim.hs", (12, 2, 6, 6), (288, 24, 6, 6)),
    Animation(
        "mandelbrot-mdva-stress",
        "examples/core/stress/MandelbrotMdvaStressAnim.hs",
        (6, 2, 0, 0),
        (300, 30, 0, 0),
        (),
        "mdva",
        "-O2",
    ),
    Animation(
        "mandelbrot-ffmpeg-stress",
        "examples/core/stress/MandelbrotFfmpegStressAnim.hs",
        (15, 30, 0, 0),
        (300, 30, 0, 0),
        (),
        "mp4",
        "-O2",
    ),
)


def selected(args, rust: bool):
    needle = getattr(args, "filter", "").lower()
    return [
        job for job in ANIMATIONS
        if job.source.endswith(".rs") == rust and needle in (job.name + " " + job.source).lower()
    ]


def check_animation(path: Path, frames: int, fps: int) -> None:
    size = path.stat().st_size
    with path.open("rb") as stream:
        header = stream.read(40)
        if struct.unpack_from("<4sH", header) != (b"MDVA", 1):
            raise ValueError(f"Invalid MDVA header: {path}")
        if struct.unpack_from("<II", header, 20) != (fps, 1):
            raise ValueError(f"Unexpected playback rate: {path}")
        stream.seek(-24, 2)
        tables, index, count, magic = struct.unpack("<QQI4s", stream.read(24))
        if (magic, count) != (b"AVDM", frames) or index + frames * 16 != size - 24 or not 40 < tables <= index:
            raise ValueError(f"Invalid MDVA frame count or footer: {path}")
        stream.seek(index)
        for offset, _, _ in struct.iter_unpack("<QII", stream.read(frames * 16)):
            if not 40 <= offset < tables:
                raise ValueError(f"Invalid MDVA frame offset: {path}")
    html = path.with_suffix(".html")
    with html.open("rb") as stream:
        start = stream.read(16384)
        stream.seek(-256, 2)
        end = stream.read()
    if (
        b'<canvas id="mdva-canvas"' not in start
        or b"application/x-mdva-base122" not in start
        or b"</html>" not in end
        or html.stat().st_size <= size
    ):
        raise ValueError(f"Missing or incomplete HTML player: {html}")


def check_mp4(path: Path, frames: int) -> None:
    if not path.is_file() or path.stat().st_size <= 0:
        raise ValueError(f"Missing or empty MP4 output: {path}")
    ffprobe = shutil.which("ffprobe")
    if ffprobe is None:
        return
    proc = subprocess.run(
        [
            ffprobe, "-v", "error", "-select_streams", "v:0",
            "-count_packets", "-show_entries", "stream=nb_read_packets",
            "-of", "csv=p=0", str(path),
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise ValueError(f"ffprobe failed on {path}: {proc.stderr.strip()}")
    got = int(proc.stdout.strip().splitlines()[-1])
    if got != frames:
        raise ValueError(f"Unexpected MP4 frame count for {path}: got {got}, expected {frames}")


def build_haskell_animation(root: Path, job: Animation, env: dict, run_cmd, direct: bool) -> Path:
    source = root / job.source
    cache = root / ".build_demos_cache/animations" / job.name
    cache.mkdir(parents=True, exist_ok=True)
    binary = cache / job.name
    cmd = [
        "ghc", "--make", job.opt_level, "-threaded", "-rtsopts", f"-i{source.parent}",
        "-outputdir", str(cache), "-o", str(binary), str(source),
    ]
    if direct:
        cmd += [f"-i{root / 'haskell/src'}", f"-i{root / 'lab/src'}"]
    else:
        cmd = ["cabal", "exec", "--offline", "--", *cmd]
        for package in ("mathdraw", "mathdraw-lab", "containers", "array", "bytestring", "directory", "process"):
            cmd.extend(["-package", package])
    run_cmd(cmd, root / "lab", env, job.name)
    return binary


def render_animation(root: Path, job: Animation, profile: str, cmd, env: dict, run_cmd, check_file, verify_player: bool) -> float:
    destination = root / "review/animations" / profile / job.name
    destination.mkdir(parents=True, exist_ok=True)
    frames, fps, pdf_count, svg_count = getattr(job, profile)
    print(f"Running {job.name} ({frames} frames at {fps} fps)...", flush=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as folder:
        work = Path(folder)
        elapsed = run_cmd(list(map(str, cmd)), work, env, job.name)
        files = sorted((work / "review").glob("*/*.*"))
        if job.kind == "mp4":
            mp4s = [p for p in files if p.suffix == ".mp4"]
            if len(mp4s) != 1:
                raise RuntimeError(f"{job.name}: expected 1 .mp4 file, got {len(mp4s)}")
            check_mp4(mp4s[0], frames)
            for path in files:
                path.replace(destination / path.name)
            return elapsed
        expected = {".mdva": 1, ".html": 1, ".pdf": pdf_count, ".svg": svg_count}
        for ext, count in expected.items():
            if sum(path.suffix == ext for path in files) != count:
                raise RuntimeError(f"{job.name}: expected {count} {ext} files")
        mdva_path = next(p for p in files if p.suffix == ".mdva")
        check_animation(mdva_path, frames, fps)
        if verify_player and shutil.which("node"):
            run_cmd(["node", str(root / "scripts/audits/check_animation.js"), str(mdva_path)], work, env, job.name)
        for path in files:
            check_file(path)
        for path in files:
            path.replace(destination / path.name)
        return elapsed
