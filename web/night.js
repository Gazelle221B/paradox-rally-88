// 景色の pak は、手元のサーバーの印か、配布一覧にあるときだけ読む。
import { PAIRS, openShelf } from './shelf.js';

const LIMIT = 48 * 1024 * 1024;

export function renderSize(width, height, dpr, light) {
  const ratio = Math.min(dpr, (light ? 1280 : 2560) / Math.max(1, width),
    (light ? 720 : 1440) / Math.max(1, height));
  return [Math.max(1, Math.round(width * ratio)), Math.max(1, Math.round(height * ratio))];
}

export async function loadNight(game, options = {}) {
  const doc = options.document ?? globalThis.document;
  const state = { loaded: false, hi: false, bytes: 0, hiBytes: 0, loadMs: 0, hiLoadMs: 0 };
  const mark = name => doc.querySelector(`meta[name="pr88-local-${name}"]`)?.content === '1';
  const marks = { 'car-2': 'night', 'era-1980': 'night', 'era-ancient': 'expedition', 'buddy-default': 'expedition' };
  const shelf = await openShelf('景色', mark('night') && (name => {
    const high = name.endsWith('-hi');
    return mark(marks[high ? name.slice(0, -3) : name] + (high ? '-hi' : ''));
  }), options);
  // 2つで1組。片方だけの組は、無いものとして扱う。
  const both = (pair, suffix = '') => Boolean(shelf) && pair.every(id => shelf.has(id + suffix));
  if (!both(PAIRS[0])) return { state, upgrade: async () => {} };
  if (!game.supports_bc()) throw Error('この端末には対応していません');
  const high = both(PAIRS[0], '-hi');
  const start = performance.now();
  const extras = both(PAIRS[1]);
  const hires = extras && both(PAIRS[1], '-hi');
  const packs = (extra, suffix = '') => Promise.all((extra ? PAIRS.flat() : PAIRS[0]).map(id => shelf.take(id + suffix, LIMIT)));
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
