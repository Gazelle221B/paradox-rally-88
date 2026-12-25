import assert from 'node:assert/strict';
import test from 'node:test';
import { createHash, webcrypto } from 'node:crypto';
import { ALL_SONG_IDS, loadMoreSongs, loadSongs, pickRotationIds, rotateRaceSongs, SESSION_CAP } from '../web/songs.js';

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
    const content = selector.includes('local-songs') ? meta.local : selector.includes('local-calls') ? meta.companion : meta.manifest;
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

test('local companion loads independently and does not change song byte count', async () => {
  const f = fixture({ local: true });
  f.meta.companion = '1';
  f.files.set('assets/companion.pak', Buffer.from([8, 8, 8, 8]));
  let installed = 0;
  f.wasm.speakersCalls = bytes => { installed++; assert.equal(bytes.length, 4); };
  const result = await loadSongs(f.wasm, f.options);
  assert.equal(result.calls.loaded, true);
  assert.equal(result.calls.bytes, 4);
  assert.equal(result.bytes, 6);
  assert.equal(installed, 1);
  delete f.meta.local;
  f.calls.length = 0;
  const alone = await loadSongs(f.wasm, f.options);
  assert.deepEqual(alone.ids, []);
  assert.equal(alone.calls.loaded, true);
  assert.equal(alone.bytes, 0);
  assert.equal(f.calls.length, 1);
});

test('broken or oversized companion does not stop songs, an unlisted release companion is never fetched', async () => {
  const f = fixture({ local: true });
  f.meta.companion = '1';
  f.files.set('assets/companion.pak', Buffer.from([1]));
  f.wasm.speakersCalls = () => { throw Error('bad companion'); };
  const broken = await loadSongs(f.wasm, f.options);
  assert.equal(broken.calls.error, 'bad companion');
  assert.equal(broken.error, null);
  assert.equal(broken.ids.length, 2);
  f.files.set('assets/companion.pak', Buffer.alloc(12_000_001));
  const huge = await loadSongs(f.wasm, f.options);
  assert.match(huge.calls.error, /予算/);
  assert.equal(huge.error, null);
  const release = fixture();
  release.meta.companion = '1';
  const publicResult = await loadSongs(release.wasm, release.options);
  assert.equal(publicResult.calls.loaded, false);
  assert.ok(release.calls.every(url => !url.includes('companion')));
});

test('missing optional companion is silent and song failure still permits companion', async () => {
  const f = fixture({ local: true });
  f.meta.companion = '1';
  const fetch = f.options.fetch;
  f.options.fetch = async url => url.endsWith('companion.pak') ? { ok: false, status: 404 } : fetch(url);
  const missing = await loadSongs(f.wasm, f.options);
  assert.deepEqual(missing.calls, { loaded: false, bytes: 0, error: null });
  assert.equal(missing.error, null);
  f.options.fetch = fetch;
  f.files.set('assets/companion.pak', Buffer.from([1]));
  f.files.delete('assets/song-ancient.pak');
  let installed = 0;
  f.wasm.speakersCalls = () => installed++;
  const result = await loadSongs(f.wasm, f.options);
  assert.ok(result.error);
  assert.equal(result.calls.loaded, true);
  assert.equal(installed, 1);
});

function withMore(f, options) {
  const ids = ['nearfuture', 'future'], added = [];
  f.wasm.speakersSong = (id, data) => { added.push([id, data.length]); };
  const query = options.document.querySelector;
  options.document.querySelector = s => s.includes('local-extra') ? { content: ids.join(',') } : query(s);
  ids.forEach((id, i) => f.files.set(`assets/song-${id}.pak`, Buffer.alloc(i + 4)));
  return added;
}

test('later songs are optional, listed only, and one failure does not stop the rest', async () => {
  const f = fixture({ local: true }), added = withMore(f, f.options);
  let progress;
  const more = await loadMoreSongs(f.wasm, { ...f.options, rotation: 0, progress: m => { progress = m; } });
  assert.equal(progress, more);
  assert.deepEqual(more, { ids: ['nearfuture', 'future'], available: ['nearfuture', 'future'], rotation: 0, bytes: 9, errors: [], done: true });
  assert.deepEqual(added, [['nearfuture', 4], ['future', 5]]);
  assert.equal(f.calls.length, 2, '一覧に無い曲は取りに行かない');
  f.files.delete('assets/song-nearfuture.pak');
  const rest = await loadMoreSongs(f.wasm, { ...f.options, rotation: 0 });
  assert.deepEqual(rest.ids, ['future']);
  assert.equal(rest.errors.length, 1);
});

test('rotation caps resident songs at SESSION_CAP, skips resident tracks, and plays all 25 active songs', async () => {
  assert.equal(ALL_SONG_IDS.length, 27);
  const avail = ALL_SONG_IDS.slice(2);
  assert.deepEqual(
    pickRotationIds(avail, 0),
    ['nearfuture', 'modern', 'future', 'hinrg', 'ancient2', 'nearfuture-ja', 'ukgarage', 'electroclash'],
  );
  const seen = new Set(['eighties', 'ancient']);
  for (let wave = 0; wave < 7; wave++) {
    const ids = pickRotationIds(avail, wave);
    assert.equal(ids.length, SESSION_CAP - 2);
    for (const id of ids) seen.add(id);
  }
  assert.equal(seen.size, 25);
  assert.ok(!seen.has('medieval') && !seen.has('earlymodern'));

  const eraOf = Object.fromEntries([
    ['eighties', 'y1980'], ['ancient', 'ancient'], ['nearfuture', 'nearfut'], ['future', 'farfut'], ['modern', 'modern'],
    ...['hinrg', 'eighties-ja', 'hinrg-ja', 'citypop', 'citypop-ja', 'aor', 'aor-ja'].map(id => [id, 'y1980']),
    ['ancient2', 'ancient'],
    ...['nearfuture-ja', 'synthwave', 'synthwave-ja', 'vaporwave', 'vaporwave-ja'].map(id => [id, 'nearfut']),
    ...['ukgarage', 'eurobeat', 'futurefunk', 'jerseyclub'].map(id => [id, 'modern']),
    ...['electroclash', 'happyhardcore', 'ambientjungle'].map(id => [id, 'farfut']),
  ]);
  const residentMap = new Map([['y1980', 'hinrg'], ['ancient', 'ancient2'], ['nearfut', 'nearfuture-ja'], ['modern', 'ukgarage'], ['farfut', 'electroclash']]);
  const f = fixture({ local: true }), added = [];
  f.wasm.speakersSong = (id, data) => added.push([id, data.length]);
  const query = f.options.document.querySelector;
  f.options.document.querySelector = s => s.includes('local-extra') ? { content: avail.join(',') } : query(s);
  avail.forEach(id => f.files.set(`assets/song-${id}.pak`, Buffer.alloc(3)));

  // Rotate wave 1: ancient2 is already resident so only 4 tracks are fetched.
  const rotated = await rotateRaceSongs(f.wasm, 1, { ...f.options, resident: residentMap });
  assert.deepEqual(rotated.ids, ['eighties-ja', 'synthwave', 'eurobeat', 'happyhardcore']);
  assert.deepEqual(rotated.errors, []);
  assert.equal(added.length, 4);

  // Simulate 20 races advancing rotation once every 2 races (matching bridge.js + songs.rs::plan).
  const loaded = new Set(['eighties', 'ancient', 'nearfuture', 'modern', 'future', 'hinrg', 'ancient2', 'nearfuture-ja', 'ukgarage', 'electroclash']);
  const simResident = new Map([['y1980', 'hinrg'], ['ancient', 'ancient2'], ['nearfut', 'nearfuture-ja'], ['modern', 'ukgarage'], ['farfut', 'electroclash']]);
  const played = new Set();
  const tour = ['y1980', 'ancient', 'nearfut', 'modern', 'farfut'];
  let wave = 1;
  for (let turn = 0; turn < 20; turn++) {
    assert.ok(loaded.size <= SESSION_CAP);
    for (const era of tour) {
      const pool = ALL_SONG_IDS.filter(id => eraOf[id] === era && loaded.has(id));
      played.add(pool[turn % pool.length]);
    }
    if ((turn + 1) % 2 === 0) {
      const stepWasm = { speakersSong: id => loaded.add(id) };
      const r = await rotateRaceSongs(stepWasm, wave++, { ...f.options, resident: simResident });
      for (const id of loaded) {
        if (!['eighties', 'ancient', 'nearfuture', 'modern', 'future'].includes(id) && ![...simResident.values()].includes(id)) {
          loaded.delete(id);
        }
      }
      assert.ok(r.ids.every(id => id !== 'ancient2'), 'ancient2 stays resident without redundant reload');
    }
  }
  assert.equal(played.size, 25, `missing: ${ALL_SONG_IDS.slice(0, 25).filter(id => !played.has(id))}`);
});

test('a release checks the later songs against its manifest', async () => {
  const f = fixture(), added = withMore(f, f.options);
  const none = await loadMoreSongs(f.wasm, f.options);
  assert.deepEqual([none.ids, none.errors, added], [[], [], []]);
  const data = Buffer.from([7, 8]), sha256 = hash(data);
  const row = { name: 'song-future', file: `assets/song-future.${sha256}.pak`, bytes: 2, sha256 };
  const list = Buffer.from(JSON.stringify({ v: 1, files: [row] })), name = `manifest.${hash(list)}.json`;
  f.files.set(name, list); f.meta.manifest = './' + name;
  f.files.set(row.file, data);
  assert.deepEqual((await loadMoreSongs(f.wasm, f.options)).ids, ['future']);
  f.files.set(row.file, Buffer.from([7, 9]));
  const bad = await loadMoreSongs(f.wasm, f.options);
  assert.deepEqual(bad.ids, []); assert.equal(bad.errors.length, 1);
  assert.equal(added.length, 1);
});

test('a release loads the companion only from its manifest', async () => {
  const f = fixture(), data = Buffer.from([5, 6]), sha256 = hash(data);
  const row = { name: 'companion', file: `assets/companion.${sha256}.pak`, bytes: 2, sha256 };
  const list = Buffer.from(JSON.stringify({ v: 1, files: [row] })), name = `manifest.${hash(list)}.json`;
  f.files.set(name, list); f.files.set(row.file, data); f.meta.manifest = './' + name;
  const got = [];
  f.wasm.speakersCalls = bytes => got.push([...bytes]);
  assert.equal((await loadSongs(f.wasm, f.options)).calls.loaded, true);
  assert.deepEqual(got, [[5, 6]]);
  assert.equal(f.calls.filter(url => url.includes('manifest')).length, 1, '一覧は1回だけ取る');
});
