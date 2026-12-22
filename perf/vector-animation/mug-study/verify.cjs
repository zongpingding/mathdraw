// Run both versions on identical compressed bytes, including every anchor and delta.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const {execFileSync} = require('node:child_process');
const {createHash} = require('node:crypto');
const {isDeepStrictEqual} = require('node:util');
const {sheet} = require('./colours.cjs');
const player = 'crates/mathdraw-export/src/html_anim/player.js';
const current = require(process.cwd()+'/'+player);
const original = {exports:{}};
new Function('module',execFileSync('git',['show','bc01f5e:'+player],{encoding:'utf8'}))(original);
const baseline = original.exports;
const root = 'target/mdva-p0/';
const out = 'target/mdva-mug-study/refactor/';
const sources = {
  full:['final-long','review/mug-haskell/full.mdva'],
  sample:['final','review/mug-haskell/sample.mdva'],
  short:['final','review/mdva-mug-60fps/mug.mdva'],
  spheres:['other','review/mdva-shading/comparison.mdva'],
  gradient:['gradient','surface(80,0,64).mdva'],
  uv:['other','surface(48,1,64).mdva'],
  paths:['other','review/mug-to-torus/mug.mdva'],
};
function read(folder,name) {
  return fs.readFileSync(root+folder+'/'+sources[name][1]);
}
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
function snapshot(api,frame,view) {
  const {m,box} = view;
  const samples = new Float32Array(box.w*box.h*16);
  const out = new Uint8ClampedArray(box.w*box.h*4).fill(87);
  for (const op of frame.ops) if (op.verts) api.sampleBatch(op,m,box,samples);
  api.resolveSamples(samples,box.w,box.h,out);
  return {samples,out};
}
function compareSamples(doc, frame, index) {
  if (!frame.ops.some(op=>op.verts)) return 0;
  if (index%30 && ![1,14,15,16,doc.footer.frameCount-1].includes(index)) return 0;
  let windows = 0;
  for (const scale of [0.5,1,1.125,4]) for (const dpr of [1,2]) {
    const a = scale*dpr;
    const m = {a,d:a,e:90.25-doc.header.widthPt*a/2,f:68.625-doc.header.heightPt*a/2};
    const view = {m,box:{x:1,y:3,w:181,h:131}};
    const old = snapshot(baseline,frame,view), next = snapshot(current,frame,view);
    assert.ok(Buffer.from(old.samples.buffer).equals(Buffer.from(next.samples.buffer)), 'samples '+index);
    assert.ok(Buffer.from(old.out.buffer).equals(Buffer.from(next.out.buffer)), 'pixels '+index);
    windows++;
  }
  return windows;
}
async function wire(name) {
  const a = new current.MdvaDocument(read(sources[name][0],name));
  const b = new current.MdvaDocument(read('mug-refactor',name));
  const cross = new baseline.MdvaDocument(b.bytes);
  const frames = a.footer.frameCount;
  assert.equal(frames,b.footer.frameCount);
  for (const key of ['header','styles','rasters']) assert.deepEqual(a[key],b[key]);
  let wins = 0, delta = 0, windows = 0, raw = 0;
  const hash = createHash('sha256');
  for (let k=0; k<frames; k++) {
    const i = k%2 ? frames-(k+1)/2 : k/2;
    const left = a.index[i], right = b.index[i];
    assert.ok(right.compLen<=left.compLen,'larger frame '+i);
    assert.equal(left.rawLen,right.rawLen);
    assert.ok(a.bytes.subarray(left.blockOffset,left.blockOffset+8)
      .equals(b.bytes.subarray(right.blockOffset,right.blockOffset+8)));
    delta += b.bytes.readUInt32LE(right.blockOffset)>>>31;
    wins += +(right.compLen<left.compLen);
    const [old,data,legacy] = await Promise.all([a._framePayload(i),b._framePayload(i),cross._framePayload(i)]);
    assert.ok(Buffer.from(old).equals(data) && Buffer.from(data).equals(legacy),'raw '+i);
    const frame = b._parseFrameOps(i,data);
    assert.ok(isDeepStrictEqual(cross._parseFrameOps(i,legacy),frame),'decoded '+i);
    hash.update(data);
    raw += data.length;
    windows += compareSamples(b,frame,i);
  }
  return {frames,delta,wins,windows,raw,rawSha:hash.digest('hex'),caps:b.header.reqCaps,
    before:a.bytes.length,after:b.bytes.length,oldSha:sha(a.bytes),newSha:sha(b.bytes)};
}
function layers(frame) {
  return frame.ops.flatMap((op,i)=>[16,17].includes(op.op)?[sheet(frame.ops[i-1],op,true)]:[]);
}
async function normals(name) {
  const flat = new current.MdvaDocument(read('mug-refactor',name));
  const fixed = new current.MdvaDocument(read('mug-smooth',name));
  const classic = new baseline.MdvaDocument(fixed.bytes);
  const control = require('./data/colours.json').smooth.details;
  const frames = fixed.footer.frameCount;
  assert.equal(flat.footer.frameCount,frames);
  assert.equal(fixed.rasters.length,0);
  let body=0, varying=0, rim=0, windows=0, outlines=0, matched=0;
  let minimum=Infinity, maximum=0;
  const hash = createHash('sha256');
  for (let f=0;f<frames;f++) {
    const [before,now,old] = await Promise.all([flat.decodeFrame(f),fixed.decodeFrame(f),classic.decodeFrame(f)]);
    assert.ok(isDeepStrictEqual(old,now),'changed decoding '+f);
    const [a,b] = [layers(before),layers(now)];
    assert.equal(a.length,2);
    assert.equal(b.length,2);
    for (let k=0;k<2;k++) {
      assert.equal(a[k].varying,0);
      assert.equal(a[k].bodyHash,b[k].bodyHash,'projected coordinates '+f);
      hash.update(b[k].bodyHash);
      body += b[k].body;
      varying += b[k].varying;
      rim += b[k].rim;
    }
    const ref = control.find(item=>item.f===f*1200/frames);
    if (ref) {
      assert.deepEqual([ref.back,ref.front],b,'OBJ comparison '+f);
      matched++;
    }
    const n = b[0].varying+b[1].varying;
    assert.ok(n>0,'no body gradients '+f);
    minimum = Math.min(minimum,n);
    maximum = Math.max(maximum,n);
    const widths = now.ops.filter(op=>op.styleId!=null).map(op=>fixed.styles[op.styleId].widthPt);
    for (const w of [1.2,1.25,2.1]) assert.ok(widths.includes(Math.fround(w)),'missing stroke '+w+' '+f);
    outlines++;
    windows += compareSamples(fixed,now,f);
  }
  return {frames,body,varying,rim,minimum,maximum,outlines,matched,windows,
    projectedSha:hash.digest('hex'),before:flat.bytes.length,after:fixed.bytes.length,sha:sha(fixed.bytes)};
}
async function main() {
  for (const key of process.argv.slice(2)) {
    const item = key.startsWith('normals-') ? await normals(key.slice(8)) : await wire(key);
    fs.writeFileSync(out+'verify-'+key+'.json',JSON.stringify(item,null,2)+'\n');
    console.log(key,item);
  }
}
main().catch(err=>{console.error(err);process.exitCode=1;});
