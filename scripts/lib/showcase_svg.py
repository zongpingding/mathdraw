"""Compact pure-vector SMIL SVG packer for README showcase animations."""

from __future__ import annotations

import re
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

SVG_NS = "http://www.w3.org/2000/svg"
ET.register_namespace("", SVG_NS)

_NUM_RE = re.compile(r"[-+]?(?:\d*\.\d+|\d+)(?:[eE][-+]?\d+)?")
_HEX6_RE = re.compile(r"^#([0-9a-fA-F])\1([0-9a-fA-F])\2([0-9a-fA-F])\3$")
_PATH_TOKEN_RE = re.compile(r"[MmLlHhVvCcSsQqTtAaZz]|[-+]?(?:\d*\.\d+|\d+)(?:[eE][-+]?\d+)?")

_HOIST_KEYS = (
    "fill-opacity",
    "stroke-opacity",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
)


def _strip_ns(tag: str) -> str:
    return tag.split("}", 1)[1] if "}" in tag else tag


def _fmt_num(val: float, decimals: int) -> str:
    if abs(val) < 0.5 * (10.0 ** (-decimals)):
        return "0"
    s = f"{val:.{decimals}f}"
    if "." in s:
        s = s.rstrip("0").rstrip(".")
    if s.startswith("0."):
        s = s[1:]
    elif s.startswith("-0."):
        s = "-" + s[2:]
    return s or "0"


def _compact_color(val: str) -> str:
    m = _HEX6_RE.match(val.strip())
    if m:
        return f"#{m.group(1)}{m.group(2)}{m.group(3)}".lower()
    return val.strip().lower() if val.startswith("#") else val.strip()


def _compact_path_d(d: str, decimals: int) -> str:
    tokens = _PATH_TOKEN_RE.findall(d)
    out: List[str] = []
    prev_was_num = False
    for tok in tokens:
        if tok[0].isalpha():
            out.append(tok)
            prev_was_num = False
        else:
            num_s = _fmt_num(float(tok), decimals)
            if prev_was_num and not num_s.startswith("-"):
                out.append(" ")
            out.append(num_s)
            prev_was_num = True
    return "".join(out)


def _compact_attrs(attrs: Dict[str, str], decimals: int) -> Dict[str, str]:
    out: Dict[str, str] = {}
    for k, v in attrs.items():
        if k == "d":
            out[k] = _compact_path_d(v, decimals)
        elif k in ("fill", "stroke"):
            c = _compact_color(v)
            if k == "stroke" and c == "none":
                continue
            out[k] = c
        elif k in ("fill-opacity", "stroke-opacity", "opacity"):
            f = float(v)
            if f >= 0.9995:
                continue
            out[k] = _fmt_num(f, 2)
        elif k == "stroke-width":
            out[k] = _fmt_num(float(v), 2)
        elif k == "stroke-miterlimit":
            if abs(float(v) - 4.0) < 1e-6:
                continue
            out[k] = _fmt_num(float(v), 1)
        elif k == "stroke-dasharray":
            out[k] = " ".join(_fmt_num(float(x), 1) for x in _NUM_RE.findall(v))
        else:
            out[k] = v
    return out


def _escape_attr(val: str) -> str:
    return val.replace("&", "&amp;").replace('"', "&quot;").replace("<", "&lt;").replace(">", "&gt;")


def _render_tag(tag: str, attrs: Dict[str, str], self_closing: bool = True) -> str:
    parts = [f"{k}=\"{_escape_attr(v)}\"" for k, v in attrs.items()]
    body = f"{tag} {' '.join(parts)}" if parts else tag
    return f"<{body}/>" if self_closing else f"<{body}>"


def _prefix_ids(elems: List[ET.Element], prefix: str) -> None:
    def walk(node: ET.Element) -> None:
        if "id" in node.attrib:
            node.attrib["id"] = prefix + node.attrib["id"]
        for k, v in list(node.attrib.items()):
            if "url(#" in v:
                node.attrib[k] = re.sub(r"url\(#([^)]+)\)", lambda m: f"url(#{prefix}{m.group(1)})", v)
        for ch in node:
            walk(ch)
    for el in elems:
        walk(el)


def _serialize_elements(elems: List[ET.Element], decimals: int) -> str:
    """Serialize elements with lossless consecutive style hoisting and stroke merging."""
    # Flatten simple nested <g> wrappers that carry no transform/clip/opacity.
    flat: List[ET.Element] = []

    def visit(node: ET.Element) -> None:
        tag = _strip_ns(node.tag)
        if tag == "g" and not node.attrib:
            for ch in node:
                visit(ch)
        else:
            flat.append(node)

    for el in elems:
        visit(el)

    lines: List[str] = []
    i = 0
    n = len(flat)
    while i < n:
        el = flat[i]
        tag = _strip_ns(el.tag)
        if tag != "path":
            attrs = _compact_attrs(dict(el.attrib), decimals)
            if len(el) == 0 and not (el.text and el.text.strip()):
                lines.append(_render_tag(tag, attrs, self_closing=True))
            else:
                inner = _serialize_elements(list(el), decimals)
                txt = (el.text or "").strip()
                lines.append(f"{_render_tag(tag, attrs, self_closing=False)}{txt}{inner}</{tag}>")
            i += 1
            continue

        # Collect maximal consecutive run of <path> elements.
        run: List[Dict[str, str]] = []
        while i < n and _strip_ns(flat[i].tag) == "path":
            run.append(_compact_attrs(dict(flat[i].attrib), decimals))
            i += 1

        # Merge adjacent pure-stroke paths (fill="none") with identical style attributes.
        merged: List[Dict[str, str]] = []
        for pa in run:
            if (
                merged
                and pa.get("fill") == "none"
                and merged[-1].get("fill") == "none"
                and {k: v for k, v in pa.items() if k != "d"}
                == {k: v for k, v in merged[-1].items() if k != "d"}
            ):
                merged[-1]["d"] = merged[-1]["d"] + pa["d"]
            else:
                merged.append(pa)

        # Group consecutive paths that share the exact same hoistable style signature.
        j = 0
        m = len(merged)
        while j < m:
            sig = tuple((k, merged[j][k]) for k in _HOIST_KEYS if k in merged[j])
            k_end = j + 1
            while k_end < m:
                sig2 = tuple((k, merged[k_end][k]) for k in _HOIST_KEYS if k in merged[k_end])
                if sig2 != sig:
                    break
                k_end += 1

            group_len = k_end - j
            if group_len >= 2 and sig:
                g_attrs = dict(sig)
                # Also hoist fill="none" + stroke if every path in this run shares them.
                if all(p.get("fill") == "none" for p in merged[j:k_end]):
                    g_attrs["fill"] = "none"
                    strokes = {p.get("stroke") for p in merged[j:k_end]}
                    if len(strokes) == 1 and None not in strokes:
                        g_attrs["stroke"] = next(iter(strokes))
                lines.append(_render_tag("g", g_attrs, self_closing=False))
                for p in merged[j:k_end]:
                    p_sub = {k: v for k, v in p.items() if k not in g_attrs}
                    lines.append(_render_tag("path", p_sub, self_closing=True))
                lines.append("</g>")
            else:
                for p in merged[j:k_end]:
                    lines.append(_render_tag("path", p, self_closing=True))
            j = k_end

    return "\n".join(lines)


def _extract_frame_content(root: ET.Element) -> Tuple[Optional[Tuple[str, str, str, str]], List[ET.Element]]:
    """Return (clip_rect_xywh_or_None, drawing_elements) from a single MathDraw SVG frame."""
    clip_rect: Optional[Tuple[str, str, str, str]] = None
    elems: List[ET.Element] = []
    for child in root:
        tag = _strip_ns(child.tag)
        if tag == "rect" and child.attrib.get("fill", "").lower() in ("#ffffff", "#fff"):
            continue
        if tag == "defs":
            for dch in child:
                if _strip_ns(dch.tag) == "clipPath":
                    for r in dch:
                        if _strip_ns(r.tag) == "rect":
                            clip_rect = (
                                _fmt_num(float(r.attrib.get("x", "0")), 1),
                                _fmt_num(float(r.attrib.get("y", "0")), 1),
                                _fmt_num(float(r.attrib.get("width", "0")), 1),
                                _fmt_num(float(r.attrib.get("height", "0")), 1),
                            )
            continue
        if tag == "g" and "clip-path" in child.attrib:
            elems.extend(list(child))
        else:
            elems.append(child)
    return clip_rect, elems


def pack_frames_to_smil_svg(
    frame_paths: Sequence[Path],
    out_path: Path,
    fps: float,
    decimals: int = 1,
    ping_pong: bool = False,
    end_hold: int = 1,
) -> Path:
    """Pack a sequence of single-frame SVGs into one compact pure-vector SMIL SVG."""
    if not frame_paths:
        raise ValueError("frame_paths must not be empty")

    roots = [ET.parse(p).getroot() for p in frame_paths]
    return _pack_frame_roots(roots, out_path, fps=fps, decimals=decimals, ping_pong=ping_pong, end_hold=end_hold)


def compact_smil_svg(
    src_path: Path,
    out_path: Path,
    fps: Optional[float] = None,
    decimals: int = 1,
) -> Path:
    """Repack and compact an existing multi-frame SMIL SVG (such as dodecahedron-unfolding)."""
    root = ET.parse(src_path).getroot()
    frame_groups = [ch for ch in root if _strip_ns(ch.tag) == "g" and ch.attrib.get("id", "").startswith("frame_")]
    if not frame_groups:
        raise ValueError(f"No frame_* groups found in {src_path}")

    # Infer fps from the first <animate dur="..."> if not supplied.
    if fps is None:
        dur_s = None
        for ch in frame_groups[0]:
            if _strip_ns(ch.tag) == "animate" and "dur" in ch.attrib:
                dur_s = float(ch.attrib["dur"].rstrip("s"))
                break
        fps = len(frame_groups) / dur_s if dur_s and dur_s > 0 else 20.0

    # Strip <animate> from each frame group and wrap into synthetic root elements.
    synth_roots: List[ET.Element] = []
    for fg in frame_groups:
        sroot = ET.Element(f"{{{SVG_NS}}}svg", dict(root.attrib))
        for ch in fg:
            if _strip_ns(ch.tag) == "animate":
                continue
            sroot.append(ch)
        synth_roots.append(sroot)

    return _pack_frame_roots(synth_roots, out_path, fps=fps, decimals=decimals, ping_pong=False, end_hold=0)


def _pack_frame_roots(
    roots: Sequence[ET.Element],
    out_path: Path,
    fps: float,
    decimals: int,
    ping_pong: bool,
    end_hold: int,
) -> Path:
    first = roots[0]
    vb_nums = [_fmt_num(float(x), 1) for x in _NUM_RE.findall(first.attrib.get("viewBox", "0 0 268 268"))]
    vb_w = vb_nums[2] if len(vb_nums) >= 4 else "268"
    vb_h = vb_nums[3] if len(vb_nums) >= 4 else "268"
    view_box = " ".join(vb_nums[:4]) if len(vb_nums) >= 4 else "0 0 268 268"

    n = len(roots)
    if ping_pong and n >= 2:
        schedule = (
            [0] * max(1, end_hold)
            + list(range(1, n - 1))
            + [n - 1] * max(1, end_hold)
            + list(range(n - 2, 0, -1))
        )
    else:
        schedule = list(range(n))

    dur_str = _fmt_num(len(schedule) / fps, 2)
    clip_rect: Optional[Tuple[str, str, str, str]] = None
    frame_bodies: List[str] = []
    for k, r in enumerate(roots):
        cr, elems = _extract_frame_content(r)
        if clip_rect is None and cr is not None:
            clip_rect = cr
        _prefix_ids(elems, f"f{k:02d}_")
        frame_bodies.append(_serialize_elements(elems, decimals))

    out_lines: List[str] = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{vb_w}pt" height="{vb_h}pt" viewBox="{view_box}">'
    ]
    if clip_rect is not None:
        cx, cy, cw, ch = clip_rect
        out_lines.append(f'<defs><clipPath id="vp"><rect x="{cx}" y="{cy}" width="{cw}" height="{ch}"/></clipPath></defs>')
    out_lines.append(f'<rect width="{vb_w}" height="{vb_h}" fill="#fff"/>')
    if clip_rect is not None:
        out_lines.append('<g clip-path="url(#vp)">')

    for k, body in enumerate(frame_bodies):
        vals = ";".join("inline" if s == k else "none" for s in schedule)
        disp = "" if k == 0 else ' display="none"'
        out_lines.append(
            f'<g id="f{k:02d}"{disp}>'
            f'<animate attributeName="display" values="{vals}" dur="{dur_str}s" calcMode="discrete" repeatCount="indefinite"/>'
        )
        if body:
            out_lines.append(body)
        out_lines.append("</g>")

    if clip_rect is not None:
        out_lines.append("</g>")
    out_lines.append("</svg>")

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("\n".join(out_lines) + "\n", encoding="utf-8")
    return out_path
