"""Historical measurements only. Run with the unmodified 67aa018 v4 daemon."""
from pathlib import Path
import json
import math

from fontTools.pens.boundsPen import BoundsPen
from fontTools.ttLib import TTFont
from session import COLOR, daemon, panel, stamp

OUT = Path("target/text-audit/before")
FONT = Path("crates/mathdraw-core/assets/LiberationSans-Regular.ttf")
SAMPLES = ["AV", "To", "AVATAR", "Hello", " Hello ", "OA0", "B", "AV\r\n\nTo\n",
           "", "   ", "中文", "AV", "Agj", "AV To Office"]


def asset(rpc, text, size, color=COLOR, font=None):
    return rpc("TextLayout", text=text, color=color, font_path=font, font_size_pt=size,
               flatten_opts=dict(curve_steps=10, miter_min_cos=.35))


def bounds(font, text, size):
    # Reconstruct baseline-relative ink independently, before v4 loses the origin.
    glyphs = font.getGlyphSet()
    scale = max(size, 1.) / font["head"].unitsPerEm
    boxes, ends = [], []
    for line, string in enumerate(text.splitlines()):
        x, y = 0., -line * max(size, 1.) * 1.25
        for c in string:
            name = font.getBestCmap().get(ord(c))
            if name is None:
                x += size * .4
                continue
            pen = BoundsPen(glyphs)
            glyphs[name].draw(pen)
            if pen.bounds:
                boxes.append([n * scale + d for n, d in zip(pen.bounds, [x, y, x, y])])
            x += glyphs[name].width * scale
        ends.append(x)
    if not boxes:
        return None, ends
    return [fn(b[i] for b in boxes) for i, fn in enumerate([min, min, max, max])], ends


def capture():
    records, stamps = [], []
    font = TTFont(FONT)
    with daemon(OUT / "daemon", 4, OUT / "capture.log") as rpc:
        for i, text in enumerate(SAMPLES):
            size = .5 if i == 11 else 12.
            a = asset(rpc, text, size)
            ink, ends = bounds(font, text, size)
            s = stamp(a, 12., 48. * (len(SAMPLES) - i - 1) + 6.)
            stamps.append(s)
            if ink:
                assert abs(ink[2]-ink[0]-s["width_pt"]) < .01
                assert abs(ink[3]-ink[1]-s["height_pt"]) < .01
            else:
                assert s["width_pt"] == s["height_pt"] == size
            records.append(dict(text=text, size=size, color=COLOR, bounds=ink, line_ends=ends,
                                stamp={k:v for k,v in s.items() if k != "asset"}))
        diagram = panel(rpc, stamps, 128., 48. * len(stamps))
        for suffix in ["Pdf", "Svg"]:
            rpc("Export" + suffix, diagram=diagram, path=str((OUT / ("samples." + suffix.lower())).resolve()))
    assert math.isclose(records[0]["line_ends"][0], 16.0078125)
    assert records[3]["stamp"]["width_pt"] == records[4]["stamp"]["width_pt"]
    (OUT / "samples.json").write_text(json.dumps(records, ensure_ascii=False, indent=2) + "\n")


if __name__ == "__main__":
    capture()
