"""Measure frame workers and CPU affinity separately for the genus-morph sample on Linux."""

from hashlib import sha256
import json
from pathlib import Path
import os
from statistics import median
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "scripts"))
from animation_demos import check_animation
from build_all_demos import managed_daemon


def render(threads, env):
    binary = ROOT / ".build_demos_cache/animations/genus-morph/genus-morph"
    with tempfile.TemporaryDirectory() as tmp:
        cmd = [binary, "sample", "+RTS", f"-N{threads}", "-RTS"]
        start = time.perf_counter()
        subprocess.run(cmd, cwd=tmp, env=env, stdout=subprocess.DEVNULL, check=True)
        elapsed = time.perf_counter() - start
        data = Path(tmp) / "review/genus-morph/genus_morph_sample.mdva"
        check_animation(data, 12, 2)
        return {"workers": threads, "seconds": round(elapsed, 4),
                "mdva": sha256(data.read_bytes()).hexdigest(),
                "html": sha256(data.with_suffix(".html").read_bytes()).hexdigest()}


def sample(label, threads, mask):
    release = ROOT / "target/release"
    env = dict(os.environ, MATHDRAW_BIN=str(release / "mathdraw"))
    saved = os.sched_getaffinity(0)
    try:
        # Spawn both client and daemon under the same CPU mask, with a fresh daemon cache.
        os.sched_setaffinity(0, mask)
        with managed_daemon(ROOT, release, env, None) as runtime:
            result = render(threads, runtime)
    finally:
        os.sched_setaffinity(0, saved)
    print(label, result["seconds"], flush=True)
    return dict(result, label=label, cpus=sorted(mask))


def main():
    cpus = os.sched_getaffinity(0)
    configs = {"one_cpu": (1, {min(cpus)}), "N1": (1, cpus), "N2": (2, cpus), "N4": (4, cpus)}
    schedules = [list(configs), list(reversed(configs)), ["N2", "one_cpu", "N4", "N1"]]
    runs = [sample(label, *configs[label]) for labels in schedules for label in labels]
    times = {label: median(s["seconds"] for s in runs if s["label"] == label) for label in configs}
    result = {"runs": runs, "median_s": times}
    print(times)
    dest = ROOT / "target/core-audit/parallel.json"
    dest.parent.mkdir(exist_ok=True, parents=True)
    dest.write_text(json.dumps(result, indent=2) + "\n")
    for key in ("mdva", "html"):
        assert len({s[key] for s in runs}) == 1, f"{key} differs"


if __name__ == "__main__":
    main()
