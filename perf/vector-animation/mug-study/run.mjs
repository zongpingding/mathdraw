import {existsSync, readFileSync, writeFileSync} from 'node:fs';
import {launch,openPage} from './chrome.mjs';
const dir = new URL('.', import.meta.url);
const source = file => readFileSync(new URL(file, dir), 'utf8');
const root = 'target/mdva-mug-study/';
const cases = {
  original:'review/mug-to-torus/mug.html',
  rust:'target/mdva-p0/other/review/mug-to-torus/mug.html',
  haskell:'review/mdva-p0/mug-1200.html',
  before:root + 'haskell-before.html',
  native:root + 'native.html',
  stream:root + 'stream.html',
  replay:root + 'replay.html',
  faces:root + 'control-faces.html',
  smooth:root + 'control-smooth.html',
  fixedSample:'target/mdva-p0/mug-smooth/review/mug-haskell/sample.html',
  flatSample:'target/mdva-p0/mug-refactor/review/mug-haskell/sample.html',
  fixed:root+'refactor/fixed.html',
  flat:root+'refactor/flat.html',
  rewrap:root+'refactor/rewrap.html',
  paths:root+'refactor/paths.html',
  spheres:root+'refactor/spheres.html',
  uv:root+'refactor/uv.html',
  gradient:root+'refactor/gradient.html',
};
if (!existsSync(cases.original)) cases.original = root + 'original.html';
if (!existsSync(cases.haskell)) cases.haskell = 'target/mdva-p0/final-long/review/mug-haskell/full.html';
const [mode = 'load', names = 'original,rust,haskell,before', rounds = '1', scale = '1'] = process.argv.slice(2);
if (mode === 'default') {
  process.env.GPU = '1';
  await run('zoom','rust,haskell',1,1);
  await run('play','rust,haskell',1,1);
} else if (mode === 'replay') {
  await run('load','rust,replay',4,1);
  await run('zoom','rust,replay',2,1);
  await run('play','rust,replay',2,1);
} else if (mode === 'visual') {
  await run('view','faces,smooth',1,1);
  await run('phase','haskell',1,1);
} else if (mode === 'suite') {
  await run('zoom', 'original,rust,haskell,before', 2, 1);
  await run('decode', 'original,rust,haskell,before,stream', 2, 1);
  await run('play', 'original,rust,haskell,before,stream', 2, 1);
  await run('zoom', 'rust,haskell', 1, 2);
} else {
  await run(mode,names,rounds,scale);
}
async function run(mode,names,rounds,scale) {
  const selected = names.split(',');
  const init = source('probe.js') + (mode === 'load' ? '' : source(mode+'.js'));
  const browser = launch();
  const log = {version:await browser.call('Browser.getVersion'),mode,dpr:+scale,gpu:!!process.env.GPU,samples:[]};
  if (log.gpu) {
    const gpu = (await browser.call('SystemInfo.getInfo')).gpu;
    log.renderer = gpu.auxAttributes.glRenderer;
    log.canvas = gpu.featureStatus['2d_canvas'];
  }
  const filename = root + mode + '-' + selected.join('-') + '-dpr' + scale + (log.gpu ? '-gpu' : '') + '.json';
  async function test(name, run) {
    const {evaluate,close} = await openPage(browser,cases[name],init,+scale);
    try {
      const boot = await evaluate('marks');
      const result = mode === 'load' ? {} : await evaluate('measure()');
      if (mode === 'view' || mode === 'gallery') saveImages(name,result);
      log.samples.push({name,run,boot,result});
      console.log(name,run,'first frame ms',boot.submitted.toFixed(1),'DEFLATE calls',boot.deflateCalls,
        JSON.stringify(result).slice(0,125));
      writeFileSync(filename,JSON.stringify(log,null,1)+'\n');
    } finally { await close(); }
  }
  try {
    for (let run=0;run<Number(rounds);run++) {
      const order = selected.slice(run%selected.length).concat(selected.slice(0,run%selected.length));
      for (const name of order) await test(name,run);
    }
  } finally { await browser.close(); }
}
function saveImages(name,result) {
  for (const [id,image] of Object.entries(result)) {
    const png = Buffer.from(image.split(',')[1], 'base64');
    writeFileSync(root + name + '-' + id + '.png', png);
    result[id] = png.length;
  }
}
