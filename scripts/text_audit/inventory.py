"""Snapshot public entry points and classify migration call sites."""
from pathlib import Path
import re
import subprocess
import sys

PATTERN = r"\b(TextLayoutSpec|textFlatten|textFontPath|assetText|defaultTextSpec|defaultTextLayout|fineTextLayout|shipoutPdf|shipoutPdfWith|TexLabel|ExportPdf|write_vector_pdf|TextLayout|layout_plain_text(_with)?|text_layout|RequireProtocol|CORE_RPC_VERSION)\b"


def classify(path):
    for prefix in ["examples/plain", "examples/core", "examples/rust", "lab/src", "lab/demos",
                   "lab/evidence", "lab/test", "packaging", "haskell/test", "haskell/src",
                   "crates/mathdraw-core", "crates/mathdraw-daemon", "crates/mathdraw-export",
                   "scripts/text_audit", "scripts", "docs/MATHDRAW_"]:
        if path.startswith(prefix):
            return prefix
    return "manual" if path.endswith(".md") else "other"


def snapshot(dest):
    entries = subprocess.check_output(["rg", "--sort", "path", "-n", PATTERN, "."], text=True)
    rows = []
    for line in entries.splitlines():
        file, number, code = line.removeprefix("./").split(":", 2)
        for token in re.finditer(PATTERN, code):
            rows.append(f"{classify(file)}\t{file}\t{number}\t{token.group()}\t{code.strip()}")
    (dest / "migration.tsv").write_text("\n".join(rows) + "\n")
    rpc = Path("crates/mathdraw-daemon/src/protocol.rs").read_text().split("pub enum RpcRequest {")[1].split("\n}")[0]
    variants = re.findall(r"^    ([A-Z]\w*)", rpc, re.M)
    (dest / "rpc.txt").write_text("\n".join(variants) + "\n")
    for name in ("Core", "Plain"):
        hs = Path(f"haskell/src/MathDraw/{name}.hs").read_text().split(") where")[0]
        (dest / (name + ".txt")).write_text(hs + "\n")
    command = ["rg", "-n", "--sort", "path", r"^pub (fn|use|struct|enum|trait|type|mod|const) ",
               "crates/mathdraw-core/src", "crates/mathdraw-export/src"]
    (dest / "rust.txt").write_bytes(subprocess.check_output(command))
    print(len(variants), "RPC variants,", len(rows), "references")


if __name__ == "__main__":
    snapshot(Path(sys.argv[1]))
