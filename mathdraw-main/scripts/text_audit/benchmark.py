"""End-to-end timings. Use one isolated daemon per workload and strategy."""
from pathlib import Path
from statistics import median
from time import perf_counter_ns
import argparse
import json
import re

from session import CORE_RPC_VERSION, COLOR, daemon, panel, stamp

CASES = ["label", "few", "digits", "words", "large", "panels", "frames", "colors"]


def inputs(case, i):
    if case == "label":
        return ["AV"], None
    if case == "few":
        return ["AV", "To", "AVATAR", "Hello"], None
    if case == "digits":
        return ["42"] * 1000, None
    if case == "words":
        return [f"word{n:03}" for n in range(1000)], None
    if case == "large":
        return ["中文"], "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc"
    if case == "colors":
        return ["AV"] * 1000, None
    return [f"Frame {i:04}" if case == "frames" else "AV To Office"], None


def workload(rpc, mode, case, i, path):
    strings, font = inputs(case, i)
    count = rpc.calls
    start = perf_counter_ns()
    rpc("BeginScope")
    begin = perf_counter_ns()
    shape_ns = asset_ns = 0
    if mode == "legacy":
        from baseline import asset
        assets = [asset(rpc, t, 12., dict(COLOR, r=(n % 4)/4.) if case == "colors" else COLOR, font)
                  for n,t in enumerate(strings)]
    else:
        from lifecycle import font as spec, shape, asset
        runs = {}
        assets = []
        for n,t in enumerate(strings):
            if mode != "reuse" or t not in runs:
                mark = perf_counter_ns()
                runs[t] = shape(rpc,t,spec(Path(font) if font else None))
                shape_ns += perf_counter_ns()-mark
            mark = perf_counter_ns()
            color = dict(COLOR,r=(n%4)/4.) if case == "colors" else COLOR
            assets.append(asset(rpc,runs[t],color))
            asset_ns += perf_counter_ns()-mark
    assets_ready = perf_counter_ns()
    stamps = [stamp(a, 4. + n % 20 * 60., 4. + n // 20 * 16.) for n,a in enumerate(assets)]
    diagram = panel(rpc, stamps, 1200. if len(stamps) > 20 else 260., 808. if len(stamps) > 20 else 32.)
    if case == "panels":
        diagram = dict(kind="HCat", items=[diagram] * 4)
    rendered = perf_counter_ns()
    args = dict(tex_labels=None) if mode=="legacy" else dict(pdf_spec=dict(
        text_mode="PdfOutlines" if mode=="outlines" else "PdfRequireEmbedded",tex_labels=None))
    response = rpc("ExportPdf", path=str(path.resolve()), diagram=diagram, **args)
    fonts = len(response.get("report",{}).get("fonts",[]))
    exported = perf_counter_ns()
    rpc("EndScope", transfer=[])
    end = perf_counter_ns()
    return dict(ms=(end-start)/1e6, scope_ms=(begin-start+end-exported)/1e6,
                assets_ms=(assets_ready-begin)/1e6,shape_ms=shape_ns/1e6,assign_ms=asset_ns/1e6,fonts=fonts, render_ms=(rendered-assets_ready)/1e6,
                pdf_ms=(exported-rendered)/1e6, bytes=path.stat().st_size,
                peak_kib=rpc.peak_kib(), calls=rpc.calls-count)


def residency(log):
    lines = log.read_text().splitlines()
    stats = [list(map(int, re.findall(r"\d+", s))) for s in lines if s.startswith("profile entries=")]
    assert stats[-1][-2:] == [0, 0]
    return dict(max_bytes=max(s[1]+s[2] for s in stats), max_pins=max(sum(s[3:5]) for s in stats))


def measure(out, mode, case):
    log = out / (case + ".log")
    binary = out.parent / "daemon"
    with daemon(binary, 4 if mode=="legacy" else CORE_RPC_VERSION, log) as rpc:
        data = [workload(rpc, mode, case, i, out / (case + ".pdf")) for i in range(36)]
        times = sorted(row["ms"] for row in data[6:])
        result = dict(case=case, startup_ms=rpc.startup_ms, cold=data[0], warm_median_ms=median(times),
                      warm_p95_ms=times[28], samples=data)
    result.update(residency(log))
    print(case, result["cold"]["ms"], result["warm_median_ms"], result["warm_p95_ms"], flush=True)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=["legacy","native","outlines","reuse"])
    args = parser.parse_args()
    dest = Path("target/text-audit") / ("before" if args.mode=="legacy" else "after") / args.mode
    dest.mkdir(exist_ok=True)
    results = [measure(dest, args.mode, case) for case in CASES]
    (dest / "results.json").write_text(json.dumps(results, indent=2) + "\n")
