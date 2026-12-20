"""Inspect MathDraw PDF resources and executed operators with qpdf JSON v2."""
import argparse
import base64
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess


TOKEN = re.compile(rb"%[^\r\n]*|<<|>>|<[^>]*>|/[^\s()<>\[\]{}%/]*|[^\s()<>\[\]{}%/]+|\S")
REFERENCE = re.compile(r"[0-9]+ [0-9]+ R")


def literal_end(data, start):
    depth = 1
    i = start + 1
    while i < len(data):
        c = data[i]
        i += 1
        if c == 92:
            i += 1
        elif c == 40:
            depth += 1
        elif c == 41:
            depth -= 1
            if not depth:
                return i
    raise ValueError("unterminated PDF string")


def tokens(data):
    pos = 0
    while (match := TOKEN.search(data, pos)):
        token = match.group()
        pos = match.end()
        if token == b"(":
            pos = literal_end(data, match.start())
            token = data[match.start():pos]
        if not token.startswith(b"%"):
            yield token


def operators(data):
    args, sequence = [], []
    for word in tokens(data):
        if word in (b"[", b"<<"):
            sequence.append(b"]" if word == b"[" else b">>")
        elif word in (b"]", b">>"):
            if not sequence or sequence.pop() != word:
                raise ValueError("unbalanced PDF operand")
        if sequence or word[:1] in b"/[(<]>+-.0123456789" or word in (b"true", b"false", b"null"):
            args.append(word)
            continue
        if word == b"BI":
            raise ValueError("inline images unsupported by the MathDraw checker")
        yield word.decode("ascii"), args
        args = []
    if args or sequence:
        raise ValueError("unfinished PDF content")


ESCAPES = {ord(k):ord(v) for k,v in zip("nrtbf", "\n\r\t\b\f")}


def pdf_bytes(token):
    if token.startswith(b"<"):
        digits = b"".join(token[1:-1].split())
        return bytes.fromhex((digits + (b"0" if len(digits)%2 else b"")).decode("ascii"))
    if not (token.startswith(b"(") and token.endswith(b")")):
        raise ValueError("expected PDF string")
    data = token[1:-1]
    result = bytearray()
    pos = 0
    while pos < len(data):
        value = data[pos]
        pos += 1
        if value != 92:
            result.append(value)
            continue
        octal = re.match(rb"[0-7]{1,3}", data[pos:])
        if octal:
            pos += len(octal[0])
            result.append(int(octal[0],8) & 255)
        elif data[pos] in (10,13):
            pos += 2 if data[pos:pos+2] == b"\r\n" else 1
        else:
            result.append(ESCAPES.get(data[pos],data[pos]))
            pos += 1
    return bytes(result)


def unicode_map(data):
    if b"beginbfrange" in data:
        raise ValueError("expected MathDraw bfchar CMap")
    mapping = {}
    for block in re.findall(rb"beginbfchar(.*?)endbfchar",data,re.S):
        for code, seq in re.findall(rb"<([0-9a-fA-F]{4})>\s*<([0-9a-fA-F]+)>",block):
            cid = int(code,16)
            if cid in mapping:
                raise ValueError("duplicate code in ToUnicode")
            mapping[cid] = bytes.fromhex(seq.decode()).decode("utf-16-be")
    return mapping


def show_bytes(args):
    return b"".join(pdf_bytes(arg) for arg in args if arg.startswith((b"(",b"<")))


class Document:
    def __init__(self, path):
        subprocess.run(["qpdf", "--check", path], check=True, stdout=subprocess.PIPE)
        command = ["qpdf", "--json=2", "--json-stream-data=inline", "--decode-level=generalized",
                   "--json-key=pages", "--json-key=qpdf", path]
        pdf = json.loads(subprocess.check_output(command))
        self.pages = pdf["pages"]
        self.objects = pdf["qpdf"][1]
        self.counts = Counter()
        self.forms = Counter()
        self.fonts = {}
        self.shows = []
        self.resources = {}
        self.logical = []
        self.mappings = {}

    def resolve(self, value):
        if isinstance(value, str) and REFERENCE.fullmatch(value):
            obj = self.objects["obj:" + value]
            return obj["value"] if "value" in obj else obj["stream"]["dict"]
        return value

    def stream(self, ref):
        stream = self.objects["obj:" + ref]["stream"]
        if "/Filter" in stream["dict"]:
            raise ValueError(f"{ref} has undecoded filters")
        return base64.b64decode(stream["data"], validate=True)

    def page_resources(self, ref):
        visited = set()
        while ref not in visited:
            visited.add(ref)
            node = self.resolve(ref)
            if "/Resources" in node:
                return self.resolve(node["/Resources"])
            if "/Parent" not in node:
                return {}
            ref = node["/Parent"]
        raise ValueError("cyclic PDF page tree")

    def describe_font(self, ref):
        font = self.resolve(ref)
        info = {"name": font.get("/BaseFont"), "type": font["/Subtype"], "unicode": font.get("/ToUnicode")}
        if info["unicode"]:
            info["unicode_bytes"] = len(self.stream(info["unicode"]))
        child = font
        if "/DescendantFonts" in font:
            child = self.resolve(self.resolve(font["/DescendantFonts"])[0])
            info.update(descendant=child["/Subtype"], widths=self.resolve(child.get("/W")),
                        cid_to_gid=child.get("/CIDToGIDMap"), encoding=font["/Encoding"])
        desc = self.resolve(child.get("/FontDescriptor", {}))
        for key in ("/FontFile", "/FontFile2", "/FontFile3"):
            if key in desc:
                data = self.stream(desc[key])
                info.update(file=desc[key], kind=key, bytes=len(data), sha256=sha256(data).hexdigest())
        return info

    def lookup(self, stack, resources, kind, name):
        name = name.decode("ascii")
        table = self.resolve(resources.get(kind, {}))
        if name not in table:
            raise ValueError(f"{stack[-1]} cannot resolve {kind} {name}")
        ref = table[name]
        self.resources.setdefault(stack[-1], {}).setdefault(kind, {})[name] = ref
        return ref

    def draw_object(self, stack, ref):
        obj = self.resolve(ref)
        if obj["/Subtype"] == "/Image":
            return
        if obj["/Subtype"] != "/Form" or ref in stack or len(stack) > 64:
            raise ValueError(f"unsupported or recursive XObject {ref}")
        self.forms[ref] += 1
        self.walk(stack + [ref], self.resolve(obj.get("/Resources", {})), self.stream(ref))

    def walk(self, stack, resources, content):
        fonts, inside, marked = [None], False, []
        for op, args in operators(content):
            self.counts[op] += 1
            if op in ("BDC","BMC"):
                actual = b"/ActualText" in args
                if actual:
                    raw = pdf_bytes(args[args.index(b"/ActualText")+1])
                    self.logical.append(raw.decode("utf-16" if raw.startswith(bytes([254,255])) else "ascii"))
                marked.append(actual)
            elif op == "EMC":
                marked.pop()
            elif op == "q":
                fonts.append(fonts[-1])
            elif op == "Q":
                if len(fonts) == 1:
                    raise ValueError("unmatched Q")
                fonts.pop()
            elif op in ("BT", "ET"):
                if inside == (op == "BT"):
                    raise ValueError(f"unbalanced {op}")
                inside = op == "BT"
            elif op == "Tf":
                ref = self.lookup(stack, resources, "/Font", args[0])
                if ref not in self.fonts:
                    self.fonts[ref] = self.describe_font(ref)
                fonts[-1] = ref
            elif op in ("Tj", "TJ", "'", '"'):
                if not inside or fonts[-1] is None:
                    raise ValueError("text outside BT/ET or missing Tf")
                codes = self.decode_codes(fonts[-1],args,any(marked)) if self.verify_mathdraw else None
                self.shows.append(dict(codes=codes,scope=stack[-1], font=fonts[-1], op=op,
                                       operands=[s.decode("latin-1") for s in args]))
            elif op == "Do":
                self.draw_object(stack, self.lookup(stack, resources, "/XObject", args[0]))
            elif op in ("gs", "sh"):
                self.lookup(stack, resources, "/ExtGState" if op == "gs" else "/Shading", args[0])
        if len(fonts) != 1 or inside or marked:
            raise ValueError(f"unbalanced state in {stack[-1]}")

    def decode_codes(self, ref, args, overridden):
        info = self.fonts[ref]
        assert info["encoding"] == "/Identity-H" and info["type"] == "/Type0"
        assert info["kind"] in ("/FontFile2","/FontFile3")
        cff = info["kind"] == "/FontFile3"
        assert info["descendant"] == ("/CIDFontType0" if cff else "/CIDFontType2")
        assert info["cid_to_gid"] == (None if cff else "/Identity")
        if ref not in self.mappings:
            self.mappings[ref] = unicode_map(self.stream(info["unicode"])) if info["unicode"] else {}
        lo,widths = info["widths"]
        data = show_bytes(args)
        assert data and len(data)%2 == 0
        codes = [int.from_bytes(data[n:n+2],"big") for n in range(0,len(data),2)]
        for code in codes:
            assert lo <= code < lo+len(widths) and widths[code-lo] >= 0
            if not overridden:
                self.logical.append(self.mappings[ref].get(code))
        return codes

    def inspect(self, verify_mathdraw=False):
        self.verify_mathdraw = verify_mathdraw
        self.logical.clear()
        self.mappings.clear()
        self.counts.clear()
        self.forms.clear()
        self.shows.clear()
        self.resources.clear()
        self.fonts.clear()
        for page in self.pages:
            ref = page["object"]
            data = b"\n".join(self.stream(c) for c in page["contents"])
            self.walk([ref], self.page_resources(ref), data)
        return dict(pages=len(self.pages), forms=self.forms, operators=self.counts,
                    fonts=self.fonts, resources=self.resources, text=self.shows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pdf", type=Path)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    result = json.dumps(Document(args.pdf).inspect(), indent=2, sort_keys=True)
    if args.out:
        args.out.write_text(result + "\n", encoding="utf-8")
    else:
        print(result)
