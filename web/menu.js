// DOM menus reflect the game snapshot. The host owns all race state and persistence.
export function moveFocus(index, direction, count) {
  if (!Number.isInteger(count) || count < 1) return -1;
  return ((index + direction) % count + count) % count;
}
export function formatTime(ms) {
  if (!Number.isFinite(ms) || ms < 0) return '—';
  const n = Math.floor(ms);
  return Math.floor(n / 60000) + ':' + String(Math.floor(n / 1000) % 60).padStart(2, '0') + '.' + String(n % 1000).padStart(3, '0');
}
export function warpCount(bits, laps = 5) {
  let count = 0;
  for (let n = 0; n < Math.min(32, Math.max(0, laps)); n++) count += (bits >>> n) & 1;
  return count;
}
// One edge per direction or button. A held Start cannot activate two consecutive screens.
export function padIntent(pad, previous = {}) {
  const b = i => (Number(pad?.buttons?.[i]?.value ?? pad?.buttons?.[i]) || 0) > .5;
  const x = Number(pad?.axes?.[0]) || 0, y = Number(pad?.axes?.[1]) || 0;
  const state = { up: b(12) || y < -.6, down: b(13) || y > .6,
    left: b(14) || x < -.6, right: b(15) || x > .6,
    accept: b(0) || b(9), back: b(1) };
  const intent = ['back', 'accept', 'up', 'down', 'left', 'right'].find(k => state[k] && !previous[k]) ?? null;
  return { intent, state };
}
export function mountMenu({ root = document.body, action, initialSettings = {}, text = {}, credits = [] }) {
  const t = text.menu ?? text;
  const words = (key, fallback) => t[key] ?? fallback;
  const doc = root.ownerDocument, win = doc.defaultView;
  const host = doc.createElement('section');
  host.id = 'race-menu';
  host.setAttribute('aria-label', 'PARADOX RALLY 88');
  host.hidden = true;
  root.append(host);
  let snapshot = {}, phase = '', sheet = null, signature = '', padState = {}, destroyed = false;
  let settings = { gentle: false, assist: 'easy', first88: true, audioSyncMs: 0, ...initialSettings };
  const swallowed = new Set();
  function el(tag, cls, value) {
    const e = doc.createElement(tag);
    if (cls) e.className = cls;
    if (value !== undefined) e.textContent = value;
    return e;
  }
  function emit(name, value) { action(name, value); }
  function button(label, callback, cls = '') {
    const b = el('button', cls, label); b.type = 'button'; b.onclick = callback; return b;
  }
  function controls() { return [...host.querySelectorAll('a[href],button:not(:disabled),select:not(:disabled),input:not(:disabled)')]; }
  function focus(index = 0) { const a = controls(); a[Math.max(0, Math.min(index, a.length - 1))]?.focus({ preventScroll: true }); }
  function closeSheet() { sheet = null; render(true); }
  function openSheet(name) { sheet = name; render(true); }
  function start() { emit(phase === 'paused' ? 'resume' : phase === 'finished' ? 'retry' : 'begin'); }
  function set(key, value) { settings[key] = value; emit('setting', { key, value }); }
  function heading(panel, eyebrow, title, detail) {
    panel.append(el('p', 'menu-eyebrow', eyebrow), el('h2', '', title));
    if (detail) panel.append(el('p', 'menu-detail', detail));
  }
  function setting(panel, label, key, options) {
    const row = el('label', 'menu-setting');
    row.append(el('span', '', label));
    const input = doc.createElement('select'); input.dataset.setting = key;
    for (const [value, label] of options) { const o = el('option', '', label); o.value = value; input.append(o); }
    if (key === 'audioSyncMs' && !options.some(([value]) => value === String(settings[key]))) {
      const o = el('option', '', String(settings[key]) + ' ms'); o.value = settings[key]; input.append(o);
    }
    input.value = String(settings[key]); input.onchange = () => {
      const value = key === 'audioSyncMs' ? Number(input.value) : ['gentle', 'first88'].includes(key) ? input.value === 'true' : input.value;
      set(key, value);
    };
    row.append(input); panel.append(row);
  }
  function render(takeFocus = false) {
    host.replaceChildren(); host.dataset.phase = phase; host.dataset.sheet = sheet ?? '';
    const visible = ['ready', 'paused', 'finished'].includes(phase);
    host.hidden = !visible;
    if (!visible) return;
    const panel = el('div', 'menu-panel');
    if (sheet) {
      panel.classList.add('menu-sheet');
      panel.setAttribute('role', 'dialog'); panel.setAttribute('aria-label', sheet === 'settings' ? words('settings', '設定') : words('credits', 'クレジット'));
      if (sheet === 'settings') {
        heading(panel, 'PIT SERVICE', words('settings', '設定'), words('settingsHelp', '変更は保存されます。レース中の設定はポーズから変更できます。'));
        setting(panel, words('gentle', '光を弱める'), 'gentle', [['true', '弱める'], ['false', '標準']]);
        if (snapshot.canAssist !== false) {
          setting(panel, words('assist', '運転の補助'), 'assist', [['easy', 'やさしい'], ['normal', 'ふつう'], ['off', 'なし']]);
          setting(panel, words('first88', '最初の88 mphを補助'), 'first88', [['true', '使う'], ['false', '使わない']]);
        } else {
          panel.append(el('p', 'menu-note', '運転の補助はレース開始前に変更できます。'));
        }
        setting(panel, words('sync', '光と音のタイミング'), 'audioSyncMs', [-100,-75,-50,-25,0,25,50,75,100,125,150,175,200].map(n=>[String(n),n === 0 ? '0 ms' : (n > 0 ? '+' : '') + n + ' ms']));
        panel.append(el('p', 'menu-note', words('syncHelp', '光が音より先なら＋、音より遅いなら−へ調整します。')));
      } else {
        heading(panel, 'CREDITS', words('credits', 'クレジット'));
        const list = el('dl', 'menu-credits');
        for (const { role, text } of credits) list.append(el('dt', '', role), el('dd', '', text));
        const link = el('a', 'menu-link', words('notices', '使用ソフトウェアのライセンス'));
        link.href = './notices.txt'; link.target = '_blank'; link.rel = 'noopener';
        panel.append(list, el('p', 'menu-detail', words('creditsDetail', '開発中の試遊版です。')), link);
      }
      panel.append(button(words('back', '戻る'), closeSheet, 'menu-primary'));
    } else if (phase === 'ready') {
      const mark = el('div', 'menu-mark'); mark.append(el('span', 'menu-name', 'PARADOX RALLY'), el('strong', 'menu-number', '88')); panel.append(mark);
      panel.append(el('p', 'menu-detail', words('readyHelp', '連ねる。弾く。88 mphで時代を越える。')));
      const row = el('label', 'menu-first-light'); const checkbox = doc.createElement('input');
      checkbox.type = 'checkbox'; checkbox.checked = Boolean(settings.gentle); checkbox.dataset.setting = 'gentle';
      checkbox.onchange = () => set('gentle', checkbox.checked);
      row.append(checkbox, el('span', '', words('gentle', '光を弱める'))); panel.append(row);
      panel.append(button(words('start', 'スタート'), start, 'menu-primary'));
      panel.append(button(words('jukebox', 'ジュークボックス (全27曲)'), () => emit('jukebox'), 'menu-jukebox'));
      const links = el('div', 'menu-links'); links.append(button(words('settings', '設定'), () => openSheet('settings')),button(words('credits', 'クレジット'), () => openSheet('credits'))); panel.append(links);
    } else if (phase === 'paused') {
      heading(panel, 'PAUSE', words('paused', 'ひと休み'), words('pausedHelp', '続きは、ここから。'));
      panel.append(button(words('resume', 'レースへ戻る'), start, 'menu-primary'),button(words('settings', '設定'), () => openSheet('settings')),button(words('retry', '最初から走る'), () => emit('retry')),button(words('title', 'タイトルへ'), () => emit('title')));
    } else {
      heading(panel, 'FINISH', words('finished', '完走'));
      const time = el('p', 'menu-time', formatTime(snapshot.clockMillis)); time.setAttribute('aria-label', '合計タイム ' + formatTime(snapshot.clockMillis)); panel.append(time);
      const stats = el('dl', 'menu-stats');
      for (const [key, value] of [[words('warps', 'ワープ成功'), warpCount(snapshot.warped, snapshot.laps) + ' / ' + (snapshot.laps ?? 5)], [words('assist', '運転の補助'), { easy: 'やさしい', normal: 'ふつう', off: 'なし' }[snapshot.assist] ?? 'やさしい']]) stats.append(el('dt', '', key),el('dd', '', value));
      panel.append(stats);
      if (snapshot.practice || snapshot.reference) panel.append(el('p', 'menu-note', words('reference', '参考記録')));
      panel.append(button(words('retry', 'もう一度走る'), start, 'menu-primary'), button(words('jukebox', 'ジュークボックス (全27曲)'), () => emit('jukebox'), 'menu-jukebox'), button(words('title', 'タイトルへ'), () => emit('title')),button(words('credits', 'クレジット'), () => openSheet('credits')));
    }
    if (!sheet) panel.append(el('p', 'menu-shortcuts', phase === 'ready' ? 'W / Enter　スタート　　↑↓ / D-pad　選択' : phase === 'paused' ? 'Esc　戻る　　R　最初から　　Q　タイトル' : 'Enter / R　もう一度　　Q　タイトル'));
    host.append(panel);
    if (takeFocus) focus(sheet === 'settings' ? 0 : phase === 'ready' ? 1 : 0);
  }
  function navigate(intent) {
    if (!intent || host.hidden) return;
    const a = controls(), i = a.indexOf(doc.activeElement), current = a[i];
    if (intent === 'back') { if (sheet) closeSheet(); else if (phase === 'paused') emit('resume'); return; }
    if (intent === 'accept') { if (current?.tagName === 'SELECT') return; current?.click(); if (!current) start(); return; }
    if (intent === 'up' || intent === 'down') { focus(moveFocus(i, intent === 'up' ? -1 : 1, a.length)); return; }
    if (current?.tagName === 'SELECT') {
      current.selectedIndex = Math.max(0, Math.min(current.options.length - 1, current.selectedIndex + (intent === 'left' ? -1 : 1)));
      current.dispatchEvent(new win.Event('change', { bubbles: true }));
    } else if (current?.type === 'checkbox') { current.click(); }
  }
  function key(e) {
    if (e.type === 'keyup') { if (swallowed.delete(e.code)) { e.preventDefault(); e.stopImmediatePropagation(); } return; }
    if (e.isComposing || e.altKey || e.ctrlKey || e.metaKey || host.hidden) return;
    let used = true;
    if (e.repeat) { if (swallowed.has(e.code)) {e.preventDefault();e.stopImmediatePropagation();} return; }
    const map = {ArrowUp:'up',ArrowDown:'down',ArrowLeft:'left',ArrowRight:'right',Escape:'back'};
    if (map[e.code]) navigate(map[e.code]);
    else if (e.code === 'Tab') { const a = controls(); focus(moveFocus(a.indexOf(doc.activeElement), e.shiftKey ? -1 : 1, a.length)); }
    else if (e.code === 'Enter' || e.code === 'NumpadEnter' || e.code === 'Space') navigate('accept');
    else if (e.code === 'KeyW' && !sheet && phase === 'ready') used = false;
    else if (e.code === 'KeyR' && !sheet && phase !== 'ready') emit('retry');
    else if (e.code === 'KeyQ' && !sheet && phase !== 'ready') emit('title');
    else used = Boolean(sheet);
    if (used) { swallowed.add(e.code); e.preventDefault(); e.stopImmediatePropagation(); }
  }
  win.addEventListener('keydown', key, true); win.addEventListener('keyup', key, true);
  function update(value) {
    if (destroyed) return;
    snapshot = value;
    for (const k of Object.keys(settings)) if (value[k] !== undefined) settings[k] = value[k];
    const next = value.paused ? 'paused' : value.phase;
    if (next !== phase) sheet = null;
    const nextSignature = [next, next === 'finished' ? value.clockMillis : '', next === 'finished' ? value.warped : ''].join('/');
    if (signature !== nextSignature) { const wasVisible = !host.hidden; phase = next; signature = nextSignature; render(!wasVisible || next === 'ready' || next === 'paused' || next === 'finished'); }
  }
  return {
    update,
    poll(pad) { const consumed = !host.hidden; const next = padIntent(pad, padState); padState = next.state; if (consumed) navigate(next.intent); return consumed; },
    get active() { return !host.hidden; },
    destroy() { destroyed = true; win.removeEventListener('keydown', key, true);win.removeEventListener('keyup', key, true);host.remove(); }
  };
}

