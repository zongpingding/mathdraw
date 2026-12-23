#!/usr/bin/env python3
"""Offline, bounded PDF calculator-function experiment. No renderer API depends on this."""
from pathlib import Path
import importlib.util
import json
import sys
import shutil
import subprocess
import time
import zlib

ROOT = Path(__file__).resolve().parents[2]
WORK = ROOT / "target/stress/pdf-shader"
LIMITS = (64, 128, 2048)


def stream(attrs, raw):
    data = zlib.compress(raw)
    head = f"<< {attrs} /Filter /FlateDecode /Length {len(data)} >>\nstream\n"
    return head.encode() + data + b"\nendstream"


def program(limit):
    # Stack between iterations: count, cx, cy, x, y. Freeze escaped points.
    step = ("1 index dup mul 1 index dup mul add 4 lt { "
            "2 copy mul 2 mul 3 index add "
            "2 index dup mul 2 index dup mul sub 5 index add "
            "exch 4 2 roll pop pop 5 -1 roll 1 add 5 1 roll } if\n")
    if limit not in LIMITS:
        raise ValueError(limit)
    code = "{ 0 3 1 roll 2 copy\n" + step * limit + f"pop pop pop pop {limit} div }}"
    if len(code) > 512 * 1024:
        raise ValueError("calculator budget exceeded")
    return code.encode()


def document(limit):
    domain = "[-2 1 -1.5 1.5]"
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 300] "
        b"/Resources << /Shading << /Field 4 0 R >> >> /Contents 5 0 R >>",
        (f"<< /ShadingType 1 /ColorSpace /DeviceGray /Domain {domain} "
         "/Matrix [100 0 0 100 200 150] /Function 6 0 R >>").encode(),
        stream("", b"/Field sh"),
        stream(f"/FunctionType 4 /Domain {domain} /Range [0 1]", program(limit)),
    ]
    pdf = bytearray(b"%PDF-1.7\n%\xff\xff\xff\xff\n")
    offsets = []
    for i, obj in enumerate(objects, 1):
        offsets.append(len(pdf))
        pdf.extend(f"{i} 0 obj\n".encode() + obj + b"\nendobj\n")
    xref = len(pdf)
    pdf.extend(b"xref\n0 7\n0000000000 65535 f \n")
    for offset in offsets:
        pdf.extend(f"{offset:010d} 00000 n \n".encode())
    pdf.extend(f"trailer\n<< /Root 1 0 R /Size 7 >>\nstartxref\n{xref}\n%%EOF\n".encode())
    return pdf


def reference(x, y, limit):
    c = z = complex(x, y)
    for n in range(limit):
        if abs(z) >= 2:
            return round(n * 255 / limit)
        z = z*z + c
    return 255


def sample(path, limit):
    data = path.read_bytes()
    lines = data.split(b"\n", 1)
    if lines[0] != b"P5":
        raise ValueError("expected raw grayscale output")
    rest = lines[1]
    while rest.startswith(b"#"):
        rest = rest.split(b"\n", 1)[1]
    dims, peak, pixels = rest.split(b"\n", 2)
    w, h = map(int, dims.split())
    if peak != b"255" or w*h != len(pixels):
        raise ValueError("inconsistent sampled image dimensions")
    errors = [abs(value - reference(3*((i % w)+0.5)/w-2, 1.5-3*((i//w)+0.5)/h, limit))
              for i, value in enumerate(pixels)]
    return dict(size=[w, h], levels=len(set(pixels)), max_error=max(errors),
                mean_error=sum(errors) / len(errors))


def qt_sample(source, dest):
    from PySide6.QtCore import QCoreApplication, QSize
    from PySide6.QtPdf import QPdfDocument

    app = QCoreApplication([])
    doc = QPdfDocument(app)
    if doc.load(source) != QPdfDocument.Error.None_:
        raise ValueError("Qt could not open PDF")
    page = doc.render(0, QSize(32, 32))
    if page.isNull():
        raise ValueError("Qt failed to render PDF")
    # Composite transparent pixels on white, like the other readers.
    values = []
    for y in range(32):
        for x in range(32):
            color = page.pixelColor(x, y)
            values.append(round(255 - (255 - color.red()) * color.alphaF()))
    Path(dest).write_bytes(b"P5\n32 32\n255\n" + bytes(values))


def probe(limit):
    path = WORK / f"calculator-{limit}.pdf"
    path.write_bytes(document(limit))
    subprocess.run(["pdfinfo", path], stdout=subprocess.DEVNULL, check=True, timeout=5)
    prefix = path.with_suffix("")
    image = prefix.with_suffix(".pgm")
    cmds = {
        "pdftoppm": ["-singlefile", "-gray", "-scale-to", "32", path, prefix],
        "gs": ["-q", "-dSAFER", "-dBATCH", "-dNOPAUSE", "-sDEVICE=pgmraw",
               "-r7.68", f"-sOutputFile={image}", path],
    }
    if importlib.util.find_spec("PySide6") and importlib.util.find_spec("PySide6.QtPdf"):
        cmds["QtPdf"] = [__file__, "--qt-sample", path, image]
    for tool, args in cmds.items():
        exe = sys.executable if tool == "QtPdf" else tool
        if not shutil.which(exe):
            continue
        start = time.monotonic()
        row = dict(iterations=limit, tool=tool, pdf=path.stat().st_size, code=len(program(limit)))
        try:
            done = subprocess.run([exe, *args], capture_output=True, timeout=10, check=True)
            row.update(seconds=time.monotonic()-start, diagnostic=done.stderr[:240].decode(errors="replace"))
            row.update(sample(image, limit))
        except (subprocess.SubprocessError, OSError, ValueError) as exc:
            row.update(error=str(exc))
        print(json.dumps(row), flush=True)


if __name__ == "__main__":
    if len(sys.argv) == 4 and sys.argv[1] == "--qt-sample":
        qt_sample(*sys.argv[2:])
        sys.exit(0)
    WORK.mkdir(parents=True, exist_ok=True)
    for iterations in LIMITS:
        probe(iterations)
