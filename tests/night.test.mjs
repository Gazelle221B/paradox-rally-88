import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { loadNight, renderSize } from '../web/night.js';
test('render resolution respects the quality ceiling without stretching the view', () => {
  assert.deepEqual(renderSize(3840, 2160, 1, false), [2560, 1440]);
  assert.deepEqual(renderSize(1920, 1080, 1, true), [1280, 720]);
  assert.deepEqual(renderSize(900, 900, 2, true), [720, 720]);
  assert.deepEqual(renderSize(960, 540, 1.5, false), [1440, 810]);
  assert.deepEqual(renderSize(0, 0, 1, true), [1, 1]);
});
function fixture({ enabled = true, high = true, light = false, bc = true, bad = false } = {}) {
  const calls = [], requests = [];
  const document = { baseURI: 'http://127.0.0.1:7388/', querySelector(selector) {
    return selector.includes('night-hi') ? (high ? { content: '1' } : null) : selector.includes('local-night') && enabled ? { content: '1' } : null;
  } };
  const game = { supports_bc: () => bc, wants_hi: () => !light, load_night: (...pair) => calls.push(['base', pair.length]), upgrade_night: (...pair) => calls.push(['hi', pair.length]) };
  const options = { document, fetch: async url => {
    requests.push(url);
    return { ok: !bad, headers: { get: () => '3' }, arrayBuffer: async () => new Uint8Array([1, 2, 3]).buffer };
  } };
  return { game, options, calls, requests };
}
test('absent opt-in causes no requests or GPU access', async () => {
  const f = fixture({ enabled: false });
  const result = await loadNight({}, f.options);
  await result.upgrade();
  assert.equal(result.state.loaded, false);
  assert.deepEqual(f.requests, []);
});
test('base pair installs before high pair and upgrade occurs once', async () => {
  const f = fixture();
  const result = await loadNight(f.game, f.options);
  assert.deepEqual(f.calls, [['base', 2]]);
  assert.equal(f.requests.length, 2);
  assert.equal(result.state.bytes, 6);
  await Promise.all([result.upgrade(), result.upgrade()]);
  assert.deepEqual(f.calls, [['base', 2], ['hi', 2]]);
  assert.equal(f.requests.length, 4);
  assert.equal(result.state.hiBytes, 6);
  assert.equal(result.state.hi, true);
});
test('light quality and absent high marker do not request high packs', async () => {
  for (const setup of [{ light: true }, { high: false }]) {
    const f = fixture(setup);
    const result = await loadNight(f.game, f.options);
    await result.upgrade();
    assert.equal(f.requests.length, 2);
  }
});
test('unsupported BC stops before fetch and failure does not partially install', async () => {
  const f = fixture({ bc: false });
  await assert.rejects(loadNight(f.game, f.options), /対応/);
  assert.equal(f.requests.length, 0);
  const failed = fixture({ bad: true });
  await assert.rejects(loadNight(failed.game, failed.options), /読み込み/);
  assert.deepEqual(failed.calls, []);
});

function release(names, damage) {
  const hash = data => createHash('sha256').update(data).digest('hex');
  const files = new Map(), requests = [], calls = [];
  const rows = names.map((name, i) => {
    const data = Buffer.from([i + 1]), sha256 = hash(data), file = `assets/${name}.${sha256}.pak`;
    files.set(file, name === damage ? Buffer.from([99]) : data);
    return { name, file, bytes: 1, sha256 };
  });
  const list = Buffer.from(JSON.stringify({ v: 1, files: rows })), manifest = `manifest.${hash(list)}.json`;
  files.set(manifest, list);
  const document = { baseURI: 'https://example.test/pr88/', querySelector: s => s.includes('pr88-manifest') ? { content: './' + manifest } : null };
  const note = name => (...packs) => calls.push([name, packs.map(p => p[0])]);
  const game = { supports_bc: () => true, wants_hi: () => true, load_night: note('night'), load_expedition: note('trip'),
    upgrade_night: note('night-hi'), upgrade_expedition: note('trip-hi') };
  const fetch = async url => {
    const name = new URL(url).pathname.replace('/pr88/', ''), data = files.get(name);
    requests.push(name);
    return { ok: !!data, headers: { get: () => data?.length }, arrayBuffer: async () => data };
  };
  return { game, calls, requests, options: { document, fetch } };
}
const all = ['car-2', 'era-1980', 'era-ancient', 'buddy-default'];
test('a release loads every listed scene pack through the manifest', async () => {
  const f = release([...all, ...all.map(id => id + '-hi')]);
  const result = await loadNight(f.game, f.options);
  assert.deepEqual(f.calls, [['night', [1, 2]], ['trip', [3, 4]]]);
  await result.upgrade();
  assert.deepEqual(f.calls.slice(2), [['night-hi', [5, 6]], ['trip-hi', [7, 8]]]);
  assert.ok(f.requests.slice(1).every(name => /^assets\/[a-z0-9-]+\.[a-f0-9]{64}\.pak$/.test(name)));
});
test('a release without scene packs stays on the plain scene, and damage installs nothing', async () => {
  const plain = release(['companion']);
  assert.equal((await loadNight(plain.game, plain.options)).state.loaded, false);
  assert.equal(plain.requests.length, 1);
  const bad = release(all, 'era-1980');
  await assert.rejects(loadNight(bad.game, bad.options), /一致/);
  assert.deepEqual(bad.calls, []);
});
