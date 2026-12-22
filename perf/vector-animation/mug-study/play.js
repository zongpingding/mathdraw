// Count draw completions, not monitor presentations or display refreshes.
const raf = () => new Promise(requestAnimationFrame);
async function observe(frame, level) {
  el('scrubber').value = frame;
  el('scrubber').dispatchEvent(new Event('input'));
  await raf();
  el('reset').click();
  await raf();
  for (let n=0; n<level; n++) {
    el('canvas').dispatchEvent(new WheelEvent('wheel',{deltaY:-1,cancelable:true}));
  }
  await raf();
  el('play').click();
  const warm = now();
  while (now()-warm < 450) await raf();
  stat.frames = [];
  stat.decodes = [];
  active = true;
  const start = now();
  while (now()-start < 3500) await raf();
  const end = now();
  active = false;
  el('play').click();
  await raf();
  return {frame,level,start,end,frames:stat.frames,decodes:stat.decodes};
}
async function measure() {
  const steps = [];
  for (const level of [0,6]) steps.push(await observe(235,level));
  return {steps,deflateCalls:marks.deflateCalls};
}
