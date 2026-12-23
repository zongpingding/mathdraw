"""Reproduce the STIX reference, then exercise only public MathDraw.Core through Lab."""
import argparse
import json
import os
from pathlib import Path
import subprocess as sp
import sys

from formula.convert import packet
from formula.checks import exercise, restart
from formula.live import HERE, OUT, ROOT
from formula.reference import reference

sys.path.insert(0, str(ROOT/"scripts/text_audit"))
from pdf_objects import Document
from session import CORE_RPC_VERSION, daemon


def proof(mode):
    tool = OUT/"proof"
    sp.run(["cabal","build","lib:mathdraw-lab","--offline"],cwd=ROOT/"lab",check=True)
    sp.run(["cabal","exec","--offline","--","ghc","-package","mathdraw-lab","-package","mathdraw",
            "-Wall","-Werror","-outputdir",OUT/"ghc","-o",tool,"scripts/FormulaProof.hs"],
           cwd=ROOT/"lab", check=True)
    binary = Path(os.environ.get("MATHDRAW_DAEMON",ROOT/"target/debug/mathdraw-daemon"))
    with daemon(binary,CORE_RPC_VERSION,OUT/(mode+".daemon.log")) as rpc:
        sock = rpc.conn.getpeername()
        rpc.conn.shutdown(2)
        rpc.disconnected = True
        if mode=="live":
            with sp.Popen([tool,"preview",sock,OUT],stdin=sp.PIPE,stdout=sp.PIPE,text=True,cwd=ROOT) as renderer:
                actual = reference(renderer)
                assert packet(actual)==(OUT/"recording.txt").read_text().strip()
        with (OUT/(mode+".report")).open("wb") as log:
            sp.run([tool,mode,sock,OUT],stdout=log,check=True,timeout=300,cwd=ROOT)
    stem = "rtex" if mode=="live" else "rtex-replay"
    path = OUT/(stem+".pdf")
    doc = Document(path)
    objects = doc.inspect(verify_mathdraw=True)
    (OUT/(stem+".objects.json")).write_text(json.dumps(objects,indent=2)+"\n")
    assert len(doc.fonts)==1 and doc.logical==[None]*7
    font, = doc.fonts.values()
    assert font["kind"]=="/FontFile3" and not font["unicode"]
    assert not Document(OUT/(stem+"-outlines.pdf")).inspect()["fonts"]
    sp.run(["pdffonts",path],check=True)
    sp.run(["pdftoppm","-singlefile","-png","-r","300",path,OUT/stem],check=True)
    if mode=="live":
        comparison = Document(OUT/"backends.pdf")
        comparison.inspect(verify_mathdraw=True)
        assert comparison.logical.count(None)==7
        from formula.verify import verify
        verify()


def main():
    parser = argparse.ArgumentParser()
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument("--live",action="store_true")
    modes.add_argument("--replay",action="store_true")
    args = parser.parse_args()
    OUT.mkdir(parents=True,exist_ok=True)
    recording = json.loads((HERE/"stix-page.json").read_text())
    exercise(recording)
    if args.live:
        restart()
    (OUT/"recording.txt").write_text(packet(recording)+"\n")
    proof("live" if args.live else "replay")


if __name__=="__main__":
    main()
