// Private XUV1 HTML experiment for ParameterGrid using the preceding mesh.
const fs = require("node:fs");
const zlib = require("node:zlib");
const assert = require("node:assert/strict");
const vm = require("node:vm");
const { MdvaDocument, crc32Ieee } = require("../../crates/mathdraw-export/src/html_anim/player.js");

const decode = ` } else if (opcode === 0x23) {
          const styleId = c.readU16();
          const dashOffsetPt = c.readF32();
          const count = c.readU32();
          const verts = ops[i-1].verts;
          const deltas = c.readU16Planes(2*count);
          const xs = new Float64Array(2*count), ys = new Float64Array(2*count);
          let index = 0;
          for (let j=0; j<deltas.length; j++) {
            index = (index + zigzagDecodeU16(deltas[j])) & 65535;
            if (index >= verts.xs.length) throw new Error("Invalid endpoint");
            xs[j] = verts.xs[index];
            ys[j] = verts.ys[index];
          }
          const counts = new Uint16Array(count).fill(2);
          ops[i] = { op: OP_POLYLINE_BATCH, styleId, dashOffsetPt, counts, xs, ys };
       `;

function references(mesh, lines) {
  const vertices = new Map();
  const { xs, ys } = mesh.verts;
  for (let i=0; i<xs.length; i++) vertices.set(xs[i]+","+ys[i],i);
  const n = lines.xs.length;
  const planes = Buffer.alloc(2*n);
  let previous = 0;
  for (let j=0; j<n; j++) {
    const id = vertices.get(lines.xs[j]+","+lines.ys[j]);
    if (id === undefined) return null;
    const delta = (id-previous)<<16>>16;
    const value = (delta<<1)^(delta>>15);
    previous = id;
    planes[j] = value & 255;
    planes[n+j] = value>>8;
  }
  return planes;
}

function transform(raw, ops) {
  let pos = 0;
  const parts = [];
  for (let j=1; j<ops.length; j++) {
    const prev=ops[j-1], lines=ops[j];
    if (lines.op !== 34 || !prev.verts || lines.counts.some(n=>n!==2)) continue;
    const planes = references(prev,lines);
    if (!planes) continue;
    const start = prev.colBytes.byteOffset - raw.byteOffset + prev.colBytes.length;
    assert.equal(raw[start],34);
    parts.push(raw.subarray(pos,start),Buffer.from([0x23]),raw.subarray(start+1,start+11),planes);
    pos = start+11+lines.counts.length*2+lines.xs.length*8;
  }
  return Buffer.concat([...parts,raw.subarray(pos)]);
}

function pack(data, doc) {
  const {tablesOffset,indexOffset,frameCount}=doc.footer;
  const header=Buffer.from(data.subarray(0,40));
  header.write("XUV1");
  const blocks=[header];
  let offset=header.length, reused=0;
  const index=Buffer.alloc(16*frameCount);
  for (let i=0; i<frameCount; i++) {
    const {blockOffset,compLen}=doc.index[i];
    const start=blockOffset+8;
    const raw=zlib.inflateRawSync(data.subarray(start,start+compLen));
    const frame=transform(raw,doc._parseFrameOps(i,raw).ops);
    if (frame.length < raw.length) reused++;
    const packed=zlib.deflateRawSync(frame);
    const prefix=Buffer.alloc(8);
    prefix.writeUInt32LE(i);
    prefix.writeUInt32LE(crc32Ieee(frame),4);
    blocks.push(prefix,packed);
    index.writeBigUInt64LE(BigInt(offset),16*i);
    index.writeUInt32LE(packed.length,16*i+8);
    index.writeUInt32LE(frame.length,16*i+12);
    offset+=8+packed.length;
  }
  const footer=Buffer.from(data.subarray(-24));
  footer.writeBigUInt64LE(BigInt(offset),0);
  footer.writeBigUInt64LE(BigInt(offset+indexOffset-tablesOffset),8);
  console.log("Frames with indexed lines",reused);
  return Buffer.concat([...blocks,data.subarray(tablesOffset,indexOffset),index,footer]);
}

async function run(segments) {
  const base="target/mdva-size/surface("+segments+",1,64)";
  const data=fs.readFileSync(base+".mdva");
  const original=new MdvaDocument(data);
  const packed=pack(data,original);
  const marker="} else if (opcode === OP_POLYLINE_BATCH)";
  const html=fs.readFileSync(base+".html","utf8")
    .replace(data.toString("base64"),packed.toString("base64"))
    .replace('tagString(this.bytes, 0) !== "MDVA"','tagString(this.bytes, 0) !== "XUV1"')
    .replace("MDVA v1.1 •","Experimental XUV1 •")
    .replace(marker,decode+marker);
  const sandbox={module:{exports:{}},Uint8Array,TextDecoder};
  vm.runInNewContext(html.split("<script>")[1].split("</script>")[0],sandbox);
  const bytes=Buffer.from(html.split('type="application/x-mdva-base64">')[1].split("</script>")[0],"base64");
  const demo=new sandbox.module.exports.MdvaDocument(bytes);
  for (let i=0; i<600; i++) {
    const j = i*157%600;
    const a=await demo.decodeFrame(j), b=await original.decodeFrame(j);
    assert.deepEqual(structuredClone(a),structuredClone(b));
  }
  console.log(segments,packed.length,Buffer.byteLength(html),"all frames equal");
  fs.mkdirSync("review/mdva-size",{recursive:true});
  fs.copyFileSync(base+".html","review/mdva-size/uv"+segments+"-original.html");
  fs.writeFileSync("review/mdva-size/uv"+segments+".html",html);
}
(async()=>{for(const n of process.argv.slice(2)) await run(n);})().catch(e=>{console.error(e);process.exitCode=1;});
