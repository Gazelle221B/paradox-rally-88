import test from 'node:test';
import assert from 'node:assert/strict';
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
