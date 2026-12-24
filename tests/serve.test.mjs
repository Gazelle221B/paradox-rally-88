import assert from 'node:assert/strict';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { get } from 'node:http';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { servePages } from '../tools/serve-pages.mjs';
import { serve } from '../tools/serve.mjs';

const folder = fileURLToPath(new URL('../web/', import.meta.url));

async function start(t, launch) {
  const app = await launch({ folder });
  t.after(() => app.close());
  // fetch は Host を変えられず、パスの .. も先に直すので、node:http で送る。
  const ask = (path, headers) => new Promise((resolve, reject) => {
    get({ host: '127.0.0.1', port: new URL(app.url).port, path, headers }, response => {
      response.resume();
      resolve({ status: response.statusCode, headers: response.headers });
    }).on('error', reject);
  });
  return { url: app.url, ask };
}

test('手元のサーバーは、Service Worker と同じ見出しを付ける', async t => {
  const { ask } = await start(t, serve);
  const { status, headers } = await ask('/?instrument=on');
  assert.equal(status, 200);
  assert.equal(headers['content-type'], 'text/html; charset=utf-8');
  assert.equal(headers['cross-origin-opener-policy'], 'same-origin');
  assert.equal(headers['cross-origin-embedder-policy'], 'require-corp');
  assert.equal(headers['cross-origin-resource-policy'], 'same-origin');
  const script = await readFile(new URL('../web/pr88-sw.js', import.meta.url), 'utf8');
  const policy = script.split("'Content-Security-Policy': ")[1].split('\n};')[0];
  assert.equal(headers['content-security-policy'], [...policy.matchAll(/"([^"]*)"/g)].map(match => match[1]).join(''));
});

test('配布版のサーバーは、サブパスだけに答え、分離の見出しも CSP も付けない', async t => {
  const { ask, url } = await start(t, servePages);
  assert.equal(new URL(url).pathname, '/paradox-rally-88/');
  const { status, headers } = await ask('/paradox-rally-88/');
  assert.equal(status, 200);
  assert.deepEqual(Object.keys(headers).filter(name => /^cross-origin|^content-security/.test(name)), []);
  assert.equal((await ask('/')).status, 404);
  assert.equal((await ask('/index.html')).status, 404);
});

test('ほかの名前で来た要求と、フォルダの外は断る', async t => {
  const { ask } = await start(t, serve);
  assert.equal((await ask('/', { Host: 'example.invalid' })).status, 403);
  for (const path of ['/../package.json', '/%2e%2e/package.json', '/..%2fpackage.json', '/..%5cpackage.json', '/pkg']) {
    assert.equal((await ask(path)).status, 404, path);
  }
});

test('曲の pak は assets 直下の通常名と配布名だけを読める', async t => {
  const root = await mkdtemp(join(tmpdir(), 'pr88-packs-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  await mkdir(join(root, 'assets', 'extra'), { recursive: true });
  const names = ['assets/song-local.pak', 'assets/song-test.' + '1'.repeat(64) + '.pak'];
  const denied = ['song-local.pak', 'assets/extra/song-test.pak', 'assets/song-test.123.pak'];
  for (const name of ['index.html', ...names, ...denied]) await writeFile(join(root, name), 'data');
  const { ask } = await start(t, () => serve({ folder: root }));
  for (const name of names) {
    const { status, headers } = await ask('/' + name);
    assert.equal(status, 200);
    assert.equal(headers['content-type'], 'application/octet-stream');
  }
  for (const name of denied) assert.equal((await ask('/' + name)).status, 404);
});

test('手元の2曲は指定したときだけ応答に入り、元のページと別の曲には触れない', async t => {
  const root = await mkdtemp(join(tmpdir(), 'pr88-local-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const songs = join(root, 'songs'), site = join(root, 'site');
  await mkdir(songs);
  await mkdir(site);
  await writeFile(join(site, 'index.html'), '<head></head>');
  await writeFile(join(songs,'song-eighties.pak'), 'eighties');
  await assert.rejects(serve({ folder: site, songs }));
  await writeFile(join(songs,'song-ancient.pak'), 'ancient');
  await writeFile(join(songs,'song-demo.pak'), 'unlisted');
  const { ask, url } = await start(t, () => serve({ folder: site, songs }));
  assert.match(await (await fetch(url)).text(), /pr88-local-songs/);
  assert.equal(await (await fetch(url + 'assets/song-ancient.pak')).text(), 'ancient');
  assert.equal((await ask('/assets/song-demo.pak')).status, 404);
  const plain = await start(t, () => serve({ folder: site }));
  assert.equal(await (await fetch(plain.url)).text(), '<head></head>');
  assert.equal((await plain.ask('/assets/song-eighties.pak')).status, 404);
});

test('手元の相棒だけでも開け、通常のサーバーからは見えない', async t => {
  const root = await mkdtemp(join(tmpdir(), 'pr88-calls-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const songs = join(root, 'songs'), site = join(root, 'site');
  await mkdir(songs);
  await mkdir(site);
  await writeFile(join(site, 'index.html'), '<head></head>');
  await writeFile(join(songs, 'companion.pak'), 'private companion');
  const { url } = await start(t, () => serve({ folder: site, songs }));
  const page = await (await fetch(url)).text();
  assert.match(page, /pr88-local-calls/);
  assert.doesNotMatch(page, /pr88-local-songs/);
  assert.equal(await (await fetch(url + 'assets/companion.pak')).text(), 'private companion');
  const plain = await start(t, () => serve({ folder: site }));
  assert.equal((await plain.ask('/assets/companion.pak')).status, 404);
  assert.equal(await readFile(join(site, 'index.html'), 'utf8'), '<head></head>');
});

test('local visual packs opt in as a complete pair and keep source HTML intact', async t => {
  const root = await mkdtemp(join(tmpdir(), 'pr88-night-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const songs = join(root, 'packs'), site = join(root, 'site');
  await mkdir(songs);
  await mkdir(site);
  await writeFile(join(site, 'index.html'), '<head></head>');
  await writeFile(join(songs, 'car-2.pak'), 'car');
  await assert.rejects(serve({ folder: site, songs }), /両方/);
  await writeFile(join(songs, 'era-1980.pak'), 'era');
  const base = await start(t, () => serve({ folder: site, songs }));
  const page = await (await fetch(base.url)).text();
  assert.match(page, /pr88-local-night/);
  assert.doesNotMatch(page, /pr88-local-night-hi/);
  assert.equal(await (await fetch(base.url + 'assets/car-2.pak')).text(), 'car');
  assert.equal(await readFile(join(site, 'index.html'), 'utf8'), '<head></head>');
  await writeFile(join(songs, 'car-2-hi.pak'), 'carhi');
  await writeFile(join(songs, 'era-1980-hi.pak'), 'erahi');
  const high = await start(t, () => serve({ folder: site, songs }));
  assert.match(await (await fetch(high.url)).text(), /pr88-local-night-hi/);
});
