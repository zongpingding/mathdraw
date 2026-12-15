"""Measure specific output regressions after the stress runs."""
import argparse
import json
import struct
import tempfile
from xml.etree import ElementTree as ET
from io import BytesIO
from pathlib import Path
import subprocess

import numpy as np
from PIL import Image


FULL = Path("review/stress/full")


def render(name, dpi):
    cmd = ["pdftoppm", "-singlefile", "-r", str(dpi), FULL / f"{name}.pdf"]
    return np.asarray(Image.open(BytesIO(subprocess.check_output(cmd, timeout=60))), dtype=np.int16)


def check_labels():
    # Measure ink added to the unlabeled base by the two different backends.
    # The 360 dpi run has five samples per bp. Windows use bottom-left origins.
    base, original, proof = (render(name, 360) for name in ("04-publication", "04", "proof"))
    assert original.shape == proof.shape == base.shape
    for label, x, y in (("d_i", 96, 126), ("F_z1", 336, 175)):
        left, top = 5 * (x - 3), base.shape[0] - 5 * (y + 17)
        window = np.s_[top:top + 97, left:left + 130]
        boxes = []
        for img in (original, proof):
            rows, cols = np.where(((base[window] - img[window]) > 110).any(axis=2))
            assert rows.size, f"missing {label}"
            boxes.append(np.array([cols.min(), rows.min(), cols.max(), rows.max()]))
        delta = np.abs(boxes[0] - boxes[1]).max() / 5
        print(label, "maximum ink edge deviation (bp)", delta)
        assert delta <= 0.4, (label, boxes)


def check_walls():
    # The rear faces must cover a substantial area, not just a few slivers.
    for name in ("05", "05-reverse"):
        r, g, b = render(name, 144).transpose(2, 0, 1)
        pink = ((r - g > 35) & (abs(g - b) < 12)).sum()
        yellow = ((r - b > 47) & (abs(g - r) < 16)).sum()
        print(name, "pink and yellow pixels", pink, yellow)
        assert min(pink, yellow) > 20000, name


def check_seams():
    # Cairo reproduces the bright seams in a uniformly black interior region.
    for cells in (300, 500):
        pdf = FULL / f"09-overlay-{cells}-2048.pdf"
        for size in (670, 1450, 2350):
            cmd = ["pdftocairo", "-png", "-singlefile", "-scale-to", str(size), pdf, "-"]
            image = Image.open(BytesIO(subprocess.check_output(cmd, timeout=60)))
            area = np.asarray(image.convert("RGB"))[int(.46*size):int(.54*size), int(.59*size):int(.64*size)]
            print(cells, size, "peak interior channel", area.max())
            assert area.max() == 0, (cells, size)


def check_band_edges():
    # Cross both inner edges near the lower-right corner, away from crossings.
    # Crop at 48 pixels per bp so the original sub-point gaps are resolved.
    scale = 48
    cmd = ["pdftoppm", "-singlefile", "-r", str(72 * scale),
           "-x", str(318 * scale), "-y", str(386 * scale),
           "-W", str(14 * scale), "-H", str(6 * scale), FULL / "01.pdf"]
    crop = np.asarray(Image.open(BytesIO(subprocess.check_output(cmd, timeout=60))))
    for edge, scan in (("lower", crop[:, 2 * scale]), ("right", crop[2 * scale, 8 * scale:])):
        # Follow the stroke from its center into the blue fill for one bp.
        dark = np.flatnonzero(scan.max(axis=1) < 100)
        assert dark.size, edge
        start = dark[dark.size // 2]
        strip = scan[start:start + scale]
        assert len(strip) == scale and int(strip[-1, 2]) - int(strip[-1, 0]) > 50, edge
        white = (strip.min(axis=1) > 240).sum()
        print("01", edge, "white pixels between grid and band", white)
        assert white == 0, edge


def check_saddle():
    # Sample the folded wing between the two blue bands at four pixels per bp.
    patch = render("01", 288)[182*4:202*4, 130*4:158*4]
    paper = (patch.min(axis=2) == 255).mean()
    ink = (patch.max(axis=2) < 120).mean()
    print("01 saddle paper and dark ink fractions", round(paper, 3), round(ink, 3))
    assert paper > 0.6 and ink > 0.01


def check_relief():
    data = (FULL / "05-relief.glb").read_bytes()
    length = struct.unpack_from("<I", data, 12)[0]
    gltf = json.loads(data[20:20 + length])
    bounds = []
    for mesh in gltf["meshes"]:
        index = mesh["primitives"][0]["attributes"]["POSITION"]
        acc = gltf["accessors"][index]
        view = gltf["bufferViews"][acc["bufferView"]]
        start = 28 + length + view.get("byteOffset", 0) + acc.get("byteOffset", 0)
        assert acc["componentType"] == 5126 and acc["type"] == "VEC3"
        z = np.ndarray(acc["count"], dtype="<f4", buffer=data, offset=start + 8,
                       strides=(view.get("byteStride", 12),))
        bounds.append((z.min(), z.max()))
    assert np.allclose(bounds, [(-0.22, 0), (0, 0.18)])
    print("05-relief wall and glyph Z extents", np.round(np.array(bounds, dtype=float), 3).tolist())


def check_hairlines(browser):
    # Isolate a real exported pen and stylesheet on white. Summed pixel
    # coverage accounts for the two antialiased rows of a centered hairline.
    doc = ET.parse(FULL.parent / "smoke/07.svg")
    pen = doc.find('.//{*}path[@vector-effect="non-scaling-stroke"]')
    assert pen is not None and pen.get("stroke") == "#000000"
    sheet = doc.find(".//{*}style")
    with tempfile.TemporaryDirectory() as tmp:
        svg = Path(tmp) / "probe.svg"
        png = Path(tmp) / "probe.png"
        for zoom in (1, 2, 4):
            root = ET.Element("{http://www.w3.org/2000/svg}svg", width="180", height="90",
                              viewBox=f"0 0 {180/zoom} {90/zoom}")
            pen.set("d", f"M1 {40/zoom}H150")
            root.extend([pen, sheet])
            ET.ElementTree(root).write(svg)
            cmd = [browser, "--headless", "--disable-gpu", "--no-first-run",
                   "--disable-background-networking", f"--user-data-dir={tmp}/profile",
                   f"--force-device-scale-factor={zoom}", "--window-size=270,260",
                   f"--screenshot={png}", svg.as_uri()]
            subprocess.run(cmd, check=True, capture_output=True, timeout=30)
            with Image.open(png) as im:
                ink = 1 - np.asarray(im.convert("L"))[:80*zoom, 80*zoom] / 255
            print("07 SVG viewBox and device scale", zoom, "coverage", round(ink.sum(), 3))
            assert abs(ink.sum() - 1) < 0.08


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--chrome", help="Chrome executable for the SVG device pixel test")
    args = parser.parse_args()
    if args.chrome:
        check_hairlines(args.chrome)
    check_saddle()
    check_band_edges()
    check_relief()
    check_labels()
    check_walls()
    check_seams()
