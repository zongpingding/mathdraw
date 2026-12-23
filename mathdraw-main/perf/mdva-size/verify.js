// Compare the embedded experimental decoder with the production MDVA reader.
const fs = require("node:fs");
const assert = require("node:assert/strict");
const vm = require("node:vm");
const zlib = require("node:zlib");
const { MdvaDocument } = require("../../crates/mathdraw-export/src/html_anim/player.js");

async function verify() {
  const original = fs.readFileSync("target/mdva-size/review/mdva-shading/comparison.mdva");
  const ref = new MdvaDocument(original);
  const html = fs.readFileSync("review/mdva-size/anchor.html","utf8");
  const bytes = Buffer.from(html.split('type="application/x-mdva-base64">')[1].split("</script>")[0],"base64");
  const sandbox = {module:{exports:{}}, Uint8Array, TextDecoder};
  vm.runInNewContext(html.split("<script>")[1].split("</script>")[0],sandbox);
  const demo = new sandbox.module.exports.MdvaDocument(bytes);
  assert.equal(demo.footer.frameCount,600);
  assert.equal(demo.rasters.length,0);
  for (let i = 0; i < 600; i++) {
    const frame = i*157%600;
    const {blockOffset,compLen} = ref.index[frame];
    const start = blockOffset + 8;
    const expected = zlib.inflateRawSync(original.subarray(start,start+compLen));
    assert(expected.equals(await demo.readPayload(frame)));
    await demo.decodeFrame(frame);
  }
  await Promise.all([599,0,15,14,16,29,30,599].map(i=>demo.decodeFrame(i)));
  console.log("600 shuffled frames identical, concurrent seeks decoded, zero raster assets");
}
verify().catch(error=>{console.error(error);process.exitCode=1;});
