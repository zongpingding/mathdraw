"""Rebuild the small OFL test fonts from the exact sources in assets/text/fonts.json."""
from hashlib import sha256
from pathlib import Path
import json
import sys

import fontTools
from fontTools import subset
from fontTools.ttLib import TTFont, TTCollection

OUT = Path("assets/text")
LATIN = " AVToB8Oficeflqax0123456789é\u0301\u0308\ufb03\U00010780"
SOURCES = [
    ("Latin", "noto/NotoSans-Regular.ttf", LATIN, 0),
    ("Bold", "noto/NotoSans-Bold.ttf", LATIN, 0),
    ("Arabic", "noto/NotoSansArabic-Regular.ttf", " السلام عليكم مرحبا بالعالم", 0),
    ("Han", "noto-cjk/NotoSansCJK-Regular.ttc", " 中文数学绘图汉字测试AV", 2),
    ("Width", "public/junicodevf/JunicodeVF-Roman.ttf", LATIN, 0),
    ("Variable", "Adwaita/AdwaitaSans-Regular.ttf", LATIN, 0),
]


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def reduce_font(path, face, name, chars):
    font = TTFont(path, fontNumber=face, recalcTimestamp=False)
    table = font["name"]
    assert "Open Font License" in table.getDebugName(13)
    source = dict(sha256=digest(path), face=face, version=table.getDebugName(5),
                  copyright=table.getDebugName(0), license=table.getDebugName(13))
    options = subset.Options()
    options.layout_features = ["*"]
    options.name_IDs = ["*"]
    options.notdef_outline = True
    options.hinting = False
    cutter = subset.Subsetter(options=options)
    cutter.populate(text=chars)
    cutter.subset(font)
    family = "MathDrawAudit" + name
    for record in table.names:
        if record.nameID in (1, 3, 4, 6, 16, 21, 25):
            record.string = family.encode(record.getEncoding())
    if "CFF " in font:
        cff = font["CFF "].cff
        cff.fontNames[0] = family
        top = cff.topDictIndex[0]
        top.FullName = top.FamilyName = family
        for i, fd in enumerate(top.FDArray):
            fd.FontName = family + str(i)
    return font, source


def build(root, tex_root):
    assert fontTools.__version__ == "4.69.1"
    files, sources = {}, {}
    faces = []
    for name, relative, chars, face in SOURCES:
        font, sources[relative] = reduce_font((tex_root if name=="Width" else root) / relative, face, name, chars)
        if name in ("Latin", "Bold"):
            faces.append(font)
        if name != "Bold":
            path = OUT / (name + (".otf" if "CFF " in font else ".ttf"))
            font.save(path)
            files[path.name] = digest(path)
    collection = TTCollection()
    collection.fonts = faces
    collection.save(OUT / "Faces.ttc")
    files["Faces.ttc"] = digest(OUT / "Faces.ttc")
    manifest = OUT / "fonts.json"
    data = dict(fonttools=fontTools.__version__, sources=sources, outputs=files)
    if manifest.exists():
        assert data == json.loads(manifest.read_text()), "font manifest differs"
    else:
        manifest.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    build(Path(sys.argv[1]) if len(sys.argv) > 1 else Path("/usr/share/fonts"),
          Path(sys.argv[2]) if len(sys.argv)>2 else Path("/usr/share/texmf-dist/fonts/truetype"))
