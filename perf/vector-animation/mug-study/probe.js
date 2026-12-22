// Injected before navigation. The original player's initial frame pauses after submission.
const now = () => performance.now();
const el = id => document.getElementById('mdva-' + id);
const marks = {deflateCalls:0, decoded:0};
const stat = {decodes:[], frames:[]};
let done, active = false, startWheel;
window.onerror = message => { window.problem = String(message); };
window.onunhandledrejection = e => { window.problem = String(e.reason); };
const script = Object.getOwnPropertyDescriptor(HTMLScriptElement.prototype, 'textContent');
if (script?.get) {
  Object.defineProperty(HTMLScriptElement.prototype, 'textContent', {...script, get() {
    if (this.id !== 'mdva-data' || marks.dataStart) return script.get.call(this);
    marks.dataStart = now();
    const result = script.get.call(this);
    marks.dataEnd = now();
    marks.characters = result.length;
    return result;
  }});
}
const original = Object.getOwnPropertyDescriptor(Node.prototype, 'textContent');
Object.defineProperty(Node.prototype, 'textContent', {
  ...original,
  get() {
    if (this.id !== 'mdva-data' || marks.dataStart) return original.get.call(this);
    marks.dataStart = now();
    const result = original.get.call(this);
    marks.dataEnd = now();
    marks.characters = result.length;
    return result;
  },
  set(value) {
    original.set.call(this, value);
    if (this.id === 'mdva-frame-label') submitted(value);
    if (this.id === 'mdva-status' && /error/i.test(value)) window.problem = value;
  }
});
function submitted(value) {
  const when = now();
  if (!marks.submitted) {
    marks.submitted = when;
    marks.label = value;
    const canvas = el('canvas');
    marks.canvas = [canvas.width,canvas.height];
    el('play').click();
    requestAnimationFrame(() => {
      marks.nextRaf = now();
      const nav = performance.getEntriesByType('navigation')[0];
      marks.responseEnd = nav.responseEnd;
      marks.domInteractive = nav.domInteractive;
      requestAnimationFrame(() => { window.testReady = true; });
    });
  }
  if (active) stat.frames.push([when, parseInt(value,10)-1, marks.decoded]);
  if (done) {
    const finish = done;
    done = null;
    finish([when-startWheel, value]);
  }
}
const nativeAtob = window.atob.bind(window);
window.atob = text => {
  marks.atobStart = now();
  const result = nativeAtob(text);
  marks.atobEnd = now();
  return result;
};
if (typeof Uint8Array.fromBase64 === 'function') {
  const convert = Uint8Array.fromBase64.bind(Uint8Array);
  Uint8Array.fromBase64 = text => {
    marks.nativeStart = now();
    const result = convert(text);
    marks.nativeEnd = now();
    return result;
  };
}
if (window.DecompressionStream) {
  const Stream = window.DecompressionStream;
  window.DecompressionStream = class extends Stream {
    constructor(type) {
      super(type);
      marks.deflateCalls++;
    }
  };
}
document.addEventListener('DOMContentLoaded', () => {
  marks.dom = now();
  const proto = MdvaPlayer.MdvaDocument.prototype;
  const decode = proto.decodeFrame;
  proto.decodeFrame = async function(index) {
    const start = now();
    if (!marks.decoded) {
      marks.decodeStart = start;
      marks.size = this.bytes.byteLength;
      marks.header = this.header;
      window.theDoc = this;
    }
    marks.decoded++;
    const result = await decode.call(this, index);
    const end = now();
    if (!marks.decodeEnd) marks.decodeEnd = end;
    if (active) stat.decodes.push([start, end, index]);
    return result;
  };
});
