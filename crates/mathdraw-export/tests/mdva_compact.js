// Exercise out-of-order and concurrent seeks against the Rust writer fixture.
const assert = require("node:assert/strict");
const { MdvaDocument } = require("../src/html_anim/player.js");

async function check() {
  const bytes = require("node:fs").readFileSync(0);
  if (process.argv[2]==="lines") {
    const end=4+bytes.readUInt32LE(0);
    const data = new Uint8Array(bytes);
    const a=new MdvaDocument(data.subarray(4,end)), b=new MdvaDocument(data.subarray(end));
    assert.deepEqual(a.styles,b.styles);
    assert.ok(require("node:util").isDeepStrictEqual(await a.decodeFrame(0),await b.decodeFrame(0)));
    return;
  }
  if (process.argv[2]==="regions") return require("./mdva_pixels.js").compareRegions(bytes);
  const doc = new MdvaDocument(bytes);
  const mode = process.argv[2];
  if (mode === "invalid") return assert.rejects(doc.decodeFrame(0));
  if (mode === "alpha") {
    const op = (await doc.decodeFrame(0)).ops[0];
    assert.deepEqual([...op.colBytes.slice(-3)],[0,128,255]);
    return;
  }
  if (mode === "mixed") {
    const ops = (await doc.decodeFrame(0)).ops;
    const lines = ops.find(op => op.op === 0x22);
    assert.deepEqual([...lines.ys], [0,0,0,16,16,0]);
    assert.deepEqual([...lines.xs], [lines.xs[0],16,16,0,0,lines.xs[0]]);
    assert.ok([0,Math.fround(0.0003)].includes(lines.xs[0]));
    assert.equal(ops.find(op => op.op === 0x11).tCnt,1026);
    return;
  }
  const order = [16, 2, 0, 1, 15, 14, 16, 1];
  const frames = await Promise.all(order.map(i => doc.decodeFrame(i)));
  for (const [k, frame] of frames.entries()) {
    const lines = frame.ops.find(op => op.op === 0x22);
    assert.deepEqual([...lines.counts], [2, 2, 2]);
    assert.deepEqual([...lines.xs], [order[k] === 2 ? 0.5 : 0, 16, 16, 0, 0, 0]);
    assert.deepEqual([...lines.ys], [0, 0, 0, 16, 16, 0]);
    const triangles = frame.ops.find(op => op.op === 0x11);
    assert.equal(triangles.colBytes[0], 255 - order[k]);
  }
  const bad = Buffer.from(bytes);
  bad[doc.index[0].blockOffset + 4] ^= 1;
  await assert.rejects(new MdvaDocument(bad).decodeFrame(1), /CRC-32 mismatch at frame 0/);
  bad.writeUInt32LE(0x80000000, doc.index[0].blockOffset);
  await assert.rejects(new MdvaDocument(bad).decodeFrame(1), /delta reference/);
  bytes[8] &= ~4;
  await assert.rejects(new MdvaDocument(bytes).decodeFrame(1), /CAP_INDEXED_LINES/);
}

check().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
