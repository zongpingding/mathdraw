#!/usr/bin/env python3
"""Check the expected demo files after a full build, without modifying them."""
import argparse
from collections import Counter
import json
from pathlib import Path
import struct
import subprocess
import xml.etree.ElementTree as ET

from build_all_demos import output_state


def check_file(path):
    if path.suffix == ".pdf":
        subprocess.run(["pdfinfo", path], check=True, stdout=subprocess.DEVNULL)
    elif path.suffix == ".svg":
        if ET.parse(path).getroot().tag.split("}")[-1] != "svg":
            raise ValueError(f"Expected SVG root in {path}")
    elif path.suffix == ".glb":
        data = path.read_bytes()
        magic, ver, size, count, kind = struct.unpack_from("<4sIII4s", data)
        if (magic, ver, size, kind) != (b"glTF", 2, len(data), b"JSON") or 20 + count > size:
            raise ValueError(f"Invalid glTF header in {path}")
        json.loads(data[20:20 + count])


def main():
    root = Path(__file__).resolve().parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, nargs="?", default=root / "review")
    folder = parser.parse_args().folder
    sources = list((root / "haskell/app").glob("*.hs"))
    export = root / "crates/mathdraw-export/src"
    sources += [export / "main.rs", *sorted((export / "bin").glob("*.rs"))]
    names = {p.name for src in sources for p in output_state(src.read_text(), root)}
    for name in sorted(names):
        check_file(folder / name)
    print("Verified", dict(Counter(Path(name).suffix for name in sorted(names))))


if __name__ == "__main__":
    main()
