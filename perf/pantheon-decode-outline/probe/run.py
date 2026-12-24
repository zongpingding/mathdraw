"""Reproduce the PDF number serialization and outline coverage measurements."""
import argparse
import csv
import hashlib
import json
import platform
import re
import subprocess
import tempfile
import zlib
from decimal import Decimal
from pathlib import Path

import numpy as np
import PIL
from PIL import Image

HERE = Path(__file__).resolve().parent
X, Y, R = 250.197, 123.333, 92.0
N = 768
CASES = ("direct", "clipped", "path", "direct-stroke", "clipped-stroke")


def table(path, rows):
    with path.open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=rows[0].keys(), lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def decode(out, tmp):
    cmd = ["cargo", "run", "--quiet", "--locked", "--offline", "--manifest-path",
           HERE / "decode/Cargo.toml", "--target-dir", tmp / "cargo"]
    raw = subprocess.check_output(cmd, text=True)
    (out / "decode.txt").write_text(raw)
    numbers = re.search(r"/Decode \[([^\]]+)\]", raw).group(1).split()
    pairs = [line.split(" => ") for line in raw.splitlines() if " => " in line]
    if len(numbers) != 4 or len(pairs) != 4:
        raise ValueError("Unexpected pdf-writer output")
    rows = []
    for (source, rounded), written in zip(pairs, numbers):
        rows.append(dict(input=source, f32_display=rounded, pdf_text=written,
                         pdf_minus_input=Decimal(written) - Decimal(source)))
    table(out / "decode.csv", rows)


def make_pdf(bits, compressed, stream):
    dictionary = (f"<< /ShadingType 4 /ColorSpace /DeviceRGB /BitsPerCoordinate {bits}"
                  " /BitsPerComponent 8 /BitsPerFlag 8 /Filter /FlateDecode"
                  f" /Decode [0 500 0 500 0 1 0 1 0 1] /Length {len(compressed)} >>")
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 500 250] "
        b"/Resources << /Shading << /S 5 0 R >> >> /Contents 4 0 R >>",
        f"<< /Length {len(stream)} >>\nstream\n".encode()+stream+b"endstream",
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


def ring(radius):
    angle = np.arange(N) * 2 * np.pi / N
    return list(zip(X + radius * np.cos(angle), Y + radius * np.sin(angle)))


def vertex(point, rgb):
    coords = [round(v / 500 * (2**24 - 1)) for v in point]
    return bytes([0]) + b"".join(v.to_bytes(3, "big") for v in coords) + bytes(rgb)


def sample(case):
    # Keep the unused shading resource in the path control to reproduce the original PDF.
    clipped = case.startswith("clipped") or case == "path"
    boundary = ring(R)
    path = (" ".join(f"{p:.7f} {q:.7f} " + ("l" if i else "m")
                     for i, (p, q) in enumerate(boundary)) + " h ").encode()
    red = (190, 0, 0)
    raw = []
    if clipped:
        outer = ring(R + 0.5)
        for i in range(N):
            patch = (boundary[i-1], outer[i-1], outer[i], boundary[i-1], outer[i], boundary[i])
            raw.extend(vertex(p, red) for p in patch)
    for i in range(N):
        raw.extend([vertex((X, Y), (255, 0, 150)), vertex(boundary[i-1], red),
                    vertex(boundary[i], red)])
    clip = path + b"W* n " if clipped else b""
    stroke = b"0 G 0.6 w " + path + b"S" if case.endswith("-stroke") else b""
    stream = b"q " + clip + b"/S sh Q " + stroke + b"\n"
    if case == "path":
        stream = path + b"f\n"
    return make_pdf(24, zlib.compress(b"".join(raw)), stream)


def reference(stroke):
    radius = (R + (0.3 if stroke else 0)) * 3
    j, i = np.mgrid[0:750, 0:1500]
    a, b = i - 3*X, j - 3*(250-Y)
    mask = np.abs(np.hypot(a + 0.5, b + 0.5) - radius) < 2
    u, v = a[mask], b[mask]
    outside = np.zeros(len(u))
    for s in range(16):
        for t in range(16):
            outside += np.square(u + (s+0.5)/16) + np.square(v + (t+0.5)/16) > radius**2
    return mask, outside / 256


def partial(values):
    return int(np.count_nonzero((values > 0) & (values < 1)))


def measure(out, mu, case):
    pdf = out / "pdf" / (case + ".pdf")
    pdf.write_bytes(sample(case))
    mask, ref = reference(case.endswith("-stroke"))
    for engine in ("poppler", "mupdf", "ghostscript"):
        prefix = out / "png" / f"{case}-{engine}"
        subprocess.run(commands(mu, pdf, prefix, 1)[engine], check=True)
        with Image.open(prefix.with_suffix(".png")) as src:
            green = np.asarray(src.convert("RGB"))[:, :, 1]
        if green.shape != mask.shape or green[380, 750] != 0 or green[0, 0] != 255:
            raise ValueError(f"Invalid sample {prefix}")
        actual = green[mask] / 255.0
        yield dict(case=case, engine=engine, pixels=len(ref), reference_partial=partial(ref),
                   actual_partial=partial(actual), mae=f"{np.abs(actual-ref).mean():.8f}")


def version(*cmd):
    return subprocess.check_output(cmd, stderr=subprocess.STDOUT, text=True).splitlines()[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="A new evidence directory")
    out = parser.parse_args().out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    (out / "pdf").mkdir()
    (out / "png").mkdir()
    with tempfile.TemporaryDirectory() as work:
        tmp = Path(work)
        decode(out, tmp)
        mu = tmp / "render_mu"
        subprocess.run(["cc", "-std=c11", "-O2", HERE / "render_mu.c", "-o", mu, "-lmupdf"], check=True)
        versions = dict(mupdf=version(mu), poppler=version("pdftoppm", "-v"),
                        ghostscript=version("gs", "--version"), rustc=version("rustc", "--version"),
                        python=platform.python_version(), pillow=PIL.__version__,
                        numpy=np.__version__, zlib=zlib.ZLIB_RUNTIME_VERSION, dpi=216)
        (out / "environment.json").write_text(json.dumps(versions, indent=2) + "\n")
        rows = [row for case in CASES for row in measure(out, mu, case)]
        table(out / "outline.csv", rows)
    files = sorted(p for p in out.rglob("*") if p.is_file())
    with (out / "sha256.txt").open("w") as f:
        for path in files:
            print(hashlib.sha256(path.read_bytes()).hexdigest(), " " + path.relative_to(out).as_posix(), file=f)
    print(f"4 serialized numbers, {len(CASES)} PDFs, {len(rows)} renders in {out}")


if __name__ == "__main__":
    main()
