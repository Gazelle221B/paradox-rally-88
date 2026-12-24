// W-4。Playwright は各ページを常に手前とみなすので、この試験だけは、新しい
// Chrome のタブを直接切り替える。非表示の値もイベントも、本物だけを使う。
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { serve } from './serve.mjs';

const app = await serve({ folder: process.argv[2] });
const folder = await mkdtemp(join(tmpdir(), 'pr88-tabs-'));
const executable = process.env.CHROME_PATH ||
  join(process.env.ProgramFiles || '', 'Google', 'Chrome', 'Application', 'chrome.exe');
const chrome = spawn(executable, [
  '--headless=new', '--enable-gpu', '--no-first-run', '--no-default-browser-check',
  '--disable-background-networking', '--disable-sync', '--disable-component-update',
  '--no-proxy-server', '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1',
  '--user-data-dir=' + folder, '--remote-debugging-address=127.0.0.1', '--remote-debugging-port=0',
  'about:blank',
], { windowsHide: true, stdio: ['ignore', 'ignore', 'pipe'] });

async function connect() {
  const url = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(Error('Chrome の起動待ちが切れた')), 15000);
    chrome.once('error', e => { clearTimeout(timer); reject(e); });
    chrome.stderr.on('data', text => {
      const found = String(text).match(/DevTools listening on (ws:\/\/127[.]0[.]0[.]1:\d+\/devtools\/browser\/[a-z0-9-]+)/i);
      if (found) { clearTimeout(timer); resolve(found[1]); }
    });
  });
  const socket = new WebSocket(url);
  await once(socket, 'open');
  let seq = 0;
  const pending = new Map();
  socket.addEventListener('message', ({ data }) => {
    const reply = JSON.parse(data);
    pending.get(reply.id)?.(reply);
    pending.delete(reply.id);
  });
  return (method, params = {}, sessionId) => new Promise((resolve, reject) => {
    const id = ++seq;
    const timer = setTimeout(() => reject(Error(method + ' の返事が無い')), 10000);
    pending.set(id, reply => {
      clearTimeout(timer);
      if (reply.error) reject(Error(reply.error.message));
      else resolve(reply.result);
    });
    socket.send(JSON.stringify({ id, method, params, sessionId }));
  });
}

async function check(send) {
  const url = app.url + '?instrument=on&pilot=ideal&first88=off&workers=2';
  const tab = await send('Target.createTarget', { url });
  const { sessionId } = await send('Target.attachToTarget', { ...tab, flatten: true });
  async function until(condition) {
    let state;
    for (let i = 0; i < 150; i++) {
      const { result } = await send('Runtime.evaluate', {
        expression: '({hidden:document.hidden,...window.observePr88?.()})', returnByValue: true,
      }, sessionId);
      state = result.value;
      if (state && condition(state)) return state;
      await wait(100);
    }
    throw Error('待ち時間を超えた ' + condition + ' ' + JSON.stringify(state));
  }
  async function enter() {
    for (const type of ['keyDown', 'keyUp']) {
      await send('Input.dispatchKeyEvent', { type, key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 }, sessionId);
    }
  }

  await until(s => s.frame > 10 && !s.hidden);
  await enter();
  const running = await until(s => s.phase === 'running' && s.heard > 0 && s.ticks > 20);
  const other = await send('Target.createTarget', { url: 'about:blank', background: false });
  await send('Target.activateTarget', other);
  const hidden = await until(s => s.hidden && s.phase === 'paused' && s.audioState === 'suspended');
  await send('Target.activateTarget', tab);
  const back = await until(s => !s.hidden && s.frame > hidden.frame + 18);
  assert.equal(back.phase, 'paused');
  assert.equal(back.audioState, 'suspended');
  assert.equal(back.ticks, hidden.ticks);
  const key = performance.now();
  await enter();
  await until(s => s.phase === 'countdown');
  const next = await until(s => s.ticks > back.ticks && s.phase === 'running' && s.audioState === 'running');
  assert.ok(performance.now() - key > 1100);
  assert.ok(next.taken > back.taken);
  assert.ok(next.marksGeneration > running.marksGeneration);
  console.log('W-4 合格', { hidden: hidden.hidden, ticks: [hidden.ticks, back.ticks, next.ticks], audio: next.audioState });
}

let send;
const closed = new Promise(resolve => chrome.once('close', resolve));
try {
  send = await connect();
  await check(send);
} finally {
  if (send) await send('Browser.close').catch(() => chrome.kill());
  else chrome.kill();
  await closed;
  await app.close();
  if (dirname(folder) === tmpdir()) await rm(folder, { recursive: true, force: true, maxRetries: 3 });
}
