// Empty the render workload: time the player's unchanged decoder without canvas operations.
async function measure() {
  const proto = MdvaPlayer.MdvaDocument.prototype;
  let parse = 0, mixed = 0, mixedCalls = 0;
  function timer(method, add) {
    const old = proto[method];
    if (!old) return;
    proto[method] = function(...args) {
      const start = now();
      const result = old.apply(this,args);
      add(now()-start);
      return result;
    };
  }
  timer('_parseFrameOps', ms => {parse += ms;});
  timer('_mixedTriangles', ms => {mixed += ms; mixedCalls++;});
  const timing = [];
  for (let n=-20;n<180;n++) {
    const frame = (n * 7 + 1200) % 1200;
    parse = mixed = mixedCalls = 0;
    const start = now();
    const result = await theDoc.decodeFrame(frame);
    const total = now()-start;
    if (n < 0) continue;
    timing.push({frame,ops:result.ops.length,total,parse,mixed,mixedCalls});
  }
  return {timing,deflateCalls:marks.deflateCalls};
}
