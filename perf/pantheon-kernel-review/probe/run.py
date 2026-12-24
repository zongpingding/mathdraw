"""Reproduce the single-stream Type 4 experiment outside MathDraw."""
import argparse
import csv
import hashlib
import itertools
import json
import platform
import subprocess
import zlib
from pathlib import Path

import PIL
from PIL import Image


def vertex(point, rgb, bits, gradient):
    x, y = point
    offset = 0.131 if gradient else 0
    scale = 0.5 + 0.5 * x / 500 if gradient else 1
    coords = [round((v + offset) / 500 * (2**bits - 1)) for v in (x, y)]
    return (bytes([0]) + b"".join(v.to_bytes(bits // 8, "big") for v in coords)
            + bytes(round(c * scale) for c in rgb))


def mesh(bits, gradient, reverse, gap):
    red, blue = (255, 0, 0), (0, 0, 255)
    faces = [([(0, 0), (240, 0), (0, 240)], red),
             ([(30, 30), (230, 30), (30, 230)], blue)]
    if reverse:
        faces.reverse()
    b, c, d = (480, 20), (270, 230), (480, 230)
    if gradient:
        b, c, d = (478.93, 25.11), (279.97, 223.52), (468.3, 230)
    faces.append(([(270, 20), b, c], red))
    # The negative control deliberately opens a gap along the shared edge.
    shift = 2 if gap else 0
    faces.append(([(x + shift, y + shift) for x, y in (b, d, c)], red))
    return b"".join(vertex(p, rgb, bits, gradient) for tri, rgb in faces for p in tri)


def make_pdf(bits, compressed):
    dictionary = (f"<< /ShadingType 4 /ColorSpace /DeviceRGB /BitsPerCoordinate {bits}"
                  " /BitsPerComponent 8 /BitsPerFlag 8 /Filter /FlateDecode"
                  f" /Decode [0 500 0 500 0 1 0 1 0 1] /Length {len(compressed)} >>")
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 500 250] "
        b"/Resources << /Shading << /S 5 0 R >> >> /Contents 4 0 R >>",
        b"<< /Length 6 >>\nstream\n/S sh\nendstream",
        dictionary.encode() + b"\nstream\n" + compressed + b"\nendstream",
    ]
    data = b"%PDF-1.7\n%\xff\xff\xff\xff\n"
    xref = b"xref\n0 6\n0000000000 65535 f \n"
    for i, obj in enumerate(objects, 1):
        xref += f"{len(data):010} 00000 n \n".encode()
        data += f"{i} 0 obj\n".encode() + obj + b"\nendobj\n"
    return data + xref + f"trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{len(data)}\n%%EOF\n".encode()


def commands(mu, pdf, prefix, aa):
    png = prefix.with_suffix(".png")
    return {
        "mupdf": [mu, str(8 * aa), pdf, png],
        "ghostscript": ["gs", "-q", "-dSAFER", "-dBATCH", "-dNOPAUSE",
                        "-sDEVICE=png16m", f"-dGraphicsAlphaBits={4 if aa else 1}",
                        "-r216", f"-sOutputFile={png}", pdf],
        "poppler": ["pdftoppm", "-aaVector", "yes" if aa else "no", "-png",
                    "-singlefile", "-r", "216", pdf, prefix],
    }


def inspect(png, gradient, reverse, gap):
    with Image.open(png) as src:
        image = src.convert("RGB")
    if image.size != (1500, 750):
        raise ValueError(f"Unexpected dimensions in {png}")
    rgb = image.getpixel((222, 512))
    # This box lies inside both triangles. Both colors have zero green.
    overlap = image.crop((180, 450, 300, 540)).getextrema()
    winner = 0 if reverse else 2
    order_ok = overlap[winner][0] >= 110 and overlap[2 - winner][1] == 0 and overlap[1][1] == 0
    box = (855, 105, 1380, 645) if gradient else (825, 75, 1425, 675)
    patch = image.crop(box)
    leaks = sum(patch.getchannel("G").histogram()[1:])
    seam_ok = leaks > 0 if gap else leaks == 0 and patch.getextrema()[0][0] >= 110
    return dict(r=rgb[0], g=rgb[1], b=rgb[2], order_ok=order_ok,
                green_pixels=leaks, expected_gap=gap, passed=order_ok and seam_ok)


def experiment(out, mu, bits, gradient, reverse, gap=False):
    name = "gradient" if gradient else "flat"
    label = "red" if reverse else "blue"
    stem = "gap-control" if gap else f"{name}-{bits}-{label}"
    raw = mesh(bits, gradient, reverse, gap)
    compressed = zlib.compress(raw)
    pdf = out / "pdf" / f"{stem}.pdf"
    pdf.write_bytes(make_pdf(bits, compressed))
    for aa, engine in itertools.product((0, 1), ("mupdf", "ghostscript", "poppler")):
        prefix = out / "png" / f"{stem}-{engine}-{aa}"
        subprocess.run(commands(mu, pdf, prefix, aa)[engine], check=True)
        result = inspect(prefix.with_suffix(".png"), gradient, reverse, gap)
        yield dict(sample=pdf.name, bits=bits, shading=name, last=label, engine=engine,
                   aa=aa, raw_bytes=len(raw), flate_bytes=len(compressed), **result)


def version(cmd):
    return subprocess.check_output(cmd, stderr=subprocess.STDOUT, text=True).splitlines()[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", required=True, type=Path, help="New directory for all artifacts")
    out = parser.parse_args().out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    (out / "pdf").mkdir()
    (out / "png").mkdir()
    mu = out / "render_mu"
    source = Path(__file__).with_name("render_mu.c")
    subprocess.run(["cc", "-std=c11", "-O2", source, "-o", mu, "-lmupdf"], check=True)
    versions = dict(mupdf=version([mu]), poppler=version(["pdftoppm", "-v"]),
                    ghostscript=version(["gs", "--version"]), python=platform.python_version(),
                    pillow=PIL.__version__, zlib=zlib.ZLIB_RUNTIME_VERSION, dpi=216)
    (out / "environment.json").write_text(json.dumps(versions, indent=2) + "\n")
    cases = itertools.product((16, 24, 32), (False, True), (False, True))
    rows = [row for case in cases for row in experiment(out, mu, *case)]
    rows.extend(experiment(out, mu, 24, False, False, gap=True))
    with (out / "results.csv").open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=rows[0].keys(), lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)
    with (out / "sha256.txt").open("w") as f:
        for path in sorted((out / "pdf").glob("*.pdf")):
            print(hashlib.sha256(path.read_bytes()).hexdigest(), " pdf/" + path.name, file=f)
    failures = [row for row in rows if not row["passed"]]
    print(f"{len(rows)} renders including six controls, {len(failures)} failures. {out}")
    if len(rows) != 78 or failures:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
