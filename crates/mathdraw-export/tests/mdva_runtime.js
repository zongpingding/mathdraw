// Check both browser codec paths against the same on-disk MDVA bytes.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
const {inflateRawSync} = require("node:zlib");
const source = fs.readFileSync(require.resolve("../src/html_anim/player.js"), "utf8");
const file = fs.readFileSync(0);
const base64 = file.toString("base64");

function loadPlayer(mode) {
  const calls = {streams:0, native:0, fallback:0};
  const context = {
    Uint8Array:class extends Uint8Array {},
    atob(input) { calls.fallback++; return atob(input); },
    DecompressionStream:class {
      constructor(format) {
        calls.streams++;
        assert.equal(format,"deflate-raw");
        if (mode === "unsupported") throw new TypeError("unsupported");
        return new DecompressionStream(format);
      }
    },
    module:{exports:{}},
  };
  if (mode === "absent") delete context.DecompressionStream;
  if (mode === "native") {
    context.Uint8Array.fromBase64 = text => {
      calls.native++;
      assert.equal(text,base64);
      return new context.Uint8Array(Buffer.from(text,"base64"));
    };
  } else {
    context.Uint8Array.fromBase64 = undefined;
  }
  vm.runInNewContext(source,context);
  return {calls,...context.module.exports};
}

async function check(mode) {
  const {MdvaDocument,decodeBase64,calls} = loadPlayer(mode);
  const bytes = decodeBase64(base64);
  assert.ok(file.equals(bytes));
  const doc = new MdvaDocument(bytes);
  const entry = doc.index[0];
  const offset = entry.blockOffset + 8;
  const compressed = file.subarray(offset,offset + entry.compLen);
  const raw = inflateRawSync(compressed);
  assert.equal(raw.length,entry.rawLen);
  assert.ok(raw.equals(await doc._framePayload(0)));
  assert.ok(raw.equals(await doc._framePayload(0)));
  assert.equal(calls.native,mode==="native" ? 1 : 0);
  assert.equal(calls.fallback,mode==="native" ? 0 : 1);
  assert.equal(calls.streams,{native:2,absent:0,unsupported:1}[mode]);

  entry.rawLen--;
  await assert.rejects(doc.decodeFrame(0));
  entry.rawLen += 2;
  await assert.rejects(doc.decodeFrame(0));
  entry.rawLen--;
  entry.compLen = Math.floor(entry.compLen/2);
  await assert.rejects(doc.decodeFrame(0));
  assert.equal(calls.streams,{native:5,absent:0,unsupported:1}[mode]);
}

(async () => {
  for (const mode of ["native","unsupported","absent"]) await check(mode);
})().catch(error => {console.error(error); process.exitCode=1;});
