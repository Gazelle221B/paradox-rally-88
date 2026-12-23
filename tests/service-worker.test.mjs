// W-11。作り物の要求で、web/pr88-sw.js を試す。
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

const scope = 'https://owner.example/paradox-rally-88/';
const script = await readFile(new URL('../web/pr88-sw.js', import.meta.url), 'utf8');

function worker(response = new Response('中身')) {
  const handlers = {}, fetched = [];
  runInNewContext(script, {
    URL, Headers, Response,
    self: { registration: { scope }, addEventListener: (name, handler) => { handlers[name] = handler; } },
    fetch: async (request, options) => { fetched.push(options.cache); return response; },
  });
  const ask = (path, options) => {
    let answer;
    const request = { url: new URL(path, scope).href, method: 'GET', headers: new Headers(), ...options };
    handlers.fetch({ request, respondWith: value => { answer = value; } });
    return answer;
  };
  return { ask, fetched };
}

function isolated(headers) {
  assert.equal(headers.get('Cross-Origin-Embedder-Policy'), 'require-corp');
  assert.equal(headers.get('Cross-Origin-Resource-Policy'), 'same-origin');
  const policy = headers.get('Content-Security-Policy').split('; ');
  assert.ok(policy.includes("default-src 'none'"));
  assert.ok(policy.includes("connect-src 'self'"));
  assert.ok(!policy.some(rule => rule.startsWith('frame-src')));
}

test('ページに、分離の見出しと CSP が付き、中身は変わらない', async () => {
  for (const path of ['', '?workers=2', 'index.html']) {
    const page = await worker(new Response('頁', { headers: { 'Content-Type': 'text/html' } })).ask(path, { mode: 'navigate' });
    isolated(page.headers);
    assert.equal(page.headers.get('Cross-Origin-Opener-Policy'), 'same-origin');
    assert.equal(page.headers.get('Content-Type'), 'text/html');
    assert.equal(await page.text(), '頁');
  }
});

test('ワーカーにも、COOP のほかは同じ見出しが付く', async () => {
  for (const destination of ['worker', 'sharedworker', 'audioworklet']) {
    const { headers } = await worker().ask('audio-worklet.js', { destination });
    isolated(headers);
    assert.equal(headers.get('Cross-Origin-Opener-Policy'), null);
  }
});

test('ほかのファイルは、回線で確かめ直すだけで、分離の見出しも CSP も足さない', async () => {
  for (const path of ['bridge.js', 'pkg/pr88_bg.wasm', 'manifest.json', 'style.css']) {
    const { ask, fetched } = worker(new Response('中身', { headers: { ETag: '"1"', 'Cache-Control': 'max-age=600' } }));
    const { headers } = await ask(path);
    assert.deepEqual(Object.fromEntries(headers),
      { 'cache-control': 'no-cache', 'content-type': 'text/plain;charset=UTF-8', etag: '"1"' });
    assert.deepEqual(fetched, ['no-cache']);
  }
});

test('Range つき、GET のほか、自分のパスの外、ほかのページには触らない', () => {
  const { ask, fetched } = worker();
  assert.equal(ask('pkg/pr88_bg.wasm', { headers: new Headers({ Range: 'bytes=0-31' }) }), undefined);
  assert.equal(ask('bridge.js', { method: 'POST' }), undefined);
  assert.equal(ask('../yoibi/', { mode: 'navigate' }), undefined);
  assert.equal(ask('../yoibi/bridge.js'), undefined);
  assert.equal(ask('https://elsewhere.example/paradox-rally-88/bridge.js'), undefined);
  assert.equal(ask('licenses/rust.html', { mode: 'navigate' }), undefined);
  assert.deepEqual(fetched, []);
});

test('失敗した応答と、一部だけの応答は、そのまま返す', async () => {
  for (const status of [206, 404, 500]) {
    const original = new Response('', { status });
    assert.equal(await worker(original).ask('', { mode: 'navigate' }), original);
  }
});
