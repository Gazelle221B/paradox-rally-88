// 分離のための読み込み直しが、1回で止まることを、作り物のブラウザで確かめる。
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { build } from 'esbuild';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { runInNewContext } from 'node:vm';

const words = JSON.parse(await readFile(new URL('../data/text/ja.json', import.meta.url), 'utf8')).shell;
const base = 'https://owner.example/paradox-rally-88/';
const { outputFiles } = await build({
  entryPoints: [fileURLToPath(new URL('../web/pages-start.js', import.meta.url))],
  bundle: true, format: 'iife', write: false, external: ['./bridge.js'],
});
const script = outputFiles[0].text.replace('import("./bridge.js")', 'loadGame()');

async function visit({ isolated = false, state = null, controlled = false, type = 'navigate', gpu = {}, refuse = false } = {}) {
  const calls = [];
  const elements = { loading: {}, progress: {}, retry: { hidden: true, focus() {} } };
  const window = { crossOriginIsolated: isolated };
  window.top = window;
  const history = { state, replaceState(value) { this.state = value; } };
  runInNewContext(script, {
    URL, setTimeout, clearTimeout, window, history,
    console: { error() {} },
    document: { getElementById: id => elements[id] },
    location: { href: base + '?workers=2', reload: () => calls.push('reload') },
    performance: { getEntriesByType: () => [{ type }] },
    navigator: { gpu, serviceWorker: {
      controller: controlled ? { scriptURL: base + 'pr88-sw.js' } : null,
      async register(url, { scope }) {
        calls.push(`register ${url} ${scope}`);
        if (refuse) throw Error('refused');
        return { active: {} };
      },
    } },
    loadGame: async () => ({ play: async () => calls.push('play') }),
  });
  await new Promise(resolve => setTimeout(resolve));
  return { calls, history, message: elements.retry.hidden ? null : elements.progress.textContent };
}

test('分離されていれば、登録も読み込み直しもせずに始める', async () => {
  const { calls, history } = await visit({ isolated: true, state: { pr88IsolationReload: true } });
  assert.deepEqual(calls, ['play']);
  assert.equal(history.state, null);
});

test('分離されていなければ、Service Worker を登録して、1回だけ読み込み直す', async () => {
  const first = await visit();
  assert.deepEqual(first.calls, [`register ${base}pr88-sw.js ${base}`, 'reload']);
  for (const again of [{ state: first.history.state }, { controlled: true, type: 'reload' }]) {
    const { calls, message } = await visit(again);
    assert.deepEqual(calls, []);
    assert.equal(message, words.notIsolated);
  }
});

test('登録できないときと、WebGPU が無いときは、理由を出して止まる', async () => {
  const refused = await visit({ refuse: true });
  assert.ok(!refused.calls.includes('reload'));
  assert.equal(refused.message, words.notIsolated);
  assert.equal((await visit({ gpu: null })).message, words.noWebgpu);
});
