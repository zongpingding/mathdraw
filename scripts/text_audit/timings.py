"""Use Cargo's exact release artifacts (including the active target directory)."""
import json
from pathlib import Path
import subprocess

out = Path("target/text-audit/after")
args = ["cargo","build","--locked","--release","-p","mathdraw-daemon","--message-format=json"]
dependencies = set()
inputs = []
for record in subprocess.check_output(args,text=True).splitlines():
    artifact = json.loads(record)
    if artifact["reason"]!="compiler-artifact":
        continue
    for f in artifact["filenames"]:
        path = Path(f)
        if path.suffix not in (".rlib",".so",".dylib"):
            continue
        dependencies.add("-L"+str(path.parent))
        name = artifact["target"]["name"]
        if name in ("mathdraw_core","subsetter"):
            inputs.extend(["--extern",name+"="+f])
cmd = ["rustc","-C","panic=abort","-O","--edition=2021","scripts/text_audit/timings.rs"]
subprocess.run([*cmd,*inputs,*sorted(dependencies),"-o",out/"timings"],check=True)
with (out/"stages.csv").open("w") as f:
    subprocess.run([out/"timings"],stdout=f,check=True)
