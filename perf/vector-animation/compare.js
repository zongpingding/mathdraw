// Decode both streams in non-sequential order, with sampled subpixel and colour checks.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const {MdvaDocument, sampleBatch, resolveSamples} =
  require("../../crates/mathdraw-export/src/html_anim/player.js");

function render(frame, scale, header) {
  const width = 128, height = 96;
  const buf = new Float32Array(width*height*16);
  const pixels = new Uint8ClampedArray(width*height*4);
  const matrix = {a:scale, d:scale, e:64-header.widthPt/2*scale+0.25, f:48-header.heightPt/2*scale-0.375};
  for (const op of frame.ops) {
    if (op.verts) sampleBatch(op, matrix, {x:0,y:0,w:width,h:height}, buf);
  }
  resolveSamples(buf, width, height, pixels);
  return {buf,pixels};
}

async function compare(base, candidate) {
  const before = new MdvaDocument(fs.readFileSync(base));
  const after = new MdvaDocument(fs.readFileSync(candidate));
  const {frameCount} = after.footer;
  assert.equal(frameCount,before.footer.frameCount);
  assert.deepEqual(before.styles, after.styles);
  const times = [], beforeTimes = [];
  assert.deepEqual(before.rasters, after.rasters);
  for (const key of Object.keys(before.header)) {
    if (key !== "reqCaps") assert.deepEqual(before.header[key],after.header[key]);
  }
  let corners = 0, windows = 0;
  for (let k=0; k<frameCount; k++) {
    const i = k%2 === 0 ? k/2 : frameCount-(k+1)/2;
    const baseStart = performance.now();
    const a = await before.decodeFrame(i);
    beforeTimes.push(performance.now()-baseStart);
    const start = performance.now();
    const b = await after.decodeFrame(i);
    times.push(performance.now()-start);
    assert.ok(require("node:util").isDeepStrictEqual(a,b), "frame "+i);
    for (const op of a.ops) if (op.verts) corners += op.indices.length;
    if (!a.ops.some(op=>op.verts)) continue;
    if (i % 30 !== 0 && ![1,14,15,16,frameCount-1].includes(i)) continue;
    for (const scale of [0.5,1,1.125,4]) {
      for (const dpr of [1,2]) {
        assert.ok(require("node:util").isDeepStrictEqual(render(a, scale*dpr, before.header), render(b, scale*dpr, after.header)), "pixel "+i);
        windows++;
      }
    }
  }
  beforeTimes.sort((a,b)=>a-b);
  times.sort((a,b)=>a-b);
  console.log(JSON.stringify({frameCount,corners,windows,bytes:after.bytes.length,
    baseMedianMs:beforeTimes[Math.floor(frameCount/2)],baseP95Ms:beforeTimes[Math.floor(frameCount*0.95)],
    caps:after.header.reqCaps,medianMs:times[Math.floor(times.length/2)],p95Ms:times[Math.floor(times.length*0.95)]}));
}

compare(...process.argv.slice(2)).catch(error => {console.error(error); process.exitCode=1;});
