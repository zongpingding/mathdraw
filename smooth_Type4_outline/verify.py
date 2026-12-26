#!/usr/bin/env python3
"""Compare the three production PDFs to the accepted renders, using the same local MuPDF."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

import numpy as np
from PIL import Image


ROOT = Path(__file__).resolve().parent
BEFORE = ROOT / "before"
ACCEPTED = ROOT / "t64all"
# Pixels/pt, x, y, width and height in pt from the top left of page one.
CROPS = {
    "cylinder": {
        "tubes": (16, 154, 105, 67, 43),
        "joints": (15, 164, 124, 21, 62),
        "sphere": (12, 162, 102, 22, 20),
    },
    "chmutov": {
        "middle": (11, 275, 62, 84, 52),
        "middle_rim": (65, 297, 80, 13, 11),
        "middle_corner": (65, 297, 87, 8, 7),
        "right": (12, 514, 72, 46, 32),
        "right_top": (40, 542, 78, 9, 5),
        "right_edge": (45, 539, 85, 5, 9),
    },
    "stress": {
        "cap": (24, 357, 260, 12, 20),
        "contact": (40, 308, 312, 15, 14),
        "cones": (8, 284, 245, 145, 110),
    },
}
EDGE_CROPS = {
    "cylinder": (16, 175, 115, 36, 32),
    "chmutov": (11, 296, 80, 48, 25),
    "stress": (5, 284, 245, 145, 110),
}
STRESS_PANELS = {
    "sphere_cone": (4, 40, 50, 155, 138),
    "torus": (4, 274, 59, 160, 110),
    "cube_saddle": (4, 14, 250, 185, 116),
    "cones": EDGE_CROPS["stress"],
}


def render(mu, pdf, path, crop, aa=8):
    subprocess.run([mu, pdf, path, *map(str, crop), str(aa)], check=True)
    with Image.open(path) as image:
        return np.asarray(image, dtype=np.int16)


def check_crop(mu, pdf, name, crop, tmp, out):
    expected = render(mu, ACCEPTED / pdf.name, tmp / "accepted.png", crop)
    actual = render(mu, pdf, out / f"{name}.png", crop)
    diff = np.abs(actual - expected).max(axis=2)
    # The full cone panel also includes distant silhouettes. Check its
    # average, and check every individual pixel at both cap contacts.
    ok = diff.mean() <= 0.1 and (diff.max() <= 16 or name == "cones" and diff.max() <= 48)
    result = dict(crop=crop, max=int(diff.max()), mean=round(float(diff.mean()), 6),
                  over_16=int((diff > 16).sum()))
    if name == "tubes":
        # Green-channel contrast at both of the reported highlight defects.
        samples = [(886, 361), (644, 302)]
        result["highlight_green"] = [int(actual[y, x, 1]) for x, y in samples]
        ok &= all(abs(int(actual[y, x, 1] - expected[y, x, 1])) <= 8 for x, y in samples)
    result["pass"] = bool(ok)
    return result


def edge_error(mu, pdf, crop, tmp):
    # Independent reference: average 6x6 samples of the unmodified scene.
    n = 6
    scale, x, y, w, h = crop
    high = render(mu, BEFORE / pdf.name, tmp / "hi.png", (n * scale, x, y, w, h))
    blocks = high.reshape(h * scale, n, w * scale, n, 3)
    mask = np.ptp(blocks, axis=(1, 3)).max(axis=2) >= 30
    if not mask.any():
        raise ValueError(f"empty edge sample in {pdf.name}")
    reference = blocks.mean(axis=(1, 3))[mask]

    def mae(source):
        low = render(mu, source, tmp / "low.png", crop)
        return round(float(np.abs(low[mask] - reference).mean()), 3)

    old, new = mae(BEFORE / pdf.name), mae(pdf)
    # Stress already had antialiased outlines. Require preservation there.
    limit = 1.05 if pdf.stem == "stress" else 0.6
    return dict(crop=crop, samples=int(mask.sum()), before=old, candidate=new,
                **{"pass": new <= limit * old})


def partial_samples(pixels):
    # Scan from white into the object, in both directions along each axis.
    # A hard edge jumps directly to the interior colour at the first sample.
    ink = 255 - pixels.min(axis=2)
    partial = total = 0
    for axis in (ink, ink.T):
        for scan in (axis, axis[:, ::-1]):
            outside, rim, inside = scan[:, :-2], scan[:, 1:-1], scan[:, 2:]
            valid = (outside <= 3) & (rim > 3) & (inside > 75)
            total += int(valid.sum())
            partial += int((valid & (rim < 0.95 * inside)).sum())
    if not total:
        raise ValueError("no silhouette transitions")
    return dict(partial=partial, total=total, ratio=round(partial / total, 5))


def check_silhouette(mu, pdf, crop, tmp):
    def measure(source, aa):
        return partial_samples(render(mu, source, tmp / "panel.png", crop, aa))

    old = measure(BEFORE / pdf.name, 8)
    new = measure(pdf, 8)
    hard = measure(pdf, 0)
    # Both the old AA result and an explicit AA-off control must be meaningful.
    ok = old["ratio"] > 0.8 and new["ratio"] >= old["ratio"] - 0.01 and hard["ratio"] < 0.1
    return dict(crop=crop, before=old, candidate=new, no_aa=hard, **{"pass": ok})


def verify(mu, candidate, tmp, out, quick):
    report = {"mupdf": subprocess.check_output([mu], text=True).strip(),
              "files": {}, "crops": {}, "edges": {}, "silhouettes": {}}
    for stem, crops in CROPS.items():
        pdf = candidate / (stem + ".pdf")
        subprocess.run(["qpdf", "--check", pdf], check=True, stdout=subprocess.DEVNULL)
        data = pdf.read_bytes()
        count = data.count(b"/ShadingType 4")
        images = data.count(b"/Subtype /Image")
        report["files"][stem] = dict(bytes=len(data), streams=count, images=images,
                                    **{"pass": count > 0 and images == 0})
        for name, crop in crops.items():
            report["crops"][name] = check_crop(mu, pdf, name, crop, tmp, out)
            if not quick:
                render(mu, BEFORE / pdf.name, out / f"{name}-before.png", crop)
        if not quick:
            report["edges"][stem] = edge_error(mu, pdf, EDGE_CROPS[stem], tmp)
    if not quick:
        for name, crop in STRESS_PANELS.items():
            report["silhouettes"][name] = check_silhouette(mu, candidate / "stress.pdf", crop, tmp)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", type=Path, default=ROOT / "after")
    parser.add_argument("--out", type=Path, default=ROOT.parent / "target/visibility-audit/type4")
    parser.add_argument("--quick", action="store_true", help="Skip the supersampling and before PNGs")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        tmp = Path(work)
        mu = tmp / "render"
        subprocess.run(["cc", "-std=c11", "-O2", ROOT / "render.c", "-o", mu, "-lmupdf"], check=True)
        report = verify(mu, args.candidate, tmp, args.out, args.quick)
    failed = []
    print("MuPDF", report["mupdf"])
    for kind in ("files", "crops", "edges", "silhouettes"):
        for name, result in report[kind].items():
            print(kind, name, result)
            if not result["pass"]:
                failed.append(f"{kind}/{name}")
    (args.out / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    if failed:
        raise SystemExit("Failed " + ", ".join(failed))


if __name__ == "__main__":
    main()
