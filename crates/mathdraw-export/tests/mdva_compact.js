// Exercise out-of-order and concurrent seeks against the Rust writer fixture.
const assert = require("node:assert/strict");
const { MdvaDocument } = require("../src/html_anim/player.js");

async function check() {
  const bytes = require("node:fs").readFileSync(0);
  const doc = new MdvaDocument(bytes);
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
