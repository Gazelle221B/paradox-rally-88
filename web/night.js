// Local visual packs are enabled only by the loopback server's explicit marker.
export function renderSize(width, height, dpr, light) {
  const ratio = Math.min(dpr, (light ? 1280 : 2560) / Math.max(1, width),
    (light ? 720 : 1440) / Math.max(1, height));
  return [Math.max(1, Math.round(width * ratio)), Math.max(1, Math.round(height * ratio))];
}

export async function loadNight(game, options = {}) {
  const doc = options.document ?? globalThis.document;
  const state = { loaded: false, hi: false, bytes: 0, hiBytes: 0, loadMs: 0, hiLoadMs: 0 };
  const enabled = doc.querySelector('meta[name="pr88-local-night"]')?.content === '1';
  const high = doc.querySelector('meta[name="pr88-local-night-hi"]')?.content === '1';
  if (!enabled || doc.querySelector('meta[name="pr88-manifest"]')) return { state, upgrade: async () => {} };
  if (!game.supports_bc()) throw Error('この端末には対応していません');
  const base = new URL(options.baseURI ?? doc.baseURI);
  if (!/^https?:$/.test(base.protocol)) throw Error('景色の参照先が不正です');
  const get = async name => {
    const url = new URL('./assets/' + name + '.pak', base);
    if (url.origin !== base.origin) throw Error('景色の参照先が不正です');
    const response = await (options.fetch ?? globalThis.fetch)(url.href, { credentials: 'same-origin', redirect: 'error' });
    if (!response.ok) throw Error('景色の読み込みに失敗しました');
    const limit = 48 * 1024 * 1024;
    if (Number(response.headers?.get('content-length')) > limit) throw Error('景色の大きさが予算を超えました');
    const data = new Uint8Array(await response.arrayBuffer());
    if (!data.length || data.length > limit) throw Error('景色の大きさが予算を超えました');
    return data;
  };
  const start = performance.now();
  const extras = doc.querySelector('meta[name="pr88-local-expedition"]')?.content === '1';
  const hires = extras && doc.querySelector('meta[name="pr88-local-expedition-hi"]')?.content === '1';
  const packs = (extra, suffix = '') => Promise.all([
    'car-2', 'era-1980', ...(extra ? ['era-ancient', 'buddy-default'] : []),
  ].map(id => get(id + suffix)));
  const pair = await packs(extras);
  game.load_night(pair[0], pair[1]);
  if (extras) game.load_expedition(pair[2], pair[3]);
  state.expedition = extras;
  state.loaded = true;
  state.bytes = pair.reduce((sum, bytes) => sum + bytes.length, 0);
  state.loadMs = performance.now() - start;
  let tried = false;
  return { state, async upgrade() {
    if (tried || !high || !game.wants_hi()) return;
    tried = true;
    const start = performance.now();
    const pair = await packs(hires, '-hi');
    game.upgrade_night(pair[0], pair[1]);
    if (hires) game.upgrade_expedition(pair[2], pair[3]);
    state.expeditionHi = hires;
    state.hi = true;
    state.hiBytes = pair.reduce((sum, bytes) => sum + bytes.length, 0);
    state.hiLoadMs = performance.now() - start;
  } };
}
