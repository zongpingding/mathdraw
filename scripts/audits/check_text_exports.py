"""Native text acceptance. Run from the repository root with a private daemon."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess as sp
import sys
from xml.etree import ElementTree as ET

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/"text_audit"))
from compare import compare
from contracts import compile_clients, invalid, publication, prefer_outlines
from extract import check, extracts, inspect, write
from lifecycle import DEST, ordered, check as leases
from pdf_objects import Document
from positions import aliases, positions, render_pair
from session import CORE_RPC_VERSION, daemon


def proof():
    sp.run(["cabal","build","lib:mathdraw","--offline"],check=True)
    sp.run(["cabal","exec","--offline","--","ghc","-package","mathdraw","-Wall","-Werror",
            "-outputdir",DEST/"ghc","-o",DEST/"proof","scripts/text_audit/TextProof.hs"],check=True)
    sp.run([sys.executable,"-B","scripts/text_audit/proof.py"],check=True)
    assert (DEST/"outlines.svg").read_bytes()==(DEST/"reverse.svg").read_bytes()
    ET.parse(DEST/"outlines.svg")
    doc = inspect("native")
    assert sorted(doc.forms.values())==[2] and len(doc.fonts)==1
    assert "".join(doc.logical)=="AV To Office"*2
    assert not Document(DEST/"outlines.pdf").inspect()["fonts"]
    (DEST/"expected.txt").write_text("AV To Office\n"*2)
    for output in extracts("native").values():
        assert output.split()==["AV","To","Office"]*2,output
    shutil.copyfile(DEST/"native.pdf",DEST/"repeated.pdf")
    render_pair("native","outlines","outlines")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out",type=Path,default=DEST)
    out = parser.parse_args().out
    DEST.mkdir(exist_ok=True,parents=True)
    binary = Path("target/debug/mathdraw-daemon")
    sp.run(["cargo","build","-p","mathdraw-daemon","--locked","--offline"],check=True)
    proof()
    compile_clients()
    leases(binary)
    with daemon(binary,CORE_RPC_VERSION,DEST/"exports.log") as rpc:
        compare(rpc)
        invalid(rpc)
        publication(rpc)
        prefer_outlines(rpc)
        aliases(rpc)
        positions(rpc)
        check(rpc)
        ordered(rpc)
    for path in DEST.glob("*.svg"):
        ET.parse(path)
    summary = {name:json.loads((DEST/(name+".report.json")).read_text()) for name in
               ("aliases","axes","latin","rtl","mixed","billboard","transformed")}
    (DEST/"text-exports.json").write_text(json.dumps(summary,indent=2)+"\n")
    if out.resolve()!=DEST.resolve():
        out.mkdir(parents=True,exist_ok=True)
        for path in DEST.iterdir():
            if path.is_file() and path.suffix in {".pdf",".svg",".png",".txt",".json"}:
                shutil.copyfile(path,out/path.name)
    print("Text export checks passed",out)


if __name__=="__main__":
    main()
