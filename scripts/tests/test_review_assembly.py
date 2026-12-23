"""Offline regression checks for the qpdf review assembly."""
import base64
import contextlib
import io
import json
from pathlib import Path
import shutil
import subprocess
from types import SimpleNamespace
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import sys
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from assemble_review import merge
from lib.animations import selected
from lib.review_pdf import ReviewDocument
from lib.review_sources import GROUPS, entries


class SourceTests(unittest.TestCase):
    def test_animation_selection_and_full_profile(self):
        args = SimpleNamespace(filter="mug")
        rust, = selected(args, True)
        haskell, = selected(args, False)
        self.assertEqual((rust.name, haskell.name), ("rust-mug", "haskell-mug"))
        self.assertEqual(rust.full[:2], (1200, 60))
        self.assertEqual(haskell.full[:2], (1200, 60))
        self.assertEqual(haskell.full_args, ("full",))
        self.assertEqual({job.name for job in selected(SimpleNamespace(filter="Anim.hs"), False)},
                         {"sphere-eversion", "genus-morph"})

    def test_cached_sources_exclude_books_and_order_animation_stages(self):
        args = SimpleNamespace(run=False, filter="", strict=True, stress_dir=None,
                               full=False, figure=None, animations="sample", formula="off")
        with TemporaryDirectory() as tmp, patch("lib.review_sources.REVIEW", Path(tmp)):
            folder = Path(tmp)
            old = folder / "earlier.pdf"
            old.write_bytes(b"old")
            old.with_suffix(".index.tsv").touch()
            source = folder / "one.pdf"
            source.write_bytes(b"input")
            keyframes = folder / "animations/sample/sphere-eversion"
            keyframes.mkdir(parents=True)
            for stage in ("s5", "s35", "s2", "s375"):
                (keyframes / f"frame_{stage}.pdf").write_bytes(b"input")
            result = entries(args, {"demo", "animation"}, folder / "book.pdf")
            self.assertEqual(result[0], (GROUPS["demo"], source))
            self.assertEqual([p.stem for _, p in result[1:]],
                             ["frame_s2", "frame_s35", "frame_s375", "frame_s5"])
            with self.assertRaisesRegex(ValueError, "overwrite a source"):
                entries(args, {"demo"}, source)


def fixture(path, rotation=0, annot=False):
    page = {"/Type": "/Page", "/Parent": "2 0 R", "/Rotate": rotation,
            "/CropBox": [20, 40, 120, 90], "/Contents": "4 0 R", "/Resources": {}}
    if annot:
        page["/Annots"] = ["5 0 R"]
    objects = {
        "trailer": {"value": {"/Root": "1 0 R", "/Size": 6}},
        "obj:1 0 R": {"value": {"/Type": "/Catalog", "/Pages": "2 0 R"}},
        "obj:2 0 R": {"value": {"/Type": "/Pages", "/Count": 1, "/Kids": ["3 0 R"],
                                "/MediaBox": [10, 20, 150, 200]}},
        "obj:3 0 R": {"value": page},
        "obj:4 0 R": {"stream": {"dict": {}, "data": base64.b64encode(b"20 40 50 25 re f\n").decode()}},
        "obj:5 0 R": {"value": {"/Type": "/Annot", "/Subtype": "/Text", "/Rect": [20, 40, 50, 50]}},
    }
    data = {"qpdf": [{"jsonversion": 2, "pdfversion": "1.5"}, objects]}
    spec = path.with_suffix(".json")
    spec.write_text(json.dumps(data))
    subprocess.run(["qpdf", "--json-input", spec, path], check=True)


@unittest.skipUnless(shutil.which("qpdf"), "needs qpdf JSON v2")
class ReviewTests(unittest.TestCase):
    def setUp(self):
        work = TemporaryDirectory()
        self.addCleanup(work.cleanup)
        folder = Path(work.name)
        self.first, self.second = folder / "样例.pdf", folder / "second.pdf"
        self.book = folder / "自定义.pdf"
        fixture(self.first)
        fixture(self.second, 90)
        self.output = contextlib.redirect_stdout(io.StringIO())

    def test_multipage_bookmarks_crop_and_rotation(self):
        pair = self.first.with_name("pair.pdf")
        subprocess.run(["qpdf", "--empty", "--pages", self.first, self.second, "--", pair], check=True)
        with self.output:
            merge([("A", pair), ("A", self.first), ("B", self.second)], self.book, 200, "qpdf")
        doc = ReviewDocument(self.book)
        boxes = [doc.get(page["object"])["/CropBox"] for page in doc.pages]
        self.assertEqual(boxes, [[0, 0, 200, 100], [0, 0, 200, 400]] * 2)
        tree = json.loads(subprocess.check_output(["qpdf", "--json", "--json-key=outlines", self.book]))["outlines"]
        self.assertEqual([(node["title"], node["destpageposfrom1"]) for node in tree], [("A", 1), ("B", 4)])
        self.assertEqual([(c["title"], c["destpageposfrom1"]) for n in tree for c in n["kids"]],
                         [("pair", 1), ("样例", 3), ("second", 4)])
        self.assertIn("3\t1\tA", self.book.with_suffix(".index.tsv").read_text())
        if shutil.which("pdftoppm"):
            self.check_pixels()

    def check_pixels(self):
        for n, path in enumerate((self.first, self.second), 1):
            cmd = ["pdftoppm", "-cropbox", "-singlefile"]
            source = subprocess.check_output([*cmd, "-r", str(144*n), path])
            dest = subprocess.check_output([*cmd, "-r", "72", "-f", str(n), self.book])
            self.assertEqual(source, dest)

    def test_preserve_output_on_failure(self):
        fixture(self.first, annot=True)
        self.book.write_bytes(b"previous")
        with self.assertRaisesRegex(ValueError, "annotations"):
            merge([("A", self.first)], self.book, 600, "qpdf")
        self.assertEqual(self.book.read_bytes(), b"previous")
        with self.output:
            merge([("A", self.first)], self.book, None, "qpdf")
        doc = ReviewDocument(self.book)
        self.assertEqual(doc.get(doc.pages[0]["object"])["/CropBox"], [20, 40, 120, 90])


if __name__ == "__main__":
    unittest.main()
