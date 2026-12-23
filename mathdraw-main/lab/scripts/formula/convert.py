"""Decode the explicitly supported subset of the rtex 0.0.5 display list."""
import json
from functools import lru_cache
import math
from pathlib import Path

from fontTools.ttLib import TTFont

from .live import HASHES, digest
from .reference import box, to_pt


class Fallback(ValueError):
    """The entire formula needs a page or an explicit error."""


def color(data):
    fields = data.split()
    if len(fields) in (2,4) and fields[1]=="g":
        rgb = [float(fields[0])]*3
        check = [fields[0],"G"]
    elif len(fields) in (4,8) and fields[3]=="rg":
        rgb = list(map(float,fields[:3]))
        check = fields[:3]+["RG"]
    else:
        raise Fallback("unsupported color command")
    if fields[len(check):] not in ([],check) or not all(0<=c<=1 for c in rgb):
        raise Fallback("unknown or out-of-range color")
    return rgb


@lru_cache(maxsize=4)
def face_metadata(path, checksum):
    # The file hash is rechecked for each use. Never cache a remote lease.
    with TTFont(path) as font:
        if "fvar" in font:
            raise Fallback("unexpected variable font")
        return font["name"].getDebugName(6),len(font.getGlyphOrder())


def font_key(f):
    path = Path(f["filename"] or "")
    if f["format"]!="opentype" or path.name not in HASHES or digest(path)!=HASHES[path.name]:
        raise Fallback("unverified font file")
    if f.get("subfont")!=1 or f.get("squeeze")!=1000 or f.get("size",0)<=0:
        raise Fallback("unverified font instance")
    name,count = face_metadata(path,HASHES[path.name])
    if name!=f["psname"]:
        raise Fallback("unexpected font instance")
    return (str(path),0,to_pt(f["size"])), count


def transform(f, expansion):
    sx = (1+expansion/1000000)*((f.get("extend") or 1000)/1000)
    return (sx,0.,f["slant"]/1000,1.)


def convert(dl):
    if dl.get("flags") or dl.get("other") or dl.get("unit")!="sp" or len(dl["lines"])!=1:
        raise Fallback("unsupported page geometry or drawing flags")
    line, = dl["lines"]
    visible = [item for item in line["items"] if item[0]!="c"]
    if not visible or visible[0][:2]!=["m","on"] or visible[-1][:2]!=["m","off"]:
        raise Fallback("missing inline formula boundaries")
    origin = visible[0][2]
    baseline = line["y"]
    faces = {key:font_key(f) for key,f in dl["fonts"].items()}
    state = {}
    ink = [0.,0.,0.]
    runs = []
    seen = 0
    for item in line["items"]:
        kind = item[0]
        if kind=="m":
            continue
        if kind=="c":
            ink = update_stack(state, item)
        elif kind=="r":
            _,x,y,w,h = item
            runs.append(("Rule",ink,to_pt(x-origin),to_pt(baseline-y-h),to_pt(w),to_pt(h)))
        elif kind=="g":
            _,fid,_,gid,x,y,width,expansion = item
            key, count = faces[str(fid)]
            if type(gid)!=int or not 0<=gid<count:
                raise Fallback("missing glyph index")
            matrix = transform(dl["fonts"][str(fid)],expansion)
            glyph = (gid,to_pt(x-origin),to_pt(baseline-y),to_pt(width),*matrix)
            if not runs or runs[-1][:3]!=("Run",ink,key):
                runs.append(("Run",ink,key,[]))
            runs[-1][3].append(glyph)
            seen+=1
        else:
            raise Fallback(f"unsupported display record {kind}")
    if seen!=dl["glyphs"]:
        raise Fallback("glyph count mismatch")
    return tuple(map(to_pt,box(dl))),runs


def update_stack(state,item):
    _,number,cmd,*data = item
    stack = state.setdefault(number,[[0.,0.,0.]])
    if cmd==2 and len(stack)>1:
        stack.pop()
    elif cmd==1:
        stack.append(color(data[0]))
    elif cmd==0:
        stack[-1] = color(data[0])
    elif cmd!=3:
        raise Fallback("invalid color stack")
    return stack[-1]


def encode(value):
    if isinstance(value,str):
        return json.dumps(value,ensure_ascii=False)
    if isinstance(value,tuple):
        return "("+",".join(map(encode,value))+")"
    if isinstance(value,list):
        return "["+",".join(map(encode,value))+"]"
    if not math.isfinite(value):
        raise Fallback("non-finite coordinate")
    return str(value)


def packet(dl):
    metrics, runs = convert(dl)
    pieces = [kind+" "+" ".join("("+encode(v)+")" for v in values) for kind,*values in runs]
    return "Layout "+encode(metrics)+" ["+",".join(pieces)+"]"
