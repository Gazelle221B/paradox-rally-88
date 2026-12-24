import assert from 'node:assert/strict';
import { mkdir, mkdtemp, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join, relative } from 'node:path';
import test from 'node:test';
import { packageWeb } from '../tools/package-web.mjs';

test('入力フォルダや、別の場所の dist/ を作り直さない', async () => {
  const pkg = join(tmpdir(), 'pr88-check', 'pkg');
  for (const dist of [pkg, dirname(pkg), join(pkg, 'dist')]) {
    await assert.rejects(packageWeb({ pkg, dist }), /出力先/);
  }
});

test('dist/ には、一覧のファイルだけが入り、前の残りは消える', async t => {
  const work = await mkdtemp(join(tmpdir(), 'pr88-package-'));
  t.after(() => rm(work, { recursive: true }));
  const pkg = join(work, 'pkg'), dist = join(work, 'dist');
  const put = async (path, body) => {
    await mkdir(dirname(path), { recursive: true });
    await writeFile(path, body);
  };
  const threads = 'snippets/wasm-bindgen-rayon-0123456789abcdef/src/workerHelpers.no-bundler.js';
  await put(join(pkg, 'pr88.js'), `import { startWorkers } from './${threads}';\n`);
  await put(join(pkg, 'pr88_bg.wasm'), 'wasm');
  await put(join(pkg, threads), '');
  await put(join(pkg, 'snippets/wasm-bindgen-rayon-00000000000000ff/src/workerHelpers.no-bundler.js'), '古い');
  await put(join(pkg, 'car.pak'), '素材');
  await put(join(dist, 'old.js'), '古い');

  const dev = await packageWeb({ pkg, dist });
  assert.equal(dev.size, 14);
  assert.ok(dev.has('dev.js') && dev.has('dev.css'));
  assert.match(new TextDecoder().decode(dev.get('bridge.js')), /dev\.js/);
  const release = await packageWeb({ pkg, dist, dev: false });
  assert.doesNotMatch(new TextDecoder().decode(release.get('bridge.js')), /dev\.(js|css)|mountDev/);

  const files = (await readdir(dist, { recursive: true, withFileTypes: true }))
    .filter(entry => entry.isFile())
    .map(entry => relative(dist, join(entry.parentPath, entry.name)).replaceAll('\\', '/'));
  assert.deepEqual(files.sort(), [
    'audio-worklet.js', 'bridge.js', 'icon.svg', 'index.html', 'manifest.json', 'menu.css', 'pages-start.js',
    'pkg/pr88.js', 'pkg/pr88_bg.wasm', 'pkg/' + threads, 'pr88-sw.js', 'style.css',
  ]);
  await put(join(pkg, 'pr88.js'), 'export class Game { apply_tuning() {} }');
  await assert.rejects(packageWeb({ pkg, dist, dev: false }), /開発用 wasm/);
});
