// Exercise the same sample coverage and resolve functions as the HTML player.
const assert = require("node:assert/strict");
const { MdvaDocument, sampleBatch, resolveSamples } = require("../src/html_anim/player.js");

function render(ops, m = {a:1,d:1,e:0,f:0}) {
  const buf = new Float32Array(16*16*16);
  const out = new Uint8ClampedArray(16*16*4);
  for (const op of ops) sampleBatch(op, m, {x:0,y:0,w:16,h:16}, buf);
  resolveSamples(buf, 16, 16, out);
  return out;
}

if (require.main===module) (async () => {
  const bytes = require("node:fs").readFileSync(0);
  const doc = new MdvaDocument(bytes);
  const frame = await doc.decodeFrame(0);
  const op = frame.ops.find(o => o.op === 0x11);
  assert.equal(op.vCnt,5);
  const image = render([op]);
  // At (3.5,3.5) the barycentric weights are (9,3.5,3.5)/16.
  const p = 4*(3*16+3);
  assert.deepEqual([...image.slice(p,p+4)],[143,56,56,255]);
  for (let i = 3; i < image.length; i+=4) assert.equal(image[i],255);

  // Separate flat chunks, reversed winding, centres on a shared diagonal.
  const flat = (indices, alpha) => ({
    ...op, op:0x10, tCnt:1, indices, colBytes:[34,108,211,alpha],
  });
  for (const alpha of [1,128,255]) {
    const left = flat([0,1,2],alpha), right = flat([4,3,2],alpha);
    const pixels = render([left,right]);
    for (let i=0; i<pixels.length; i+=4) {
      assert.deepEqual([...pixels.slice(i,i+4)],[34,108,211,alpha]);
    }
    const zoomed = render([right,left],{a:1.125,d:1.125,e:-0.75,f:-1.25});
    assert.deepEqual(zoomed,pixels);
  }
  // True overlap still accumulates alpha, unlike a shared boundary.
  assert.equal(render([flat([0,1,2],128),flat([0,1,2],128)])[3],192);
  bytes.writeUInt32LE(0,8);
  await assert.rejects(new MdvaDocument(bytes).decodeFrame(0),/CAP_GOURAUD/);
})().catch(err => { console.error(err); process.exitCode=1; });

module.exports.compareRegions = async function (bytes) {
  const end=4+bytes.readUInt32LE(0);
  const a=new MdvaDocument(bytes.subarray(4,end)), b=new MdvaDocument(bytes.subarray(end));
  const frames=await Promise.all([a.decodeFrame(0),b.decodeFrame(0)]);
  const surfaces=frames.map(frame=>frame.ops.filter(op=>op.verts));
  assert.ok(surfaces[1].some(op=>op.op===0x13));
  assert.deepEqual(frames[0].ops.filter(op=>!op.verts),frames[1].ops.filter(op=>!op.verts));
  for (const scale of [0.5,1,1.125,4]) for (const dpr of [1,2]) {
    const m={a:scale*dpr,d:scale*dpr,e:0.25,f:0.75};
    for (let y=0;y<129;y+=13) {
      const strip={x:0,y,w:130,h:13};
      const buffers=surfaces.map(ops=>{
        const samples=new Float32Array(strip.w*strip.h*16);
        const rgba=new Uint8ClampedArray(strip.w*strip.h*4);
        for (const op of ops) sampleBatch(op,m,strip,samples);
        resolveSamples(samples,strip.w,strip.h,rgba);
        return {samples,rgba};
      });
      assert.ok(require("node:util").isDeepStrictEqual(...buffers),"subpixel or RGBA mismatch");
    }
  }
};
