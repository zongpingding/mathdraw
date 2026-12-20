"""Condense the v4/v5 timing records. Timings are inclusive wall times in milliseconds."""
from pathlib import Path
import csv
import json
from statistics import median

OUT = Path("target/text-audit/after")


def summarize():
    table = []
    for mode in ("legacy","outlines","native","reuse"):
        dest = OUT.parent/"before" if mode=="legacy" else OUT
        for result in json.loads((dest/mode/"results.json").read_text()):
            warm = result["samples"][6:]
            row = dict(mode=mode,case=result["case"],startup=result["startup_ms"],cold=result["cold"]["ms"],
                       median=result["warm_median_ms"],p95=result["warm_p95_ms"])
            for key in warm[0]:
                if key!="ms":
                    row[key]=median([s[key] for s in warm])
            row.update(rss_max=max(s["peak_kib"] for s in result["samples"]),
                       budget=result["max_bytes"],pins=result["max_pins"])
            table.append(row)
    with (OUT/"performance.csv").open("w") as f:
        writer = csv.DictWriter(f,fieldnames=dict.fromkeys(k for row in table for k in row),lineterminator="\n")
        writer.writeheader()
        writer.writerows(table)
    return table


if __name__=="__main__":
    for row in summarize():
        print(row["case"],row["mode"],round(row["median"],3),round(row["p95"],3))
