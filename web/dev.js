// 開発用の調整値パネルと測定表示(?dev)。手元のビルドだけで読み込む。
// CSP に従い、インライン style と HTML 文字列を使わず、DOM API と外部 CSS だけで組み立てる。

const REPO_DOC_BASE = 'https://github.com/Gazelle221B/paradox-rally-88/blob/main/';
const UPDATE_INTERVAL_MS = 250;
const COUNT_UNITS = new Set(['回', '本', '回/秒']);

const METRICS = [
  ['frame', 'フレーム', formatInt],
  ['phase', '段階', formatText],
  ['lap', '周', formatInt],
  ['dist', '距離', v => formatFixed(v, 1, ' m')],
  ['mph', '速度', v => formatFixed(v, 1, ' mph')],
  ['intervalMs', '間隔', ms],
  ['cpuMs', 'CPU', v => formatFixed(v, 2, ' ms')],
  ['updateMs', '計算', ms],
  ['pictureMs', '景色の選択', ms],
  ['commandsMs', '描画命令', ms],
  ['gpuMs', 'GPU', v => formatFixed(v, 2, ' ms')],
  ['gpuBytes', 'GPU 概算', v => formatFixed(v / (1024 * 1024), 1, ' MiB')],
  ...['影', '本描画', '明るい所', '横ぼかし', '縦ぼかし', '仕上げ'].map(
    (label, i) => ['gpu' + i, label, ms],
  ),
  ['draws', '描画', formatInt],
  ['triangles', '三角形', formatInt],
  ['gaps', '音途切れ', formatInt],
  ['audibleSeconds', '聞こえる位置', v => formatFixed(v, 2, ' s')],
  ['workers', 'スレッド', formatInt],
  ['wasmBytes', 'WASM', v => formatFixed(v / (1024 * 1024), 1, ' MiB')],
];

function ms(value) {
  return formatFixed(value, 2, ' ms');
}

function formatText(value) {
  return typeof value === 'string' && value.length > 0 ? value : '未測定';
}

function formatInt(value) {
  return typeof value === 'number' && Number.isFinite(value) ? String(Math.round(value)) : '未測定';
}

function formatFixed(value, digits, suffix) {
  return typeof value === 'number' && Number.isFinite(value) ? `${value.toFixed(digits)}${suffix}` : '未測定';
}

function formatNum(value) {
  return typeof value === 'number' && Number.isFinite(value) ? String(Number(value.toFixed(4))) : '未測定';
}

function docHref(doc) {
  if (typeof doc !== 'string' || !doc.startsWith('docs/') || doc.includes('..')) return null;
  const hash = doc.indexOf('#');
  const path = hash === -1 ? doc : doc.slice(0, hash);
  const frag = hash === -1 ? '' : doc.slice(hash + 1);
  const encodedPath = path.split('/').map(encodeURIComponent).join('/');
  return REPO_DOC_BASE + encodedPath + (frag ? `#${encodeURIComponent(frag)}` : '');
}

function rangeStep(item) {
  const span = item.max - item.min;
  if (!(span > 0)) return '1';
  if (COUNT_UNITS.has(item.unit)) return '1';
  if (span <= 2) return '0.01';
  if (span <= 10) return '0.05';
  if (span <= 30) return '0.1';
  return '1';
}

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function errorMessage(error) {
  return error instanceof Error && error.message ? error.message : String(error);
}

function readJson(raw, fallback) {
  if (typeof raw !== 'string') return fallback;
  return JSON.parse(raw);
}

export function mountDev(game, observe = () => readJson(game.observe(), {})) {
  const panel = el('aside', 'dev-panel');
  panel.setAttribute('aria-label', '開発用パネル');

  const head = el('div', 'dev-head');
  const title = el('h2', 'dev-title', '開発');
  const badge = el('span', 'dev-badge');
  badge.hidden = true;
  title.append(badge);

  const toggleBtn = el('button', 'dev-btn', '畳む');
  toggleBtn.type = 'button';
  toggleBtn.setAttribute('aria-expanded', 'true');
  head.append(title, toggleBtn);

  const body = el('div', 'dev-body');

  // 測定
  const metricsSec = el('section', 'dev-section');
  metricsSec.append(el('h3', 'dev-section-head', '測定'));
  const metricsGrid = el('dl', 'dev-metrics');
  const metricValues = new Map();
  for (const [key, label] of METRICS) {
    const box = el('div', 'dev-metric');
    const dd = el('dd', null, '未測定');
    box.append(el('dt', null, label), dd);
    metricsGrid.append(box);
    metricValues.set(key, dd);
  }
  metricsSec.append(metricsGrid);

  // 操作とログ
  const toolsSec = el('section', 'dev-section');
  const toolbar = el('div', 'dev-toolbar');

  const filterInput = el('input', 'dev-filter');
  filterInput.type = 'search';
  filterInput.placeholder = '絞り込み';
  filterInput.setAttribute('aria-label', '調整値の絞り込み');

  const onlyBtn = el('button', 'dev-btn', '変更のみ');
  onlyBtn.type = 'button';
  onlyBtn.setAttribute('aria-pressed', 'false');

  const exportBtn = el('button', 'dev-btn', '書き出し');
  exportBtn.type = 'button';

  const importBtn = el('button', 'dev-btn', '読み込み');
  importBtn.type = 'button';

  const fileInput = el('input', 'dev-file');
  fileInput.type = 'file';
  fileInput.accept = '.json,application/json';

  const resetAllBtn = el('button', 'dev-btn', 'すべて戻す');
  resetAllBtn.type = 'button';

  toolbar.append(filterInput, onlyBtn, exportBtn, importBtn, fileInput, resetAllBtn);

  const log = el('p', 'dev-log', '');
  log.setAttribute('role', 'status');
  toolsSec.append(toolbar, log);

  // 調整値一覧
  const list = el('div', 'dev-list');
  const emptyNote = el('p', 'dev-empty', '一致する項目はありません。');
  emptyNote.hidden = true;
  list.append(emptyNote);

  body.append(metricsSec, toolsSec, list);
  panel.append(head, body);
  document.body.append(panel);

  let collapsed = false;
  let onlyModified = false;
  let lastObserveAt = -Infinity;
  const rows = new Map();

  function returnFocus() {
    const active = document.activeElement;
    if (active && panel.contains(active) && typeof active.blur === 'function') {
      active.blur();
    }
  }

  function setLog(message, isError = false) {
    log.textContent = message;
    log.classList.toggle('is-error', isError);
  }

  function renderMetrics() {
    try {
      const data = observe();
      data.gpuPassMs?.forEach((n, i) => { data['gpu' + i] = n; });
      if (data.rate > 0 && Number.isFinite(data.heard)) data.audibleSeconds = data.heard / data.rate;
      for (const [key, , format] of METRICS) {
        const node = metricValues.get(key);
        const value = data && typeof data === 'object' ? data[key] : undefined;
        node.textContent = value === null || value === undefined ? '未測定' : format(value);
      }
    } catch (error) {
      setLog(`測定の取得に失敗: ${errorMessage(error)}`, true);
    }
  }

  function applyFilter() {
    const query = filterInput.value.trim().toLowerCase();
    let visible = 0;
    for (const row of rows.values()) {
      const hitQuery = !query || row.searchKey.includes(query);
      const hitMod = !onlyModified || row.modified;
      const show = hitQuery && hitMod;
      row.root.hidden = !show;
      if (show) visible += 1;
    }
    emptyNote.hidden = visible > 0;
  }

  function syncTuning() {
    const items = readJson(game.tuning(), []);
    const changes = readJson(game.changes(), {});
    const changedKeys = new Set(changes && typeof changes === 'object' ? Object.keys(changes) : []);

    for (const item of items) {
      const def = Number.isFinite(item.default) ? item.default : item.value;
      const fixed = !(item.max > item.min);
      const modified = changedKeys.has(item.name) || Math.abs(item.value - def) > 1e-9;

      let row = rows.get(item.name);
      if (!row) {
        row = createRow(item, def, fixed);
        rows.set(item.name, row);
        list.append(row.root);
      }
      row.value = item.value;
      row.defaultValue = def;
      row.modified = modified;
      row.range.value = String(item.value);
      if (document.activeElement !== row.num) {
        row.num.value = formatNum(item.value);
      }
      row.root.classList.toggle('is-modified', modified);
      row.tag.hidden = !modified;
      row.resetBtn.disabled = fixed || !modified;
    }

    const modCount = changedKeys.size;
    badge.textContent = `変更 ${modCount}`;
    badge.hidden = modCount === 0;
    resetAllBtn.disabled = modCount === 0;
    applyFilter();
  }

  function commitTune(name, rawValue, { blur = false } = {}) {
    const num = Number(rawValue);
    if (blur) {
      // blur で change が出ても、一度の Enter で二重に送らない。
      const row = rows.get(name);
      if (row && row.num === document.activeElement) row.num.value = String(row.value);
      returnFocus();
    }
    if (String(rawValue).trim() === '' || !Number.isFinite(num)) {
      setLog(`数値として読めません: ${name}`, true);
      syncTuning();
      return;
    }
    try {
      game.tune(name, num);
      syncTuning();
      setLog(`更新: ${name} = ${formatNum(num)}`);
    } catch (error) {
      setLog(`更新失敗(${name}): ${errorMessage(error)}`, true);
      syncTuning();
    }
  }

  function createRow(item, def, fixed) {
    const root = el('div', 'dev-item');

    const top = el('div', 'dev-item-top');
    const nameNode = el('span', 'dev-item-name', item.name);
    const tag = el('span', 'dev-item-tag', '変更済み');
    tag.hidden = true;
    top.append(nameNode, tag);

    const meta = el('div', 'dev-item-meta');
    const unitText = item.unit ? ` ${item.unit}` : '';
    meta.append(
      el('span', null, `既定 ${formatNum(def)}${unitText}`),
      el('span', null, fixed ? '固定' : `範囲 ${formatNum(item.min)}〜${formatNum(item.max)}`),
    );

    const href = docHref(item.doc);
    if (href) {
      const link = el('a', 'dev-link', '参照');
      link.href = href;
      link.target = '_blank';
      link.rel = 'noopener noreferrer';
      link.title = item.doc;
      meta.append(link);
    }

    const controls = el('div', 'dev-controls');
    const range = el('input', 'dev-range');
    range.type = 'range';
    range.min = String(item.min);
    range.max = String(item.max);
    range.step = rangeStep(item);
    range.disabled = fixed;
    range.setAttribute('aria-label', `${item.name} スライダー`);

    const num = el('input', 'dev-num');
    num.type = 'number';
    num.min = String(item.min);
    num.max = String(item.max);
    num.step = 'any';
    num.disabled = fixed;
    num.setAttribute('aria-label', `${item.name} 数値`);

    const unit = el('span', 'dev-unit', item.unit ?? '');

    const resetBtn = el('button', 'dev-btn', '戻す');
    resetBtn.type = 'button';
    resetBtn.disabled = fixed;

    range.addEventListener('input', () => {
      commitTune(item.name, range.value);
    });
    range.addEventListener('change', () => {
      returnFocus();
    });

    num.addEventListener('change', () => {
      if (!num.value || Number(num.value) !== row.value) {
        commitTune(item.name, num.value);
      }
    });
    num.addEventListener('keydown', event => {
      if (event.key === 'Enter') {
        event.stopPropagation();
        commitTune(item.name, num.value, { blur: true });
      } else if (event.key === 'Escape') {
        event.stopPropagation();
        num.value = formatNum(row.value);
        returnFocus();
      }
    });

    resetBtn.addEventListener('click', () => {
      commitTune(item.name, row.defaultValue, { blur: true });
    });

    controls.append(range, num, unit, resetBtn);
    root.append(top, meta, controls);

    const row = {
      root,
      tag,
      range,
      num,
      resetBtn,
      value: item.value,
      defaultValue: def,
      modified: false,
      searchKey: `${item.name} ${item.unit ?? ''} ${item.doc ?? ''}`.toLowerCase(),
    };
    return row;
  }

  toggleBtn.addEventListener('click', () => {
    collapsed = !collapsed;
    panel.classList.toggle('is-collapsed', collapsed);
    body.hidden = collapsed;
    toggleBtn.textContent = collapsed ? '開く' : '畳む';
    toggleBtn.setAttribute('aria-expanded', String(!collapsed));
    if (!collapsed) {
      lastObserveAt = -Infinity;
      renderMetrics();
    }
    returnFocus();
  });

  filterInput.addEventListener('input', applyFilter);
  filterInput.addEventListener('keydown', event => {
    if (event.key === 'Escape') {
      event.stopPropagation();
      returnFocus();
    }
  });

  onlyBtn.addEventListener('click', () => {
    onlyModified = !onlyModified;
    onlyBtn.classList.toggle('is-active', onlyModified);
    onlyBtn.setAttribute('aria-pressed', String(onlyModified));
    applyFilter();
    returnFocus();
  });

  exportBtn.addEventListener('click', () => {
    try {
      const parsed = readJson(game.changes(), {});
      const count = parsed && typeof parsed === 'object' ? Object.keys(parsed).length : 0;
      const text = `${JSON.stringify(parsed, null, 2)}\n`;
      const blob = new Blob([text], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = 'pr88-tuning.json';
      document.body.append(a);
      a.click();
      a.remove();
      URL.revokeObjectURL(url);
      setLog(count > 0 ? `変更 ${count} 件を書き出しました。` : '変更はありません(空の JSON を書き出しました)。');
    } catch (error) {
      setLog(`書き出し失敗: ${errorMessage(error)}`, true);
    }
    returnFocus();
  });

  importBtn.addEventListener('click', () => {
    fileInput.click();
    returnFocus();
  });

  fileInput.addEventListener('change', async () => {
    const file = fileInput.files?.[0];
    fileInput.value = '';
    if (!file) return;
    try {
      const text = await file.text();
      game.apply_tuning(text);
      syncTuning();
      const count = Object.keys(readJson(game.changes(), {})).length;
      setLog(`読み込み完了(変更 ${count} 件)。`);
    } catch (error) {
      setLog(`読み込み失敗: ${errorMessage(error)}`, true);
    }
    returnFocus();
  });

  resetAllBtn.addEventListener('click', () => {
    try {
      game.apply_tuning('{}');
      syncTuning();
      setLog('すべて既定値に戻しました。');
    } catch (error) {
      setLog(`リセット失敗: ${errorMessage(error)}`, true);
    }
    returnFocus();
  });

  syncTuning();
  renderMetrics();

  return function updateDev(now = performance.now()) {
    if (collapsed) return;
    if (now - lastObserveAt < UPDATE_INTERVAL_MS) return;
    lastObserveAt = now;
    renderMetrics();
  };
}
