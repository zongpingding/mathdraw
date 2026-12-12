#!/usr/bin/env python3
"""Render the release demo in a temporary directory and sample both output formats."""
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
WIDTH, HEIGHT = 590, 580


def check_pixels(name, pdf):
    ppm = subprocess.check_output(
        ["pdftoppm", "-singlefile", "-scale-to", str(WIDTH), "-"], input=pdf)
    magic, size, color, data = ppm.split(b"\n", 3)
    if (magic, size, color) != (b"P6", b"590 580", b"255") or len(data) != WIDTH * HEIGHT * 3:
        raise ValueError(f"{name} has unexpected raster dimensions")
    # Cyclic occlusion in the upper right, then the cap and two outer walls.
    samples = {(386, 216): (22, 69, 158), (484, 216): (247, 84, 46),
               (435, 135): (0, 150, 143), (122, 422): (242, 82, 45),
               (132, 465): (0, 121, 115), (176, 386): (20, 62, 143)}
    for (x, y), expected in samples.items():
        i = 3 * (y * WIDTH + x)
        actual = tuple(data[i:i + 3])
        if max(abs(a - b) for a, b in zip(actual, expected)) > 10:
            raise ValueError(f"{name} at {(x, y)} expected {expected}, got {actual}")
    print(f"{name} passed {len(samples)} pixel checks")


def main():
    with tempfile.TemporaryDirectory(prefix="mathdraw-visual-") as tmp:
        svg = Path(tmp) / "boundary.svg"
        subprocess.run([ROOT / "target/release/boundary_demo", svg], cwd=tmp, check=True)
        check_pixels("PDF", (Path(tmp) / "review/boundary_demo.pdf").read_bytes())
        check_pixels("SVG", subprocess.check_output(["rsvg-convert", "-f", "pdf", svg]))


if __name__ == "__main__":
    main()
