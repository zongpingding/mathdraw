"""Numerical evidence for eviction and scope release across two 1000-frame sequences."""
from pathlib import Path
import json
import re

from session import CORE_RPC_VERSION, daemon, panel, stamp
from lifecycle import DEST, asset, shape


def stress(binary, changing):
    name = "changing" if changing else "fixed"
    log = DEST/(name+".frames.log")
    samples = []
    with daemon(binary,CORE_RPC_VERSION,log,1) as rpc:
        for n in range(1000):
            rpc("BeginScope")
            ink = asset(rpc,shape(rpc,f"Frame {n if changing else 0:04}"))
            page = panel(rpc,[stamp(ink,5.,5.)],120.,35.)
            rpc("ExportSvg",path=str((DEST/(name+".svg")).resolve()),diagram=page)
            rpc("EndScope",transfer=[])
            rss = Path(f"/proc/{rpc.pid}/status").read_text()
            samples.append(int(re.search(r"VmRSS:\s+(\d+)",rss)[1]))
    stats = [list(map(int,re.findall(r"\d+",line))) for line in log.read_text().splitlines()
             if line.startswith("profile entries=")]
    frames = stats[6:6001:6]
    assert len(frames)==1000 and all(row[-2:]==[0,0] for row in frames)
    assert max(row[1]+row[2] for row in stats) <= 1024*1024
    record = dict(case=name,budget=1024*1024,cache_hits=log.read_text().count("cache_hits=1"),
                  frames=frames,rss_kib=samples)
    (DEST/(name+".frames.json")).write_text(json.dumps(record,indent=2)+"\n")
    print(name, record["cache_hits"], frames[-1], samples[0], max(samples), samples[-1])


if __name__=="__main__":
    for changing in (False,True):
        stress(DEST/"daemon",changing)
