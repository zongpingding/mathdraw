// Locate every varying-colour triangle relative to the prepended bleed skirts.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const {createHash} = require('node:crypto');
const {inflateRawSync} = require('node:zlib');
const {MdvaDocument,crc32Ieee} = require('../../../crates/mathdraw-export/src/html_anim/player.js');
const root = 'target/mdva-mug-study/';
const cases = [0,1,150,311,540,750,1001];

function readFrame(doc,index) {
  const {blockOffset,compLen,rawLen} = doc.index[index];
  const begin = blockOffset+8;
  assert.equal(doc.bytes.readUInt32LE(blockOffset),index);
  const raw = inflateRawSync(doc.bytes.subarray(begin,begin+compLen),{maxOutputLength:rawLen});
  assert.equal(raw.length,rawLen);
  assert.equal(crc32Ieee(raw),doc.bytes.readUInt32LE(blockOffset+4));
  return doc._parseFrameOps(index,raw);
}
function checkRim(clip,op) {
  assert.equal(clip.op,1);
  assert(!clip.path.cmds.includes(2));
  const {xs,ys} = clip.path;
  const n = xs.length;
  assert(2*n<op.tCnt);
  for (let j=0;j<n;j++) {
    const k = op.indices[6*j];
    assert.equal(xs[j],op.verts.xs[k]);
    assert.equal(ys[j],op.verts.ys[k]);
    assert.equal(k,op.indices[6*j+3]);
    assert.equal(op.indices[6*j+2],op.indices[6*j+4]);
  }
  return 2*n;
}
function bodySample(op,rim) {
  const coords = new Float64Array(6*(op.tCnt-rim));
  for (let k=3*rim; k<3*op.tCnt; k++) {
    const i = op.indices[k], p = (k-3*rim)*2;
    coords[p] = op.verts.xs[i];
    coords[p+1] = op.verts.ys[i];
  }
  return createHash('sha256').update(coords).digest('hex');
}
function sheet(clip,op,save) {
  const rim = checkRim(clip,op);
  const n = op.op === 16 ? op.tCnt : op.vCnt;
  const bytes = op.colBytes;
  const color = i => bytes[i] | (bytes[i+n]<<8) | (bytes[i+2*n]<<16) | (bytes[i+3*n]<<24);
  let varying = 0, varyingRim = 0;
  const palette = new Set();
  const hash = save ? createHash('sha256') : null;
  const pixels = save ? new Uint32Array(op.tCnt*3) : null;
  for (let t=0;t<op.tCnt;t++) {
    const a = color(op.op === 16 ? t : op.indices[3*t]);
    const b = color(op.op === 16 ? t : op.indices[3*t+1]);
    const c = color(op.op === 16 ? t : op.indices[3*t+2]);
    if ((a & b & c) >>> 24 !== 255) throw new Error('Unexpected transparency');
    const gradient = a !== b || b !== c;
    if (pixels) pixels.set([a,b,c],t*3);
    if (t<rim) { varyingRim += +gradient; continue; }
    palette.add(a).add(b).add(c);
    varying += +gradient;
  }
  const item = {body:op.tCnt-rim,rim,varying,varyingRim,colours:palette.size};
  if (save) {
    item.bodyHash = bodySample(op,rim);
    item.rgbaHash = hash.update(pixels).digest('hex');
  }
  return item;
}
function inspect(file,full) {
  const doc = new MdvaDocument(fs.readFileSync(file));
  const results = [], details = [], strokes = new Array(doc.styles.length).fill(0);
  const curves = new Array(doc.styles.length).fill(0);
  let outlines = 0, mixedSheets = 0;
  const count = doc.footer.frameCount;
  assert.equal(count, full ? 1200 : cases.length);
  for (let k=0;k<count;k++) {
    const f = full ? k : cases[k];
    const {ops} = readFrame(doc,k);
    const save = cases.includes(f);
    let outlined = false;
    for (const op of ops) {
      if (op.op === 33) strokes[op.styleId]++;
      if (op.op === 34) curves[op.styleId]++;
      if (op.styleId != null && doc.styles[op.styleId].widthPt > 2) outlined = true;
    }
    outlines += +outlined;
    const list = ops.flatMap((op,i) => {
      if (op.op !== 16 && op.op !== 17) return [];
      return [sheet(ops[i-1],op,save)];
    });
    assert.equal(list.length,2);
    mixedSheets += list.filter(op=>op.varyingRim>0).length;
    if (save) details.push({f,back:list[0],front:list[1]});
    results.push(...list);
  }
  const sum = key => results.reduce((total,item) => total+item[key],0);
  const colours = results.filter((_,i) => i%2).map(x=>x.colours).sort((a,b)=>a-b);
  return {file,count,bytes:doc.bytes.length,body:sum('body'),rim:sum('rim'),varying:sum('varying'),
    outlines,mixedSheets,styles:doc.styles.map((v,i)=>({width:v.widthPt,rgba:v.rgba,
      strokes:strokes[i],curves:curves[i]})),
    varyingRim:sum('varyingRim'),frontPalette:[colours[0],colours[Math.floor(count/2)],colours[count-1]],details};
}
function main() {
  const full = inspect('target/mdva-p0/final-long/review/mug-haskell/full.mdva',true);
  const before = inspect('target/mdva-p0/base/review/mug-haskell/full.mdva',true);
  for (const field of ['body','rim','varying','varyingRim','details','styles','frontPalette']) {
    assert.deepEqual(full[field],before[field]);
  }
  const faces = inspect(root+'control-faces.mdva',false);
  const smooth = inspect(root+'control-smooth.mdva',false);
  assert.deepEqual(faces.details,full.details);
  for (const [i,item] of faces.details.entries()) {
    for (const side of ['front','back']) {
      assert.equal(item[side].bodyHash,smooth.details[i][side].bodyHash);
    }
  }
  fs.writeFileSync(root+'colours.json',JSON.stringify({full,before,faces,smooth},null,2)+'\n');
  for (const item of [full,faces,smooth]) console.log({...item,details:undefined});
}
if (require.main === module) main();
module.exports = {sheet};
