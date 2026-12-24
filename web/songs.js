import { openShelf } from './shelf.js';

// Packs are optional. Only an explicit local opt-in or a packaged release loads them.
const IDS = ['eighties', 'ancient'];
// 5周で先に鳴る時代から順に。id は src/speakers/songs.rs と同じ。
const MORE = ['nearfuture', 'modern', 'future', 'hinrg', 'ancient2', 'nearfuture-ja', 'ukgarage', 'electroclash'];
const LIMIT = 12_000_000;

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

// The first pair and the later songs share one rule for what a local page may load.
function songShelf(options) {
  const doc = options.document ?? globalThis.document;
  const local = doc.querySelector('meta[name="pr88-local-songs"]')?.content === '1';
  const extra = (doc.querySelector('meta[name="pr88-local-extra"]')?.content ?? '').split(',');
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

// The other songs arrive one by one while the game is already playable.
// A missing or broken song is skipped: its era keeps playing a loaded one.
export async function loadMoreSongs(wasm, options = {}) {
  const more = { ids: [], bytes: 0, errors: [], done: false };
  const run = (async () => {
    try {
      const shelf = await songShelf(options);
      for (const id of MORE) {
        if (!shelf?.has('song-' + id)) continue;
        try {
          const data = await shelf.take('song-' + id, LIMIT);
          wasm.speakersSong(id, data);
          more.bytes += data.length;
          more.ids.push(id);
        } catch (error) { more.errors.push(id + ': ' + String(error.message ?? error)); }
      }
    } catch (error) { more.errors.push(String(error.message ?? error)); }
    more.done = true;
    return more;
  })();
  options.progress?.(more);
  return run;
}
