"""Audit the actual independent mug frames. No large derived assets are written."""
import base64
from collections import Counter
import hashlib
import json
from pathlib import Path
from struct import unpack_from
import zlib


OUT = Path("target/mdva-mug-study")
PAGE = Path("review/mdva-p0/mug-1200.html")
RUST = Path("review/mug-to-torus/mug.mdva")
ARCHIVE = RUST.with_suffix(".html")
if not ARCHIVE.exists():
    ARCHIVE = OUT / "original.html"
if not RUST.exists():
    RUST = Path("target/mdva-p0/other/review/mug-to-torus/mug.mdva")
BEFORE = Path("target/mdva-p0/base/review/mug-haskell/full.mdva")
AFTER = Path("target/mdva-p0/final-long/review/mug-haskell/full.mdva")
if not PAGE.exists():
    PAGE = AFTER.with_suffix(".html")


def identity(path, mdva):
    """Validate the embedded base64 payload in aligned chunks against the on-disk MDVA."""
    tag = b'<script id="mdva-data" type="application/x-mdva-base64">'
    with path.open('rb') as html, mdva.open("rb") as data:
        pos = html.read(8192).index(tag) + len(tag)
        html.seek(pos)
        while raw := data.read(3 * 65536):
            assert html.read(4 * ((len(raw) + 2) // 3)) == base64.b64encode(raw)
        length = html.tell() - pos
        tail = html.read()
    assert tail.startswith(b"</script>")
    player = tail.split(b"<script>")[1].split(b"</script>")[0].strip()
    with path.open("rb") as source:
        sha = hashlib.file_digest(source, "sha256").hexdigest()
    return dict(html=str(path), bytes=path.stat().st_size, sha256=sha, base64=length,
                fixed=path.stat().st_size-length, js=hashlib.sha256(player).hexdigest())


def path_cmds(data, offset, kind, stats):
    nc, = unpack_from("<I", data, offset)
    np, = unpack_from("<I", data, offset+nc+4)
    stats[kind+"_commands"] += nc
    stats[kind+"_moves"] += data.count(0, offset+4, offset+nc+4)
    stats[kind+"_points"] += np
    return kind, offset + nc + 8 + np*8


def triangle(data, i, kind, stats):
    n, = unpack_from("<H", data, i)
    stats["vertices"] += n
    if kind == 0x12:
        t, = unpack_from("<I", data, i+2)
        offset = i + 6 + 8*n + 6*t
        mask = data[offset:offset+(t+7)//8]
        gradient = int.from_bytes(mask, "little").bit_count()
        colours = (t + 2*gradient)*4
        stats["mixed_gradient_faces"] += gradient
        stats["mixed_faces"] += t
        end = offset+len(mask)+colours
    else:
        t, = unpack_from("<I", data, i+2+8*n)
        colours = 4*(n if kind == 0x11 else t)
        end = i + 6 + 8*n + 6*t + colours
    stats["faces"] += t
    stats["colour_bytes"] += colours
    stats["index_bytes"] += 6*t
    stats["vertex_position_bytes"] += 8*n
    return "surface", end


def line(data, i, kind, stats):
    n, = unpack_from("<I", data, i+6)
    points = sum(unpack_from("<" + str(n) + "H", data, i+10))
    i += 10 + 2*n
    stats["line_paths"] += n
    stats["line_points"] += points
    if kind == 0x22:
        return "line", i+points*8
    if kind in (0x24,0x25):
        distinct, = unpack_from("<H", data, i)
        i += 2 + 8*distinct
    return "line", i+points*2


def op(data, i, stats):
    code = data[i]
    stats[hex(code)] += 1
    i += 1
    if code in (1,0x20,0x21):
        kind, offset = {1:("clip",1),0x20:("fill",5),0x21:("stroke",6)}[code]
        return path_cmds(data, i+offset, kind, stats)
    if code in (2,3,4):
        return "other", i+int(code == 3)
    if code in (0x10,0x11,0x12):
        return triangle(data,i,code,stats)
    if code in (0x22,0x24,0x25,0x26):
        return line(data,i,code,stats)
    raise ValueError(f"Unexpected opcode {code:#x} at {i-1}")


def ranges(raw, stats):
    count, = unpack_from("<I", raw)
    spans = []
    i = 4
    sheets = 0
    for _ in range(count):
        previous = stats["faces"]
        label, end = op(raw,i,stats)
        if label == "surface":
            label = ("back", "front")[sheets]
            stats[label+"_faces"] += stats["faces"] - previous
            sheets += 1
        stats[label+"_raw"] += end-i
        if spans and spans[-1][0] == label:
            spans[-1][1] = end
        else:
            spans.append([label,end])
        i = end
    assert i == len(raw) and sheets in (0,2)
    stats["op_count"] += count
    return spans


def charge(comp, raw, spans, stats):
    """Approximate compressed split by bytes consumed at each output boundary.

    Each frame shares a DEFLATE dictionary and bitstream. Assign block headers and the
    frame op count to the first range. These are inclusive costs, not deletion savings.
    """
    decoder = zlib.decompressobj(-15)
    src, start = comp, 0
    for label, end in spans:
        part = decoder.decompress(src, end-start)
        assert part == raw[start:end]
        rest = decoder.unconsumed_tail
        stats[label+"_compressed"] += len(src)-len(rest)
        src, start = rest, end
    assert not decoder.decompress(src) and decoder.eof
    stats[spans[-1][0]+"_compressed"] += len(src)


def audit(path, htmls):
    data = path.read_bytes()
    toc, count, marker = unpack_from("<QI4s", data, len(data)-16)
    assert count == 1200 and marker == b"AVDM"
    stats = Counter()
    anchor = None
    for n in range(count):
        offset, size, length = unpack_from("<QII", data, toc+n*16)
        idx, crc = unpack_from("<II", data, offset)
        assert idx == n, "Unexpected delta frame"
        comp = data[offset+8:offset+8+size]
        raw = zlib.decompress(comp,-15)
        assert length == len(raw) and zlib.crc32(raw) == crc
        if n % 15 == 0:
            anchor = length
        elif length == anchor:
            stats["equal_anchor_length"] += 1
        charge(comp,raw,ranges(raw,stats),stats)
        stats["payload"] += size
        stats["raw"] += length
    assert sum(v for k,v in stats.items() if k.endswith("_compressed")) == stats["payload"]
    assert sum(v for k,v in stats.items() if k.endswith("_raw"))+4*count == stats["raw"]
    return dict(mdva=str(path),sha256=hashlib.sha256(data).hexdigest(),bytes=len(data),
                html=[identity(h,path) for h in htmls],frames=count,totals=stats)


def main():
    OUT.mkdir(exist_ok=True, parents=True)
    rust_current = Path("target/mdva-p0/other/review/mug-to-torus/mug.html")
    variants = [PAGE, OUT / "native.html", OUT / "stream.html"]
    results = {
        "rust":audit(RUST,[ARCHIVE,rust_current]),
        "haskell":audit(AFTER,variants),
        "before":audit(BEFORE,[OUT / "haskell-before.html"])
    }
    assert results["rust"]["html"][1]["js"] == results["haskell"]["html"][0]["js"]
    assert results["before"]["html"][0]["js"] == results["haskell"]["html"][0]["js"]
    (OUT / "wire.json").write_text(json.dumps(results,indent=2)+"\n")
    for name, result in results.items():
        print(name, result["totals"])


if __name__ == "__main__":
    main()
