"""Measure PDF reader and sampling differences against the raw RGB8 sample grid."""
from io import BytesIO
from pathlib import Path
import subprocess
import tempfile

import numpy as np
from PIL import Image


def reference(folder, cells):
    with tempfile.TemporaryDirectory() as tmp:
        pdf = folder / f"09-raster-{cells}-2048.pdf"
        subprocess.run(["pdfimages", pdf, Path(tmp) / "raw"], check=True, timeout=60)
        samples = np.array(Image.open(Path(tmp) / "raw-000.ppm"))
    assert samples.shape == (cells, cells, 3)
    black = np.max(samples, axis=2) == 0
    edges = np.zeros_like(black)
    for axis in (0, 1):
        delta = black != np.roll(black, 1, axis=axis)
        edges |= delta | np.roll(delta, -1, axis=axis)
    return samples, edges


def compare(folder, cells, mode):
    pdf = folder / f"09-{mode}-{cells}-2048.pdf"
    # The 300 pt panel starts 14 pt from the page edges. At 720 dpi both
    # 300 and 500 cell grids have an integral number of pixels per cell.
    cmd = ["pdftoppm", "-r", "720", "-x", "140", "-y", "140", "-W", "3000",
           "-H", "3000", "-singlefile", "-aaVector", "no", pdf]
    rendered = np.asarray(Image.open(BytesIO(subprocess.check_output(cmd, timeout=120))))
    assert rendered.shape == (3000, 3000, 3)
    samples, edges = reference(folder, cells)
    scale = 3000 // cells
    blocks = rendered.reshape(cells, scale, cells, scale, 3)
    total = edge = maximum = 0
    for stripe in range(cells):
        error = np.abs(blocks[stripe].astype(np.int16) - samples[stripe, :, None, :])
        total += error.sum()
        edge += error[:, edges[stripe]].sum()
        maximum = max(maximum, error.max())
    print(cells, mode, "mean", total / rendered.size, "edge", edge / (edges.sum() * scale**2 * 3),
          "max", maximum, flush=True)


if __name__ == "__main__":
    for count in (300, 500):
        for method in ("raster", "overlay", "gouraud"):
            compare(Path("review/stress/full"), count, method)
