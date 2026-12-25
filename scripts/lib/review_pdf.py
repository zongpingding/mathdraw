"""Normalize visible PDF page widths and add bookmarks using qpdf JSON v2."""

import base64
import json
import math
import subprocess
from itertools import groupby
from pathlib import Path


def pdf_number(value):
    return f"{value:.12f}".rstrip("0").rstrip(".") or "0"


class ReviewDocument:
    def __init__(self, path):
        doc = json.loads(subprocess.check_output([
            "qpdf", "--json=2", "--json-key=pages", "--json-key=qpdf", "--json-stream-data=none", path,
        ]))
        self.pages = doc["pages"]
        meta, self.objects = doc["qpdf"]
        self.last_id = meta["maxobjectid"]
        self.updates = {}

    def get(self, ref):
        return self.objects["obj:" + ref]["value"] if isinstance(ref, str) else ref

    def put(self, value, ref=None):
        if ref is None:
            self.last_id += 1
            ref = f"{self.last_id} 0 R"
        self.updates["obj:" + ref] = {"value": value}
        return ref

    def stream(self, text):
        ref = self.put(None)
        data = base64.b64encode(text.encode("ascii")).decode("ascii")
        self.updates["obj:" + ref] = {"stream": {"dict": {}, "data": data}}
        return ref

    def inherited(self, page, key):
        node = page
        while key not in node:
            if "/Parent" not in node:
                return None
            node = self.get(node["/Parent"])
        return self.get(node[key])

    def normalize(self, width):
        suffix = self.stream("\nQ\n")
        for info in self.pages:
            ref = info["object"]
            page = self.get(ref).copy()
            media = list(map(self.get, self.inherited(page, "/MediaBox")))
            crop = list(map(self.get, self.inherited(page, "/CropBox") or media))
            x, y = max(media[0], crop[0]), max(media[1], crop[1])
            w, h = min(media[2], crop[2]) - x, min(media[3], crop[3]) - y
            if min(w, h) <= 0 or self.inherited(page, "/Rotate") not in (None, 0):
                raise ValueError(f"Invalid or unflattened page {info['pageposfrom1']}")
            scale = width / w
            self.page_annotations(page, x, y, scale)
            matrix = " ".join(map(pdf_number, [scale, 0, 0, scale, -scale*x, -scale*y]))
            prefix = self.stream(f"q\n{matrix} cm\n")
            page["/Contents"] = [prefix, *info["contents"], suffix]
            page["/MediaBox"] = page["/CropBox"] = [0, 0, width, width * h / w]
            for key in ("/UserUnit", "/TrimBox", "/ArtBox", "/BleedBox"):
                page.pop(key, None)
            self.put(page, ref)

    def page_annotations(self, page, x, y, scale):
        if "/Annots" not in page:
            return
        visible = []
        for ref in self.get(page["/Annots"]) or []:
            annot = self.get(ref)
            # A hidden /Screen can still carry page-open actions for a player
            # that is no longer present on the static review page.
            if annot.get("/Subtype") == "/Screen" and annot.get("/F", 0) & 2:
                continue
            self.scale_annotation(ref, x, y, scale)
            visible.append(ref)
        page["/Annots"] = visible

    def scale_annotation(self, ref, x, y, scale):
        # animate.sty uses widget rectangles. Their appearance streams stay in
        # the original local coordinate system and are fitted to the new Rect.
        annot = self.get(ref)
        if annot.get("/Subtype") not in ("/Widget", "/Link") or not isinstance(ref, str):
            raise ValueError("Unsupported annotations require --original-width to keep their positions")
        updated = annot.copy()
        for key in ("/Rect", "/QuadPoints"):
            if key in annot:
                coords = self.get(annot[key])
                updated[key] = [(self.get(v) - (x if i % 2 == 0 else y)) * scale for i, v in enumerate(coords)]
        self.put(updated, ref)

    def bookmarks(self, rows):
        def link(parent, children):
            refs = [ref for ref, _ in children]
            for i, (_, child) in enumerate(children):
                child["/Parent"] = parent
                if i:
                    child["/Prev"] = refs[i-1]
                if i+1 < len(children):
                    child["/Next"] = refs[i+1]
            return {"/First": refs[0], "/Last": refs[-1], "/Count": len(children)}

        def item(title, start):
            return {"/Title": "u:" + title, "/Dest": [self.pages[start-1]["object"], "/FitH", None]}

        root = {"/Type": "/Outlines"}
        root_id = self.put(root)
        groups = []
        total_kids = 0
        for name, batch in groupby(rows, key=lambda row: row[2]):
            group = list(batch)
            parent = item(name, group[0][0])
            dedup = []
            for start, _, _, _, bookmark in group:
                if not dedup or dedup[-1][0] != bookmark:
                    dedup.append((bookmark, start))
            children = [item(bm, start) for bm, start in dedup]
            total_kids += len(children)
            ref = self.put(parent)
            parent.update(link(ref, [(self.put(c), c) for c in children]))
            groups.append((ref, parent))
        root.update(link(root_id, groups))
        root["/Count"] += total_kids
        catalog = self.objects["trailer"]["value"]["/Root"]
        self.put({**self.get(catalog), "/Outlines": root_id, "/PageMode": "/UseOutlines"}, catalog)


def prepare_review(source: Path, dest: Path, rows, width):
    flat = source
    if width is not None:
        flat = dest.with_name("flat.pdf")
        subprocess.run(["qpdf", source, "--flatten-rotation", flat], check=True)
    doc = ReviewDocument(flat)
    if len(doc.pages) != sum(row[1] for row in rows):
        raise ValueError("Merged page count differs from input total")
    if width is not None:
        doc.normalize(width)
    doc.bookmarks(rows)
    patch = dest.with_name("pages.json")
    patch.write_text(json.dumps({"qpdf": [{"jsonversion": 2}, doc.updates]}, allow_nan=False))
    subprocess.run(["qpdf", flat, f"--update-from-json={patch}", "--deterministic-id", dest], check=True)
    subprocess.run(["qpdf", "--check", dest], check=True)
    outlines = json.loads(subprocess.check_output(["qpdf", "--json=2", "--json-key=outlines", dest]))["outlines"]
    targets = [(g["title"], c["title"], c["destpageposfrom1"]) for g in outlines for c in g["kids"]]
    expected = []
    for name, batch in groupby(rows, key=lambda row: row[2]):
        last_bm = None
        for start, _, group, _, bookmark in batch:
            if bookmark != last_bm:
                expected.append((group, bookmark, start))
                last_bm = bookmark
    if targets != expected:
        raise ValueError("Review bookmarks do not match source pages")
    if width is not None:
        result = ReviewDocument(dest)
        for info in result.pages:
            page = result.get(info["object"])
            if not math.isclose(page["/MediaBox"][2], width, abs_tol=0.00001):
                raise ValueError(f"Width mismatch on page {info['pageposfrom1']}")
