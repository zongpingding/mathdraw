"""One trusted inline formula, rtex 0.0.5 JSON lines. Never return a stale page."""
import contextlib
from hashlib import sha256
import json
import os
from pathlib import Path
import queue
import shutil
import signal
import subprocess as sp
import tempfile
import threading
import time

from fontTools.ttLib import TTFont

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
OUT = ROOT / "target/text-audit/positioned"
FORMULA = r"\frac{x_i^2}{\sqrt{1+x}}"
MATH = "STIXTwoMath-Regular.otf"
TEXT = "STIXTwoText-Regular.otf"
HASHES = {
    MATH: "95bc2729e41faf93b0bcae9e96c4dc4da45855067fd0581e621e30734fe8d90b",
    TEXT: "df7466d8cd44a4e376d14f28af7aff5e25d77f475aa2164988360db07db96966",
}
ENGINE = "a32de25533e121ee66439dfc281d96ce98747989df1a89ae7615cf73cc4934f2"


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def environment():
    cache = OUT / "project/cache"
    cache.mkdir(parents=True, exist_ok=True)
    return dict(os.environ, TEXMFCACHE=str(cache), TEXMFVAR=str(cache), TEXMFOUTPUT=str(cache))


def setup():
    engine = Path(shutil.which("rtex") or "rtex").resolve()
    if digest(engine) != ENGINE:
        raise ValueError("unverified rtex executable")
    directory = Path(sp.check_output(["kpsewhich", MATH], text=True).strip()).resolve().parent
    fonts = {}
    for name, checksum in HASHES.items():
        path = directory / name
        with TTFont(path) as face:
            os2 = face["OS/2"]
            if digest(path) != checksum or os2.fsType != 0 or ("MATH" in face) != (name == MATH):
                raise ValueError(f"unverified STIX instance {name}")
            fonts[name] = dict(path=str(path), sha256=checksum, version=face["name"].getDebugName(5),
                               fsType=os2.fsType, os2=os2.version, glyphs=len(face.getGlyphOrder()))
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "stix.json").write_text(json.dumps(dict(engine=ENGINE, fonts=fonts), indent=2)+"\n")
    return (HERE / "reference.tex").read_text().replace("@FONTDIR@", str(directory))


def compile_tex(project, name, source):
    project.mkdir(parents=True, exist_ok=True)
    (project / (name+".tex")).write_text(source)
    with (project / (name+".stdout")).open("wb") as log:
        sp.run(["lualatex", "-interaction=nonstopmode", "-halt-on-error", "-no-shell-escape",
                "-recorder", name+".tex"], cwd=project, env=environment(), stdout=log,
               stderr=sp.STDOUT, timeout=90, check=True)
    return project / (name+".pdf")


def read_events(stream, mailbox, raw):
    try:
        for line in stream:
            raw.write(line)
            raw.flush()
            mailbox.put(json.loads(line))
    finally:
        mailbox.put(None)


@contextlib.contextmanager
def process(src, name):
    with tempfile.TemporaryDirectory(dir=OUT) as folder, \
            (OUT / (name+".jsonl")).open("wb") as raw, (OUT / (name+".stderr")).open("wb") as log:
        project = Path(folder)
        (project / "main.tex").write_bytes(src)
        child = sp.Popen(["rtex", "serve", "--project", project], env=environment(),
                         stdin=sp.PIPE, stdout=sp.PIPE, stderr=log, start_new_session=True)
        mailbox = queue.Queue()
        thread = threading.Thread(target=read_events, args=(child.stdout, mailbox, raw), daemon=True)
        thread.start()
        try:
            yield Session(child, mailbox, src)
        finally:
            with contextlib.suppress(BrokenPipeError):
                child.stdin.close()
            try:
                child.wait(timeout=8)
                thread.join(2)
            except sp.TimeoutExpired:
                os.killpg(child.pid, signal.SIGKILL)
                child.wait()
            if thread.is_alive():
                with contextlib.suppress(ProcessLookupError):
                    os.killpg(child.pid, signal.SIGKILL)
                thread.join(3)
            child.stdout.close()


class Inexact(ValueError):
    """A fresh, converged layout cannot be represented exactly."""


class Session:
    def __init__(self, child, mailbox, source):
        self.child = child
        self.mailbox = mailbox
        self.source = source
        self.pages = {}
        self.paragraphs = {}
        self.revision = 1
        self.events = []
        self.final = None

    def send(self, cmd, **fields):
        self.child.stdin.write((json.dumps(dict(cmd=cmd, **fields))+"\n").encode())
        self.child.stdin.flush()

    def wait(self, predicate, seconds=30):
        end = time.monotonic()+seconds
        while True:
            try:
                event = self.mailbox.get(timeout=max(0, end-time.monotonic()))
            except queue.Empty:
                raise TimeoutError(f"no matching event for revision {self.revision}") from None
            if event is None:
                raise RuntimeError("rtex exited")
            if event.get("reply") == "error":
                raise ValueError(event["message"])
            self.events.append(event.get("event", event.get("reply")))
            if event.get("versions", {}).get("source_revision", self.revision) != self.revision:
                continue
            if event.get("event") == "LayoutUpdate":
                self.layout(event)
            if event.get("event") == "ParagraphUpdate":
                self.paragraph(event)
            if predicate(event):
                return event

    def layout(self, e):
        self.pages = {k:v for k,v in self.pages.items() if k <= e["pages_total"]}
        for page in e["pages_changed"]:
            self.pages[page["page"]] = page
            fallback = page.get("pdf_fallback")
            if isinstance(fallback,str) and Path(fallback).is_file():
                shutil.copyfile(fallback, OUT / f"upstream-{self.child.pid}-{self.revision}.pdf")
        if e["compile"]["state"] != "Ok":
            raise ValueError(f'compile failure {e["compile"]}')
        if e["convergence"]["state"] != "Converged":
            return
        if e["pages_total"] != 1 or not self.pages.get(1, {}).get("exact"):
            raise Inexact("expected one exact page")
        self.final = self.pages[1]["dl"]

    def paragraph(self, e):
        key = e["par_id"]
        if e["status"] == "removed":
            self.paragraphs.pop(key, None)
        elif e["status"] == "ok" and not e["context_stale"] and not e["pagination_stale"]:
            self.paragraphs[key] = e["dl"]
        else:
            self.paragraphs.pop(key, None)

    def converge(self, request=True):
        if request:
            self.send("request_layout")
        self.wait(lambda e: self.final is not None)
        return self.final

    def edit(self, source):
        if self.source == source:
            return dict(routed="cache", source_revision=self.revision)
        before, after = self.source.decode(), source.decode()
        start = len(os.path.commonprefix([before, after]))
        tail = len(os.path.commonprefix([before[start:][::-1], after[start:][::-1]]))
        end = len(before)-tail
        self.send("edit", path="main.tex", start=len(before[:start].encode()),
                  end=len(before[:end].encode()), text=after[start:len(after)-tail])
        self.final = None
        self.paragraphs.clear()
        self.revision += 1
        result = self.wait(lambda e:e.get("reply") == "edit")["result"]
        if self.revision != result["source_revision"]:
            raise ValueError("revision mismatch")
        self.source = source
        for key in result["outcome"]["removed"]:
            self.paragraphs.pop(key, None)
        return result

    def preview(self, result):
        update = self.wait(lambda e:e.get("event") == "ParagraphUpdate" and e.get("edit_id")==result["edit_id"])
        if update["par_id"] not in self.paragraphs:
            raise Inexact(f"unusable preview: {update['status']} {update.get('reasons')}")
        return self.paragraphs[update["par_id"]], update["timing"]
