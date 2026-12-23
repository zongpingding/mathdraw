#!/usr/bin/env python3
"""Exercise live Core stroke contracts and build a finite, ordered visual review."""

import argparse
import hashlib
import json
import re
import shutil
import subprocess
import sys
from itertools import product
from pathlib import Path
from xml.etree import ElementTree as ET

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS_DIR))
sys.path.insert(0, str(SCRIPTS_DIR / "text_audit"))
from stroke_audit.pdf import read, triangles
from lifecycle import VIEW, asset, reject, shape
from session import CORE_RPC_VERSION, daemon, overlay_layer, stamp

ROOT = Path("target/stroke-audit")
OUT = Path("review/stroke")
STRESS = Path("review/stress/smoke")
SHEETS = ["14-" + k for k in ("matrix", "needles", "caps", "seams", "torture", "spikes")]
BLUE = {"r": 0.09, "g": 0.32, "b": 0.65, "a": 1.0}
ORANGE = {"r": 0.97, "g": 0.32, "b": 0.09, "a": 1.0}
INK = {"r": 0.06, "g": 0.14, "b": 0.23, "a": 1.0}
JOINS = ("Miter", "Round", "Bevel")
CAPS = ("Butt", "Round", "Square")


def pen(width=6.0, join="Miter", cap="Butt", limit=4.0, dash=(), color=BLUE):
    return {
        "width_pt": width,
        "line_join": join,
        "line_cap": cap,
        "miter_limit": limit,
        "dash_pt": dash,
        "color": color,
    }


def line(points, style, fill=None):
    cmds = [{"op": "LineTo" if i else "MoveTo", "x": x, "y": y} for i, (x, y) in enumerate(points)]
    if fill:
        cmds.append({"op": "Close"})
    return {"cmds": cmds, "stroke": style, "fill": fill}


def label(rpc, text, x, y, size=12.0):
    return stamp(asset(rpc, shape(rpc, text, size=size), INK), x, y)


def overlay(rpc, w, h, items, stamps=()):
    return rpc("Render2DOverlay", viewport_pt=[w, h], layer=overlay_layer(items, stamps))["diagram"]


def export(rpc, diagram, base):
    rpc(
        "ExportPdf",
        diagram=diagram,
        path=str(base.with_suffix(".pdf").resolve()),
        pdf_spec={"text_mode": "PdfPreferEmbedded"},
    )
    path = base.with_suffix(".svg")
    rpc("ExportSvg", diagram=diagram, path=str(path.resolve()))
    return ET.parse(path).getroot()


def paths(svg, width):
    return [e.attrib for e in svg.findall(".//{*}path") if float(e.get("stroke-width", 0)) == width]


def check_matrix():
    pdf = [s for s in read(STRESS / "14-matrix.pdf") if s.get("w") == 24.0]
    svg = paths(ET.parse(STRESS / "14-matrix.svg"), 24.0)
    assert len(pdf) == len(svg) == 9
    for (cap, join), p, s in zip(product(CAPS, JOINS), pdf, svg):
        assert (p["J"], p["j"], p["M"]) == (CAPS.index(cap), JOINS.index(join), 4.0)
        assert (s["stroke-linecap"], s["stroke-linejoin"], s["stroke-miterlimit"]) == (
            cap.lower(),
            join.lower(),
            "4",
        )
    assert [s["M"] for s in read(STRESS / "14-spikes.pdf") if s.get("M", 0) > 20] == [458, 459, 12000]


def validate(rpc):
    reject(rpc, "RequireProtocol", "PROTOCOL_MISMATCH", version=CORE_RPC_VERSION - 1)
    cmd = line([(0.0, 0.0), (5.0, 5.0)], pen())
    wrong = [
        {"width_pt": -1.0},
        {"width_pt": float("inf")},
        {"width_pt": 1e-100},
        {"line_join": "Mitre"},
        {"line_cap": "Flat"},
        {"miter_limit": 0.99},
        {"miter_limit": float("nan")},
        {"miter_limit": float("inf")},
        {"miter_limit": 1e100},
        {"dash_pt": [0.0, 0.0]},
        {"dash_pt": [-1.0, 3.0]},
        {"dash_pt": [float("nan")]},
    ]
    bad = [dict(pen(), **fields) for fields in wrong]
    bad += [{k: v for k, v in pen().items() if k != key} for key in ("line_cap", "line_join", "miter_limit")]
    for style in bad:
        response = rpc.request("BuildPath2D", items=[dict(cmd, stroke=style)])
        assert response["status"] == "Err", (style, response)
    sizes = [
        rpc("BuildPath2D", items=[dict(cmd, stroke=pen(cap=c))])["width_pt"] for c in ["Butt", "Square", "Butt"]
    ]
    assert sizes[0] == sizes[2] and sizes[0] < sizes[1]
    print("Rejected", len(bad), "invalid strokes. A/B/A widths", sizes)


def coordinates(rpc):
    values = [
        11.123457,
        17.987664,
        111.127631,
        110.119934,
        160.212125,
        26.005383,
        222.050607,
        90.411233,
        300.789136,
        60.898772,
    ]
    cmds = [
        {"op": "MoveTo", "x": values[0], "y": values[1]},
        {"op": "LineTo", "x": values[2], "y": values[3]},
        dict(op="CubicTo", **dict(zip(("x1", "y1", "x2", "y2", "x", "y"), values[4:]))),
    ]
    items = [
        {"cmds": cmds, "stroke": pen(1.25, j, c, 20.0, [0.0005, 2.0, 3.0])} for j, c in product(JOINS, CAPS)
    ]
    box = overlay(rpc, 340.0, 150.0, items)
    layout = {"kind": "HCat", "items": [{"kind": "StrutX", "width_pt": 12.34567}, box]}
    layout = {"kind": "VCat", "items": [layout, {"kind": "StrutY", "height_pt": 7.34567}]}
    svg = export(rpc, layout, ROOT / "coordinates")
    pdf = [
        [v for op, args in p["path"] for v in args]
        for p in read(ROOT / "coordinates.pdf")
        if p.get("w") == 1.25
    ]
    xml = paths(svg, 1.25)
    assert all(float(p["stroke-dasharray"].split()[0]) > 0 for p in xml)
    svg_coords = [list(map(float, re.findall(r"[-.0-9]+", p["d"]))) for p in xml]
    result = {}
    for fmt, samples in [("svg", svg_coords), ("pdf", pdf)]:
        assert len(samples) == 9 and samples == [samples[0]] * 9
        actual = samples[0]
        assert len(actual) == len(values)
        if fmt == "svg":
            height = float(svg.attrib["viewBox"].split()[-1])
            actual[1::2] = [height - y for y in actual[1::2]]
        errors = [abs(v - ([26.34567, 21.34567][i % 2] + values[i])) for i, v in enumerate(actual)]
        result[fmt] = {"max_pt": max(errors), "index": errors.index(max(errors))}
        print(fmt, errors)
        assert max(errors) <= 0.001
    (ROOT / "errors.json").write_text(json.dumps(result, indent=2) + "\n")


def alpha(rpc):
    pairs = [(0.1, 1.0), (1.0, 0.1), (0.0, 1.0), (1.0, 0.0), (0.35, 0.65), (0.5, 0.5), (1.0, 1.0)]
    labels = [label(rpc, "Fill / stroke opacity     +     repeated panel", 16.0, 174.0, 17.0)]
    items = []
    for i, (fa, sa) in enumerate(pairs):
        x = 23.0 + 102 * i
        items.append(
            line(
                [(x, 56.0), (x + 34, 141.0), (x + 68, 56.0)],
                pen(8.0, color=dict(BLUE, a=sa)),
                dict(ORANGE, a=fa),
            )
        )
        labels.append(label(rpc, f"{fa:g} / {sa:g}", x + 5.0, 18.0))
    page = overlay(rpc, 730.0, 212.0, items, labels)
    svg = export(rpc, {"kind": "VCat", "items": [page, page]}, OUT / "opacity")
    pdf = [p for p in read(OUT / "opacity.pdf") if p.get("w") == 8.0]
    assert [(p["/ca"], p["/CA"]) for p in pdf] == pairs * 2
    assert [(float(p["fill-opacity"]), float(p["stroke-opacity"])) for p in paths(svg, 8.0)] == pairs
    assert svg.find(".//{*}use[@href='#panel_0']") is not None


def assets(rpc):
    items, stamps = [], []
    for i, name in enumerate(["Direct", "Path items", "SVG path", "Imported SVG"]):
        stamps.append(label(rpc, name, 24.0 + 205 * i, 352.0, 15.0))
    for y, (join, cap, limit, dash) in zip(
        [260.0, 150.0, 40.0],
        [
            ("Miter", "Butt", 25.0, []),
            ("Round", "Round", 4.0, [12.0, 5.0]),
            ("Bevel", "Square", 4.0, [18.0, 12.0]),
        ],
    ):
        p = pen(6.0, join, cap, limit, dash)
        stamps.append(label(rpc, f"{join}   /   {cap}   /   {limit:g}     {dash or 'solid'}", 24.0, y + 45.0))
        d = "M20 20 L150 20 L20 33.75"
        structured = line([(20.0, -20.0), (150.0, -20.0), (20.0, -33.75)], p)
        a = rpc("BuildPath2D", items=[structured])
        b = rpc("ParseSvgPath", d=d, stroke=p)
        file = ROOT / "external.svg"
        ds = " ".join(map(str, dash)) or "none"
        file.write_text(
            f'<svg xmlns="http://www.w3.org/2000/svg" width="200" height="60">'
            f'<path d="{d}" fill="none" stroke="#1752a6" stroke-width="6" stroke-linejoin="{join.lower()}" '
            f'stroke-linecap="{cap.lower()}" stroke-miterlimit="{limit}" stroke-dasharray="{ds}"/></svg>'
        )
        c = rpc("ImportAsset", path=str(file.resolve()), kind={"kind": "Svg"})
        for key in ["width_pt", "height_pt"]:
            assert abs(a[key] - b[key]) < 0.001 and abs(b[key] - c[key]) < 0.001, (a, b, c)
        for x, view in zip([14.0, 219.0, 424.0, 629.0], [None, a, b, c]):
            w, h = a["width_pt"], a["height_pt"]
            items.append(
                line([(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)], pen(0.5, color=dict(INK, a=0.4)))
            )
            if view:
                stamps.append(stamp(view, x, y))
            else:
                dx = 0 if cap == "Butt" else 3.0
                items.append(line([(x + dx, y + h - 3), (x + dx + 130, y + h - 3), (x + dx, y + h - 16.75)], p))
    export(rpc, overlay(rpc, 840.0, 395.0, items, stamps), OUT / "assets")


def frames(rpc):
    h = rpc(
        "RegisterPrimitive",
        spec={"Sphere": {"center": [0.0, 0.0, 0.0], "radius": 1.0, "u_segs": 16, "v_segs": 8}},
    )["handle"]

    def material(cap):
        return {
            "base_color": dict(BLUE, a=0.36),
            "specular": 0.1,
            "transparency": "PerFacet",
            "shading": "Faceted",
            "mesh_edge": {"kind": "TriangleEdges", "stroke": pen(0.8, cap=cap, color=INK)},
        }

    mesh = {
        "target": {"Handle": h},
        "transform": [float(i % 5 == 0) for i in range(16)],
        "material": material("Butt"),
        "silhouette_stroke": pen(1.6, color=INK),
        "hidden_silhouette_stroke": pen(0.8, dash=[4.0, 3.0]),
    }
    curve = {
        "points": [[-1.45, 0.0, -0.65], [0.0, 0.0, 0.5], [1.45, 0.0, -0.65]],
        "engineering_lines": True,
        "visible_stroke": pen(6.0, cap="Square", color=dict(ORANGE, a=0.75)),
        "hidden_stroke": pen(3.0, dash=[7.0, 4.0]),
        "vertex_colors": [ORANGE, INK, BLUE],
        "markers": [
            {"position": t, "kind": {"kind": "Cone3D", "length": 0.22, "radius": 0.08, "color": ORANGE}}
            for t in [0.0, 1.0]
        ],
    }
    scene = {"meshes": [mesh], "curves": [curve], "decals": []}
    options = {"view": VIEW, "viewport_pt": [250.0, 250.0]}
    ready = rpc("PrepareScene", scene=scene)
    change = [{"node": ready["nodes"][0], "material": material("Square")}]
    panels = [rpc("RenderWith", scene=scene, **options)["diagram"]]
    for updates in [[], change, []]:
        panels.append(
            rpc("RenderPreparedFrame", prepared=ready["handle"], updates=updates, **options)["diagram"]
        )
    xml = []
    for i, box in enumerate(panels):
        xml.append(ET.tostring(export(rpc, box, ROOT / f"frame{i}")))
    assert xml[0] == xml[1] == xml[3] and xml[1] != xml[2]
    for index, expected in enumerate(["butt", "butt", "square", "butt"]):
        edges = [a for a in paths(ET.fromstring(xml[index]), 0.8) if "stroke-dasharray" not in a]
        assert edges and all(a["stroke-linecap"] == expected for a in edges)
    legend = overlay(
        rpc,
        750.0,
        52.0,
        [],
        [
            label(rpc, t, x, 19.0, 13.0)
            for x, t in [
                (16.0, "A   /   Prepared, butt"),
                (266.0, "B   /   Square update"),
                (516.0, "A   /   No update"),
            ]
        ],
    )
    export(rpc, {"kind": "VCat", "items": [legend, {"kind": "HCat", "items": panels[1:]}]}, OUT / "frames")


def footprint(file):
    """Read the rendered ink mask, ignoring differences of hue."""
    data = subprocess.check_output(["pdftoppm", "-singlefile", "-r", "288", "-gray", "-aaVector", "no", file])
    fmt, dims, maximum, gray = data.split(b"\n", 3)
    assert fmt == b"P5" and maximum == b"255"
    w, h = map(int, dims.split())
    assert len(gray) == w * h
    return gray.translate(bytes(int(i < 180) for i in range(256)))


def colored_coverage(rpc):
    pts = [[-1.0, 0.0, -0.5], [0.0, 0.0, 0.5], [1.0, 0.0, -0.5]]
    cover = []
    for join, cap in product(JOINS, CAPS):
        masks = []
        svg = []
        for i, colors in enumerate([None, [INK] * 3, [INK, BLUE, ORANGE]]):
            curve = {
                "points": pts,
                "visible_stroke": pen(9.0, join, cap, color=INK),
                "engineering_lines": False,
                "vertex_colors": colors,
            }
            fields = {
                "scene": {"curves": [curve], "meshes": [], "decals": []},
                "viewport_pt": [155.0, 155.0],
                "view": VIEW,
            }
            box = rpc("RenderWith", **fields)["diagram"]
            base = ROOT / f"curve-{join}-{cap}-{i}"
            svg.append(ET.tostring(export(rpc, box, base)))
            masks.append(footprint(base.with_suffix(".pdf")))
        assert svg[0] == svg[1] and masks[0] == masks[1], (join, cap)
        delta = sum(a != b for a, b in zip(masks[0], masks[2]))
        painted = sum(masks[0])
        cover.append({"join": join, "cap": cap, "pixels": painted, "delta": delta})
        print(join, cap, delta, painted)
    (ROOT / "coverage.json").write_text(json.dumps(cover, indent=2) + "\n")
    assert all(r["pixels"] and r["delta"] < 0.01 * r["pixels"] for r in cover)
    curve["visible_stroke"] = pen(2.0, dash=[0.000001, 0.000001])
    reply = rpc.request("RenderWith", **fields)
    assert reply["status"] == "Err" and "dash" in str(reply["error"]), reply


def combine(baseline):
    check_matrix()
    names = []
    if baseline:
        with daemon(ROOT / "before/mathdraw-daemon", 5, ROOT / "old-version.log") as rpc:
            reject(rpc, "RequireProtocol", "PROTOCOL_MISMATCH", version=6)
        for stage in ("before", "alpha", "after"):
            name = "09-" + stage
            for ext in (".pdf", ".svg"):
                shutil.copyfile(ROOT / stage / ("09" + ext), OUT / (name + ext))
            names.append(name)
        assert triangles(OUT / "09-alpha.pdf", 1) == triangles(OUT / "09-after.pdf", 0)
        old = [p for p in read(OUT / "09-before.pdf") if p.get("w") == 1.35]
        assert [p["path"] for p in old] == triangles(OUT / "09-after.pdf", 0)
        assert all((p["/ca"], p["/CA"]) == (0.1, 0.1) for p in old)
    for name in SHEETS:
        for ext in (".pdf", ".svg"):
            shutil.copyfile(STRESS / (name + ext), OUT / (name + ext))
    proofs = ["opacity", "assets", "frames"]
    books = {"stroke-review" if baseline else "stroke-current": names + SHEETS + proofs}
    if baseline:
        books["stroke-pending"] = names + proofs
    if not (OUT / "14-extremes.pdf").exists():
        books["14-extremes"] = SHEETS
    for name, sheets in books.items():
        dest = OUT / (name + ".pdf")
        subprocess.run(
            [
                "qpdf",
                "--deterministic-id",
                "--empty",
                "--pages",
                *[OUT / (k + ".pdf") for k in sheets],
                "--",
                dest,
            ],
            check=True,
        )
        subprocess.run(["qpdf", "--check", dest], check=True)
    if baseline:
        files = [OUT / (n + ext) for n in names + SHEETS + proofs for ext in (".pdf", ".svg")]
        files.extend(OUT / (n + ".pdf") for n in ("14-extremes", "stroke-review", "stroke-pending"))
        (OUT / "SHA256SUMS").write_text(
            "".join(f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {f}\n" for f in files)
        )


if __name__ == "__main__":
    args = argparse.ArgumentParser()
    args.add_argument("--baseline", action="store_true", help="include archived v5 Lab fixtures and handshake")
    args.add_argument("--proofs-only", action="store_true", help="Skip combining stress sheets")
    opt = args.parse_args()
    ROOT.mkdir(parents=True, exist_ok=True)
    OUT.mkdir(parents=True, exist_ok=True)
    with daemon(Path("target/release/mathdraw-daemon"), CORE_RPC_VERSION, ROOT / "check.log") as client:
        for check in [validate, coordinates, alpha, assets, frames, colored_coverage]:
            check(client)
    if not opt.proofs_only:
        combine(opt.baseline)
