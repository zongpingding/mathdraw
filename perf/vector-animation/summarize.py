"""Check every candidate against the two published directories and summarize the study."""
import csv
import filecmp
import hashlib
import json
import os
import re
import struct
import subprocess
import tempfile
from collections import Counter
from pathlib import Path


ROOT = Path("target/mdva-p0")
PATHS = {
    "sample": ("base", "final", "review/mug-haskell/sample"),
    "short": ("base", "final", "review/mdva-mug-60fps/mug"),
    "spheres": ("base", "other", "review/mdva-shading/comparison"),
    "uv": ("base", "other", "surface(48,1,64)"),
    "gradient": ("base-gradient", "gradient", "surface(80,0,64)"),
    "rust": ("base", "other", "review/mug-to-torus/mug"),
    "full": ("base", "final-long", "review/mug-haskell/full"),
}


def inspect(stem, name):
    binary = stem.with_suffix(".mdva")
    page = stem.with_suffix(".html")
    entries = []
    with binary.open("rb") as stream:
        stream.seek(8)
        caps, = struct.unpack("<I", stream.read(4))
        stream.seek(-16, 2)
        index, count, magic = struct.unpack("<QI4s", stream.read(16))
        assert magic == b"AVDM"
        stream.seek(index)
        directory = list(struct.iter_unpack("<QII", stream.read(16 * count)))
        for frame, (offset, compressed, raw) in enumerate(directory):
            stream.seek(offset)
            field, = struct.unpack("<I", stream.read(4))
            assert field & 0x7fffffff == frame
            entries.append((compressed, raw, field >> 31))
        stream.seek(0)
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    with page.open("rb") as stream:
        title = re.search(r"<title>(.*?)</title>", stream.read(1024).decode(errors="replace"))[1]
    with tempfile.TemporaryDirectory(dir=ROOT) as folder:
        wrapped = Path(folder) / "rewrapped.html"
        subprocess.run([ROOT / "final/mathdraw", "wrap-html", binary, wrapped, "--title", title], check=True)
        size = wrapped.stat().st_size
    log = (stem.relative_to(ROOT).parts[0], name)
    times = (ROOT / log[0] / (log[1] + ".log")).read_text()
    seconds, rss = re.search(r"([0-9.]+)s client (\d+)KiB", times).groups()
    delta = sum(e[2] for e in entries)
    return dict(sha256=digest, mdva=binary.stat().st_size, html=page.stat().st_size, samePlayerHtml=size,
                caps=caps, independent=count-delta, delta=delta, seconds=float(seconds), clientKiB=int(rss)), entries


def summarize(name):
    left, right, stem = PATHS[name]
    if name == "rust" and "MDVA_RUST_REFERENCE" in os.environ:
        reference = os.environ["MDVA_RUST_REFERENCE"]
        assert filecmp.cmp(ROOT / reference / (stem + ".mdva"), ROOT / left / (stem + ".mdva"), shallow=False)
        left = reference
    base, before = inspect(ROOT / left / stem, name)
    actual, after = inspect(ROOT / right / stem, name)
    checks = json.loads((ROOT / (name + ".json")).read_text())
    assert "test result: ok" in (ROOT / (name + ".rust")).read_text()
    with (ROOT / (name + ".csv")).open() as f:
        data = [{k: int(v) for k, v in r.items()} for r in csv.DictReader(f)]
    assert len(data) == len(before) == len(after) == checks["frameCount"]
    columns = list(data[0])
    plans = columns[columns.index("mixed"):columns.index("chosenCaps")]
    for i, row in enumerate(data):
        assert row["frame"] == i
        assert (row["base"], row["raw"]) == before[i][:2]
        best = min([row["base"]] + [row[plan] for plan in plans])
        assert (best, row["chosenRaw"]) == after[i][:2], (name, i, best, after[i])
        if i % 15 == 0:
            assert before[i] == after[i] and not after[i][2]
    assert actual["mdva"] <= base["mdva"] and actual["samePlayerHtml"] == actual["html"]
    sums = {k: sum(r[k] for r in data) for k in columns if k not in ("frame", "chosenCaps")}
    saved = {k: sum(max(r["base"] - r[k], 0) for r in data) for k in plans}
    wins = {k: sum(r[k] < r["base"] for r in data) for k in plans}
    return dict(base=base, actual=actual, checks=checks, totals=sums, savedVsBase=saved,
                winsVsBase=wins, selected=Counter(r["chosenCaps"] for r in data))


if __name__ == "__main__":
    stats = {}
    for key in PATHS:
        stats[key] = summarize(key)
        print(key, stats[key]["base"]["mdva"], stats[key]["actual"]["mdva"], flush=True)
    (ROOT / "results.json").write_text(json.dumps(stats, indent=2) + "\n")
