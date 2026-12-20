"""Exercise the installed module surface and publication failure paths."""
from pathlib import Path
import subprocess as sp
from tempfile import TemporaryDirectory

from fontTools.ttLib import TTFont
from extract import write
from lifecycle import DEST, FIXTURES, asset, font, reject, shape
from session import panel, stamp


def compile_clients():
    clients = [
        ("Core","good = shapeText (TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 9) \"AV\" >>= assetGlyphRun (Color 0 0 0 1)",None),
        ("Plain","good = assetText defaultTextSpec black \"AV\"",None),
        ("Core","bad = assetText","assetText"),
        ("Core","bad = TextLayoutSpec","TextLayoutSpec"),
        ("Core","bad = shipoutPdfWith","shipoutPdfWith"),
        ("Core","bad p = shipoutPdf \"a.pdf\" Nothing p","PdfSpec"),
        ("Plain","bad = assetText defaultTextSpec \"AV\" 12 black","assetText"),
    ]
    with TemporaryDirectory() as tmp, (DEST/"surface.log").open("w") as log:
        file = Path(tmp)/"Client.hs"
        for module,code,error in clients:
            file.write_text(f"module Client where\nimport MathDraw.{module}\n{code}\n")
            command = ["ghc","-fno-code","-hide-all-packages","-package","base","-package","mathdraw",file]
            proc = sp.run(["cabal","exec","--offline","--",*command],stdout=sp.PIPE,stderr=sp.STDOUT,text=True)
            print(proc.stdout,file=log)
            assert (proc.returncode==0 if not error else proc.returncode!=0 and error in proc.stdout
                    and ("not in scope" in proc.stdout or "match expected type" in proc.stdout)),proc.stdout


def refuse(rpc,diagram,path,mode,code,labels=None):
    spec = dict(text_mode=mode,tex_labels=labels)
    reject(rpc,"ExportPdf",code,diagram=diagram,path=str(path.resolve()),pdf_spec=spec)


def publication(rpc):
    path = DEST/"sentinel.pdf"
    page = panel(rpc,[stamp(asset(rpc,shape(rpc,"AV")),6.,6.)],72.,24.)
    mode = "PdfRequireEmbedded"
    assert not write(rpc,"sentinel",page)["tex_written"]
    assert write(rpc,"empty-labels",page,labels=[])["tex_written"]
    label = dict(panel=0,baseline=[26.,6.],latex="$x^2$")
    assert write(rpc,"sidecar",page,labels=[label])["tex_written"]
    doc = r"""\documentclass{article}
\usepackage{graphicx,trimclip}
\begin{document}\input{sidecar.pdf_tex}\end{document}"""
    (DEST/"external.tex").write_text(doc)
    sp.run(["pdflatex","-interaction=nonstopmode","-halt-on-error","-no-shell-escape","external.tex"],
           cwd=DEST,stdout=sp.DEVNULL,check=True)
    old = path.read_bytes()
    refuse(rpc,page,path,mode,"INVALID_LABEL",[dict(label,panel=1)])
    with TemporaryDirectory() as tmp:
        blocked = Path(tmp)/"blocked.pdf"
        blocked.write_bytes(old)
        (Path(tmp)/"blocked.pdf_tex").mkdir()
        refuse(rpc,page,blocked,mode,"IO_ERROR",[label])
        assert blocked.read_bytes()==old and len(list(Path(tmp).iterdir()))==2
        for flags in (2,6,256,512):
            face = Path(tmp)/"restricted.ttf"
            with TTFont(FIXTURES/"Latin.ttf") as f:
                f["OS/2"].fsType=flags
                f.save(face)
            ink = asset(rpc,shape(rpc,"AV",font(face)))
            denied = panel(rpc,[stamp(ink,6.,6.)],72.,24.)
            for policy in ("PdfOutlines","PdfPreferEmbedded",mode):
                refuse(rpc,denied,path,policy,"PDF_FONT_POLICY")
                assert path.read_bytes()==old


def invalid(rpc):
    spec = dict(font=font(),size_pt=12.,shaping=dict(features=[]))
    reject(rpc,"ShapeText","TEXT_LIMIT",text_spec=spec,text="a"*65537)
    reject(rpc,"ShapeText","INVALID_TEXT_SIZE",text_spec=dict(spec,size_pt=float("nan")),text="x")
    with TemporaryDirectory() as tmp:
        path = Path(tmp)/"broken.ttf"
        path.write_bytes((FIXTURES/"Latin.ttf").read_bytes()[:20])
        reject(rpc,"ShapeText","INVALID_FONT",text_spec=dict(spec,font=font(path)),text="x")
    r = shape(rpc,"A")
    item, = rpc("GetGlyphRunItems",run=r["handle"])["items"]
    raw = dict(font=font(),size_pt=12.,advance=[10.,0.],text="A")
    for code,change in [("INVALID_GLYPH",dict(gid=65535)),("INVALID_CLUSTER",dict(cluster=[0,2])),
                        ("INVALID_POSITION",dict(origin=[float("inf"),0.]))]:
        reject(rpc,"BuildPositionedGlyphRun",code,spec=raw,items=[dict(item,**change)])
    assert shape(rpc,"A")["metrics"]==r["metrics"]


def prefer_outlines(rpc):
    # A color table for B does not affect the monochrome AV outlines.
    from fontTools.colorLib.builder import buildCOLR, buildCPAL
    with TemporaryDirectory() as tmp, TTFont(FIXTURES/"Latin.ttf") as face:
        path = Path(tmp)/"hybrid.ttf"
        cmap = face.getBestCmap()
        face["CPAL"] = buildCPAL([[(0.,0.,0.,1.)]])
        face["COLR"] = buildCOLR({cmap[66]:[(cmap[65],0)]})
        face.save(path)
        ink = asset(rpc,shape(rpc,"AV",font(path)))
        page = panel(rpc,[stamp(ink,6.,6.)],72.,24.)
        report = write(rpc,"fallback",page,"PdfPreferEmbedded")
        assert report["outlined"]==2 and "color" in report["occurrences"][0]["fallback"]
        refuse(rpc,page,Path(tmp)/"strict.pdf","PdfRequireEmbedded","PDF_EMBED")
        assert not (Path(tmp)/"strict.pdf").exists()
