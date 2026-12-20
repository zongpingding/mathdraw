"""Reproduce the S0 inputs with explicit multiline placement and missing-glyph errors."""
import json

from baseline import SAMPLES
from extract import write
from lifecycle import DEST,asset,font,reject,shape,svg
from session import panel,stamp


def compare(rpc):
    rows = []
    stamps = []
    for n,source in enumerate(SAMPLES):
        size = .5 if n==11 else 12.
        spec = dict(font=font(),shaping=dict(features=[]),size_pt=size)
        row = dict(text=source,size=size,lines=[])
        rows.append(row)
        if source=="中文":
            reject(rpc,"ShapeText","MISSING_GLYPH",text_spec=spec,text=source)
            row.update(error="MISSING_GLYPH")
            continue
        for i,text in enumerate(source.replace("\r\n","\n").split("\n")):
            run = shape(rpc,text,size=size)
            bounds = run["metrics"]["ink"]
            row["lines"].append(run["metrics"])
            if bounds:
                ink = asset(rpc,run)
                x = 12.+bounds[0] if "\n" in source else 12.
                y = 48.*(len(SAMPLES)-n-1)+6.+(2-i)*size*1.25+bounds[1] if "\n" in source else 48.*(len(SAMPLES)-n-1)+6.
                stamps.append(stamp(ink,x,y))
    page = panel(rpc,stamps,128.,48.*len(SAMPLES))
    write(rpc,"samples",page)
    svg(rpc,page,"samples")
    (DEST/"samples.json").write_text(json.dumps(rows,ensure_ascii=False,indent=2)+"\n")
