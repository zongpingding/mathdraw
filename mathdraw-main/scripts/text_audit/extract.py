"""Compare PDF logical strings, including ActualText, with independent Poppler output."""
import json
from pathlib import Path
import subprocess

from lifecycle import DEST, FIXTURES, asset, font, shape
from pdf_objects import Document
from session import CORE_RPC_VERSION, daemon, panel, stamp

CASES = [
    ("latin","Latin.ttf","office ffi ﬃ",0,[]),
    ("mark","Latin.ttf","q\u0301",0,[]),
    ("nonbmp","Latin.ttf","\U00010780",0,[]),
    ("han","Han.otf","中文",0,[]),
    ("collection","Faces.ttc","AV",1,[]),
    ("variable","Variable.ttf","AV",0,[("wght",700.)]),
    ("rtl","Arabic.ttf","سلام",0,[]),
]


def write(rpc, name, diagram, mode="PdfRequireEmbedded", labels=None):
    path = DEST / (name+".pdf")
    spec = dict(text_mode=mode,tex_labels=labels)
    report = rpc("ExportPdf",path=str(path.resolve()),diagram=diagram,pdf_spec=spec)["report"]
    (DEST/(name+".report.json")).write_text(json.dumps(report,indent=2)+"\n")
    return report


def inspect(name):
    path = DEST / (name+".pdf")
    doc = Document(path)
    summary = doc.inspect(verify_mathdraw=True)
    (DEST/(name+".objects.json")).write_text(json.dumps(summary,indent=2)+"\n")
    fonts = subprocess.check_output(["pdffonts",path])
    (DEST/(name+".fonts.txt")).write_bytes(fonts)
    for line in fonts.splitlines()[2:]:
        assert line.split()[-5:-2] == [b"yes"]*3, line
    return doc


def extracts(name):
    path = DEST / (name+".pdf")
    results = {}
    for kind,options in [("raw",["-raw"]),("default",[])]:
        data = subprocess.check_output(["pdftotext","-enc","UTF-8",*options,path,"-"])
        (DEST/(name+"."+kind+".txt")).write_bytes(data)
        results[kind] = data.decode().rstrip("\n\f")
    return results


def verify_readers(name, expected, logical, outputs):
    # Only the pinned Poppler Arabic fixture uses visual order and RLE/PDF.
    assert logical == expected, (name, "PDF logical text", repr(logical))
    assert set(outputs) == {"raw", "default"}
    codes = list(map(ord, expected))
    if name == "rtl":
        assert codes == [0x633, 0x644, 0x627, 0x645]
        codes = [0x202B, *reversed(codes), 0x202C]
    for mode, actual in outputs.items():
        assert list(map(ord, actual)) == codes, (name, mode, repr(actual), codes)


def check(rpc):
    for name,file,text,face,axes in CASES:
        rpc("BeginScope")
        run = shape(rpc,text,font(FIXTURES/file,face,axes),24.)
        ink = asset(rpc,run)
        diagram = panel(rpc,[stamp(ink,8.,8.)],200.,48.)
        report = write(rpc,name,diagram)
        assert report["embedded"] and not report["unmapped"] and len(report["fonts"])==1
        write(rpc,name+"-outlines",diagram,"PdfOutlines")
        rpc("EndScope",transfer=[])
        doc = inspect(name)
        logical = "".join(doc.logical)
        outputs = extracts(name)
        print(name,repr(text),repr(logical),outputs,flush=True)
        verify_readers(name, text, logical, outputs)


if __name__ == "__main__":
    with daemon(Path("target/debug/mathdraw-daemon"),CORE_RPC_VERSION,DEST/"extract.log") as session:
        check(session)
