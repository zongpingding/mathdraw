// Trigger the real wheel handler on a paused frame. The label changes after drawCurrent renders.
const raf = () => new Promise(requestAnimationFrame);
function action(trigger) {
  return new Promise(resolve => {
    done = resolve;
    startWheel = now();
    trigger();
  });
}
function wheel(deltaY) {
  el('canvas').dispatchEvent(new WheelEvent('wheel',{deltaY, cancelable:true}));
}
async function seek(index) {
  await action(() => {
    el('scrubber').value = index;
    el('scrubber').dispatchEvent(new Event('input'));
  });
  await action(() => el('reset').click());
  await raf();
}
async function atZoom(frame, level, events) {
  for (let k=0; k<level; k++) wheel(-1);
  await raf();
  const before = marks.decoded;
  for (let trial=0;trial<10;trial++) {
    const start = now();
    const [ms,label] = await action(() => wheel(trial%2 ? 1 : -1));
    await raf();
    if (trial < 2) continue;
    events.push({frame, level, percent:Number(/(\d+)%/.exec(label)[1]),
      ms, toRaf:now()-start});
  }
  if (marks.decoded !== before) throw new Error('Unexpected frame re-decode');
  await action(() => el('reset').click());
}
async function measure() {
  const events = [];
  for (const f of [1,150,311,540,750,1001]) {
    await seek(f);
    for (const level of [0,6,12]) await atZoom(f,level,events);
  }
  return {events,decodes:marks.decoded,deflateCalls:marks.deflateCalls};
}
