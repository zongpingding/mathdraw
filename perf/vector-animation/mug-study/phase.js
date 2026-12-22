// Profile a copy of the shipped renderer in a separate closure. Instrument strip boundaries only.
function renderer() {
  const holder = {};
  const meter = {};
  let code = Array.from(document.scripts).at(-1).textContent;
  function instrument(from,to) {
    if (code.split(from).length !== 2) throw new Error('Expected unique text ' + from);
    code = code.replace(from,to);
  }
  instrument('globalScope.MdvaPlayer =', 'holder.player =');
  instrument('if (typeof document !== "undefined") {', 'if (false) {');
  const clear = code.match(/samples\.fill\(0, 0, [^;]+\);/)[0];
  instrument(clear, `
    const ta = performance.now();
    ${clear}
    const tb = performance.now();`);
  instrument('resolveSamples(samples, box.w, strip.h, pixels.data);', `
    const tc = performance.now();
    resolveSamples(samples, box.w, strip.h, pixels.data);
    const td = performance.now();`);
  instrument('box.x, strip.y, box.w, strip.h);', `box.x, strip.y, box.w, strip.h);
    const te = performance.now();
    meter.strips++;
    meter.pixels += strip.h * box.w;
    meter.clear += tb - ta;
    meter.sample += tc - tb;
    meter.resolve += td - tc;
    meter.copy += te - td;
    for (let k=start; k<end; k++) meter.tests += ops[k].tCnt;`);
  new Function('holder', 'meter', code)(holder, meter);
  return {draw:holder.player.renderFrameToCanvas2D,meter};
}
function layers(frame) {
  const mesh = op => [16,17].includes(op.op);
  const tris = frame.ops.filter(mesh);
  if (tris.length !== 2) throw new Error('Need exactly two mesh batches');
  const keep = predicate => ({...frame,ops:frame.ops.filter(predicate)});
  return {full:frame, curves:keep(op => !mesh(op)), frontOnly:keep(op => op !== tris[0]),
    surface:keep(op => ![33,34].includes(op.op))};
}
function compare(canvas, vt, variants, instrumented) {
  function snapshot(draw, frame) {
    draw(theDoc,frame,canvas,vt);
    const ctx = canvas.getContext('2d');
    return new Uint32Array(ctx.getImageData(0,0,canvas.width,canvas.height).data.buffer);
  }
  const reference = snapshot(MdvaPlayer.renderFrameToCanvas2D, variants.full);
  const timed = snapshot(instrumented, variants.full);
  const cut = snapshot(MdvaPlayer.renderFrameToCanvas2D, variants.frontOnly);
  let changed = 0;
  for (let i=0; i<reference.length; i++) {
    if (reference[i] !== timed[i]) throw new Error('Instrumentation altered pixels');
    if (reference[i] !== cut[i]) changed++;
  }
  return changed;
}
function transform(zoom) {
  const {widthPt,heightPt} = theDoc.header;
  const rect = el('canvas').getBoundingClientRect();
  const scale = Math.min(rect.width/widthPt,rect.height/heightPt) * 0.96 * zoom;
  return {scale, tx:(rect.width-widthPt*scale)/2, ty:(rect.height-heightPt*scale)/2, dpr:devicePixelRatio};
}
async function trial(profiler, variants, f, zoom) {
  const {draw,meter} = profiler;
  const canvas = el('canvas'), vt = transform(zoom);
  const samples = [];
  for (let run=0; run<4; run++) {
    const names = Object.keys(variants);
    const order = names.slice(run).concat(names.slice(0,run));
    for (const kind of order) {
      await new Promise(requestAnimationFrame);
      Object.assign(meter,{pixels:0,strips:0,clear:0,sample:0,resolve:0,copy:0,tests:0});
      const start = now();
      draw(theDoc,variants[kind],canvas,vt);
      const ms = now()-start;
      if (run) samples.push({kind,ms,...meter});
    }
  }
  const check = document.createElement('canvas');
  check.width = canvas.width;
  check.height = canvas.height;
  check.getContext('2d', {willReadFrequently:true});
  const changed = compare(check,vt,variants,draw);
  return {f,zoom,changed,samples};
}
async function measure() {
  const results = [];
  const profiler = renderer();
  for (const f of [1,150,311,540,750,1001]) {
    const variants = layers(await theDoc.decodeFrame(f));
    for (const zoom of [1,2,4]) results.push(await trial(profiler,variants,f,zoom));
  }
  return {results};
}
