"""Measure pure-vector MDVA v1.1 streams. Run from the repository root."""
import collections
import json
from pathlib import Path
import struct
import subprocess
import sys
import zlib
import numpy as np
import zstandard

OUT = Path("target/mdva-size")
CLI = Path("target/release/mathdraw")


def stream(path):
    data = path.read_bytes()
    tables, index, count, magic = struct.unpack_from("<QQI4s", data, len(data)-24)
    assert magic == b"AVDM" and data[:4] == b"MDVA"
    assert struct.unpack_from("<H", data, 6)[0] == 1
    if struct.unpack_from("<I", data, 8)[0] & ~1:
        raise ValueError("Historical study requires independent frames and explicit polylines")
    return data, tables, index, list(struct.iter_unpack("<QII", data[index:-24]))[:count]


def retime(path, name):
    """Reindex even frames of a 1200-frame loop, copying compressed payloads verbatim."""
    data, tables, index, blocks = stream(path)
    assert len(blocks) == 1200 and struct.unpack_from("<II",data,20) == (60,1)
    out = bytearray(data[:40])
    offsets = bytearray()
    for i, (offset, size, raw) in enumerate(blocks[::2]):
        offsets.extend(struct.pack("<QII", len(out), size, raw))
        out.extend(struct.pack("<I",i))
        out.extend(data[offset+4:offset+8+size])
    start = len(out)
    out.extend(data[tables:index])
    end = len(out)
    out.extend(offsets)
    out.extend(struct.pack("<QQI4s", start, end, 600, b"AVDM"))
    result = OUT / (name+".mdva")
    result.write_bytes(out)
    subprocess.run([CLI,"wrap-html",result,result.with_suffix(".html"),"--title","Deformation"],check=True)
    return result


def parts(raw):
    # Collect byte planes without reordering the triangles within a batch.
    groups = collections.defaultdict(bytearray)
    pos = 4
    for _ in range(struct.unpack_from("<I",raw)[0]):
        start = pos
        code = raw[pos]
        pos += 1
        key = "paths"
        if code in (16,17):
            n = struct.unpack_from("<H", raw,pos)[0]
            pos += 2
            groups["positions"].extend(raw[pos:pos+8*n])
            pos += 8*n
            t = struct.unpack_from("<I", raw,pos)[0]
            pos += 4
            groups["indices"].extend(raw[pos:pos+6*t])
            pos += 6*t
            start, key = pos, "colours"
            pos += 4*(n if code==17 else t)
        elif code in (1,32,33):
            pos += {1:1,32:5,33:6}[code]
            pos += 4 + struct.unpack_from("<I",raw,pos)[0]
            pos += 4 + 8*struct.unpack_from("<I",raw,pos)[0]
            if code==33:
                key = "strokes"
        elif code==34:
            key = "lines"
            count = struct.unpack_from("<I",raw,pos+6)[0]
            pos += 10
            pts = np.frombuffer(raw,dtype="<u2",count=count,offset=pos)
            pos += 2*count + 8*int(pts.sum())
        elif code==3:
            pos += 1
        else:
            assert code in (2,4)
        groups[key].extend(raw[start:pos])
    assert pos == len(raw)
    return groups


def measure(path):
    data, tables, index, blocks = stream(path)
    assert len(blocks)==600
    assert struct.unpack_from("<II",data,20)==(60,1)
    html = path.with_suffix(".html").stat().st_size
    overhead = html-4*((len(data)+2)//3)
    sizes = collections.Counter()
    fields = collections.Counter()
    equal = collections.Counter()
    previous = {}
    compressor = zstandard.ZstdCompressor(level=6)
    for start in range(0,600,30):
        group = bytearray()
        differences = bytearray()
        last = b""
        for i in range(start,start+30):
            offset, size, raw_size = blocks[i]
            raw = zlib.decompress(data[offset+8:offset+8+size],-15)
            assert len(raw)==raw_size
            assert struct.unpack_from("<II",data,offset)==(i,zlib.crc32(raw))
            sizes["deflate"] += size
            sizes["zstd"] += len(compressor.compress(raw))
            sizes["raw"] += len(raw)
            group.extend(raw)
            if len(last)==len(raw):
                differences.extend(np.subtract(np.frombuffer(raw,'u1'),np.frombuffer(last,'u1')).tobytes())
            else:
                differences.extend(raw)
            last = raw
            current = parts(raw)
            for key,value in current.items():
                equal[key] += int(value == previous.get(key))
            previous = current
            if i % 30 == 0:
                sizes["zlib9_sample"] += len(zlib.compress(raw,9,wbits=-15))
                sizes["deflate_sample"] += size
                for key,value in current.items():
                    fields[key] += len(zlib.compress(value,6,wbits=-15))
        sizes["group30"] += len(compressor.compress(group))
        sizes["diff30"] += len(compressor.compress(differences))
    return dict(file=path.name,mdva=len(data),html=html,shell=overhead,
                metadata=len(data)-sizes["deflate"],sizes=sizes,
                field_sample=fields,identical_previous=equal)


if __name__ == '__main__':
    for arg in sys.argv[1:]:
        path = Path(arg)
        if len(stream(path)[-1])==1200:
            path = retime(path, "hs600" if path.stem=="full" else "rust600")
        print(json.dumps(measure(path)),flush=True)
