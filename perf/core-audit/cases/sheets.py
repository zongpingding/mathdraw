"""Assemble supplementary PDF evidence and quantify stroke deltas inside the panel."""
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

from PIL import Image, ImageChops

BASE = Path(__file__).resolve().parents[1]
ROOT = BASE.parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
from merge_review_pdfs import merge


def pixels(image):
    return image.get_flattened_data() if hasattr(image, "get_flattened_data") else image.getdata()


def compare(strokes):
    with TemporaryDirectory() as tmp:
        for key in ("order", "dashes"):
            images = []
            for name in ("source", "keep", "stack"):
                path = strokes / f"{key}-{name}.pdf"
                prefix = Path(tmp) / path.stem
                subprocess.run(["pdftoppm", "-singlefile", "-r", "144", "-png", path, prefix], check=True)
                with Image.open(prefix.with_suffix(".png")) as im:
                    images.append(im.convert("RGB").crop((48, 48, im.width-48, im.height-48)))
            for label, other in zip(("keep", "stack"), images[1:]):
                delta = ImageChops.difference(images[0], other)
                print(key, label, "pixels delta > 8", sum(max(p)>8 for p in pixels(delta)))


def main():
    run = ROOT / "target/core-audit"
    base = run / "after/render"
    strokes = run / "strokes"
    compare(strokes)
    samples = run / "uv"
    samples.mkdir(exist_ok=True)
    entries = []
    for path in sorted(base.glob("*/uv.pdf")):
        dest = samples / (path.parent.name + ".pdf")
        shutil.copyfile(path, dest)
        entries.append(("UV", dest))
    entries += [("Glass", p) for p in sorted((base / "glass").glob("*.pdf"))]
    entries += [("Box transforms", strokes / f"{key}-{name}.pdf")
                for key in ("order", "dashes") for name in ("source", "keep", "stack")]
    assert len(entries) == 35
    merge(entries, BASE / "results/edge-samples.pdf", 600., "qpdf")


if __name__ == "__main__":
    main()
