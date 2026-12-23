// Count exact matches on the existing quantized screen grid.
const {MdvaDocument}=require("../../crates/mathdraw-export/src/html_anim/player.js");
const fs=require("node:fs");

async function measure(path) {
  const doc = new MdvaDocument(fs.readFileSync(path));
  let vertices=0, triangles=0, endpoints=0, matched=0, unique=0, repeats=0;
  for (let i=0;i<doc.footer.frameCount;i+=30) {
    const frame=await doc.decodeFrame(i);
    const points=new Set();
    const lines=new Set();
    for(const op of frame.ops.filter(o=>[16,17].includes(o.op))) {
      vertices+=op.vCnt;
      triangles+=op.tCnt;
      for(let j=0;j<op.vCnt;j++) points.add(op.verts.xs[j]+","+op.verts.ys[j]);
    }
    unique+=points.size;
    for(const op of frame.ops.filter(o=>o.op===34)) {
      for(let j=0;j<op.xs.length;j++) {
        const key=op.xs[j]+","+op.ys[j];
        endpoints++;
        if(points.has(key)) matched++;
        if(lines.has(key)) repeats++;
        lines.add(key);
      }
    }
  }
  console.log(JSON.stringify({path,vertices,triangles,unique,endpoints,matched,repeats}));
}
(async()=>{for(const p of process.argv.slice(2)) await measure(p);})();
