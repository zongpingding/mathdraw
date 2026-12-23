"""Compare one 3D curve scene before/after KeepRaw and single-panel stacking."""

from pathlib import Path
import sys


ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "scripts"))
from check_stroke_exports import BLUE, ORANGE, VIEW, export, pen
from session import CORE_RPC_VERSION, daemon


def curve(y, color, dash=()):
    return dict(points=[[-1., 0., y], [1., 0., -y]], engineering_lines=False,
                visible_stroke=pen(7., cap="Butt", color=color, dash=dash))


def main():
    folder = ROOT / "target/core-audit/strokes"
    folder.mkdir(parents=True, exist_ok=True)
    with daemon(ROOT / "target/release/mathdraw-daemon", CORE_RPC_VERSION, folder / "log") as rpc:
        curves = [curve(-.6, BLUE), curve(0., ORANGE), curve(.6, BLUE)]
        for label, lines in [("order", curves), ("dashes", [curve(.35, BLUE, [11., 5.])])]:
            raw = rpc("RenderWith", scene=dict(curves=lines, meshes=[], decals=[]),
                      viewport_pt=[180., 180.], view=VIEW)["diagram"]
            keep = rpc("TransformBox", diagram=raw, spec=dict(tri_mode=dict(kind="KeepRaw")))["diagram"]
            stack = rpc("StackBoxes", diagrams=[raw])["diagram"]
            for name, box in [("source", raw), ("keep", keep), ("stack", stack)]:
                svg = export(rpc, box, folder / f"{label}-{name}")
                print(label, name, [(e.get("stroke"), e.get("d")) for e in svg.findall(".//{*}path")
                                    if float(e.get("stroke-width", 0)) == 7])


if __name__ == "__main__":
    main()
