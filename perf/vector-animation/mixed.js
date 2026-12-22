// Offline size experiment on independent, I32/64 MDVA frames. Never emits a production stream.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const zlib = require("node:zlib");
const { MdvaDocument } = require("../../crates/mathdraw-export/src/html_anim/player.js");

function writeDeltas(values, width) {
  const n = values.length;
  const planes = Buffer.alloc(n * width);
  let last = 0;
  for (let i = 0; i < n; i++) {
    const d = values[i] - last;
    last = values[i];
    const z = (d << 1) ^ (d >> 31);
    assert.ok(width === 4 || z >>> 16 === 0);
    for (let j = 0; j < width; j++) planes[j*n+i] = z >>> (8*j);
  }
  return planes;
}

function readDeltas(bytes, start, n, width) {
  const output = new Int32Array(n);
  let last = 0;
  for (let i = 0; i < n; i++) {
    let z = 0;
    for (let j = 0; j < width; j++) z |= bytes[start+j*n+i] << (8*j);
    last += (z >>> 1) ^ -(z & 1);
    output[i] = last;
  }
  return output;
}

function colour(op, id) {
  const c = op.colBytes, n = op.vCnt;
  return c[id] | (c[n+id] << 8) | (c[2*n+id] << 16) | (c[3*n+id] << 24);
}

function encode(op) {
  const xs = [], ys = [], ids = [], seen = new Map();
  for (let i = 0; i < op.vCnt; i++) {
    const x = op.verts.xs[i]*64, y = op.verts.ys[i]*64;
    const key = x + "," + y;
    if (!seen.has(key)) {
      seen.set(key, xs.length);
      xs.push(x);
      ys.push(y);
    }
    ids.push(seen.get(key));
  }
  const flags = Buffer.alloc(Math.ceil(op.tCnt / 8));
  const values = [];
  for (let i = 0; i < op.tCnt; i++) {
    const a = colour(op, op.indices[i*3]);
    const b = colour(op, op.indices[i*3+1]);
    const c = colour(op, op.indices[i*3+2]);
    values.push(a);
    if (a !== b || a !== c) {
      flags[i >> 3] |= 1 << (i & 7);
      values.push(b,c);
    }
  }
  const colours = Buffer.alloc(values.length * 4);
  for (let i = 0; i < values.length; i++) {
    for (let j = 0; j < 4; j++) colours[j*values.length+i] = values[i] >>> (8*j);
  }
  const header = Buffer.alloc(7);
  header[0] = 0xff; // Private marker for this experiment only.
  header.writeUInt16LE(xs.length, 1);
  header.writeUInt32LE(op.tCnt, 3);
  const indices = op.indices.map(i => ids[i]);
  return Buffer.concat([header, writeDeltas(xs,4), writeDeltas(ys,4),
    writeDeltas(indices,2), flags, colours]);
}

function verify(bytes, op) {
  const n = bytes.readUInt16LE(1), t = bytes.readUInt32LE(3);
  assert.equal(t, op.tCnt);
  const xs = readDeltas(bytes, 7, n, 4);
  const ys = readDeltas(bytes, 7+4*n, n, 4);
  const indices = readDeltas(bytes, 7+8*n, 3*t, 2);
  const flags = 7+8*n+6*t, colours = flags+Math.ceil(t/8);
  const mixed = i => (bytes[flags+(i >> 3)] >> (i & 7)) & 1;
  let count = t;
  for (let i = 0; i < t; i++) count += 2*mixed(i);
  assert.equal(colours+4*count, bytes.length);
  let cursor = 0;
  for (let k = 0; k < indices.length; k++) {
    const id = op.indices[k];
    assert.equal(xs[indices[k]] / 64, op.verts.xs[id]);
    assert.equal(ys[indices[k]] / 64, op.verts.ys[id]);
    for (let ch = 0; ch < 4; ch++) {
      assert.equal(bytes[colours+ch*count+cursor], op.colBytes[ch*op.vCnt+id]);
    }
    if (k%3 === 2 || mixed(Math.floor(k/3))) cursor++;
  }
  assert.equal(cursor, count);
}

function transform(raw, ops) {
  const pieces = [];
  let cursor = 0;
  for (const op of ops.filter(o => o.op === 0x11)) {
    const end = op.colBytes.byteOffset - raw.byteOffset + op.colBytes.length;
    const start = end - (7 + 12*op.vCnt + 6*op.tCnt);
    assert.ok(start >= cursor && raw[start] === 0x11);
    const bytes = encode(op);
    verify(bytes, op);
    pieces.push(raw.subarray(cursor, start), bytes);
    cursor = end;
  }
  return Buffer.concat([...pieces,raw.subarray(cursor)]);
}

async function main(file) {
  const doc = new MdvaDocument(fs.readFileSync(file));
  assert.equal(doc.header.coordMode, 1);
  assert.equal(doc.header.coordScale, 64);
  assert.equal(doc.header.reqCaps, 1); // No dependent indexed lines or delta frames.
  const result = {frames: doc.footer.frameCount, original: 0, mixed: 0, smaller: 0, corners: 0};
  for (let i = 0; i < result.frames; i++) {
    const raw = await doc._framePayload(i);
    const {ops} = doc._parseFrameOps(i, raw);
    const candidate = transform(raw, ops);
    for (const op of ops) if (op.op === 0x11) result.corners += op.indices.length;
    const a = zlib.deflateRawSync(raw, {level:6}).length;
    const b = zlib.deflateRawSync(candidate, {level:6}).length;
    result.original += a;
    result.mixed += b;
    if (b < a) result.smaller++;
  }
  console.log(JSON.stringify({node:process.version,zlib:process.versions.zlib,...result}, null, 2));
}

main(process.argv[2]).catch(error => { console.error(error); process.exitCode = 1; });
