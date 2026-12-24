// 開発用パネル(web/dev.js, web/dev.css)の単体試験。
// 作り物の DOM と game の口だけで、調整・書き出し・読み込み・測定・フォーカス・CSP 規約を確かめる。
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { mountDev } from '../web/dev.js';

const ALLOWED_GAME_METHODS = new Set(['tuning', 'tune', 'apply_tuning', 'changes', 'observe']);

class FakeClassList {
  #set = new Set();
  add(...names) { for (const n of names) if (n) this.#set.add(n); }
  remove(...names) { for (const n of names) this.#set.delete(n); }
  toggle(name, force) {
    const on = force === undefined ? !this.#set.has(name) : Boolean(force);
    if (on) this.#set.add(name); else this.#set.delete(name);
    return on;
  }
  contains(name) { return this.#set.has(name); }
  toString() { return Array.from(this.#set).join(' '); }
}

class FakeElement {
  constructor(tag, doc) {
    this.tagName = tag.toUpperCase();
    this.ownerDocument = doc;
    this.children = [];
    this.parentNode = null;
    this.attributes = new Map();
    this.classList = new FakeClassList();
    this.listeners = new Map();
    this.hidden = false;
    this.disabled = false;
    this.value = '';
    this.textContent = '';
    this.href = '';
    this.download = '';
    this.target = '';
    this.rel = '';
    this.title = '';
    this.type = '';
    this.files = null;
    this.clicked = 0;
  }

  get className() { return this.classList.toString(); }
  set className(value) {
    this.classList = new FakeClassList();
    for (const part of String(value).split(/\s+/)) this.classList.add(part);
  }

  setAttribute(name, value) {
    if (name === 'style') throw new Error('CSP violation: inline style attribute is forbidden');
    this.attributes.set(name, String(value));
  }
  getAttribute(name) { return this.attributes.get(name) ?? null; }

  append(...nodes) {
    for (const node of nodes) {
      node.parentNode = this;
      this.children.push(node);
    }
  }
  remove() {
    if (!this.parentNode) return;
    const i = this.parentNode.children.indexOf(this);
    if (i >= 0) this.parentNode.children.splice(i, 1);
    this.parentNode = null;
  }
  contains(node) {
    let cur = node;
    while (cur) {
      if (cur === this) return true;
      cur = cur.parentNode;
    }
    return false;
  }

  addEventListener(type, fn) {
    if (!this.listeners.has(type)) this.listeners.set(type, []);
    this.listeners.get(type).push(fn);
  }
  dispatch(type, event = {}) {
    const ev = { type, target: this, stopPropagation() { this.stopped = true; }, ...event };
    for (const fn of this.listeners.get(type) ?? []) fn(ev);
    return ev;
  }
  click() {
    this.clicked += 1;
    if (this.tagName === 'A' && this.download) {
      this.ownerDocument.downloads.push({ href: this.href, download: this.download });
    }
    this.dispatch('click');
  }
  focus() { this.ownerDocument.activeElement = this; }
  blur() {
    if (this.ownerDocument.activeElement === this) {
      this.ownerDocument.activeElement = this.ownerDocument.body;
    }
  }

  findAll(predicate, out = []) {
    if (predicate(this)) out.push(this);
    for (const child of this.children) child.findAll(predicate, out);
    return out;
  }
  find(predicate) { return this.findAll(predicate)[0] ?? null; }
}

function installFakeDom() {
  const prev = {
    document: globalThis.document,
    URL: globalThis.URL,
    fetch: globalThis.fetch,
  };
  const doc = {
    activeElement: null,
    downloads: [],
    createElement(tag) { return new FakeElement(tag, doc); },
  };
  doc.body = new FakeElement('body', doc);
  doc.activeElement = doc.body;

  const blobs = new Map();
  let seq = 0;
  const FakeURL = class extends prev.URL {
    static createObjectURL(blob) {
      const id = `blob:test-${++seq}`;
      blobs.set(id, blob);
      return id;
    }
    static revokeObjectURL(id) {
      blobs.delete(id);
    }
  };
  const createdBlobs = [];
  const origCreate = FakeURL.createObjectURL;
  FakeURL.createObjectURL = blob => {
    createdBlobs.push(blob);
    return origCreate(blob);
  };

  let fetchCalls = 0;
  globalThis.document = doc;
  globalThis.URL = FakeURL;
  globalThis.fetch = () => {
    fetchCalls += 1;
    throw new Error('auto fetch is forbidden');
  };

  return {
    doc,
    createdBlobs,
    getFetchCalls: () => fetchCalls,
    restore() {
      globalThis.document = prev.document;
      globalThis.URL = prev.URL;
      globalThis.fetch = prev.fetch;
    },
  };
}

function createFakeGame() {
  const defaults = [
    { name: '計算の刻み', value: 60, default: 60, unit: '回/秒', min: 60, max: 60, doc: 'docs/features/driving/design.md#数値' },
    { name: '素の最高速', value: 100, default: 100, unit: 'mph', min: 90, max: 120, doc: 'docs/features/driving/design.md#数値' },
    { name: 'ニトロ1本・時間', value: 1.78, default: 1.78, unit: '秒', min: 0.5, max: 5, doc: 'docs/features/smash-nitro/design.md#数値' },
  ];
  const values = new Map(defaults.map(d => [d.name, d.value]));
  const stats = {
    observeCalls: 0,
    tuneCalls: [],
    applyCalls: [],
    observed: {
      frame: 120,
      phase: 'race',
      lap: 2,
      dist: 456.78,
      mph: 88.4,
      workers: 4,
      wasmBytes: 16 * 1024 * 1024,
      draws: 18,
      triangles: 4200,
      cpuMs: 1.25,
      gpuMs: null,
      gaps: 0,
    },
  };

  const target = {
    tuning() {
      return JSON.stringify(defaults.map(d => ({ ...d, value: values.get(d.name) })));
    },
    tune(name, value) {
      const def = defaults.find(d => d.name === name);
      if (!def) throw new Error(`未知の項目: ${name}`);
      if (typeof value !== 'number' || !Number.isFinite(value) || value < def.min || value > def.max) {
        throw new Error(`範囲外: ${value}`);
      }
      values.set(name, value);
      stats.tuneCalls.push([name, value]);
    },
    apply_tuning(json) {
      stats.applyCalls.push(json);
      const parsed = JSON.parse(json);
      if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
        throw new Error('オブジェクト形式の JSON が必要です');
      }
      for (const [k, v] of Object.entries(parsed)) {
        const def = defaults.find(d => d.name === k);
        if (!def) throw new Error(`未知の項目: ${k}`);
        if (typeof v !== 'number' || !Number.isFinite(v) || v < def.min || v > def.max) {
          throw new Error(`範囲外(${k}): ${v}`);
        }
      }
      for (const d of defaults) values.set(d.name, d.default);
      for (const [k, v] of Object.entries(parsed)) values.set(k, v);
    },
    changes() {
      const diff = {};
      for (const d of defaults) {
        const v = values.get(d.name);
        if (v !== d.default) diff[d.name] = v;
      }
      return JSON.stringify(diff);
    },
    observe() {
      stats.observeCalls += 1;
      return JSON.stringify(stats.observed);
    },
  };

  const game = new Proxy(target, {
    get(obj, prop) {
      if (typeof prop === 'string' && !ALLOWED_GAME_METHODS.has(prop)) {
        throw new Error(`契約外のメソッド呼び出し: ${prop}`);
      }
      return obj[prop];
    },
  });

  return { game, stats, values };
}

test('初期描画・参照リンク・固定項目・自動fetchなし・許可メソッドのみ利用', () => {
  const env = installFakeDom();
  try {
    const { game, stats } = createFakeGame();
    mountDev(game);

    assert.equal(env.getFetchCalls(), 0);
    assert.equal(stats.observeCalls, 1);

    const items = env.doc.body.findAll(n => n.classList.contains('dev-item'));
    assert.equal(items.length, 3);

    // 固定項目(min === max)は無効化される
    const fixedRange = items[0].find(n => n.classList.contains('dev-range'));
    const fixedNum = items[0].find(n => n.classList.contains('dev-num'));
    assert.equal(fixedRange.disabled, true);
    assert.equal(fixedNum.disabled, true);

    // 参照リンクはリポジトリの docs への新しいタブリンクのみ
    const link = items[1].find(n => n.tagName === 'A');
    assert.ok(link);
    assert.equal(
      link.href,
      'https://github.com/Gazelle221B/paradox-rally-88/blob/main/docs/features/driving/design.md#%E6%95%B0%E5%80%A4',
    );
    assert.equal(link.target, '_blank');
    assert.equal(link.rel, 'noopener noreferrer');

    // 未測定の GPU は「未測定」と出る
    const metrics = env.doc.body.findAll(n => n.classList.contains('dev-metric'));
    const gpuMetric = metrics.find(m => m.children[0].textContent === 'GPU');
    const wasmMetric = metrics.find(m => m.children[0].textContent === 'WASM');
    assert.equal(gpuMetric.children[1].textContent, '未測定');
    assert.equal(wasmMetric.children[1].textContent, '16.0 MiB');
  } finally {
    env.restore();
  }
});

test('スライダー・数値入力・1件戻す・すべて戻す・フォーカス復帰', () => {
  const env = installFakeDom();
  try {
    const { game, values } = createFakeGame();
    mountDev(game);

    const items = env.doc.body.findAll(n => n.classList.contains('dev-item'));
    const speedRow = items[1];
    const range = speedRow.find(n => n.classList.contains('dev-range'));
    const num = speedRow.find(n => n.classList.contains('dev-num'));
    const resetOne = speedRow.find(n => n.tagName === 'BUTTON');
    const badge = env.doc.body.find(n => n.classList.contains('dev-badge'));
    const resetAll = env.doc.body.find(n => n.tagName === 'BUTTON' && n.textContent === 'すべて戻す');

    // スライダー更新と変更済み表示
    range.focus();
    range.value = '108';
    range.dispatch('input');
    assert.equal(values.get('素の最高速'), 108);
    assert.equal(speedRow.classList.contains('is-modified'), true);
    assert.equal(badge.hidden, false);
    assert.equal(badge.textContent, '変更 1');
    range.dispatch('change');
    assert.equal(env.doc.activeElement, env.doc.body);

    // 数値入力 Enter で確定してフォーカス復帰
    num.focus();
    num.value = '112';
    const enterEv = num.dispatch('keydown', { key: 'Enter' });
    assert.equal(enterEv.stopped, true);
    assert.equal(values.get('素の最高速'), 112);
    assert.equal(env.doc.activeElement, env.doc.body);

    // 数値入力 Escape で破棄してフォーカス復帰
    num.focus();
    num.value = '999';
    const escEv = num.dispatch('keydown', { key: 'Escape' });
    assert.equal(escEv.stopped, true);
    assert.equal(values.get('素の最高速'), 112);
    assert.equal(num.value, '112');
    assert.equal(env.doc.activeElement, env.doc.body);

    // 1件戻す
    resetOne.focus();
    resetOne.click();
    assert.equal(values.get('素の最高速'), 100);
    assert.equal(speedRow.classList.contains('is-modified'), false);
    assert.equal(badge.hidden, true);
    assert.equal(env.doc.activeElement, env.doc.body);

    // 複数変更してすべて戻す
    game.tune('素の最高速', 105);
    game.tune('ニトロ1本・時間', 2.5);
    range.value = '106';
    range.dispatch('input');
    assert.equal(badge.textContent, '変更 2');
    resetAll.focus();
    resetAll.click();
    assert.equal(values.get('素の最高速'), 100);
    assert.equal(values.get('ニトロ1本・時間'), 1.78);
    assert.equal(badge.hidden, true);
    assert.equal(env.doc.activeElement, env.doc.body);
  } finally {
    env.restore();
  }
});

test('差分 JSON の書き出しと読み込み(正常と異常)', async () => {
  const env = installFakeDom();
  try {
    const { game, values } = createFakeGame();
    mountDev(game);

    const items = env.doc.body.findAll(n => n.classList.contains('dev-item'));
    const speedRange = items[1].find(n => n.classList.contains('dev-range'));
    speedRange.value = '104';
    speedRange.dispatch('input');

    // 書き出し
    const exportBtn = env.doc.body.find(n => n.tagName === 'BUTTON' && n.textContent === '書き出し');
    exportBtn.click();
    assert.equal(env.doc.downloads.length, 1);
    assert.equal(env.doc.downloads[0].download, 'pr88-tuning.json');
    const exportedText = await env.createdBlobs[0].text();
    assert.deepEqual(JSON.parse(exportedText), { '素の最高速': 104 });

    // 読み込み(正常)
    const fileInput = env.doc.body.find(n => n.classList.contains('dev-file'));
    const log = env.doc.body.find(n => n.classList.contains('dev-log'));
    fileInput.files = [{ async text() { return JSON.stringify({ 'ニトロ1本・時間': 2.25 }); } }];
    fileInput.dispatch('change');
    await new Promise(resolve => setTimeout(resolve, 0));
    assert.equal(values.get('素の最高速'), 100);
    assert.equal(values.get('ニトロ1本・時間'), 2.25);
    assert.equal(log.classList.contains('is-error'), false);

    // 読み込み(不正 JSON で例外になっても落ちずにログ表示)
    fileInput.files = [{ async text() { return '{broken'; } }];
    fileInput.dispatch('change');
    await new Promise(resolve => setTimeout(resolve, 0));
    assert.equal(log.classList.contains('is-error'), true);
    assert.match(log.textContent, /^読み込み失敗:/);
    assert.equal(values.get('ニトロ1本・時間'), 2.25);
  } finally {
    env.restore();
  }
});

test('毎フレーム更新の250ms間引きと折り畳み時の停止・展開時の即時更新', () => {
  const env = installFakeDom();
  try {
    const { game, stats } = createFakeGame();
    const update = mountDev(game);
    assert.equal(stats.observeCalls, 1);

    update(0);
    assert.equal(stats.observeCalls, 2);
    update(100);
    update(249);
    assert.equal(stats.observeCalls, 2);
    update(250);
    assert.equal(stats.observeCalls, 3);

    // 折り畳み中は observe() を呼ばない
    const toggleBtn = env.doc.body.find(n => n.tagName === 'BUTTON' && n.textContent === '畳む');
    toggleBtn.click();
    assert.equal(toggleBtn.textContent, '開く');
    update(1000);
    update(2000);
    assert.equal(stats.observeCalls, 3);

    // 展開時に即時更新
    stats.observed.mph = 91.5;
    toggleBtn.click();
    assert.equal(stats.observeCalls, 4);
    const speedMetric = env.doc.body.findAll(n => n.classList.contains('dev-metric'))
      .find(m => m.children[0].textContent === '速度');
    assert.equal(speedMetric.children[1].textContent, '91.5 mph');
  } finally {
    env.restore();
  }
});

test('CSP 規約: インライン style・HTML 文字列・自動 fetch・外部フォントを含まない', async () => {
  const js = await readFile(new URL('../web/dev.js', import.meta.url), 'utf8');
  const css = await readFile(new URL('../web/dev.css', import.meta.url), 'utf8');

  assert.doesNotMatch(js, /\binnerHTML\b|\bouterHTML\b|\binsertAdjacentHTML\b/);
  assert.doesNotMatch(js, /\.style\b|setAttribute\(\s*['"]style['"]/);
  assert.doesNotMatch(js, /\bfetch\s*\(/);
  assert.doesNotMatch(css, /@import\b|url\(\s*['"]?https?:/i);
});
