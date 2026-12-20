"""Recreate the independent shaping oracle without using Rust."""
from pathlib import Path
from subprocess import check_output, run
from hashlib import sha256
from tempfile import TemporaryDirectory
from fontTools.ttLib import TTFont
import json

ROOT = Path("assets/text")
BUNDLED = Path("crates/mathdraw-core/assets/LiberationSans-Regular.ttf")


def cases():
    for text in ("AV", "To", "AVATAR"):
        for kern in (0, 1):
            yield make(BUNDLED, text, feature=f"kern={kern}")
    for text in ("ffi", "office"):
        for liga in (0, 1):
            yield make(ROOT / "Latin.ttf", text, feature=f"liga={liga}")
    for text in ("ﬃ", "q\u0301", "\U00010780", "é"):
        yield make(ROOT / "Latin.ttf", text)
    yield make(ROOT / "Arabic.ttf", "سلام", direction="rtl", script="Arab", language="ar")
    yield make(ROOT / "Han.otf", "中文", script="Hani", language="zh")
    for face in (0, 1):
        yield make(ROOT / "Faces.ttc", "AV", face=face)
    for w in (100, 400, 650, 900):
        yield make(ROOT / "Variable.ttf", "AV", axis=f"wght={w}")


def make(font, text, face=0, axis="", direction="ltr", script="Latn", language="en", feature=""):
    return dict(font=str(font), face=face, axis=axis, direction=direction, script=script,
                language=language, feature=feature, text=text)


def capture(binary, case):
    lines = check_output([binary, *map(str, case.values())], text=True).splitlines()
    version, upem = lines[0].split()
    items = [list(map(int, line.split())) for line in lines[1:]]
    return dict(**case, sha256=sha256(Path(case["font"]).read_bytes()).hexdigest(),
                harfbuzz=version, upem=int(upem), items=items,
                advance_pt=12 * sum(item[2] for item in items) / int(upem))


def validate(rows):
    assert [r["advance_pt"] for r in rows[:4]] == [16.0078125, 15.1171875, 14.00390625, 12.673828125]
    assert [len(r["items"]) for r in rows[6:10]] == [3, 1, 6, 4]
    assert rows[7]["items"][0][0] == rows[10]["items"][0][0]
    mark = rows[11]["items"][1]
    assert mark[1] == mark[2] == 0 and any(mark[4:])
    assert rows[16]["advance_pt"] != rows[17]["advance_pt"]
    assert len({r["advance_pt"] for r in rows[18:]}) == 4
    latin = TTFont(ROOT / "Latin.ttf")
    assert latin["glyf"][latin.getBestCmap()[ord("é")]].isComposite()
    arabic = TTFont(ROOT / "Arabic.ttf")
    raw = [arabic.getGlyphID(arabic.getBestCmap()[ord(c)]) for c in "سلام"]
    assert [i[0] for i in rows[14]["items"]] != raw[::-1]
    assert "CFF " in TTFont(ROOT / "Han.otf")


def main():
    with TemporaryDirectory() as temp:
        binary = Path(temp) / "oracle"
        flags = check_output(["pkg-config", "--cflags", "--libs", "harfbuzz"], text=True).split()
        run(["cc", "-Wall", "-Werror", "scripts/text_audit/reference.c", "-o", binary, *flags], check=True)
        results = [capture(binary, case) for case in cases()]
    for row in results:
        print(row["text"], row["advance_pt"], row["items"])
    validate(results)
    (ROOT / "golden.json").write_text(json.dumps(results, ensure_ascii=False, indent=2) + "\n")


if __name__ == "__main__":
    main()
