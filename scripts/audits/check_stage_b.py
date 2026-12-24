#!/usr/bin/env python3
"""Stage B0/B1/B2 3-engine production PDF pixel audit (Poppler, MuPDF, Ghostscript)."""
import json
import os
import subprocess
import sys
from pathlib import Path
from PIL import Image


def run(cmd, env=None):
    res = subprocess.run(cmd, env=env, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"Command failed: {' '.join(cmd)}\n{res.stderr}")


def render_pdf(pdf: Path, out_png: Path, engine: str, dpi: int, aa: bool):
    if engine == "poppler":
        prefix = str(out_png.with_suffix(""))
        cmd = ["pdftoppm", "-png", "-singlefile", "-r", str(dpi)]
        if not aa:
            cmd += ["-aa", "no", "-aaVector", "no"]
        cmd += [str(pdf), prefix]
        run(cmd)
    elif engine == "mupdf":
        cmd = ["mutool", "draw", "-q", "-r", str(dpi), "-A", "8" if aa else "0", "-o", str(out_png), str(pdf)]
        run(cmd)
    elif engine == "ghostscript":
        bits = "4" if aa else "1"
        cmd = [
            "gs", "-q", "-dNOPAUSE", "-dBATCH", "-sDEVICE=png16m",
            f"-r{dpi}", f"-dGraphicsAlphaBits={bits}", f"-dTextAlphaBits={bits}",
            f"-sOutputFile={out_png}", str(pdf),
        ]
        run(cmd)
    else:
        raise ValueError(engine)


def max_interior_diff(img_a: Path, img_b: Path, margin_frac: float = 0.2):
    a = Image.open(img_a).convert("RGB")
    b = Image.open(img_b).convert("RGB")
    assert a.size == b.size, f"size mismatch {a.size} vs {b.size}"
    w, h = a.size
    x0, x1 = int(w * margin_frac), int(w * (1.0 - margin_frac))
    y0, y1 = int(h * margin_frac), int(h * (1.0 - margin_frac))
    pa, pb = a.load(), b.load()
    max_d = 0
    diff_px = 0
    for y in range(y0, y1):
        for x in range(x0, x1):
            ra, ga, ba = pa[x, y]
            rb, gb, bb = pb[x, y]
            d = max(abs(ra - rb), abs(ga - gb), abs(ba - bb))
            if d > 0:
                diff_px += 1
            if d > max_d:
                max_d = d
    return max_d, diff_px


def center_rgb(img_path: Path):
    im = Image.open(img_path).convert("RGB")
    w, h = im.size
    return list(im.getpixel((w // 2, h // 2)))


def count_partial_edge_pixels(img_path: Path):
    im = Image.open(img_path).convert("RGB")
    px = im.load()
    w, h = im.size
    partial = 0
    for y in range(h):
        for x in range(w):
            r, g, b = px[x, y]
            if (r, g, b) != (255, 255, 255) and not (25 <= r <= 50 and 75 <= g <= 105 and 165 <= b <= 195):
                partial += 1
    return partial


def main():
    root = Path(__file__).resolve().parents[2]
    out_dir = root / "target" / "visibility-audit" / "stage-b"
    out_dir.mkdir(parents=True, exist_ok=True)

    env = os.environ.copy()
    env["CARGO_INCREMENTAL"] = "0"
    env["MATHDRAW_STAGE_B_OUT"] = str(out_dir)
    run(["cargo", "test", "-p", "mathdraw-export", "--test", "pdf_shading_b", "b0_b1_b2_dump_audit_pdfs_when_requested", "--locked"], env=env)

    engines = ["poppler", "mupdf", "ghostscript"]
    dpis = [144, 288, 864]
    report = {"quad_seam": [], "overlap_order": [], "disc_outline": [], "bit_depth_sizes": {}}

    for name in ["disc_bits16.pdf", "disc_clipped.pdf", "disc_bits32.pdf", "disc_l0.pdf"]:
        report["bit_depth_sizes"][name] = (out_dir / name).stat().st_size

    # 1. Batch-invariance seam check: intact vs split across white/black, 3 engines, 3 dpis, AA on/off
    for bg in ["white", "black"]:
        p_intact = out_dir / f"quad_intact_{bg}.pdf"
        p_split = out_dir / f"quad_split_{bg}.pdf"
        for eng in engines:
            for dpi in dpis:
                for aa in [True, False]:
                    tag = f"{eng}_{dpi}_aa{int(aa)}"
                    img_i = out_dir / f"intact_{bg}_{tag}.png"
                    img_s = out_dir / f"split_{bg}_{tag}.png"
                    render_pdf(p_intact, img_i, eng, dpi, aa)
                    render_pdf(p_split, img_s, eng, dpi, aa)
                    max_d, diff_px = max_interior_diff(img_i, img_s)
                    report["quad_seam"].append({
                        "bg": bg, "engine": eng, "dpi": dpi, "aa": aa,
                        "max_diff": max_d, "diff_pixels": diff_px,
                    })

    # 2. Single-stream Type 4 overlap order: AB must show blue in center, BA must show red in center
    for eng in engines:
        for aa in [True, False]:
            tag = f"{eng}_288_aa{int(aa)}"
            img_ab = out_dir / f"overlap_ab_{tag}.png"
            img_ba = out_dir / f"overlap_ba_{tag}.png"
            render_pdf(out_dir / "overlap_ab.pdf", img_ab, eng, 288, aa)
            render_pdf(out_dir / "overlap_ba.pdf", img_ba, eng, 288, aa)
            c_ab = center_rgb(img_ab)
            c_ba = center_rgb(img_ba)
            ok = (c_ab[2] > 200 and c_ab[0] < 60) and (c_ba[0] > 200 and c_ba[2] < 60)
            report["overlap_order"].append({
                "engine": eng, "aa": aa, "center_ab": c_ab, "center_ba": c_ba, "pass": ok,
            })

    # 3. Unstroked smooth disc: clipped+skirt vs direct L0 partial edge pixels at 288 dpi AA=on
    for eng in engines:
        img_clip = out_dir / f"disc_clipped_{eng}_288.png"
        img_l0 = out_dir / f"disc_l0_{eng}_288.png"
        render_pdf(out_dir / "disc_clipped.pdf", img_clip, eng, 288, True)
        render_pdf(out_dir / "disc_l0.pdf", img_l0, eng, 288, True)
        report["disc_outline"].append({
            "engine": eng,
            "clipped_partial_px": count_partial_edge_pixels(img_clip),
            "l0_partial_px": count_partial_edge_pixels(img_l0),
        })

    rep_path = out_dir / "report.json"
    rep_path.write_text(json.dumps(report, indent=2))

    bad_seam = [r for r in report["quad_seam"] if r["max_diff"] != 0]
    bad_order = [r for r in report["overlap_order"] if not r["pass"]]
    print(f"Stage B 3-engine audit complete: {len(report['quad_seam'])} seam checks ({len(bad_seam)} diffs), "
          f"{len(report['overlap_order'])} overlap checks ({len(bad_order)} fails).")
    print("Bit-depth PDF sizes:", report["bit_depth_sizes"])
    print("Disc unstroked outline partial px (288dpi AA=on):", report["disc_outline"])
    if bad_seam or bad_order:
        print("FAILURES:", bad_seam, bad_order)
        sys.exit(1)


if __name__ == "__main__":
    main()
