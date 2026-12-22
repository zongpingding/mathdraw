// MathDraw Vector Animation (MDVA v1.1) Independent JS Decoder & Minimal Canvas2D Player.
// Zero external dependencies. Supports both Browser (Canvas2D + DecompressionStream) and Node.js
// (for automated wire-contract verification tests).

(function (globalScope) {
  "use strict";

  const MDVA_HEADER_BYTES = 40;
  const MDVA_FOOTER_BYTES = 24;
  const MDVA_FRAME_BLOCK_HEADER_BYTES = 8;
  const MDVA_FRAME_INDEX_ENTRY_BYTES = 16;
  const MDVA_CHUNK_HEADER_BYTES = 16;

  const FLAG_COMPRESSED_DEFLATE_RAW = 1 << 0;
  const CHUNK_FLAG_REQUIRED = 1 << 0;
  const STYLE_FLAG_HAIRLINE = 1 << 0;

  const OP_PUSH_CLIP = 0x01;
  const OP_POP_CLIP = 0x02;
  const OP_PUSH_GROUP = 0x03;
  const OP_POP_GROUP = 0x04;
  const CAP_GOURAUD = 1;
  const CAP_FRAME_DELTA = 2;
  const CAP_INDEXED_LINES = 4;
  const CAP_MIXED = 8;
  const OP_TRI_BATCH_MIXED = 0x12;
  const CAP_REGION = 16;
  const OP_REGION = 0x13;
  const CAP_LOCAL_LINES=32, CAP_SHARED_LINES=64;
  const OP_LOCAL_LINES=0x24, OP_SHARED_LINES=0x25, OP_REUSE_LINES=0x26;
  const SUPPORTED_CAPS = CAP_LOCAL_LINES | CAP_SHARED_LINES | CAP_REGION | CAP_MIXED | CAP_GOURAUD | CAP_FRAME_DELTA | CAP_INDEXED_LINES;
  const FRAME_DELTA_BIT = 0x80000000;
  const ANCHOR_INTERVAL = 15;
  const OP_TRI_BATCH_GOURAUD = 0x11;
  const OP_TRI_BATCH_FLAT = 0x10;
  const OP_PATH_FILL = 0x20;
  const OP_PATH_STROKE = 0x21;
  const OP_POLYLINE_BATCH = 0x22;
  const OP_INDEXED_LINES = 0x23;
  const OP_DRAW_RASTER = 0x30;

  const DEFAULT_LIMITS = {
    maxFrameRawBytes: 64 * 1024 * 1024,
    maxStackDepth: 64,
    maxRasterPixels: 16777216,
    maxStyles: 65535,
    maxRasters: 4096,
    maxDashLen: 32,
    maxFpsDen: 10000,
  };

  // Precompute IEEE 802.3 CRC-32 table
  const CRC_TABLE = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) {
      c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
    }
    CRC_TABLE[n] = c >>> 0;
  }

  function crc32Ieee(bytes) {
    let crc = 0xffffffff;
    for (let i = 0; i < bytes.length; i++) {
      crc = CRC_TABLE[(crc ^ bytes[i]) & 0xff] ^ (crc >>> 8);
    }
    return (~crc) >>> 0;
  }

  function zigzagDecodeU32(v) {
    return ((v >>> 1) ^ -(v & 1)) | 0;
  }

  function zigzagDecodeU16(v) {
    const s = ((v >>> 1) ^ -(v & 1)) & 0xffff;
    return s >= 0x8000 ? s - 0x10000 : s;
  }

  function u64ToSafeNumber(dv, offset, label) {
    const v = dv.getBigUint64(offset, true);
    if (v > BigInt(Number.MAX_SAFE_INTEGER)) {
      throw new Error(`${label} exceeds Number.MAX_SAFE_INTEGER`);
    }
    return Number(v);
  }

  function rgbaCss(r, g, b, a) {
    if (a === 255) return `rgb(${r},${g},${b})`;
    return `rgba(${r},${g},${b},${(a / 255).toFixed(4)})`;
  }

  function tagString(bytes, offset) {
    return String.fromCharCode(
      bytes[offset],
      bytes[offset + 1],
      bytes[offset + 2],
      bytes[offset + 3]
    );
  }

  class ByteCursor {
    constructor(bytes, start = 0, end = bytes.length) {
      this.bytes = bytes;
      this.dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      this.pos = start;
      this.end = end;
    }
    remaining() {
      return this.end - this.pos;
    }
    ensure(n) {
      if (n < 0 || this.pos + n > this.end) {
        throw new Error(`Unexpected EOF: need ${n} bytes at ${this.pos} (end=${this.end})`);
      }
    }
    readU8() {
      this.ensure(1);
      return this.bytes[this.pos++];
    }
    readU16() {
      this.ensure(2);
      const v = this.dv.getUint16(this.pos, true);
      this.pos += 2;
      return v;
    }
    readU32() {
      this.ensure(4);
      const v = this.dv.getUint32(this.pos, true);
      this.pos += 4;
      return v;
    }
    readU64Number(label) {
      this.ensure(8);
      const v = u64ToSafeNumber(this.dv, this.pos, label);
      this.pos += 8;
      return v;
    }
    readF32() {
      this.ensure(4);
      const v = this.dv.getFloat32(this.pos, true);
      this.pos += 4;
      if (!Number.isFinite(v)) {
        throw new Error(`Non-finite f32 value: ${v}`);
      }
      return v;
    }
    readBytes(n) {
      this.ensure(n);
      const out = this.bytes.subarray(this.pos, this.pos + n);
      this.pos += n;
      return out;
    }
    readF32Planes(count) {
      this.ensure(count * 4);
      const out = new Float32Array(count);
      const scratch = new ArrayBuffer(4);
      const sb = new Uint8Array(scratch);
      const sf = new Float32Array(scratch);
      const base = this.pos;
      const b = this.bytes;
      for (let i = 0; i < count; i++) {
        sb[0] = b[base + i];
        sb[1] = b[base + count + i];
        sb[2] = b[base + 2 * count + i];
        sb[3] = b[base + 3 * count + i];
        const v = sf[0];
        if (!Number.isFinite(v)) {
          throw new Error(`Non-finite f32 plane coordinate: ${v}`);
        }
        out[i] = v;
      }
      this.pos += count * 4;
      return out;
    }
    readU32Planes(count) {
      this.ensure(count * 4);
      const out = new Uint32Array(count);
      const base = this.pos;
      const b = this.bytes;
      for (let i = 0; i < count; i++) {
        out[i] =
          (b[base + i] |
            (b[base + count + i] << 8) |
            (b[base + 2 * count + i] << 16) |
            (b[base + 3 * count + i] << 24)) >>>
          0;
      }
      this.pos += count * 4;
      return out;
    }
    readU16Planes(count) {
      this.ensure(count * 2);
      const out = new Uint16Array(count);
      const base = this.pos;
      const b = this.bytes;
      for (let i = 0; i < count; i++) {
        out[i] = b[base + i] | (b[base + count + i] << 8);
      }
      this.pos += count * 2;
      return out;
    }
  }

  // Pure-JS RFC 1951 raw DEFLATE fallback (zero dependencies, works in sandboxed iframes & file://).
  const LEN_BASE = new Uint16Array([
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31,
    35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258
  ]);
  const LEN_EXTRA = new Uint8Array([
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2,
    3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0
  ]);
  const DIST_BASE = new Uint16Array([
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193,
    257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577
  ]);
  const DIST_EXTRA = new Uint8Array([
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6,
    7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13
  ]);
  const CL_ORDER = new Uint8Array([16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15]);

  function buildHuff(lengths, numSyms) {
    const counts = new Uint16Array(16);
    let maxBits = 0;
    for (let i = 0; i < numSyms; i++) {
      const l = lengths[i];
      if (l > 0) {
        counts[l]++;
        if (l > maxBits) maxBits = l;
      }
    }
    if (maxBits === 0) return { table: new Int32Array(1), maxBits: 0 };
    const nextCode = new Uint16Array(16);
    let code = 0;
    for (let bits = 1; bits <= maxBits; bits++) {
      code = (code + counts[bits - 1]) << 1;
      nextCode[bits] = code;
    }
    const tableSize = 1 << maxBits;
    const table = new Int32Array(tableSize);
    table.fill(-1);
    for (let sym = 0; sym < numSyms; sym++) {
      const len = lengths[sym];
      if (len === 0) continue;
      let c = nextCode[len]++;
      // Reverse `len` bits for LSB-first DEFLATE bit stream
      let rev = 0;
      for (let b = 0; b < len; b++) {
        rev = (rev << 1) | (c & 1);
        c >>>= 1;
      }
      const entry = (sym << 5) | len;
      const step = 1 << len;
      for (let idx = rev; idx < tableSize; idx += step) {
        table[idx] = entry;
      }
    }
    return { table, maxBits };
  }

  const FIXED_LIT = (() => {
    const lens = new Uint8Array(288);
    lens.fill(8, 0, 144);
    lens.fill(9, 144, 256);
    lens.fill(7, 256, 280);
    lens.fill(8, 280, 288);
    return buildHuff(lens, 288);
  })();
  const FIXED_DIST = (() => {
    const lens = new Uint8Array(32);
    lens.fill(5);
    return buildHuff(lens, 32);
  })();

  function inflateRawPureJs(src, expectedRawLen, maxRawBytes) {
    if (expectedRawLen > maxRawBytes) {
      throw new Error(`raw_len ${expectedRawLen} exceeds maxFrameRawBytes ${maxRawBytes}`);
    }
    const out = new Uint8Array(expectedRawLen);
    let outPos = 0;
    let bytePos = 0;
    let bitBuf = 0;
    let bitCnt = 0;

    function needBits(n) {
      while (bitCnt < n) {
        if (bytePos >= src.length) throw new Error("Unexpected EOF in DEFLATE stream");
        bitBuf |= src[bytePos++] << bitCnt;
        bitCnt += 8;
      }
    }
    function readBits(n) {
      if (n === 0) return 0;
      needBits(n);
      const v = bitBuf & ((1 << n) - 1);
      bitBuf >>>= n;
      bitCnt -= n;
      return v;
    }
    function decodeSym(huff) {
      if (huff.maxBits === 0) throw new Error("Empty Huffman tree");
      while (bitCnt < huff.maxBits && bytePos < src.length) {
        bitBuf |= src[bytePos++] << bitCnt;
        bitCnt += 8;
      }
      const entry = huff.table[bitBuf & ((1 << huff.maxBits) - 1)];
      if (entry < 0) throw new Error("Invalid Huffman code in DEFLATE stream");
      const len = entry & 31;
      if (len > bitCnt) throw new Error("Unexpected EOF decoding Huffman symbol");
      bitBuf >>>= len;
      bitCnt -= len;
      return entry >>> 5;
    }

    let bfinal = 0;
    while (!bfinal) {
      bfinal = readBits(1);
      const btype = readBits(2);
      if (btype === 0) {
        // Align to byte boundary
        const skip = bitCnt & 7;
        bitBuf >>>= skip;
        bitCnt -= skip;
        while (bitCnt >= 8) {
          bytePos--;
          bitCnt -= 8;
        }
        bitBuf = 0;
        bitCnt = 0;
        if (bytePos + 4 > src.length) throw new Error("Truncated stored DEFLATE block");
        const len = src[bytePos] | (src[bytePos + 1] << 8);
        const nlen = src[bytePos + 2] | (src[bytePos + 3] << 8);
        bytePos += 4;
        if ((len ^ 0xffff) !== nlen) throw new Error("Invalid stored DEFLATE block length check");
        if (bytePos + len > src.length) throw new Error("Truncated stored DEFLATE payload");
        if (outPos + len > expectedRawLen) throw new Error("Decompressed size exceeds expected raw_len");
        out.set(src.subarray(bytePos, bytePos + len), outPos);
        bytePos += len;
        outPos += len;
      } else if (btype === 1 || btype === 2) {
        let litHuff = FIXED_LIT;
        let distHuff = FIXED_DIST;
        if (btype === 2) {
          const hlit = readBits(5) + 257;
          const hdist = readBits(5) + 1;
          const hclen = readBits(4) + 4;
          const clLens = new Uint8Array(19);
          for (let i = 0; i < hclen; i++) clLens[CL_ORDER[i]] = readBits(3);
          const clHuff = buildHuff(clLens, 19);
          const total = hlit + hdist;
          const lengths = new Uint8Array(total);
          let i = 0;
          while (i < total) {
            const sym = decodeSym(clHuff);
            if (sym < 16) {
              lengths[i++] = sym;
            } else if (sym === 16) {
              if (i === 0) throw new Error("Invalid repeat code in DEFLATE header");
              const rep = readBits(2) + 3;
              const prev = lengths[i - 1];
              for (let r = 0; r < rep && i < total; r++) lengths[i++] = prev;
            } else if (sym === 17) {
              const rep = readBits(3) + 3;
              for (let r = 0; r < rep && i < total; r++) lengths[i++] = 0;
            } else if (sym === 18) {
              const rep = readBits(7) + 11;
              for (let r = 0; r < rep && i < total; r++) lengths[i++] = 0;
            } else {
              throw new Error(`Invalid code-length symbol ${sym}`);
            }
          }
          litHuff = buildHuff(lengths.subarray(0, hlit), hlit);
          distHuff = buildHuff(lengths.subarray(hlit, total), hdist);
        }
        while (true) {
          const sym = decodeSym(litHuff);
          if (sym < 256) {
            if (outPos >= expectedRawLen) throw new Error("Decompressed size exceeds expected raw_len");
            out[outPos++] = sym;
          } else if (sym === 256) {
            break;
          } else {
            const li = sym - 257;
            if (li >= LEN_BASE.length) throw new Error(`Invalid DEFLATE length symbol ${sym}`);
            const len = LEN_BASE[li] + readBits(LEN_EXTRA[li]);
            const di = decodeSym(distHuff);
            if (di >= DIST_BASE.length) throw new Error(`Invalid DEFLATE distance symbol ${di}`);
            const dist = DIST_BASE[di] + readBits(DIST_EXTRA[di]);
            if (dist > outPos) throw new Error("Invalid DEFLATE lookback distance");
            if (outPos + len > expectedRawLen) throw new Error("Decompressed size exceeds expected raw_len");
            for (let k = 0; k < len; k++) {
              out[outPos] = out[outPos - dist];
              outPos++;
            }
          }
        }
      } else {
        throw new Error(`Invalid DEFLATE block type ${btype}`);
      }
    }
    if (outPos !== expectedRawLen) {
      throw new Error(`Decompressed size ${outPos} !== expected raw_len ${expectedRawLen}`);
    }
    return out;
  }

  // Probe the format with the actual stream. Some browsers only support zlib-wrapped data.
  let canStreamRaw = typeof DecompressionStream === "function";
  function rawInflater() {
    if (!canStreamRaw) return null;
    try {
      return new DecompressionStream("deflate-raw");
    } catch (_) {
      canStreamRaw = false;
      return null;
    }
  }

  async function feedInflater(writer, input) {
    // Keep backpressure on highly compressible input until the reader checks the output size.
    const chunk = 16 * 1024;
    for (let i = 0; i < input.length; i += chunk) {
      await writer.write(input.subarray(i, i + chunk));
    }
    await writer.close();
  }

  async function readInflated(reader, length) {
    const out = new Uint8Array(length);
    let written = 0;
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      if (value.byteLength > length - written) {
        const error = new Error(`Decompressed frame size exceeds expected ${length}`);
        await reader.cancel(error);
        throw error;
      }
      out.set(value, written);
      written += value.byteLength;
    }
    if (written !== length) throw new Error(`Decompressed size ${written} !== expected raw_len ${length}`);
    return out;
  }

  async function inflateRawBounded(compBytes, expectedRawLen, maxRawBytes) {
    if (expectedRawLen > maxRawBytes) {
      throw new Error(`raw_len ${expectedRawLen} exceeds maxFrameRawBytes ${maxRawBytes}`);
    }
    const ds = rawInflater();
    if (!ds) return inflateRawPureJs(compBytes, expectedRawLen, maxRawBytes);
    // Only an unsupported format permits fallback. Never retry a failed or oversized stream.
    const [out] = await Promise.all([
      readInflated(ds.readable.getReader(), expectedRawLen),
      feedInflater(ds.writable.getWriter(), compBytes),
    ]);
    return out;
  }

  class MdvaDocument {
    constructor(bytes, limits = DEFAULT_LIMITS) {
      this.bytes = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
      this.limits = { ...DEFAULT_LIMITS, ...limits };
      if (this.bytes.byteLength < MDVA_HEADER_BYTES + MDVA_FOOTER_BYTES) {
        throw new Error(`MDVA file too small (${this.bytes.byteLength} bytes)`);
      }

      // 1. Header (40 B)
      const hc = new ByteCursor(this.bytes, 0, MDVA_HEADER_BYTES);
      if (tagString(this.bytes, 0) !== "MDVA") {
        throw new Error("Invalid MDVA header magic");
      }
      hc.pos = 4;
      const version = hc.readU16();
      if (version !== 1) throw new Error(`Unsupported MDVA version ${version}`);
      const flags = hc.readU16();
      if ((flags & ~FLAG_COMPRESSED_DEFLATE_RAW) !== 0) {
        throw new Error(`Unknown MDVA header flags: 0x${flags.toString(16)}`);
      }
      const reqCaps = hc.readU32();
      if ((reqCaps & ~SUPPORTED_CAPS) !== 0) {
        throw new Error(`Unsupported required MDVA capability bits: 0x${reqCaps.toString(16)}`);
      }
      const widthPt = hc.readF32();
      const heightPt = hc.readF32();
      if (widthPt <= 0 || heightPt <= 0) {
        throw new Error(`Invalid canvas size ${widthPt}x${heightPt}`);
      }
      const fpsNum = hc.readU32();
      const fpsDen = hc.readU32();
      if (fpsNum === 0 || fpsDen === 0 || fpsDen > this.limits.maxFpsDen) {
        throw new Error(`Invalid fps ${fpsNum}/${fpsDen}`);
      }
      const coordMode = hc.readU8();
      if (coordMode !== 0 && coordMode !== 1) {
        throw new Error(`Unknown coord_mode ${coordMode}`);
      }
      const playbackMode = hc.readU8();
      if (playbackMode > 2) throw new Error(`Unknown playback_mode ${playbackMode}`);
      const exportPolicy = hc.readU8();
      if (exportPolicy > 1) throw new Error(`Unknown export_policy ${exportPolicy}`);
      const reserved = hc.readU8();
      if (reserved !== 0) throw new Error(`Non-zero header reserved byte ${reserved}`);
      const coordScale = hc.readF32();
      if (coordMode === 1 && coordScale <= 0) {
        throw new Error(`Invalid coord_scale ${coordScale} for I32PlanarDelta`);
      }
      const bgRgba = Array.from(hc.readBytes(4));
      this.header = {
        version,
        flags,
        reqCaps,
        widthPt,
        heightPt,
        fpsNum,
        fpsDen,
        coordMode,
        playbackMode,
        exportPolicy,
        coordScale,
        bgRgba,
      };

      // 2. Footer (last 24 B)
      const footerStart = this.bytes.byteLength - MDVA_FOOTER_BYTES;
      const fc = new ByteCursor(this.bytes, footerStart, this.bytes.byteLength);
      const tablesOffset = fc.readU64Number("tables_offset");
      const indexOffset = fc.readU64Number("index_offset");
      const frameCount = fc.readU32();
      if (tagString(this.bytes, this.bytes.byteLength - 4) !== "AVDM") {
        throw new Error("Invalid MDVA footer magic");
      }
      if (frameCount === 0) throw new Error("frame_count must be >= 1");
      if (tablesOffset < MDVA_HEADER_BYTES || indexOffset < tablesOffset || indexOffset > footerStart) {
        throw new Error("Invalid footer table/index offsets");
      }
      if (indexOffset + frameCount * MDVA_FRAME_INDEX_ENTRY_BYTES !== footerStart) {
        throw new Error("Frame index table size mismatch");
      }
      if ((reqCaps & CAP_FRAME_DELTA) && (frameCount > FRAME_DELTA_BIT || !(flags & FLAG_COMPRESSED_DEFLATE_RAW))) {
        throw new Error("Invalid frame delta stream");
      }
      this.footer = { tablesOffset, indexOffset, frameCount };

      // 3. Tagged Global Chunks
      let styles = null;
      let rasters = null;
      const tc = new ByteCursor(this.bytes, tablesOffset, indexOffset);
      while (tc.remaining() > 0) {
        if (tc.remaining() < MDVA_CHUNK_HEADER_BYTES) {
          throw new Error("Truncated global chunk header");
        }
        const tag = tagString(this.bytes, tc.pos);
        tc.pos += 4;
        const cFlags = tc.readU8();
        tc.pos += 3; // reserved
        const bodyLen = tc.readU64Number("chunk body_len");
        const bodyStart = tc.pos;
        tc.ensure(bodyLen);
        const bodyEnd = bodyStart + bodyLen;
        tc.pos = bodyEnd;
        if (tag === "STYL") {
          if (styles !== null) throw new Error("Duplicate STYL chunk");
          styles = this._parseStyles(new ByteCursor(this.bytes, bodyStart, bodyEnd));
        } else if (tag === "RAST") {
          if (rasters !== null) throw new Error("Duplicate RAST chunk");
          rasters = this._parseRasters(new ByteCursor(this.bytes, bodyStart, bodyEnd));
        } else if ((cFlags & CHUNK_FLAG_REQUIRED) !== 0) {
          throw new Error(`Unknown required global chunk: ${tag}`);
        }
      }
      if (styles === null) throw new Error("Missing required STYL chunk");
      if (rasters === null) throw new Error("Missing required RAST chunk");
      this.styles = styles;
      this.rasters = rasters;

      // 4. Frame Index Table
      const ic = new ByteCursor(this.bytes, indexOffset, footerStart);
      this.index = new Array(frameCount);
      for (let i = 0; i < frameCount; i++) {
        const blockOffset = ic.readU64Number("block_offset");
        const compLen = ic.readU32();
        const rawLen = ic.readU32();
        if (
          blockOffset < MDVA_HEADER_BYTES ||
          blockOffset + MDVA_FRAME_BLOCK_HEADER_BYTES + compLen > tablesOffset
        ) {
          throw new Error(`Invalid frame ${i} block range`);
        }
        if (rawLen > this.limits.maxFrameRawBytes) {
          throw new Error(`Frame ${i} raw_len ${rawLen} exceeds budget`);
        }
        this.index[i] = { blockOffset, compLen, rawLen };
      }
    }

    _parseStyles(c) {
      const count = c.readU32();
      if (count > this.limits.maxStyles) throw new Error(`STYL count ${count} exceeds limit`);
      const out = new Array(count);
      for (let i = 0; i < count; i++) {
        const rgba = Array.from(c.readBytes(4));
        const widthPt = c.readF32();
        const miterLimit = c.readF32();
        if (widthPt < 0 || miterLimit <= 0) throw new Error("Invalid style width/miter");
        const cap = c.readU8();
        const join = c.readU8();
        const flags = c.readU8();
        if (cap > 2 || join > 2 || (flags & ~STYLE_FLAG_HAIRLINE) !== 0) {
          throw new Error("Invalid style cap/join/flags");
        }
        const dashLen = c.readU8();
        if (dashLen > this.limits.maxDashLen) throw new Error(`dash_len ${dashLen} exceeds limit`);
        const dashesPt = new Array(dashLen);
        for (let d = 0; d < dashLen; d++) {
          const v = c.readF32();
          if (v < 0) throw new Error("Negative dash length");
          dashesPt[d] = v;
        }
        out[i] = {
          rgba,
          css: rgbaCss(rgba[0], rgba[1], rgba[2], rgba[3]),
          widthPt,
          miterLimit,
          cap: cap === 0 ? "butt" : cap === 1 ? "round" : "square",
          join: join === 0 ? "miter" : join === 1 ? "round" : "bevel",
          hairline: (flags & STYLE_FLAG_HAIRLINE) !== 0,
          dashesPt,
        };
      }
      if (c.remaining() !== 0) throw new Error("Trailing bytes in STYL chunk");
      return out;
    }

    _parseRasters(c) {
      const count = c.readU32();
      if (count > this.limits.maxRasters) throw new Error(`RAST count ${count} exceeds limit`);
      const out = new Array(count);
      for (let i = 0; i < count; i++) {
        const codec = c.readU8();
        const interp = c.readU8();
        c.readU16(); // reserved
        if (codec !== 0 || interp > 1) throw new Error("Invalid raster codec/interpolate");
        const widthPx = c.readU32();
        const heightPx = c.readU32();
        if (widthPx === 0 || heightPx === 0 || widthPx * heightPx > this.limits.maxRasterPixels) {
          throw new Error(`Raster dimensions ${widthPx}x${heightPx} exceed budget`);
        }
        const dataLen = c.readU32();
        const bytes = c.readBytes(dataLen);
        out[i] = { codec, interpolate: interp === 1, widthPx, heightPx, bytes, bitmap: null };
      }
      if (c.remaining() !== 0) throw new Error("Trailing bytes in RAST chunk");
      return out;
    }

    async decodeFrame(frameIdx) {
      const payload = await this._framePayload(frameIdx);
      return this._parseFrameOps(frameIdx, payload);
    }

    async _framePayload(frameIdx) {
      if (!Number.isInteger(frameIdx) || frameIdx < 0 || frameIdx >= this.footer.frameCount) {
        throw new Error(`frameIdx ${frameIdx} out of range`);
      }
      const entry = this.index[frameIdx];
      const bh = new ByteCursor(
        this.bytes,
        entry.blockOffset,
        entry.blockOffset + MDVA_FRAME_BLOCK_HEADER_BYTES
      );
      const hdrIdx = bh.readU32();
      const crcExpected = bh.readU32();
      const delta = (this.header.reqCaps & CAP_FRAME_DELTA) && hdrIdx >= FRAME_DELTA_BIT;
      const actual = delta ? hdrIdx - FRAME_DELTA_BIT : hdrIdx;
      if (actual !== frameIdx) {
        throw new Error(`FrameBlockHeader frame_idx ${hdrIdx} !== ${frameIdx}`);
      }
      const compStart = entry.blockOffset + MDVA_FRAME_BLOCK_HEADER_BYTES;
      const compSlice = this.bytes.subarray(compStart, compStart + entry.compLen);
      let rawPayload;
      if ((this.header.flags & FLAG_COMPRESSED_DEFLATE_RAW) !== 0) {
        rawPayload = await inflateRawBounded(compSlice, entry.rawLen, this.limits.maxFrameRawBytes);
      } else {
        if (entry.compLen !== entry.rawLen) throw new Error("Uncompressed compLen !== rawLen");
        rawPayload = compSlice;
      }
      if (delta) {
        const base = frameIdx - frameIdx % ANCHOR_INTERVAL;
        if (base === frameIdx || entry.rawLen !== this.index[base].rawLen) {
          throw new Error("Invalid MDVA delta reference");
        }
        // Concurrent seeks can replace the cache while this request is suspended.
        // Await the local promise and keep at most one group head in the cache.
        if (this.anchor?.index !== base) {
          this.anchor = { index: base, payload: this._framePayload(base) };
        }
        const anchor = await this.anchor.payload;
        for (let j = 0; j < rawPayload.length; j++) rawPayload[j] += anchor[j];
      }
      const crcActual = crc32Ieee(rawPayload);
      if (crcActual !== crcExpected) {
        throw new Error(
          `CRC-32 mismatch at frame ${frameIdx}: expected 0x${crcExpected.toString(16)}, got 0x${crcActual.toString(16)}`
        );
      }
      return rawPayload;
    }

    _decodeCoordStreamAbs(c, count) {
      const xs = new Float64Array(count);
      const ys = new Float64Array(count);
      if (this.header.coordMode === 0) {
        const fx = c.readF32Planes(count);
        const fy = c.readF32Planes(count);
        for (let i = 0; i < count; i++) {
          xs[i] = fx[i];
          ys[i] = fy[i];
        }
      } else {
        const inv = 1.0 / this.header.coordScale;
        const dxs = c.readU32Planes(count);
        const dys = c.readU32Planes(count);
        let px = 0;
        let py = 0;
        for (let i = 0; i < count; i++) {
          px += zigzagDecodeU32(dxs[i]);
          py += zigzagDecodeU32(dys[i]);
          xs[i] = px * inv;
          ys[i] = py * inv;
        }
      }
      return { xs, ys };
    }

    _decodeCompactPath(c) {
      const cmdCnt = c.readU32();
      const cmds = c.readBytes(cmdCnt);
      const ptCnt = c.readU32();
      let expectedPts = 0;
      for (let i = 0; i < cmdCnt; i++) {
        const cmd = cmds[i];
        if (cmd === 0 || cmd === 1) expectedPts += 1;
        else if (cmd === 2) expectedPts += 3;
        else if (cmd === 3) expectedPts += 0;
        else throw new Error(`Invalid path cmd ${cmd}`);
      }
      if (expectedPts !== ptCnt) {
        throw new Error(`CompactPath ptCnt ${ptCnt} !== expected ${expectedPts}`);
      }
      const xs = new Float64Array(ptCnt);
      const ys = new Float64Array(ptCnt);
      if (this.header.coordMode === 0) {
        const fx = c.readF32Planes(ptCnt);
        const fy = c.readF32Planes(ptCnt);
        for (let i = 0; i < ptCnt; i++) {
          xs[i] = fx[i];
          ys[i] = fy[i];
        }
      } else {
        const inv = 1.0 / this.header.coordScale;
        const dxs = c.readU32Planes(ptCnt);
        const dys = c.readU32Planes(ptCnt);
        let p = 0;
        let cx = 0, cy = 0, sx = 0, sy = 0;
        for (let i = 0; i < cmdCnt; i++) {
          const cmd = cmds[i];
          if (cmd === 0) {
            cx = zigzagDecodeU32(dxs[p]);
            cy = zigzagDecodeU32(dys[p]);
            sx = cx;
            sy = cy;
            xs[p] = cx * inv;
            ys[p] = cy * inv;
            p += 1;
          } else if (cmd === 1) {
            cx += zigzagDecodeU32(dxs[p]);
            cy += zigzagDecodeU32(dys[p]);
            xs[p] = cx * inv;
            ys[p] = cy * inv;
            p += 1;
          } else if (cmd === 2) {
            const x1 = cx + zigzagDecodeU32(dxs[p]);
            const y1 = cy + zigzagDecodeU32(dys[p]);
            const x2 = cx + zigzagDecodeU32(dxs[p + 1]);
            const y2 = cy + zigzagDecodeU32(dys[p + 1]);
            const x3 = cx + zigzagDecodeU32(dxs[p + 2]);
            const y3 = cy + zigzagDecodeU32(dys[p + 2]);
            cx = x3;
            cy = y3;
            xs[p] = x1 * inv;
            ys[p] = y1 * inv;
            xs[p + 1] = x2 * inv;
            ys[p + 1] = y2 * inv;
            xs[p + 2] = x3 * inv;
            ys[p + 2] = y3 * inv;
            p += 3;
          } else {
            cx = sx;
            cy = sy;
          }
        }
      }
      return { cmds, xs, ys };
    }

    _decodeIndices(c, count, vertexCount) {
      const indices = c.readU16Planes(count);
      let previous = 0;
      for (let k = 0; k < indices.length; k++) {
        previous = (previous + zigzagDecodeU16(indices[k])) & 0xffff;
        if (previous >= vertexCount) throw new Error(`Vertex index ${previous} >= ${vertexCount}`);
        indices[k] = previous;
      }
      return indices;
    }

    _region(c) {
      const fail = () => { throw new Error("Invalid MDVA solid region"); };
      if (!(this.header.reqCaps & CAP_REGION) || this.header.coordMode !== 1) fail();
      const rgba = c.readBytes(4), count = c.readU16();
      if (rgba[3] !== 255 || !count || count > 341) fail();
      const ends = [];
      let n = 0;
      for (let i=0; i<count; i++) {
        const size = c.readU16();
        n += size;
        if (size<3 || n>1024) fail();
        ends.push(n);
      }
      c.ensure(8*n);
      const decode = () => {
        const values = c.readU32Planes(n);
        let sum = 0;
        return Array.from(values, v => {
          sum += zigzagDecodeU32(v);
          if (sum < -1073741824 || sum >= 1073741824) fail();
          return sum;
        });
      };
      const x = decode(), y = decode();
      validateContours(x,y,ends,fail);
      const inv = 1/this.header.coordScale;
      const verts = { xs:Float64Array.from(x,v=>v*inv), ys:Float64Array.from(y,v=>v*inv) };
      return {op:OP_REGION, verts, ends, rgba};
    }

    _mixedTriangles(c) {
      const required = CAP_GOURAUD | CAP_MIXED;
      if ((this.header.reqCaps & required) !== required) throw new Error("Missing mixed triangle capabilities");
      const n = c.readU16(), tCnt = c.readU32();
      if (!n || !tCnt || tCnt * 10 > this.limits.maxFrameRawBytes) throw new Error("Invalid mixed triangle count");
      c.ensure(8*n + 10*tCnt + Math.ceil(tCnt/8));
      const points = this._decodeCoordStreamAbs(c, n);
      const indices = this._decodeIndices(c, 3*tCnt, n);
      const flags = c.readBytes(Math.ceil(tCnt/8));
      if (tCnt % 8 && flags[flags.length-1] >> (tCnt%8)) throw new Error("Invalid mixed triangle padding");
      const mixed = i => (flags[i >> 3] >> (i & 7)) & 1;
      let count = tCnt;
      for (let i = 0; i < tCnt; i++) count += 2 * mixed(i);
      const bytes = c.readBytes(4*count);
      // Most positions have very few colours. Probe a bounded list of one-based
      // vertex IDs, then spill to a map for high-valence or hostile inputs.
      const limit = Math.min(indices.length, 65535);
      const heads = new Uint16Array(n), next = new Uint16Array(limit);
      const positions = new Uint16Array(limit), colours = new Int32Array(limit);
      const spill = new Map();
      let vCnt = 0, cursor = 0;
      for (let k = 0; k < indices.length; k++) {
        const pos = indices[k];
        const rgba = bytes[cursor] | (bytes[cursor+count] << 8) |
          (bytes[cursor+2*count] << 16) | (bytes[cursor+3*count] << 24);
        let id = heads[pos], tried = 0;
        while (id && colours[id-1] !== rgba) {
          id = next[id-1];
          tried++;
        }
        const overflow = tried === 8;
        const key = overflow ? pos * 4294967296 + (rgba >>> 0) : 0;
        if (overflow) id = spill.get(key);
        if (!id) {
          if (vCnt === 65535) throw new Error("Expanded mixed vertex count exceeds u16");
          positions[vCnt] = pos;
          colours[vCnt] = rgba;
          next[vCnt] = heads[pos];
          id = ++vCnt;
          if (overflow) spill.set(key, id);
          else heads[pos] = id;
        }
        indices[k] = id - 1;
        if (k % 3 === 2 || mixed(Math.floor(k/3))) cursor++;
      }
      const xs = new Float64Array(vCnt), ys = new Float64Array(vCnt);
      const colBytes = new Uint8Array(vCnt*4);
      for (let i = 0; i < vCnt; i++) {
        xs[i] = points.xs[positions[i]];
        ys[i] = points.ys[positions[i]];
        for (let ch = 0; ch < 4; ch++) colBytes[ch*vCnt+i] = colours[i] >>> (8*ch);
      }
      return { op: OP_TRI_BATCH_GOURAUD, vCnt, verts: { xs, ys }, tCnt, indices, colBytes };
    }

    _dictionaryLines(c, opcode, tables) {
      const required = opcode===OP_LOCAL_LINES ? CAP_LOCAL_LINES : CAP_SHARED_LINES;
      const fail = () => { throw new Error("Invalid polyline dictionary"); };
      if (!(this.header.reqCaps & required)) fail();
      const styleId=c.readU16(), dashOffsetPt=c.readF32(), count=c.readU32();
      if (styleId>=this.styles.length || !count) fail();
      c.ensure(count*6);
      const counts=new Uint16Array(count);
      let points=0;
      for (let i=0; i<count; i++) {
        const n=c.readU16();
        if (n<2) fail();
        counts[i]=n;
        points+=n;
      }
      tables.points+=points;
      if (tables.points*8>this.limits.maxFrameRawBytes) fail();
      let table=tables.shared;
      if (opcode!==OP_REUSE_LINES) {
        const n=c.readU16();
        if (!n) fail();
        c.ensure(n*8+points*2);
        table=this._decodeCoordStreamAbs(c,n);
        if (opcode===OP_SHARED_LINES) tables.shared=table;
      }
      if (!table) fail();
      const indices=this._decodeIndices(c,points,table.xs.length);
      const xs=new Float64Array(points), ys=new Float64Array(points);
      for (let i=0;i<points;i++) {
        xs[i]=table.xs[indices[i]];
        ys[i]=table.ys[indices[i]];
      }
      return {op:OP_POLYLINE_BATCH,styleId,dashOffsetPt,counts,xs,ys};
    }

    _indexedLines(c, mesh, styleId, dashOffsetPt, count) {
      if (!(this.header.reqCaps & CAP_INDEXED_LINES) || !mesh || !isTriangle(mesh.op)) {
        throw new Error("Indexed lines require CAP_INDEXED_LINES and a preceding triangle batch");
      }
      const indices = this._decodeIndices(c, 2 * count, mesh.vCnt);
      const xs = new Float64Array(indices.length);
      const ys = new Float64Array(indices.length);
      for (let j = 0; j < indices.length; j++) {
        xs[j] = mesh.verts.xs[indices[j]];
        ys[j] = mesh.verts.ys[indices[j]];
      }
      const counts = new Uint16Array(count).fill(2);
      return { op: OP_POLYLINE_BATCH, styleId, dashOffsetPt, counts, xs, ys };
    }

    _parseFrameOps(frameIdx, rawPayload) {
      const c = new ByteCursor(rawPayload, 0, rawPayload.byteLength);
      const opCount = c.readU32();
      c.ensure(opCount);
      const tables={points:0};
      const ops = new Array(opCount);
      const stack = [];
      for (let i = 0; i < opCount; i++) {
        const opcode = c.readU8();
        if (opcode!==OP_REUSE_LINES) tables.shared=null;
        if (opcode===OP_LOCAL_LINES || opcode===OP_SHARED_LINES || opcode===OP_REUSE_LINES) {
          ops[i]=this._dictionaryLines(c,opcode,tables);
        } else if (opcode === OP_PUSH_CLIP) {
          if (stack.length >= this.limits.maxStackDepth) throw new Error("Stack depth exceeded");
          const rule = c.readU8();
          if (rule > 1) throw new Error(`Invalid fill_rule ${rule}`);
          const path = this._decodeCompactPath(c);
          stack.push("clip");
          ops[i] = { op: opcode, rule: rule === 1 ? "evenodd" : "nonzero", path };
        } else if (opcode === OP_POP_CLIP) {
          if (stack.pop() !== "clip") throw new Error("Mismatched POP_CLIP");
          ops[i] = { op: opcode };
        } else if (opcode === OP_PUSH_GROUP) {
          if (stack.length >= this.limits.maxStackDepth) throw new Error("Stack depth exceeded");
          const opacity = c.readU8();
          stack.push("group");
          ops[i] = { op: opcode, opacity };
        } else if (opcode === OP_POP_GROUP) {
          if (stack.pop() !== "group") throw new Error("Mismatched POP_GROUP");
          ops[i] = { op: opcode };
        } else if (opcode === OP_REGION) {
          ops[i] = this._region(c);
        } else if (opcode === OP_TRI_BATCH_MIXED) {
          ops[i] = this._mixedTriangles(c);
        } else if (isTriangle(opcode)) {
          if (opcode === OP_TRI_BATCH_GOURAUD && !(this.header.reqCaps & CAP_GOURAUD)) {
            throw new Error("Gouraud triangles require CAP_GOURAUD");
          }
          const vCnt = c.readU16();
          const verts = this._decodeCoordStreamAbs(c, vCnt);
          const tCnt = c.readU32();
          const indices = this._decodeIndices(c, tCnt * 3, vCnt);
          const colBytes = c.readBytes((opcode === OP_TRI_BATCH_FLAT ? tCnt : vCnt) * 4);
          ops[i] = { op: opcode, vCnt, verts, tCnt, indices, colBytes };
        } else if (opcode === OP_PATH_FILL) {
          const rule = c.readU8();
          if (rule > 1) throw new Error(`Invalid fill_rule ${rule}`);
          const col = c.readBytes(4);
          const path = this._decodeCompactPath(c);
          ops[i] = {
            op: opcode,
            rule: rule === 1 ? "evenodd" : "nonzero",
            css: rgbaCss(col[0], col[1], col[2], col[3]),
            path,
          };
        } else if (opcode === OP_PATH_STROKE) {
          const styleId = c.readU16();
          if (styleId >= this.styles.length) throw new Error(`styleId ${styleId} out of range`);
          const dashOffsetPt = c.readF32();
          const path = this._decodeCompactPath(c);
          ops[i] = { op: opcode, styleId, dashOffsetPt, path };
        } else if (opcode === OP_POLYLINE_BATCH || opcode === OP_INDEXED_LINES) {
          const styleId = c.readU16();
          if (styleId >= this.styles.length) throw new Error(`styleId ${styleId} out of range`);
          const dashOffsetPt = c.readF32();
          const lineCnt = c.readU32();
          if (opcode === OP_INDEXED_LINES) {
            ops[i] = this._indexedLines(c, ops[i-1], styleId, dashOffsetPt, lineCnt);
            continue;
          }
          c.ensure(lineCnt * 2);
          const counts = new Uint16Array(lineCnt);
          let totalPts = 0;
          for (let l = 0; l < lineCnt; l++) {
            const n = c.readU16();
            if (n < 2) throw new Error(`Polyline point count ${n} < 2`);
            counts[l] = n;
            totalPts += n;
          }
          c.ensure(totalPts * 8);
          const xs = new Float64Array(totalPts);
          const ys = new Float64Array(totalPts);
          if (this.header.coordMode === 0) {
            const fx = c.readF32Planes(totalPts);
            const fy = c.readF32Planes(totalPts);
            for (let k = 0; k < totalPts; k++) {
              xs[k] = fx[k];
              ys[k] = fy[k];
            }
          } else {
            const inv = 1.0 / this.header.coordScale;
            const dxs = c.readU32Planes(totalPts);
            const dys = c.readU32Planes(totalPts);
            let cur = 0;
            for (let l = 0; l < lineCnt; l++) {
              let px = 0, py = 0;
              for (let j = 0; j < counts[l]; j++) {
                const dx = zigzagDecodeU32(dxs[cur]);
                const dy = zigzagDecodeU32(dys[cur]);
                if (j === 0) {
                  px = dx;
                  py = dy;
                } else {
                  px += dx;
                  py += dy;
                }
                xs[cur] = px * inv;
                ys[cur] = py * inv;
                cur++;
              }
            }
          }
          ops[i] = { op: opcode, styleId, dashOffsetPt, counts, xs, ys };
        } else if (opcode === OP_DRAW_RASTER) {
          const assetId = c.readU16();
          if (assetId >= this.rasters.length) throw new Error(`assetId ${assetId} out of range`);
          const affine = [
            c.readF32(), c.readF32(), c.readF32(),
            c.readF32(), c.readF32(), c.readF32(),
          ];
          const opacity = c.readU8();
          const hasClip = c.readU8();
          let clipPath = null;
          if (hasClip === 1) clipPath = this._decodeCompactPath(c);
          else if (hasClip !== 0) throw new Error(`Invalid raster hasClip ${hasClip}`);
          ops[i] = { op: opcode, assetId, affine, opacity, clipPath };
        } else {
          throw new Error(`Unknown opcode 0x${opcode.toString(16)}`);
        }
      }
      if (stack.length !== 0) {
        throw new Error(`Unclosed clip/group stack (${stack.length}) at end of frame ${frameIdx}`);
      }
      if (c.remaining() !== 0) {
        throw new Error(`Trailing ${c.remaining()} bytes in frame ${frameIdx}`);
      }
      return { frameIdx, ops };
    }
  }

  function tracePath(ctx, path) {
    ctx.beginPath();
    const { cmds, xs, ys } = path;
    let p = 0;
    for (let i = 0; i < cmds.length; i++) {
      const cmd = cmds[i];
      if (cmd === 0) {
        ctx.moveTo(xs[p], ys[p]);
        p += 1;
      } else if (cmd === 1) {
        ctx.lineTo(xs[p], ys[p]);
        p += 1;
      } else if (cmd === 2) {
        ctx.bezierCurveTo(xs[p], ys[p], xs[p + 1], ys[p + 1], xs[p + 2], ys[p + 2]);
        p += 3;
      } else {
        ctx.closePath();
      }
    }
  }

  function isTriangle(op) {
    return op === OP_TRI_BATCH_FLAT || op === OP_TRI_BATCH_GOURAUD;
  }

  // Resolve a whole run of batches together, including u16 chunk boundaries.
  // Rows and spans are half-open. Both owners evaluate their common edge from
  // top to bottom, so every sample on it belongs to exactly one triangle.
  function triangleBounds(ops, start, end, m, width, height) {
    let left = width, top = height, right = 0, bottom = 0;
    for (let i = start; i < end; i++) {
      const { xs, ys } = ops[i].verts;
      for (let j = 0; j < xs.length; j++) {
        const x = xs[j] * m.a + m.e, y = ys[j] * m.d + m.f;
        left = Math.min(left, x);
        top = Math.min(top, y);
        right = Math.max(right, x);
        bottom = Math.max(bottom, y);
      }
    }
    const x = Math.max(0, Math.floor(left)), y = Math.max(0, Math.floor(top));
    return { x, y, w: Math.min(width, Math.ceil(right)) - x, h: Math.min(height, Math.ceil(bottom)) - y };
  }

  // Premultiplied source-over at sample resolution. Interpolate straight
  // sRGB before multiplication, retaining draw order for overlapping facets.
  function span(buf, pos, count, c, dx, dy, u, v) {
    let r = c[0] + u * dx[0] + v * dy[0];
    let g = c[1] + u * dx[1] + v * dy[1];
    let b = c[2] + u * dx[2] + v * dy[2];
    let a = c[3] + u * dx[3] + v * dy[3];
    // Constant full opacity replaces every covered sample. Keep the same
    // incremental colour arithmetic for gradients as in the general path.
    if (a === 255 && dx[3] === 0 && dy[3] === 0) {
      for (let i = 0; i < count; i++, pos += 4) {
        buf[pos] = r; buf[pos+1] = g; buf[pos+2] = b; buf[pos+3] = 255;
        r += dx[0]; g += dx[1]; b += dx[2];
      }
      return;
    }
    for (let i = 0; i < count; i++, pos += 4) {
      const opacity = Math.min(1, Math.max(0, a / 255));
      const keep = 1 - opacity;
      buf[pos] = r * opacity + buf[pos] * keep;
      buf[pos+1] = g * opacity + buf[pos+1] * keep;
      buf[pos+2] = b * opacity + buf[pos+2] * keep;
      buf[pos+3] = a + buf[pos+3] * keep;
      r += dx[0]; g += dx[1]; b += dx[2]; a += dx[3];
    }
  }

  // Integer predicates use exact products even at the I32 quantization limit.
  function validateContours(x,y,ends,fail) {
    const seen = new Set(), edges = [], areas = [], rings = [];
    const orient = (a,b,c) => BigInt(x[b]-x[a])*BigInt(y[c]-y[a]) - BigInt(y[b]-y[a])*BigInt(x[c]-x[a]);
    let first = 0;
    for (const end of ends) {
      let area = 0n;
      const ring = [];
      for (let a=first; a<end; a++) {
        const key = x[a]+","+y[a];
        if (seen.has(key)) fail();
        seen.add(key);
        const b = a+1===end ? first : a+1;
        area += BigInt(x[a])*BigInt(y[b])-BigInt(x[b])*BigInt(y[a]);
        ring.push([a,b]);
        edges.push(x[a]<x[b] || (x[a]===x[b] && y[a]<y[b]) ? [a,b] : [b,a]);
      }
      areas.push(area);
      rings.push(ring);
      first = end;
    }
    edges.sort(([a],[b])=>x[a]-x[b]);
    for (let i=0; i<edges.length; i++) {
      const [a,b] = edges[i];
      for (let j=i+1; j<edges.length && x[edges[j][0]]<=x[b]; j++) {
        const [c,d] = edges[j];
        if (Math.min(y[a],y[b])>Math.max(y[c],y[d]) || Math.max(y[a],y[b])<Math.min(y[c],y[d])) continue;
        if (a===d || b===c) continue;
        if (a===c || b===d) {
          if (!orient(a,b,c) && !orient(a,b,d)) fail();
        } else if (orient(a,b,c)*orient(a,b,d)<=0n && orient(c,d,a)*orient(c,d,b)<=0n) fail();
      }
    }
    const area = areas.reduce((a,b)=>a+b,0n);
    if (!area) fail();
    rings.forEach((ring,i)=>{
      const p = ring[0][0];
      let positive = area>0n;
      for (const other of rings) {
        if (ring===other) continue;
        for (const [a,b] of other) {
          if ((y[a]>y[p])!==(y[b]>y[p]) && (orient(a,b,p)>0n)===(y[b]>y[a])) positive=!positive;
        }
      }
      if (!areas[i] || (areas[i]>0n)!==positive) fail();
    });
  }

  function sampleRegion(op,m,box,buf) {
    const {verts:{xs,ys}, ends, rgba} = op;
    const w = box.w*2, h = box.h*2;
    const edges = [], zero = [0,0,0,0];
    let first=0;
    for (const end of ends) {
      for (let a=first; a<end; a++) {
        let i=a, j=a+1===end ? first : a+1;
        if (ys[i]>ys[j]) [i,j]=[j,i];
        const y0=2*(ys[i]*m.d+m.f-box.y), y1=2*(ys[j]*m.d+m.f-box.y);
        if (y0===y1 || y1<=0.5 || y0>h-0.5) continue;
        edges.push({x0:2*(xs[i]*m.a+m.e-box.x), x1:2*(xs[j]*m.a+m.e-box.x), y0,y1});
      }
      first=end;
    }
    if (!edges.length) return;
    const left = Math.max(0,Math.ceil(Math.min(...edges.map(e=>e.y0))-0.5));
    const stop = Math.min(h,Math.ceil(Math.max(...edges.map(e=>e.y1))-0.5));
    const cuts=[];
    for (let row=left; row<stop; row++) {
      const y=row+0.5;
      cuts.length=0;
      for (const {x0,x1,y0,y1} of edges) {
        if (y>=y0 && y<y1) cuts.push(x0+(y-y0)*(x1-x0)/(y1-y0));
      }
      cuts.sort((a,b)=>a-b);
      for (let i=0; i<cuts.length; i+=2) {
        const l=Math.max(0,Math.ceil(cuts[i]-0.5)), r=Math.min(w,Math.ceil(cuts[i+1]-0.5));
        if (r>l) span(buf,4*(row*w+l),r-l,rgba,zero,zero,0,0);
      }
    }
  }

  function sampleBatch(op, m, box, buf) {
    if (op.op===OP_REGION) return sampleRegion(op,m,box,buf);
    const { verts: { xs, ys }, indices, tCnt, colBytes } = op;
    const flat = op.op === OP_TRI_BATCH_FLAT;
    const stride = flat ? tCnt : op.vCnt;
    const w = box.w * 2, h = box.h * 2;
    const c = new Float64Array(4), dx = new Float64Array(4), dy = new Float64Array(4);
    for (let t = 0; t < tCnt; t++) {
      let i = indices[3*t], j = indices[3*t+1], k = indices[3*t+2];
      if (ys[i] > ys[j]) [i,j] = [j,i];
      if (ys[j] > ys[k]) [j,k] = [k,j];
      if (ys[i] > ys[j]) [i,j] = [j,i];
      const x0 = 2*(xs[i]*m.a + m.e - box.x), y0 = 2*(ys[i]*m.d + m.f - box.y);
      const x1 = 2*(xs[j]*m.a + m.e - box.x), y1 = 2*(ys[j]*m.d + m.f - box.y);
      const x2 = 2*(xs[k]*m.a + m.e - box.x), y2 = 2*(ys[k]*m.d + m.f - box.y);
      const first = Math.max(0, Math.ceil(y0-0.5));
      const stop = Math.min(h, Math.ceil(y2-0.5));
      if (first >= stop) continue;
      const area = (x1-x0)*(y2-y0) - (x2-x0)*(y1-y0);
      if (!area) continue;
      for (let ch = 0; ch < 4; ch++) {
        const offset = stride * ch;
        c[ch] = colBytes[offset + (flat ? t : i)];
        if (flat) continue;
        const d1 = colBytes[offset+j] - c[ch], d2 = colBytes[offset+k] - c[ch];
        dx[ch] = (d1*(y2-y0) - d2*(y1-y0)) / area;
        dy[ch] = (d2*(x1-x0) - d1*(x2-x0)) / area;
      }
      for (let row = first; row < stop; row++) {
        const y = row + 0.5;
        const a = x0 + (y-y0)*(x2-x0)/(y2-y0);
        const b = y < y1 ? x0 + (y-y0)*(x1-x0)/(y1-y0) : x1 + (y-y1)*(x2-x1)/(y2-y1);
        const l = Math.max(0, Math.ceil(Math.min(a,b)-0.5));
        const r = Math.min(w, Math.ceil(Math.max(a,b)-0.5));
        if (r > l) span(buf, 4*(row*w+l), r-l, c, dx, dy, l+0.5-x0, y-y0);
      }
    }
  }

  function resolveSamples(buf, w, h, out) {
    const stride = w * 8;
    for (let y = 0; y < h; y++) {
      let p = 2*y*stride, dst = 4*y*w;
      for (let x = 0; x < w; x++, p += 8, dst += 4) {
        const q = p + stride;
        const alpha = buf[p+3] + buf[p+7] + buf[q+3] + buf[q+7];
        const scale = alpha ? 255 / alpha : 0;
        out[dst]   = scale * (buf[p]   + buf[p+4] + buf[q]   + buf[q+4]);
        out[dst+1] = scale * (buf[p+1] + buf[p+5] + buf[q+1] + buf[q+5]);
        out[dst+2] = scale * (buf[p+2] + buf[p+6] + buf[q+2] + buf[q+6]);
        out[dst+3] = alpha / 4;
      }
    }
  }

  // Canvas drawImage preserves the current clip and isolated group. Reuse
  // scratch space across frames and cap the multisample allocation per strip.
  let triangleCanvas, samples = new Float32Array(0);
  function drawTriangles(ctx, ops, start, end) {
    const m = ctx.getTransform();
    const box = triangleBounds(ops, start, end, m, ctx.canvas.width, ctx.canvas.height);
    if (box.w <= 0 || box.h <= 0) return;
    const rows = Math.min(box.h, Math.max(1, Math.floor(524288 / box.w)));
    const size = box.w * rows * 16;
    if (samples.length < size) samples = new Float32Array(size);
    if (!triangleCanvas) triangleCanvas = document.createElement("canvas");
    if (triangleCanvas.width < box.w) triangleCanvas.width = box.w;
    if (triangleCanvas.height < rows) triangleCanvas.height = rows;
    const scratch = triangleCanvas.getContext("2d");
    const pixels = scratch.createImageData(box.w, rows);
    ctx.save();
    ctx.resetTransform();
    for (let row = 0; row < box.h; row += rows) {
      const strip = { ...box, y: box.y + row, h: Math.min(rows, box.h-row) };
      samples.fill(0, 0, box.w * strip.h * 16);
      for (let i = start; i < end; i++) sampleBatch(ops[i], m, strip, samples);
      resolveSamples(samples, box.w, strip.h, pixels.data);
      scratch.putImageData(pixels, 0, 0, 0, 0, box.w, strip.h);
      ctx.drawImage(triangleCanvas, 0, 0, box.w, strip.h, box.x, strip.y, box.w, strip.h);
    }
    ctx.restore();
  }

  function renderFrameToCanvas2D(doc, frame, targetCanvas, viewTransform) {
    const W = targetCanvas.width;
    const H = targetCanvas.height;
    const baseCtx = targetCanvas.getContext("2d");
    const [br, bg, bb, ba] = doc.header.bgRgba;
    baseCtx.setTransform(1, 0, 0, 1, 0, 0);
    baseCtx.clearRect(0, 0, W, H);
    if (ba > 0) {
      baseCtx.fillStyle = rgbaCss(br, bg, bb, ba);
      baseCtx.fillRect(0, 0, W, H);
    }

    const { scale, tx, ty, dpr } = viewTransform;
    // Transform from pt space (top-left origin, Y-down) into canvas backing pixels
    const applyRootTransform = (ctx) => {
      ctx.setTransform(scale * dpr, 0, 0, scale * dpr, tx * dpr, ty * dpr);
    };

    const activeClips = [];
    const layerStack = [{ ctx: baseCtx, canvas: targetCanvas, opacity: 1.0 }];
    applyRootTransform(baseCtx);

    const currentCtx = () => layerStack[layerStack.length - 1].ctx;

    const applyStrokeStyle = (ctx, style, dashOffsetPt) => {
      ctx.strokeStyle = style.css;
      ctx.lineCap = style.cap;
      ctx.lineJoin = style.join;
      ctx.miterLimit = style.miterLimit;
      if (style.hairline) {
        // Non-scaling 1.0 CSS px stroke regardless of zoom
        ctx.lineWidth = 1.0 / Math.max(scale, 1e-6);
      } else {
        ctx.lineWidth = style.widthPt;
      }
      ctx.setLineDash(style.dashesPt);
      ctx.lineDashOffset = dashOffsetPt;
    };

    for (let i = 0; i < frame.ops.length; i++) {
      const op = frame.ops[i];
      const ctx = currentCtx();
      if (op.op === OP_PUSH_CLIP) {
        ctx.save();
        tracePath(ctx, op.path);
        ctx.clip(op.rule);
        activeClips.push({ rule: op.rule, path: op.path, depth: layerStack.length });
      } else if (op.op === OP_POP_CLIP) {
        ctx.restore();
        activeClips.pop();
      } else if (op.op === OP_PUSH_GROUP) {
        // Isolated offscreen compositing layer for WholeObjectGroup / PerSheetGroup
        const off = document.createElement("canvas");
        off.width = W;
        off.height = H;
        const octx = off.getContext("2d");
        applyRootTransform(octx);
        // Re-apply active outer clips onto offscreen buffer
        for (let c = 0; c < activeClips.length; c++) {
          tracePath(octx, activeClips[c].path);
          octx.clip(activeClips[c].rule);
        }
        layerStack.push({ ctx: octx, canvas: off, opacity: op.opacity / 255.0 });
      } else if (op.op === OP_POP_GROUP) {
        const popped = layerStack.pop();
        const parent = currentCtx();
        parent.save();
        parent.setTransform(1, 0, 0, 1, 0, 0);
        parent.globalAlpha = popped.opacity;
        parent.drawImage(popped.canvas, 0, 0);
        parent.restore();
      } else if (isTriangle(op.op) || op.op === OP_REGION) {
        let end = i + 1;
        while (end < frame.ops.length && (isTriangle(frame.ops[end].op) || frame.ops[end].op === OP_REGION)) end++;
        drawTriangles(ctx, frame.ops, i, end);
        i = end - 1;
      } else if (op.op === OP_PATH_FILL) {
        tracePath(ctx, op.path);
        ctx.fillStyle = op.css;
        ctx.fill(op.rule);
      } else if (op.op === OP_PATH_STROKE) {
        const st = doc.styles[op.styleId];
        applyStrokeStyle(ctx, st, op.dashOffsetPt);
        tracePath(ctx, op.path);
        ctx.stroke();
      } else if (op.op === OP_POLYLINE_BATCH) {
        const st = doc.styles[op.styleId];
        applyStrokeStyle(ctx, st, op.dashOffsetPt);
        const { counts, xs, ys } = op;
        ctx.beginPath();
        let cur = 0;
        for (let l = 0; l < counts.length; l++) {
          const n = counts[l];
          ctx.moveTo(xs[cur], ys[cur]);
          for (let j = 1; j < n; j++) {
            ctx.lineTo(xs[cur + j], ys[cur + j]);
          }
          cur += n;
        }
        ctx.stroke();
      } else if (op.op === OP_DRAW_RASTER) {
        const asset = doc.rasters[op.assetId];
        if (asset && asset.bitmap) {
          ctx.save();
          if (op.clipPath) {
            tracePath(ctx, op.clipPath);
            ctx.clip("evenodd");
          }
          ctx.globalAlpha *= op.opacity / 255.0;
          ctx.imageSmoothingEnabled = asset.interpolate;
          const [a, b, c, d, e, f] = op.affine;
          ctx.transform(a, b, c, d, e, f);
          ctx.drawImage(asset.bitmap, 0, 0, 1, 1);
          ctx.restore();
        }
      }
    }
  }

  function decodeBase64(b64) {
    if (typeof Uint8Array.fromBase64 === "function") return Uint8Array.fromBase64(b64);
    const bin = atob(b64);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out;
  }

  async function bootBrowserPlayer() {
    const canvas = document.getElementById("mdva-canvas");
    const statusEl = document.getElementById("mdva-status");
    const btnPlay = document.getElementById("mdva-play");
    const scrubber = document.getElementById("mdva-scrubber");
    const frameLabel = document.getElementById("mdva-frame-label");
    const speedSel = document.getElementById("mdva-speed");
    const btnReset = document.getElementById("mdva-reset");
    const dataEl = document.getElementById("mdva-data");
    if (!canvas || !dataEl) return;

    let doc;
    try {
      const bytes = decodeBase64(dataEl.textContent || "");
      doc = new MdvaDocument(bytes);
    } catch (err) {
      statusEl.textContent = `MDVA decode error: ${err.message}`;
      return;
    }

    // Pre-decode embedded PNG rasters if any
    for (const r of doc.rasters) {
      try {
        const blob = new Blob([r.bytes], { type: "image/png" });
        r.bitmap = await createImageBitmap(blob);
      } catch (_) {}
    }

    const { widthPt, heightPt, fpsNum, fpsDen, playbackMode } = doc.header;
    const frameCount = doc.footer.frameCount;
    const fps = fpsNum / fpsDen;
    scrubber.max = String(Math.max(0, frameCount - 1));

    let playing = frameCount > 1;
    let direction = 1;
    let speed = 1.0;
    let currentFrame = 0;
    let userZoom = 1.0;
    let panX = 0;
    let panY = 0;
    let accumSec = 0;
    let lastTs = null;
    const frameCache = new Map();

    async function getFrame(idx) {
      if (frameCache.has(idx)) return frameCache.get(idx);
      const f = await doc.decodeFrame(idx);
      if (frameCache.size > 16) {
        const firstKey = frameCache.keys().next().value;
        frameCache.delete(firstKey);
      }
      frameCache.set(idx, f);
      return f;
    }

    function computeViewTransform() {
      const rect = canvas.getBoundingClientRect();
      const dpr = Math.min(window.devicePixelRatio || 1, 3);
      const targetW = Math.max(1, Math.round(rect.width * dpr));
      const targetH = Math.max(1, Math.round(rect.height * dpr));
      if (canvas.width !== targetW || canvas.height !== targetH) {
        canvas.width = targetW;
        canvas.height = targetH;
      }
      const fit = Math.min(rect.width / widthPt, rect.height / heightPt) * 0.96;
      const scale = fit * userZoom;
      const tx = (rect.width - widthPt * scale) * 0.5 + panX;
      const ty = (rect.height - heightPt * scale) * 0.5 + panY;
      return { scale, tx, ty, dpr };
    }

    let renderSeq = 0;
    async function drawCurrent() {
      const seq = ++renderSeq;
      const frame = await getFrame(currentFrame);
      if (seq !== renderSeq) return;
      const vt = computeViewTransform();
      renderFrameToCanvas2D(doc, frame, canvas, vt);
      scrubber.value = String(currentFrame);
      frameLabel.textContent = `${currentFrame + 1} / ${frameCount} (${fps.toFixed(1)} fps, ${(userZoom * 100).toFixed(0)}%)`;
    }

    function advanceFrame() {
      if (frameCount <= 1) {
        playing = false;
        return;
      }
      if (playbackMode === 0) {
        if (currentFrame + 1 < frameCount) currentFrame++;
        else {
          playing = false;
          btnPlay.textContent = "Play";
        }
      } else if (playbackMode === 1) {
        currentFrame = (currentFrame + 1) % frameCount;
      } else {
        let next = currentFrame + direction;
        if (next >= frameCount) {
          direction = -1;
          next = Math.max(0, frameCount - 2);
        } else if (next < 0) {
          direction = 1;
          next = Math.min(frameCount - 1, 1);
        }
        currentFrame = next;
      }
    }

    function tick(ts) {
      if (lastTs === null) lastTs = ts;
      const dt = Math.min(0.1, (ts - lastTs) / 1000);
      lastTs = ts;
      if (playing && frameCount > 1) {
        accumSec += dt * speed;
        const step = 1.0 / fps;
        let stepped = false;
        while (accumSec >= step) {
          accumSec -= step;
          advanceFrame();
          stepped = true;
        }
        if (stepped) drawCurrent();
      }
      requestAnimationFrame(tick);
    }

    btnPlay.textContent = playing ? "Pause" : "Play";
    btnPlay.addEventListener("click", () => {
      if (playbackMode === 0 && currentFrame === frameCount - 1 && !playing) {
        currentFrame = 0;
      }
      playing = !playing;
      btnPlay.textContent = playing ? "Pause" : "Play";
    });
    scrubber.addEventListener("input", () => {
      playing = false;
      btnPlay.textContent = "Play";
      currentFrame = Number(scrubber.value) | 0;
      drawCurrent();
    });
    speedSel.addEventListener("change", () => {
      speed = parseFloat(speedSel.value) || 1.0;
    });
    btnReset.addEventListener("click", () => {
      userZoom = 1.0;
      panX = 0;
      panY = 0;
      drawCurrent();
    });

    canvas.addEventListener("wheel", (e) => {
      e.preventDefault();
      const factor = e.deltaY < 0 ? 1.12 : 1 / 1.12;
      userZoom = Math.max(0.25, Math.min(20.0, userZoom * factor));
      drawCurrent();
    }, { passive: false });

    let dragging = false;
    let dragX = 0, dragY = 0;
    canvas.addEventListener("pointerdown", (e) => {
      dragging = true;
      dragX = e.clientX;
      dragY = e.clientY;
      canvas.setPointerCapture(e.pointerId);
    });
    canvas.addEventListener("pointermove", (e) => {
      if (!dragging) return;
      panX += e.clientX - dragX;
      panY += e.clientY - dragY;
      dragX = e.clientX;
      dragY = e.clientY;
      drawCurrent();
    });
    canvas.addEventListener("pointerup", () => { dragging = false; });

    window.addEventListener("resize", () => drawCurrent());
    statusEl.textContent = `MDVA v1.1 • ${widthPt.toFixed(0)}×${heightPt.toFixed(0)} pt • mode=${doc.header.coordMode === 0 ? "F32Planar" : "I32PlanarDelta"}`;
    await drawCurrent();
    requestAnimationFrame(tick);
  }

  if (typeof module !== "undefined" && module.exports) {
    module.exports = { decodeBase64, sampleBatch, resolveSamples, MdvaDocument, crc32Ieee, inflateRawPureJs, DEFAULT_LIMITS };
  } else {
    globalScope.MdvaPlayer = { MdvaDocument, renderFrameToCanvas2D, bootBrowserPlayer };
    if (typeof document !== "undefined") {
      if (document.readyState === "loading") {
        document.addEventListener("DOMContentLoaded", bootBrowserPlayer);
      } else {
        bootBrowserPlayer();
      }
    }
  }
})(typeof globalThis !== "undefined" ? globalThis : this);
