"use strict";

// Use the shipped player decoder, without a browser or a raster comparison.
const { readFileSync } = require("node:fs");
const { MdvaDocument, decodeBase122 } = require("../../crates/mathdraw-export/src/html_anim/player.js");

async function check(path) {
  const source = readFileSync(path);
  const html = readFileSync(path.replace(/\.mdva$/, ".html"), "utf8");
  const tag = '<script id="mdva-data" type="application/x-mdva-base122">';
  const begin = html.indexOf(tag);
  const end = html.indexOf("</script>", begin);
  if (begin < 0 || end < 0 || !source.equals(decodeBase122(html.slice(begin + tag.length, end)))) {
    throw new Error("HTML payload differs from " + path);
  }
  const doc = new MdvaDocument(new Uint8Array(source));
  for (let i = 0; i < doc.footer.frameCount; i++) {
    const frame = await doc.decodeFrame(i);
    if (frame.frameIdx !== i || !frame.ops.length) throw new Error("Invalid frame " + i);
  }
  console.log(path, doc.footer.frameCount, "frames decoded, embedded data identical");
}

async function main() {
  for (const path of process.argv.slice(2)) await check(path);
}

main().catch(error => { console.error(error); process.exitCode = 1; });
