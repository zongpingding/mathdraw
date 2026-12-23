"""Compare Tm operands, exact paths, vector stamps and perspective billboards."""
import json
import re
import subprocess
from xml.etree import ElementTree

from PIL import Image, ImageChops, ImageStat
from extract import write
from lifecycle import DEST, FIXTURES, VIEW, asset, font, shape, svg
from pdf_objects import Document, operators
from session import COLOR, stamp, panel

POSITION_TOLERANCE_PT = .01
DPI = 300


def render_pair(native, outlines, svg_name):
    dest = DEST/native
    for stem in (native,outlines):
        subprocess.run(["pdftoppm","-singlefile","-r",str(DPI),"-png",DEST/(stem+".pdf"),DEST/stem],check=True)
    subprocess.run(["rsvg-convert","-d",str(DPI),"-p",str(DPI),DEST/(svg_name+".svg"),
                    "-o",DEST/(native+"-svg.png")],check=True)
    ref = Image.open(dest.with_suffix(".png")).convert("RGB")
    report = {}
    for name in (outlines,native+"-svg"):
        raster = Image.open(DEST/(name+".png")).convert("RGB")
        assert max(abs(x-y) for x,y in zip(ref.size,raster.size))<=1
        diff = ImageChops.difference(ref,raster)
        diff.save(DEST/(name+"-diff.png"))
        report[name] = ImageStat.Stat(diff).mean
    (DEST/(native+".differences.json")).write_text(json.dumps(report,indent=2)+"\n")


def positions(rpc):
    source = font(FIXTURES/"Latin.ttf")
    original = shape(rpc,"AV To",source,24.)
    items = rpc("GetGlyphRunItems",run=original["handle"])["items"]
    matrices = [[0.,1.,-1.,0.],[-1.,0.,0.,1.],[1.,0.,0.,1.],[1.,0.,.35,1.],[1.2,0.,0.,.8]]
    for i,item in enumerate(items):
        item.update(transform=matrices[i],origin=[i*29.,3. if i==1 else 0.])
    spec = dict(font=source,size_pt=24.,advance=[150.,0.],text="AV To")
    changed = rpc("BuildPositionedGlyphRun",spec=spec,items=items)
    l,b,r,t = changed["metrics"]["ink"]
    assert l<0
    ink = asset(rpc,changed)
    rect = dict(stamp(ink,20.,15.),width_pt=(r-l)*1.25,height_pt=(t-b)*.8)
    viewport = [250.,80.]
    page = panel(rpc,[rect],*viewport)
    svg(rpc,page,"transformed")
    write(rpc,"transformed",page)
    write(rpc,"transformed-outlines",page,"PdfOutlines")
    raw = Document(DEST/"transformed.pdf")
    raw.inspect(verify_mathdraw=True)
    content = b"\n".join(raw.stream(ref) for ref in raw.pages[0]["contents"])
    operands = [list(map(float,args)) for op,args in operators(content) if op=="Tm"]
    assert len(operands)==len(items),operands
    errors = []
    for tm,g in zip(operands,items):
        a,u,c,d = g["transform"]
        x,y = g["origin"]
        want = [1.25*a,.8*u,1.25*c,.8*d,34+(x-l)*1.25,29+(y-b)*.8]
        errors.extend(abs(v-z) for v,z in zip(want,tm))
    paths = rpc("GetRunOutlines",run=changed["handle"])["paths"]
    expected = [((p[0]["x"]-l)*1.25+20,(p[0]["y"]-b)*.8+15) for p in paths if p]
    def starts(name):
        root = ElementTree.parse(DEST/(name+".svg"))
        return [tuple(map(float,re.match(r"M([-\d.]+) ([-\d.]+)",s.get("d")).groups()))
                for s in root.iter("{http://www.w3.org/2000/svg}path") if s.get("fill-rule")=="nonzero"]
    label = dict(anchor=[0.,0.,0.],offset_pt=[-105.,-25.],asset=ink["handle"],
                 width_pt=rect["width_pt"],height_pt=rect["height_pt"],color_override=COLOR)
    scene = dict(meshes=[],curves=[],decals=[],labels=[label])
    billboard = rpc("RenderWith",view=VIEW,scene=scene,viewport_pt=viewport)["diagram"]
    svg(rpc,billboard,"billboard")
    assert write(rpc,"billboard",billboard)["embedded"]==len(items)
    for name in ("transformed","billboard"):
        actual = starts(name)
        assert len(actual)==len(expected),(actual,expected)
        errors.extend(abs(a-b) for p,q in zip(actual,expected) for a,b in zip(p,q))
    assert max(errors)<POSITION_TOLERANCE_PT,max(errors)
    (DEST/"position-errors.json").write_text(json.dumps(errors)+"\n")
    render_pair("transformed","transformed-outlines","transformed")


def aliases(rpc):
    f = font(FIXTURES/"Latin.ttf")
    a,b = [shape(rpc,text,f,22.) for text in ("ffi","ﬃ")]
    items = rpc("GetGlyphRunItems",run=a["handle"])["items"]
    assert len(items)==1
    spec = dict(font=f,size_pt=22.,advance=a["metrics"]["advance"],text=None)
    c = rpc("BuildPositionedGlyphRun",spec=spec,items=[dict(items[0],cluster=None)])
    stamps = [stamp(asset(rpc,run),10.+i*40.,8.) for i,run in enumerate([a,b,c])]
    report = write(rpc,"aliases",panel(rpc,stamps,150.,40.))
    assert report["embedded"]==3 and report["unmapped"]==1 and len(report["fonts"])==1
    doc = Document(DEST/"aliases.pdf")
    doc.inspect(verify_mathdraw=True)
    assert doc.logical==["ffi","ﬃ",None] and len({f["file"] for f in doc.fonts.values()})==1
    inks = [asset(rpc,shape(rpc,"AV",font(FIXTURES/"Variable.ttf",0,[("wght",w)]))) for w in (400.,700.)]
    axis = panel(rpc,[stamp(ink,i*46.,10.) for i,ink in enumerate(inks)],100.,34.)
    assert len(write(rpc,"axes",axis)["fonts"])==2
