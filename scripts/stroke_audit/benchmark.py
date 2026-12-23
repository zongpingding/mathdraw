"""Measure the same inputs on saved v5 and current release binaries."""

import json
import math
import os
import subprocess
from pathlib import Path
from statistics import median
from time import perf_counter

from lifecycle import VIEW
from session import COLOR, CORE_RPC_VERSION, daemon, overlay_layer, panel, stamp


def measure(fn):
    start = perf_counter()
    value = fn()
    return value, (perf_counter() - start) * 1000


def fixture(case, version):
    pen = {"color": COLOR, "width_pt": 1.35, "dash_pt": []}
    if version >= 6:
        pen.update(line_cap="Round", line_join="Round", miter_limit=4.0)
    if case == "colored":
        pts = [[math.cos(t / 45), math.sin(t / 45), t / 600 - 1] for t in range(1200)]
        colors = [dict(COLOR, r=t / 1200) for t in range(1200)]
        curve = {"points": pts, "visible_stroke": pen, "engineering_lines": False, "vertex_colors": colors}
        scene = {"curves": [curve], "meshes": [], "decals": []}
        return "RenderWith", {"view": VIEW, "scene": scene, "viewport_pt": [360.0, 360.0]}
    if case == "dashes":
        pen["dash_pt"] = [1.0, 1.0]
        cmds = [{"op": "MoveTo", "x": 0.0, "y": 0.0}, {"op": "LineTo", "x": 1000.0, "y": 0.0}]
        return "BuildPath2D", {"items": [{"cmds": cmds, "stroke": pen}]}
    items = []
    for n in range(1000):
        x, y = n % 40 * 10.0, n // 40 * 10.0
        cmds = [
            {"op": "MoveTo", "x": x, "y": y},
            {"op": "LineTo", "x": x + 5.0, "y": y + 7.0},
            {"op": "LineTo", "x": x + 8.0, "y": y},
        ]
        items.append({"cmds": cmds, "stroke": pen})
    layer = overlay_layer(items) if version == CORE_RPC_VERSION else {"items": items}
    return "Render2DOverlay", {"layer": layer, "viewport_pt": [400.0, 250.0]}


def sample(rpc, out, task):
    op, fields = task
    rpc("BeginScope")
    data, build = measure(lambda: rpc(op, **fields))
    if op == "BuildPath2D":
        page, layout = measure(lambda: panel(rpc, [stamp(data, 5.0, 5.0)], 1020.0, 20.0))
    else:
        page, layout = data["diagram"], 0
    _, pdf = measure(
        lambda: rpc(
            "ExportPdf", path=str(out.resolve()), diagram=page, pdf_spec={"text_mode": "PdfPreferEmbedded"}
        )
    )
    _, svg = measure(lambda: rpc("ExportSvg", path=str(out.with_suffix(".svg").resolve()), diagram=page))
    rpc("EndScope", transfer=[])
    return {"build": build, "layout": layout, "pdf": pdf, "svg": svg, "total": build + layout + pdf + svg}


def benchmark(folder, version, repeats=9):
    for case in ("09", "batch", "dashes", "colored"):
        out = folder / (case + "-perf.pdf")
        with daemon(folder / "mathdraw-daemon", version, folder / (case + ".log")) as rpc:
            if case == "09":
                env = dict(os.environ, MATHDRAW_SOCKET=rpc.conn.getpeername())
                rpc.conn.shutdown(2)
                rpc.disconnected = True

                def run(out=out, env=env):
                    _, ms = measure(
                        lambda: subprocess.run(
                            [folder / "driver", out, out.with_suffix(".svg")], env=env, check=True
                        )
                    )
                    return {"total": ms}
            else:
                task = fixture(case, version)

                def run(out=out, task=task):
                    return sample(rpc, out, task)

            cold = run()
            warm = [run() for _ in range(repeats)]
            row = {
                "case": case,
                "version": version,
                "cold": cold,
                "warm": warm,
                "median": {key: median(x[key] for x in warm) for key in cold},
                "peak_kib": rpc.peak_kib(),
                "pdf_bytes": out.stat().st_size,
                "svg_bytes": out.with_suffix(".svg").stat().st_size,
            }
            (folder / (case + ".json")).write_text(json.dumps(row, indent=2) + "\n")
            print(case, cold, row["median"], row["peak_kib"], flush=True)


if __name__ == "__main__":
    import sys

    benchmark(Path(sys.argv[1]), int(sys.argv[2]) if len(sys.argv) > 2 else CORE_RPC_VERSION)
