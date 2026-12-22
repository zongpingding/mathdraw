// Use Chrome's private debugging pipe. No network listener or npm dependencies.
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

export function launch() {
  const dir = mkdtempSync(join(tmpdir(), 'mdva-profile-'));
  const args = ['--headless', '--disable-background-networking', '--no-first-run',
    '--no-default-browser-check', '--remote-debugging-pipe', '--disable-extensions',
    '--user-data-dir=' + dir, 'about:blank'];
  if (!process.env.GPU) args.unshift('--disable-gpu');
  const browser = spawn(process.env.CHROME || 'google-chrome', args, {
    stdio: ['ignore', 'ignore', 'pipe', 'pipe', 'pipe']
  });
  let serial = 0, buf = '', errors = '';
  const pending = new Map();
  browser.stderr.on('data', d => { errors = (errors + d).slice(-2000); });
  for (const stream of browser.stdio.slice(3)) {
    stream.on('error', err => { errors += err.message; });
  }
  browser.on('exit', () => {
    for (const item of pending.values()) item.reject(new Error(errors || 'Chrome closed'));
    pending.clear();
  });
  browser.stdio[4].setEncoding('utf8').on('data', d => {
    const msgs = (buf + d).split('\0');
    buf = msgs.pop();
    for (const msg of msgs) receive(JSON.parse(msg));
  });
  function receive(msg) {
    const item = pending.get(msg.id);
    if (!item) return;
    pending.delete(msg.id);
    if (msg.error) item.reject(new Error(JSON.stringify(msg.error)));
    else item.resolve(msg.result);
  }
  function call(method, params = {}, sessionId) {
    if (browser.exitCode !== null) throw new Error(errors);
    return new Promise((resolve, reject) => {
      const id = ++serial;
      pending.set(id, {resolve, reject});
      browser.stdio[3].write(JSON.stringify({id, method, params, sessionId}) + '\0');
    });
  }
  async function close() {
    if (browser.exitCode === null && !browser.signalCode) {
      const done = once(browser, 'exit');
      await call('Browser.close').catch(() => {});
      await done;
    }
    rmSync(dir, {recursive: true, force: true, maxRetries: 3});
  }
  return {call, close};
}

export async function openPage(browser, html, init, dpr) {
  const {targetId} = await browser.call('Target.createTarget', {url:'about:blank'});
  const {sessionId} = await browser.call('Target.attachToTarget', {targetId, flatten:true});
  const send = (name, params) => browser.call(name, params, sessionId);
  await send('Page.enable');
  await send('Emulation.setDeviceMetricsOverride', {
    width:1000, height:800, deviceScaleFactor:dpr, mobile:false
  });
  await send('Page.addScriptToEvaluateOnNewDocument', {source:init});
  const response = await send('Page.navigate', {url:pathToFileURL(html).href});
  if (response.errorText) throw new Error(response.errorText);
  const evaluate = async (expression) => {
    const msg = await send('Runtime.evaluate', {expression, awaitPromise:true,
      returnByValue:true, timeout:120000});
    if (msg.exceptionDetails) throw new Error(JSON.stringify(msg.exceptionDetails));
    return msg.result.value;
  };
  const close = () => browser.call('Target.closeTarget', {targetId});
  const deadline = Date.now() + 30000;
  while (Date.now() < deadline) {
    if (await evaluate('!!window.testReady')) return {evaluate, close};
    const trouble = await evaluate('window.problem');
    if (trouble) throw new Error(trouble);
    await new Promise(done => setTimeout(done, 50));
  }
  throw new Error('Startup timed out for ' + html);
}
