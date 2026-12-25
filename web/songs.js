import { openShelf } from './shelf.js';

// Packs are optional. Only an explicit local opt-in or a packaged release loads them.
const IDS = ['eighties', 'ancient'];
// 5時代すべての代表曲を先に揃える(slots 0..5)。
export const SESSION_CAP = 10;
export const CORE_MORE = ['nearfuture', 'modern', 'future'];
export const ROTATION_POOLS = {
  y1980: ['hinrg', 'eighties-ja', 'hinrg-ja', 'citypop', 'citypop-ja', 'aor', 'aor-ja'],
  ancient: ['ancient2'],
  nearfut: ['nearfuture-ja', 'synthwave', 'synthwave-ja', 'vaporwave', 'vaporwave-ja'],
  modern: ['ukgarage', 'eurobeat', 'futurefunk', 'jerseyclub'],
  farfut: ['electroclash', 'happyhardcore', 'ambientjungle'],
};
export const EXTRA_ERAS = ['medieval', 'earlymodern'];
const POOL_ORDER = ['y1980', 'ancient', 'nearfut', 'modern', 'farfut'];
export const ALL_SONG_IDS = [
  ...IDS,
  ...CORE_MORE,
  ...POOL_ORDER.flatMap(era => ROTATION_POOLS[era]),
  ...EXTRA_ERAS,
];
const MORE_IDS = ALL_SONG_IDS.filter(id => !IDS.includes(id));
const LIMIT = 12_000_000;
const ROTATION_KEY = 'pr88.songRotation';
const eraResident = new Map();

function readAndBumpRotation() {
  try {
    const raw = Number(globalThis.localStorage?.getItem(ROTATION_KEY));
    const current = Number.isInteger(raw) && raw >= 0 ? raw : 0;
    globalThis.localStorage?.setItem(ROTATION_KEY, String((current + 1) % 10000));
    return current;
  } catch {
    return 0;
  }
}

export function pickRotationIds(available, rotation = 0, limit = SESSION_CAP - IDS.length) {
  const has = new Set(available);
  const picked = [];
  for (const id of CORE_MORE) {
    if (picked.length < limit && has.has(id)) picked.push(id);
  }
  const wave = Math.max(0, Math.floor(rotation));
  for (const era of POOL_ORDER) {
    if (picked.length >= limit) break;
    const pool = ROTATION_POOLS[era].filter(id => has.has(id));
    if (pool.length) picked.push(pool[wave % pool.length]);
  }
  return picked;
}

export async function loadSongs(wasm, options = {}) {
  const calls = await loadCalls(wasm, options);
  const songs = await loadSongPair(wasm, options);
  return { ...songs, calls };
}

// 声は、手元の印か、配布一覧にあるときだけ読む。
export async function loadCalls(wasm, options = {}) {
  let bytes = 0;
  try {
    const doc = options.document ?? globalThis.document;
    const local = doc.querySelector('meta[name="pr88-local-calls"]')?.content === '1';
    const shelf = await openShelf('相棒', local && (() => true), options);
    if (!shelf?.has('companion')) return { loaded: false, bytes: 0, error: null };
    const data = await shelf.take('companion', LIMIT);
    bytes = data.length;
    wasm.speakersCalls(data);
    return { loaded: true, bytes, error: null };
  } catch (error) {
    if (error.status === 404) return { loaded: false, bytes: 0, error: null };
    return { loaded: false, bytes, error: String(error.message ?? error) };
  }
}

// The first pair, later rotating songs, and Jukebox share one rule for what a page may load.
export function songShelf(options = {}) {
  const doc = options.document ?? globalThis.document;
  const local = doc.querySelector('meta[name="pr88-local-songs"]')?.content === '1';
  const extra = (doc.querySelector('meta[name="pr88-local-extra"]')?.content ?? '').split(',').filter(Boolean);
  return openShelf('曲', local && (name => IDS.concat(extra).includes(name.slice(5))), options);
}

async function loadSongPair(wasm, options = {}) {
  const start = performance.now();
  let bytes = 0;
  const done = (ids, error) => ({ ids, bytes, loadMs: error === null && !ids.length && !bytes ? 0 : performance.now() - start, error });
  try {
    const shelf = await songShelf(options);
    if (!shelf || !IDS.some(id => shelf.has('song-' + id))) return done([], null);
    const packs = await Promise.all(IDS.map(async id => {
      const data = await shelf.take('song-' + id, LIMIT);
      bytes += data.length;
      return data;
    }));
    wasm.speakersSongs(...packs);
    return done([...IDS], null);
  } catch (error) {
    return done([], String(error.message ?? error));
  }
}

// The other songs arrive one by one while the game is already playable, capped at SESSION_CAP
// total decoded tracks so WASM stays well below its shared-memory limit.
export async function loadMoreSongs(wasm, options = {}) {
  const more = { ids: [], available: [], rotation: 0, bytes: 0, errors: [], done: false };
  const run = (async () => {
    try {
      const shelf = await songShelf(options);
      if (shelf) {
        for (const id of MORE_IDS) {
          if (shelf.has('song-' + id)) more.available.push(id);
        }
      }
      const rotation = options.rotation ?? (more.available.length > CORE_MORE.length ? readAndBumpRotation() : 0);
      more.rotation = rotation;
      const selected = pickRotationIds(more.available, rotation, SESSION_CAP - IDS.length);
      eraResident.clear();
      for (const id of selected) {
        try {
          const data = await shelf.take('song-' + id, LIMIT);
          wasm.speakersSong(id, data);
          more.bytes += data.length;
          more.ids.push(id);
          const era = POOL_ORDER.find(key => ROTATION_POOLS[key].includes(id));
          if (era) eraResident.set(era, id);
        } catch (error) { more.errors.push(id + ': ' + String(error.message ?? error)); }
      }
    } catch (error) { more.errors.push(String(error.message ?? error)); }
    more.done = true;
    return more;
  })();
  options.progress?.(more);
  return run;
}

// Rotate the non-core 5 resident slots between races so one browser session visits all 25 active-era songs.
// Already-resident songs (such as single-track pools like ancient2) are skipped instead of re-fetched.
export async function rotateRaceSongs(wasm, wave, options = {}) {
  const loaded = [];
  const errors = [];
  const tracking = options.resident ?? eraResident;
  try {
    const shelf = await songShelf(options);
    if (!shelf) return { ids: loaded, errors };
    const step = Math.max(0, Math.floor(wave));
    for (const era of POOL_ORDER) {
      const pool = ROTATION_POOLS[era].filter(id => shelf.has('song-' + id));
      if (!pool.length) continue;
      const id = pool[step % pool.length];
      if (tracking.get(era) === id) continue;
      try {
        const data = await shelf.take('song-' + id, LIMIT);
        wasm.speakersSong(id, data);
        tracking.set(era, id);
        loaded.push(id);
      } catch (error) { errors.push(id + ': ' + String(error.message ?? error)); }
    }
  } catch (error) { errors.push(String(error.message ?? error)); }
  return { ids: loaded, errors };
}
