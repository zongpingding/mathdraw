"""Compile the six studies against exposed modules, run and inspect each page."""
import os
import shutil
import subprocess as sp
import sys
from pathlib import Path
from xml.etree import ElementTree

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/"scripts/text_audit"))
from session import daemon
from pdf_objects import Document

out = ROOT/"target/text-audit/after/lab"
out.mkdir(exist_ok=True,parents=True)
sp.run(["cabal","build","lib:mathdraw-lab","--offline"],cwd=ROOT/"lab",check=True)
sp.run(["cabal","exec","--offline","--","ghc","-package","mathdraw-lab","-package","mathdraw",
        "-idemos","-iscripts","-Wall","-Werror","-outputdir",out/"ghc","-o",out/"study","scripts/TextStudies.hs"],
       cwd=ROOT/"lab",check=True)
with daemon(ROOT/"target/release/mathdraw-daemon",5,out/"studies.log") as rpc:
    sock = rpc.conn.getpeername()
    rpc.conn.shutdown(2)
    rpc.disconnected = True
    sp.run([out/"study",out],cwd=ROOT,env=dict(os.environ,MATHDRAW_SOCKET=sock),check=True,timeout=180)
for name in ("TextOnPath","TextInRegion","GlyphPacking","Parshape","TypographyEffects","GlyphExtrusionAndWarp","TypographyDemo","RegionTypesettingDemo"):
    path = out/(name+".pdf")
    doc = Document(path)
    doc.inspect(verify_mathdraw=True)
    assert bool(doc.fonts)==(name!="GlyphExtrusionAndWarp")
    ElementTree.parse(out/(name+".svg"))
    sp.run(["pdftoppm","-png","-singlefile","-r","125",path,out/name],check=True)
    if name.endswith("Demo"):
        for ext in (".pdf",".svg"):
            dest = ROOT/"review/text"
            dest.mkdir(parents=True,exist_ok=True)
            shutil.copyfile(out/(name+ext),dest/(name+ext))
proof = Document(out/"positioned.pdf")
proof.inspect(verify_mathdraw=True)
assert len(proof.fonts)==1 and "".join(proof.logical)=="AV To Office"*5
assert not Document(out/"positioned-outlines.pdf").inspect()["fonts"]
for ext in (".pdf",".svg","-outlines.pdf"):
    shutil.copyfile(out/("positioned"+ext),ROOT/"review/text"/("positioned"+ext))
