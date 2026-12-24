import assert from 'node:assert/strict';
import test from 'node:test';
import { createHash, webcrypto } from 'node:crypto';
import { loadSongs } from '../web/songs.js';

const hash = data => createHash('sha256').update(data).digest('hex');
function fixture({ local = false, corrupt = false, omit = false, duplicate = false } = {}) {
  const files = new Map(), calls = [], installed = [];
  const rows = ['eighties', 'ancient'].map((id, i) => {
    const data = Buffer.from([i, 2, 3]);
    const sha256 = hash(data), file = `assets/song-${id}.${sha256}.pak`;
    files.set(file, corrupt ? Buffer.from([9]) : data);
    files.set(`assets/song-${id}.pak`, data);
    return { name: `song-${id}`, file, bytes: data.length, sha256 };
  });
  if (omit) rows.pop();
  if (duplicate) rows.push(rows[0]);
  const manifest = Buffer.from(JSON.stringify({ v: 1, files: rows }));
  const manifestName = `manifest.${hash(manifest)}.json`;
  files.set(manifestName, manifest);
  const meta = local ? { local: '1' } : { manifest: './' + manifestName };
  const document = { baseURI: 'http://localhost/sub-path/index.html', querySelector: selector => {
    const content = selector.includes('local-songs') ? meta.local : meta.manifest;
    return content === undefined ? null : { content };
  } };
  const fetch = async url => {
    calls.push(url);
    const data = files.get(new URL(url).pathname.replace('/sub-path/', ''));
    return { ok: !!data, headers: { get: () => data?.length }, arrayBuffer: async () => data };
  };
  const wasm = { speakersSongs: (...packs) => installed.push(packs) };
  return { files, meta, calls, installed, wasm, options: { document, fetch, crypto: webcrypto } };
}

test('ordinary checkout never fetches absent songs', async () => {
  const f = fixture(); delete f.meta.manifest;
  const result = await loadSongs(f.wasm, f.options);
  assert.deepEqual(result.ids, []); assert.equal(result.error, null);
  assert.equal(f.calls.length, 0); assert.equal(f.installed.length, 0);
});

test('release verifies manifest and both hashed packs under a subdirectory', async () => {
  const f = fixture(), result = await loadSongs(f.wasm, f.options);
  assert.equal(result.error, null); assert.deepEqual(result.ids, ['eighties', 'ancient']);
  assert.equal(result.bytes, 6); assert.equal(f.installed.length, 1);
  assert.ok(f.calls.every(url => url.startsWith('http://localhost/sub-path/')));
});

test('local opt-in loads fixed names as one pair', async () => {
  const f = fixture({ local: true }), result = await loadSongs(f.wasm, f.options);
  assert.equal(result.error, null); assert.equal(f.installed.length, 1);
  assert.equal(f.calls.length, 2);
});

test('missing, duplicate or damaged release song installs no partial pair', async () => {
  for (const option of [{ omit: true }, { duplicate: true }, { corrupt: true }]) {
    const f = fixture(option), result = await loadSongs(f.wasm, f.options);
    assert.ok(result.error); assert.deepEqual(result.ids, []); assert.equal(f.installed.length, 0);
  }
});

test('tampered manifest and external references fail before installation', async () => {
  const f = fixture();
  f.files.set(f.meta.manifest.slice(2), Buffer.from('{}'));
  assert.ok((await loadSongs(f.wasm, f.options)).error);
  f.meta.manifest = 'https://outside.invalid/manifest.json';
  assert.ok((await loadSongs(f.wasm, f.options)).error);
  assert.equal(f.calls.length, 1); assert.equal(f.installed.length, 0);
});

test('decoder failure returns a soft error', async () => {
  const f = fixture({ local: true });
  f.wasm.speakersSongs = () => { throw Error('bad Ogg'); };
  const result = await loadSongs(f.wasm, f.options);
  assert.equal(result.error, 'bad Ogg'); assert.deepEqual(result.ids, []);
});
