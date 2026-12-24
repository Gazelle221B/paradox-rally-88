// pak の置き場。配布版は、名前にハッシュが入った一覧だけを信じる。手元のサーバーは、印のある物だけを出す。
export const PAIRS = [['car-2', 'era-1980'], ['era-ancient', 'buddy-default']];
const cache = new WeakMap();

// 戻り値の has(name) が false の pak は、取りに行かない。take は、一覧と合わない中身を返さない。
// local(name) は、配布一覧の無いページで、その pak を出してよいかを答える。どちらでもないページは null。
export async function openShelf(what, local, options = {}) {
  const doc = options.document ?? globalThis.document;
  const fetch = options.fetch ?? globalThis.fetch;
  const crypto = options.crypto ?? globalThis.crypto;
  const base = new URL(options.baseURI ?? doc.baseURI);
  const url = path => {
    const result = new URL(path, base);
    if (!/^https?:$/.test(base.protocol) || result.origin !== base.origin ||
        !result.pathname.startsWith(new URL('./', base).pathname) || result.search || result.hash) {
      throw Error(what + 'の参照先が不正です');
    }
    return result.href;
  };
  const get = async (path, limit) => {
    const response = await fetch(url(path), { credentials: 'same-origin', redirect: 'error' });
    if (!response.ok) throw Object.assign(Error(what + 'の読み込みに失敗しました'), { status: response.status });
    if (Number(response.headers?.get('content-length')) > limit) throw Error(what + 'の大きさが予算を超えました');
    const data = new Uint8Array(await response.arrayBuffer());
    if (!data.length || data.length > limit) throw Error(what + 'の大きさが予算を超えました');
    return data;
  };
  const meta = doc.querySelector('meta[name="pr88-manifest"]');
  if (!meta) return local ? { has: local, take: (name, limit) => get(`./assets/${name}.pak`, limit) } : null;

  const hex = async data => [...new Uint8Array(await crypto.subtle.digest('SHA-256', data))].map(b => b.toString(16).padStart(2, '0')).join('');
  const read = async () => {
    if (!/^\.\/manifest\.[a-f0-9]{64}\.json$/.test(meta.content)) throw Error('配布一覧の名前が不正です');
    const raw = await get(meta.content, 1_000_000);
    if (await hex(raw) !== meta.content.split('.')[2]) throw Error('配布一覧が一致しません');
    const manifest = JSON.parse(new TextDecoder().decode(raw));
    if (manifest.v !== 1 || !Array.isArray(manifest.files)) throw Error('配布一覧の形が不正です');
    return manifest.files;
  };
  // 曲、声、景色が、同じ一覧を1回だけ取る。
  const known = cache.get(doc) ?? new Map();
  cache.set(doc, known);
  if (!known.has(meta.content)) known.set(meta.content, read());
  const files = await known.get(meta.content);
  const find = name => files.filter(row => row.name === name);
  return {
    has: name => find(name).length !== 0,
    take: async (name, limit) => {
      const [row, ...rest] = find(name);
      if (!row || rest.length || !/^[a-f0-9]{64}$/.test(row.sha256) || !Number.isSafeInteger(row.bytes) || row.bytes <= 0 || row.bytes > limit ||
          row.file !== `assets/${name}.${row.sha256}.pak`) throw Error(what + 'の配布一覧が不正です');
      const data = await get('./' + row.file, limit);
      if (data.length !== row.bytes || await hex(data) !== row.sha256) throw Error(what + 'が配布一覧と一致しません');
      return data;
    },
  };
}
