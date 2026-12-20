"""Compare the full-page fallback to Poppler's rendering of its original TeX page."""
import json
import math
from pathlib import Path
from statistics import median
import subprocess

from PIL import Image, ImageChops, ImageStat

from .live import OUT
from pdf_objects import Document

DPI = 720
MARGIN_PT = 14+4
MAX_MEAN_GRAY_ERROR = 14


def summary(values):
    return dict(median=median(values),p95=sorted(values)[math.ceil(.95*len(values))-1])


def png(path,stem):
    dest = OUT/stem
    subprocess.run(["pdftoppm","-r",str(DPI),"-png","-singlefile",path,dest],check=True)
    return Image.open(dest.with_suffix(".png")).convert("L")



def formula_overlay():
    from .reference import to_pt
    raw = json.loads((OUT/"page.json").read_text())
    line, = raw["lines"]
    left = next(i[2] for i in line["items"] if i[:2]==["m","on"])
    source = Image.open(OUT/"lua.png").convert("L")
    result = Image.open(OUT/"rtex.png").convert("L")
    ox = round((to_pt(left)-MARGIN_PT)*300/72)
    oy = round((to_pt(line["y"]-line["h"])-MARGIN_PT)*300/72)
    original = source.crop((ox,oy,ox+result.width,oy+result.height))
    Image.merge("RGB",(result,original,original)).save(OUT/"stix-overlay.png")
    inset = round((MARGIN_PT-1)*300/72)
    box = (inset,inset,result.width-inset,result.height-inset)
    delta = ImageChops.difference(original,result).crop(box)
    error = ImageStat.Stat(delta).mean[0]
    assert error < MAX_MEAN_GRAY_ERROR,error
    return error


def verify():
    entries = [json.loads(s) for s in (OUT/"bridge.jsonl").read_text().splitlines()]
    fallback, = [e for e in entries if e.get("fallback")]
    assert entries[0]["starts"]==1 and entries[-1]["starts"]==2
    assert any("error" in e for e in entries)
    assert sum(e.get("route")=="cache" for e in entries)>=5
    original = Path(fallback["page"])
    before = png(original,"whole-reference")
    after = png(OUT/"whole.pdf","whole")
    margin = round(MARGIN_PT*DPI/72)
    actual = after.crop((margin,margin,margin+before.width,margin+before.height))
    delta = ImageChops.difference(before,actual)
    delta.save(OUT/"whole-diff.png")
    error = ImageStat.Stat(delta).mean[0]
    assert error < MAX_MEAN_GRAY_ERROR and actual.getextrema()[0]<32,error
    assert not Document(OUT/"whole.pdf").inspect()["fonts"]
    doc = Document(OUT/"interleaved.pdf")
    doc.inspect(verify_mathdraw=True)
    assert doc.logical==[None]*7
    for stem in ("rtex","delimiters","interleaved","recovered","whole","backends"):
        raw = subprocess.check_output(["pdftotext","-raw",OUT/(stem+".pdf"),"-"])
        (OUT/(stem+".raw.txt")).write_bytes(raw)
    times = {}
    for row in (OUT/"live.report").read_text().splitlines():
        if not row.startswith("time "):
            continue
        _,name,index,_,_,ns = row.split()
        part = "first" if int(index)==0 else "warm" if int(index)<=5 else "repeat"
        times.setdefault(name+"_"+part,[]).append(int(ns)/1000000)
    values = {k:summary(v) for k,v in times.items()}
    edits = json.loads((OUT/"edits.json").read_text())
    for field in ("preview_us","draw_us","convert_us","total_us"):
        values[field]=summary([e[field] for e in edits])
    values["mean_gray_error"]=error
    values["native_gray_error"]=formula_overlay()
    values["final_us"]=edits[-1]["final_us"]
    values["fallback"]=fallback
    (OUT/"measurements.json").write_text(json.dumps(values,indent=2)+"\n")
    print("Page difference",error)
