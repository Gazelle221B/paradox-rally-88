// Packs are optional. Only an explicit local opt-in or a packaged release loads them.
const IDS = ['eighties', 'ancient'];
const LIMIT = 12_000_000;

export async function loadSongs(wasm, options = {}) {
  const calls = await loadCalls(wasm, options);
  const songs = await loadSongPair(wasm, options);
  return { ...songs, calls };
}

// Only a local server's explicit marker enables companion audio.
export async function loadCalls(wasm, options = {}) {
  const doc = options.document ?? globalThis.document;
  if (doc.querySelector('meta[name="pr88-local-calls"]')?.content !== '1' ||
      doc.querySelector('meta[name="pr88-manifest"]')) return { loaded: false, bytes: 0, error: null };
  let bytes = 0;
  try {
    const base = new URL(options.baseURI ?? doc.baseURI);
    const target = new URL('./assets/companion.pak', base);
    if (!/^https?:$/.test(base.protocol) || target.origin !== base.origin) throw Error('相棒の参照先が不正です');
    const response = await (options.fetch ?? globalThis.fetch)(target.href, { credentials: 'same-origin', redirect: 'error' });
    if (response.status === 404) return { loaded: false, bytes: 0, error: null };
    if (!response.ok) throw Error('相棒の読み込みに失敗しました');
    if (Number(response.headers?.get('content-length')) > LIMIT) throw Error('相棒の大きさが予算を超えました');
    const data = new Uint8Array(await response.arrayBuffer());
    bytes = data.length;
    if (!bytes || bytes > LIMIT) throw Error('相棒の大きさが予算を超えました');
    wasm.speakersCalls(data);
    return { loaded: true, bytes, error: null };
  } catch (error) {
    return { loaded: false, bytes, error: String(error.message ?? error) };
  }
}

async function loadSongPair(wasm, options = {}) {
  const doc = options.document ?? globalThis.document;
  const fetch = options.fetch ?? globalThis.fetch;
  const crypto = options.crypto ?? globalThis.crypto;
  const base = new URL(options.baseURI ?? doc.baseURI);
  const start = performance.now();
  let bytes = 0;
  try {
    const local = doc.querySelector('meta[name="pr88-local-songs"]')?.content === '1';
    const meta = doc.querySelector('meta[name="pr88-manifest"]');
    if (!local && !meta) return { ids: [], bytes: 0, loadMs: 0, error: null };
    const url = path => {
      const result = new URL(path, base);
      if (result.origin !== base.origin || !result.pathname.startsWith(new URL('./', base).pathname) || result.search || result.hash) {
        throw Error('曲の参照先が不正です');
      }
      return result.href;
    };
    const get = async (path, limit) => {
      const response = await fetch(url(path), { credentials: 'same-origin', redirect: 'error' });
      if (!response.ok) throw Error('曲の読み込みに失敗しました');
      if (Number(response.headers?.get('content-length')) > limit) throw Error('曲の大きさが予算を超えました');
      const buffer = new Uint8Array(await response.arrayBuffer());
      if (buffer.byteLength > limit) throw Error('曲の大きさが予算を超えました');
      return buffer;
    };
    let rows;
    if (meta) {
      if (!/^\.\/manifest\.[a-f0-9]{64}\.json$/.test(meta.content)) throw Error('配布一覧の名前が不正です');
      const raw = await get(meta.content, 1_000_000);
      const hex = async data => [...new Uint8Array(await crypto.subtle.digest('SHA-256', data))].map(b => b.toString(16).padStart(2, '0')).join('');
      if (await hex(raw) !== meta.content.split('.')[2]) throw Error('配布一覧が一致しません');
      const manifest = JSON.parse(new TextDecoder().decode(raw));
      if (manifest.v !== 1 || !Array.isArray(manifest.files)) throw Error('配布一覧の形が不正です');
      rows = IDS.map(id => manifest.files.filter(row => row.name === 'song-' + id));
      if (rows.every(a => a.length === 0)) return { ids: [], bytes: 0, loadMs: performance.now() - start, error: null };
      rows = rows.map((matches, i) => {
        const row = matches[0];
        if (matches.length !== 1 || !/^[a-f0-9]{64}$/.test(row.sha256) || !Number.isSafeInteger(row.bytes) || row.bytes <= 0 || row.bytes > LIMIT ||
            row.file !== `assets/song-${IDS[i]}.${row.sha256}.pak`) throw Error('曲の配布一覧が不正です');
        return row;
      });
      const packs = await Promise.all(rows.map(async row => {
        const data = await get('./' + row.file, LIMIT);
        if (data.length !== row.bytes || await hex(data) !== row.sha256) throw Error('曲が配布一覧と一致しません');
        bytes += data.length;
        return data;
      }));
      wasm.speakersSongs(...packs);
    } else {
      const packs = await Promise.all(IDS.map(id => get(`./assets/song-${id}.pak`, LIMIT)));
      bytes = packs.reduce((n, data) => n + data.length, 0);
      wasm.speakersSongs(...packs);
    }
    return { ids: [...IDS], bytes, loadMs: performance.now() - start, error: null };
  } catch (error) {
    return { ids: [], bytes, loadMs: performance.now() - start, error: String(error.message ?? error) };
  }
}
