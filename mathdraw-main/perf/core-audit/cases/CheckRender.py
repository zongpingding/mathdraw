#!/usr/bin/env python3
"""Check UV SVG geometry and measure order sensitivity of rendered PDF pixels."""
import io
import json
import re
import subprocess
import xml.etree.ElementTree as ET
from pathlib import Path
from statistics import median

from PIL import Image, ImageChops

ROOT = Path.cwd()
NS = "{http://www.w3.org/2000/svg}"


def uv_spans(path):
    doc = ET.parse(path).getroot()
    spans = []
    for elem in doc.iter(NS + "path"):
        if elem.get("stroke") != "#eb1a2e":
            continue
        xs = [float(v) for v in re.findall(r"[ML](-?[\d.]+)",elem.attrib["d"])]
        assert xs
        spans.append([min(xs),max(xs)])
    return spans


def rgb(im,x,y):
    w,h=im.size
    X,Y=round(w*x),round(h*y)
    points = [im.getpixel((a,b)) for a in range(X-6,X+7) for b in range(Y-6,Y+7)]
    return [int(median(c)) for c in zip(*points)]


def glass_metrics(raster):
    rows=[]
    for a in sorted(raster.glob("*-rb.png")):
        b=a.with_name(a.name.replace("-rb.png","-br.png"))
        ar=Image.open(a).convert("RGB")
        br=Image.open(b).convert("RGB")
        w,h=ar.size
        diff=ImageChops.difference(ar,br)
        box=tuple(int(n) for n in (.35*w,.35*h,.65*w,.65*h))
        crop=diff.crop(box)
        dp=crop.get_flattened_data() if hasattr(crop, "get_flattened_data") else crop.getdata()
        hits=[x for x in range(box[0],box[2]) if max(diff.getpixel((x,h//2)))>8]
        rows.append(dict(case=a.stem.removesuffix("-rb"),
                         rb=[rgb(ar,.38,.48),rgb(ar,.62,.48)],
                         br=[rgb(br,.38,.48),rgb(br,.62,.48)],
                         diff_gt8_fraction=round(sum(max(v)>8 for v in dp)/len(dp),4),
                         center_row_different_columns=hits))
    return rows


def check_facet_coverage(folder):
    def raster(path):
        data = subprocess.check_output(["pdftoppm", "-singlefile", "-r", "144", path])
        return Image.open(io.BytesIO(data)).convert("RGB")

    rows = {}
    for path in sorted(folder.glob("*-facet-??.pdf")):
        direct, raw = raster(path), raster(folder / "raw" / path.name)
        delta = ImageChops.difference(direct, raw)
        diff = delta.get_flattened_data() if hasattr(delta, "get_flattened_data") else delta.getdata()
        changed = sum(any(pixel) for pixel in diff)
        # Each side has constant color. Exclude only the frame and true crossing.
        w, h = direct.size
        boxes = [(int(w*x), int(h*.25), int(w*y), int(h*.75))
                 for x, y in ((.25, .48), (.52, .75))]
        spans = [max(hi-lo for lo, hi in direct.crop(box).getextrema()) for box in boxes]
        rows[path.stem] = dict(raw_diff_pixels=changed, channel_ranges=spans)
    assert len(rows) == 8
    (ROOT/"facet-coverage.json").write_text(json.dumps(rows, indent=2)+"\n")


def main():
    draw=ROOT/"render"
    uv={p.parent.name:uv_spans(p) for p in sorted(draw.glob("*/uv.svg"))}
    assert all(intervals == [[186.0,186.0]] for name,intervals in uv.items()
               if name == "flat-control" or name.startswith("fold-gap"))
    seam=uv["sphere-seam"]
    assert any(b<40 for _,b in seam) and any(a>228 for a,_ in seam)
    assert all(b<40 or a>228 for a,b in seam)
    (ROOT/"uv-metrics.json").write_text(json.dumps(uv,indent=2)+"\n")
    raster=ROOT/"raster"
    raster.mkdir(exist_ok=True)
    for p in sorted((draw/"glass").glob("*.pdf")):
        subprocess.run(["pdftoppm","-png","-r","120","-singlefile",p,raster/p.stem],check=True)
    check_facet_coverage(draw/"glass")
    rows=glass_metrics(raster)
    assert len(rows)==12
    (ROOT/"transparency-metrics.json").write_text(json.dumps(rows,indent=2)+"\n")


if __name__=="__main__":
    main()
