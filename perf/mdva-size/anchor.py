"""Isolated HTML experiment for equal-length frame payloads only."""
from base64 import b64encode
import struct
import zlib
from pathlib import Path
import numpy as np
from study import stream, OUT

SOURCE = OUT / "review/mdva-shading/comparison.mdva"
DEST = Path("review/mdva-size")
GROUP = 15


def pack():
    data, tables, index, blocks = stream(SOURCE)
    assert len(blocks) == 600 and len({n for _, _, n in blocks}) == 1
    result = bytearray(data[:40])
    # Private magic keeps experimental payloads out of production readers.
    result[:4] = b"XS15"
    offsets = bytearray()
    for i, (start, size, length) in enumerate(blocks):
        raw = zlib.decompress(data[start+8:start+8+size],-15)
        assert struct.unpack_from("<II", data,start) == (i,zlib.crc32(raw))
        current = np.frombuffer(raw,"u1")
        if i % GROUP == 0:
            anchor = current
            payload = raw
        else:
            payload = (current-anchor).tobytes()
        packed = zlib.compress(payload,6,wbits=-15)
        offsets.extend(struct.pack("<QII",len(result),len(packed),length))
        result.extend(data[start:start+8])
        result.extend(packed)
    new_tables = len(result)
    result.extend(data[tables:index])
    new_index = len(result)
    result.extend(offsets)
    result.extend(struct.pack("<QQI4s",new_tables,new_index,len(blocks),b"AVDM"))
    return result


def player(html):
    # Only the copy embedded in the proof of concept gets this reader.
    replacements = [
        ('async decodeFrame(frameIdx) {', '''async decodeFrame(frameIdx) {
      const raw = await this.readPayload(frameIdx);
      return this._parseFrameOps(frameIdx, raw);
    }

    async readPayload(frameIdx) {'''),
        ('const crcActual = crc32Ieee(rawPayload);', '''const base = frameIdx - frameIdx % 15;
      if (base !== frameIdx) {
        if (this.anchorIndex !== base) {
          const key = await this.readPayload(base);
          this.anchorBytes = key;
          this.anchorIndex = base;
        }
        if (this.anchorBytes.length !== rawPayload.length) throw new Error("Size mismatch");
        for (let j = 0; j < rawPayload.length; j++) rawPayload[j] += this.anchorBytes[j];
      }
      const crcActual = crc32Ieee(rawPayload);'''),
        ('return this._parseFrameOps(frameIdx, rawPayload);','return rawPayload;'),
        ('tagString(this.bytes, 0) !== "MDVA"', 'tagString(this.bytes, 0) !== "XS15"'),
        ('MDVA v1.1 •','Experimental XS15 •')]
    for key,value in replacements:
        assert html.count(key)==1, key
        html=html.replace(key,value)
    return html


if __name__ == "__main__":
    DEST.mkdir(parents=True,exist_ok=True)
    html=SOURCE.with_suffix(".html").read_text()
    data=pack()
    original=b64encode(SOURCE.read_bytes()).decode()
    assert html.count(original)==1
    (DEST/"baseline.html").write_text(html)
    (DEST/"anchor.html").write_text(player(html.replace(original,b64encode(data).decode())))
    print("Experimental bytes:",len(data),"HTML:",(DEST/"anchor.html").stat().st_size)
