// Feed only geometry and style through the Haskell frontend, then verify every decoded path.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const {MdvaDocument} = require('../../../crates/mathdraw-export/src/html_anim/player.js');
const dir = 'target/mdva-mug-study/';
const {createHash} = require('node:crypto');
function word(n) {
  const out = Buffer.alloc(4);
  out.writeUInt32LE(n);
  return out;
}

function row(op,styles) {
  assert([32,33].includes(op.op));
  const style = styles[op.styleId];
  let values;
  if (style) values = [...style.rgba,style.widthPt];
  else {
    assert.equal(op.rule,'nonzero');
    const [r,g,b,a=1] = op.css.match(/[\d.]+/g).map(Number);
    values = [r,g,b,Math.round(255*a),0];
  }
  const buf = Buffer.alloc(12 + op.path.cmds.length + 8*op.path.xs.length);
  buf.set(values.slice(0,4));
  buf.writeFloatLE(values[4],4);
  buf.writeUInt32LE(op.path.cmds.length,8);
  let i=0, pos=12;
  for (const command of op.path.cmds) {
    assert([0,1,3].includes(command));
    buf[pos++] = command;
    if (command === 3) continue;
    pos = buf.writeInt32LE(op.path.xs[i]*64,pos);
    pos = buf.writeInt32LE((720-op.path.ys[i])*64,pos);
    i++;
  }
  assert.equal(i,op.path.xs.length);
  assert.equal(pos,buf.length);
  return buf;
}
function store(fd,original,styles) {
  const body = Buffer.concat([word(original.length),...original.map(op=>row(op,styles))]);
  fs.writeFileSync(fd,word(body.length));
  fs.writeFileSync(fd,body);
}
function check(a,b) {
  const {path:p,...left} = a, {path:q,...right} = b;
  assert.deepEqual(left,right);
  assert.deepEqual(p.cmds,q.cmds);
  assert.equal(p.xs.length,q.xs.length);
  for (let i=0;i<p.xs.length;i++) {
    assert.equal(p.xs[i]+14,q.xs[i]);
    assert.equal(p.ys[i]+14,q.ys[i]);
  }
  return p.xs.length;
}
async function content(doc,index) {
  const {ops} = await doc.decodeFrame(index);
  assert.deepEqual([ops[0].op,ops[1].op,ops.at(-1).op],[32,1,2]);
  return ops.slice(2,-1);
}
async function main() {
  const path = 'review/mug-to-torus/mug.mdva';
  const rust = new MdvaDocument(fs.readFileSync(fs.existsSync(path) ? path : 'target/mdva-p0/other/'+path));
  const emit = process.argv[2] === 'emit';
  const hs = emit ? null : new MdvaDocument(fs.readFileSync(dir + 'replay.mdva'));
  const frames = rust.footer.frameCount;
  const fd = emit ? fs.openSync(dir+'paths.bin','w') : null;
  if (emit) fs.writeFileSync(fd,word(frames));
  const stats = {rustPayload:0,haskellPayload:0,items:0,points:0,frames,marginPt:14};
  if (hs) {
    assert.equal(hs.footer.frameCount,frames);
    assert.equal(hs.header.reqCaps,0);
    assert.deepEqual(rust.styles,hs.styles);
  }
  for (let i=0; i<frames; i++) {
    const original = await content(rust,i);
    if (emit) {
      store(fd,original,rust.styles);
      continue;
    }
    const replay = await content(hs,i);
    assert.equal(replay.length,original.length);
    stats.rustPayload += rust.index[i].compLen;
    stats.haskellPayload += hs.index[i].compLen;
    stats.items += original.length;
    original.forEach((op,j)=> {stats.points+=check(op,replay[j]);});
  }
  if (!hs) return fs.closeSync(fd);
  stats.haskellHtmlBytes = fs.statSync(dir+'replay.html').size;
  stats.haskellSha256 = createHash('sha256').update(hs.bytes).digest('hex');
  stats.haskellFileBytes = hs.bytes.length;
  stats.haskellPagePt = [hs.header.widthPt,hs.header.heightPt];
  stats.rustPagePt = [rust.header.widthPt,rust.header.heightPt];
  fs.writeFileSync(dir+'replay.json',JSON.stringify(stats,null,2)+'\n');
  console.log(stats);
}
main().catch(err => {console.error(err);process.exitCode=1;});
