// Compare 20-frame mug previews, or the anchor and compact frame of a region fixture.
const fs = require("node:fs");
const player = fs.readFileSync("crates/mathdraw-export/src/html_anim/player.js", "utf8");
const inputs = process.argv.slice(2).map(f => fs.readFileSync(f).toString("base64"));

async function verify(inputs) {
  const { MdvaDocument, renderFrameToCanvas2D } = window.MdvaPlayer;
  const docs = inputs.map(data => new MdvaDocument(Uint8Array.from(atob(data), c=>c.charCodeAt(0))));
  if (location.hash==="#preview") {
    document.body.style="margin:0;display:grid;grid-template-columns:repeat(3,400px)";
    for (const i of [0,2,5,8,10,15]) {
      const canvas=document.createElement("canvas");
      canvas.width=400;
      canvas.height=310;
      const frame=await docs[1].decodeFrame(i);
      renderFrameToCanvas2D(docs[1],frame,canvas,{scale:0.4,tx:2.4,ty:5.4,dpr:1});
      document.body.appendChild(canvas);
    }
    return;
  }
  const canvas = document.createElement("canvas");
  canvas.width = 1080;
  canvas.height = 820;
  const ctx = canvas.getContext("2d", {willReadFrequently:true});
  const region=docs[1].footer.frameCount===1;
  const {widthPt,heightPt}=docs[1].header;
  const cx=widthPt/2, cy=heightPt/2;
  const clip={op:1,rule:"nonzero",path:{cmds:[0,1,1,1,3],xs:[0.15,0.78,0.78,0.15].map(x=>x*widthPt),
    ys:[0.16,0.16,0.86,0.86].map(y=>y*heightPt)}};
  let pixels = 0, checks = 0;
  for (const i of region ? [0,1] : [19,0,14,1,15,16]) {
    const frames = await Promise.all(docs.map(doc => doc.decodeFrame(region ? 0 : i)));
    for (const scale of region ? [0.5,1,1.125,4,60] : [0.5,1,1.125,4]) for (const dpr of [1,2]) {
      const transform = {scale,dpr,tx:540/dpr-cx*scale+0.25,ty:410/dpr-cy*scale-0.375};
      const [a,b] = frames.map(({ops}, k) => {
        if (i % 2) ops = [clip,{op:3,opacity:182},{op:3,opacity:115},...ops,{op:4},{op:4},{op:2}];
        renderFrameToCanvas2D(docs[k],{ops},canvas,transform);
        return new Uint32Array(ctx.getImageData(0,0,canvas.width,canvas.height).data.buffer);
      });
      if (a.every(v=>v===a[0])) throw new Error("Empty rendering");
      for (let p=0; p<a.length; p++) {
        if (a[p]!==b[p]) throw new Error(JSON.stringify({i,scale,dpr,p}));
      }
      pixels+=a.length;
      checks++;
    }
  }
  document.body.textContent = JSON.stringify({checks,pixels,differences:0});
}

process.stdout.write(`<!DOCTYPE html><body><script>${player}
document.removeEventListener("DOMContentLoaded",MdvaPlayer.bootBrowserPlayer);
(${verify})(${JSON.stringify(inputs)}).catch(e=>document.body.textContent=e.stack);
</script></body>`);
