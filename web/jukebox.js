// ジュークボックス(全27曲フルトラック視聴モード): 4ステム独立ミキサー + 64バンド FFT ビジュアライザー + アイリス同期。
import tracks from '../data/jukebox.json';
import { padIntent } from './menu.js';
import { songShelf } from './songs.js';

const RATE = 48_000;
const LIMIT = 12_000_000;
const BARS = 64;
const STEM_ORDER = ['vocals', 'bass', 'drums', 'other', 'backing'];
const STEM_LABELS = {
  vocals: 'VOCALS',
  bass: 'BASS',
  drums: 'DRUMS',
  other: 'OTHER',
  backing: 'BACKING',
};
const ERA_LABELS = {
  y1980: '1980s',
  ancient: 'ANCIENT',
  nearfut: 'NEAR FUT',
  modern: 'MODERN',
  farfut: 'FAR FUT',
  medieval: 'MEDIEVAL',
  earlymodern: 'EARLY MOD',
};
const FILTERS = [
  { key: 'all', label: 'ALL' },
  { key: 'y1980', label: '1980s' },
  { key: 'ancient', label: 'ANCIENT' },
  { key: 'nearfut', label: 'NEAR' },
  { key: 'modern', label: 'MODERN' },
  { key: 'farfut', label: 'FAR' },
  { key: 'extra', label: 'EXTRA' },
];
const ERA_COLORS = {
  y1980: ['#ff5226', '#ff9b52', '#9ce2cf'],
  ancient: ['#ff6a1a', '#ffd04d', '#ff3b14'],
  nearfut: ['#00d9ff', '#ff3ea5', '#7ef9ff'],
  modern: ['#ffb347', '#3dd6c6', '#f3ebdd'],
  farfut: ['#5ce1e6', '#a855f7', '#ff6ad5'],
  medieval: ['#e0a458', '#d95d39', '#f3ebdd'],
  earlymodern: ['#d4a373', '#9ce2cf', '#f3ebdd'],
};
const VISEME_INDEX = {
  aa: 0, ih: 1, ou: 2, ee: 3, oh: 4,
  SIL: 5, PP: 6, FF: 7, TH: 8, DD: 9,
  KK: 10, CH: 11, SS: 12, NN: 13, RR: 14,
  AA: 15, E: 16, I: 17, O: 18, U: 19,
};

function fmtClock(sec) {
  if (!Number.isFinite(sec) || sec < 0) return '0:00';
  const n = Math.floor(sec);
  return `${Math.floor(n / 60)}:${String(n % 60).padStart(2, '0')}`;
}

function findBeat(beats, pos48) {
  if (!Array.isArray(beats) || beats.length < 2) return { index: 0, phase: 0 };
  let lo = 0;
  let hi = beats.length - 1;
  while (lo + 1 < hi) {
    const mid = (lo + hi) >> 1;
    if (beats[mid] <= pos48) lo = mid;
    else hi = mid;
  }
  const a = beats[lo];
  const b = beats[Math.min(lo + 1, beats.length - 1)];
  const phase = b > a ? Math.max(0, Math.min(1, (pos48 - a) / (b - a))) : 0;
  return { index: lo, phase };
}

function findViseme(visemes, pos48) {
  if (!Array.isArray(visemes) || !visemes.length) return 5;
  let lo = 0;
  let hi = visemes.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (visemes[mid].end <= pos48) lo = mid + 1;
    else hi = mid;
  }
  const cue = visemes[lo];
  if (cue && cue.start <= pos48 && pos48 < cue.end) {
    return VISEME_INDEX[cue.shape] ?? 5;
  }
  return 5;
}

export function mountJukebox({ root = document.body, wasm, onOpen, onClose, getGentle = () => false, options = {} }) {
  const doc = root.ownerDocument;
  const win = doc.defaultView;

  const panel = doc.createElement('section');
  panel.id = 'jukebox-ui';
  panel.setAttribute('aria-label', 'JUKEBOX 88');
  panel.hidden = true;

  const vizCanvas = doc.createElement('canvas');
  vizCanvas.id = 'jukebox-viz';
  vizCanvas.setAttribute('aria-hidden', 'true');
  vizCanvas.hidden = true;
  root.append(vizCanvas, panel);

  let active = false;
  let filter = 'all';
  let selectedId = tracks[0]?.id ?? 'eighties';
  let repeat = 'all'; // 'all' | 'one'
  let shuffle = false;
  let volume = 0.8;
  let muted = new Set();
  let solo = null;
  let available = null; // Set<string> | null

  let ctx = null;
  let master = null;
  let analyser = null;
  let freqData = null;
  let waveData = null;
  const peaks = new Float32Array(BARS);

  let current = null; // { id, meta, vocalLevel, visemes, duration, buffers, roles }
  let sources = []; // [{ role, src, gain }]
  let playing = false;
  let loading = false;
  let errorText = '';
  let startAtCtx = 0;
  let offsetSec = 0;
  let loadSeq = 0;
  let seeking = false;
  let smoothEnergy = 0;
  let idleClock = 0;
  let lastNow = 0;
  let gentle = false;
  let padState = {};
  let waitPadRelease = false;
  const trackButtons = new Map();

  const el = (tag, cls, text) => {
    const node = doc.createElement(tag);
    if (cls) node.className = cls;
    if (text !== undefined) node.textContent = text;
    return node;
  };

  function visibleTracks() {
    return tracks.filter(t => {
      if (filter === 'all') return true;
      if (filter === 'extra') return t.era === 'medieval' || t.era === 'earlymodern';
      return t.era === filter;
    });
  }

  function currentMeta() {
    return tracks.find(t => t.id === selectedId) ?? tracks[0];
  }

  function currentTimeSec() {
    if (!current) return 0;
    if (!playing || !ctx) return Math.max(0, Math.min(current.duration, offsetSec));
    const elapsed = Math.max(0, ctx.currentTime - startAtCtx);
    return Math.max(0, Math.min(current.duration, offsetSec + elapsed));
  }

  function stemGain(role) {
    if (solo !== null) return solo === role ? 1 : 0;
    return muted.has(role) ? 0 : 1;
  }

  function applyGains() {
    if (!ctx) return;
    const now = ctx.currentTime;
    if (master) master.gain.setTargetAtTime(volume, now, 0.02);
    for (const entry of sources) {
      entry.gain.gain.setTargetAtTime(stemGain(entry.role), now, 0.02);
    }
    updateStemButtons();
  }

  function stopSources() {
    for (const entry of sources) {
      try {
        entry.src.onended = null;
        entry.src.stop();
        entry.src.disconnect();
        entry.gain.disconnect();
      } catch {
        // already stopped
      }
    }
    sources = [];
  }

  function ensureAudio() {
    if (ctx) {
      if (ctx.state === 'suspended') ctx.resume().catch(() => {});
      return ctx;
    }
    const AC = win.AudioContext || win.webkitAudioContext;
    if (!AC) throw Error('このブラウザでは AudioContext が使えません');
    try {
      ctx = new AC({ latencyHint: 'playback', sampleRate: RATE });
    } catch {
      ctx = new AC({ latencyHint: 'playback' });
    }
    master = ctx.createGain();
    master.gain.value = volume;
    analyser = ctx.createAnalyser();
    analyser.fftSize = 512;
    analyser.smoothingTimeConstant = 0.78;
    master.connect(analyser);
    analyser.connect(ctx.destination);
    freqData = new Uint8Array(analyser.frequencyBinCount);
    waveData = new Uint8Array(analyser.fftSize);
    if (ctx.state === 'suspended') ctx.resume().catch(() => {});
    return ctx;
  }

  function startFrom(sec) {
    if (!current || !ctx) return;
    stopSources();
    offsetSec = Math.max(0, Math.min(Math.max(0, current.duration - 0.05), sec));
    const when = ctx.currentTime + 0.03;
    startAtCtx = when;
    const myTrack = current;
    const mySeq = loadSeq;
    let endedHandled = false;
    sources = myTrack.roles.map(role => {
      const src = ctx.createBufferSource();
      src.buffer = myTrack.buffers[role];
      const gain = ctx.createGain();
      gain.gain.value = stemGain(role);
      src.connect(gain);
      gain.connect(master);
      if (role === myTrack.roles[0]) {
        src.onended = () => {
          if (endedHandled || !playing || loadSeq !== mySeq || current !== myTrack) return;
          endedHandled = true;
          playing = false;
          offsetSec = 0;
          if (repeat === 'one') {
            startFrom(0);
          } else {
            nextTrack(1);
          }
        };
      }
      src.start(when, offsetSec);
      return { role, src, gain };
    });
    playing = true;
    renderHeader();
    updateTransport();
  }

  function pausePlayback() {
    if (!playing) return;
    offsetSec = currentTimeSec();
    playing = false;
    stopSources();
    renderHeader();
    updateTransport();
  }

  function togglePlay() {
    if (!active) return;
    if (loading) return;
    if (playing) {
      pausePlayback();
      return;
    }
    try {
      ensureAudio();
      if (current && current.id === selectedId) {
        const at = offsetSec >= current.duration - 0.1 ? 0 : offsetSec;
        startFrom(at);
      } else {
        void loadAndPlay(selectedId, true);
      }
    } catch (error) {
      errorText = String(error.message ?? error);
      renderHeader();
    }
  }

  async function refreshAvailable() {
    try {
      const shelf = await songShelf(options);
      const set = new Set();
      if (shelf) {
        for (const t of tracks) {
          if (shelf.has('song-' + t.id)) set.add(t.id);
        }
      }
      available = set;
      renderList();
    } catch {
      available = new Set();
      renderList();
    }
  }

  async function loadAndPlay(id, autoPlay = true) {
    const seq = ++loadSeq;
    selectedId = id;
    stopSources();
    playing = false;
    offsetSec = 0;
    errorText = '';
    loading = true;
    // Drop the previous track's AudioBuffers immediately so RAM stays tiny.
    current = null;
    peaks.fill(0);
    panel.dataset.era = currentMeta().era;
    renderHeader();
    renderStemBar();
    updateActiveTrack();
    updateTransport();

    try {
      const shelf = await songShelf(options);
      if (seq !== loadSeq) return;
      if (!shelf?.has('song-' + id)) {
        throw Error('この環境には音源パックがありません');
      }
      const bytes = await shelf.take('song-' + id, LIMIT);
      if (seq !== loadSeq) return;
      const unpacked = wasm.speakersUnpackJukebox(bytes);
      const meta = JSON.parse(unpacked.meta);
      const vocalLevel = unpacked.vocalLevel;
      const roles = STEM_ORDER.filter(r => unpacked.stems && unpacked.stems[r]);
      if (!roles.length) throw Error('ステムが見つかりません');

      const audio = ensureAudio();
      const buffers = {};
      let duration = 0;
      await Promise.all(roles.map(async role => {
        const raw = unpacked.stems[role];
        const copy = raw.slice().buffer;
        const decoded = await audio.decodeAudioData(copy);
        buffers[role] = decoded;
        duration = Math.max(duration, decoded.duration);
      }));
      if (seq !== loadSeq) return;

      current = {
        id,
        meta,
        vocalLevel,
        visemes: Array.isArray(meta.visemes) ? meta.visemes : [],
        duration,
        buffers,
        roles,
      };
      loading = false;
      renderHeader();
      renderStemBar();
      renderList();
      if (autoPlay && active) {
        if (audio.state === 'suspended') {
          await audio.resume().catch(() => {});
          if (seq !== loadSeq || !active || playing) return;
        }
        if (audio.state === 'running') {
          startFrom(offsetSec);
        } else {
          playing = false;
          renderHeader();
          updateTransport();
        }
      } else {
        updateTransport();
      }
    } catch (error) {
      if (seq !== loadSeq) return;
      loading = false;
      errorText = String(error.message ?? error);
      renderHeader();
      updateTransport();
    }
  }

  function nextTrack(step) {
    const list = visibleTracks();
    const pool = list.length ? list : tracks;
    if (!pool.length) return;
    if (shuffle && pool.length > 1) {
      const candidates = pool.filter(t => t.id !== selectedId);
      const pick = candidates[Math.floor(Math.random() * candidates.length)];
      void loadAndPlay(pick.id, true);
      return;
    }
    const idx = pool.findIndex(t => t.id === selectedId);
    const next = pool[((idx < 0 ? 0 : idx) + step + pool.length) % pool.length];
    void loadAndPlay(next.id, true);
  }

  // Build static DOM shell once (strict CSP: no innerHTML, no inline styles/scripts).
  const top = el('header', 'jb-top');
  const brand = el('div', 'jb-brand');
  brand.append(el('span', 'jb-brand-name', 'JUKEBOX'), el('strong', 'jb-brand-num', '88'));
  const backBtn = el('button', 'jb-back', '← タイトルへ');
  backBtn.type = 'button';
  backBtn.onclick = () => close();
  top.append(brand, backBtn);

  const nowCard = el('div', 'jb-now');
  const nowBadges = el('div', 'jb-badges');
  const nowEra = el('span', 'jb-era-pill', '');
  const nowLang = el('span', 'jb-lang-pill', '');
  const nowBpm = el('span', 'jb-meta-pill', '');
  nowBadges.append(nowEra, nowLang, nowBpm);
  const nowTitle = el('h2', 'jb-title', '');
  const nowGenre = el('p', 'jb-genre', '');
  const nowStatus = el('p', 'jb-status', '');
  nowCard.append(nowBadges, nowTitle, nowGenre, nowStatus);

  const seekWrap = el('div', 'jb-seek-wrap');
  const seekBar = doc.createElement('input');
  seekBar.type = 'range';
  seekBar.className = 'jb-seek';
  seekBar.min = '0';
  seekBar.max = '1000';
  seekBar.value = '0';
  seekBar.setAttribute('aria-label', '再生位置');
  const timeRow = el('div', 'jb-times');
  const timeNow = el('span', '', '0:00');
  const timeEnd = el('span', '', '0:00');
  timeRow.append(timeNow, timeEnd);
  seekBar.addEventListener('pointerdown', () => { seeking = true; });
  seekBar.addEventListener('pointerup', () => { seeking = false; });
  seekBar.addEventListener('pointercancel', () => { seeking = false; });
  seekBar.addEventListener('change', () => {
    seeking = false;
    if (!current) return;
    const sec = (Number(seekBar.value) / 1000) * current.duration;
    if (playing) startFrom(sec);
    else { offsetSec = sec; updateTransport(); }
  });
  seekWrap.append(seekBar, timeRow);

  const transport = el('div', 'jb-transport');
  const prevBtn = el('button', 'jb-btn', '⏮');
  prevBtn.type = 'button';
  prevBtn.title = '前の曲';
  prevBtn.setAttribute('aria-label', '前の曲');
  prevBtn.onclick = () => nextTrack(-1);

  const playBtn = el('button', 'jb-btn jb-play', '▶');
  playBtn.type = 'button';
  playBtn.title = '再生 / 一時停止';
  playBtn.setAttribute('aria-label', '再生 / 一時停止');
  playBtn.onclick = () => togglePlay();

  const nextBtn = el('button', 'jb-btn', '⏭');
  nextBtn.type = 'button';
  nextBtn.title = '次の曲';
  nextBtn.setAttribute('aria-label', '次の曲');
  nextBtn.onclick = () => nextTrack(1);

  const shuffleBtn = el('button', 'jb-btn jb-mode', 'SHF');
  shuffleBtn.type = 'button';
  shuffleBtn.setAttribute('aria-pressed', 'false');
  shuffleBtn.onclick = () => {
    shuffle = !shuffle;
    shuffleBtn.setAttribute('aria-pressed', String(shuffle));
    shuffleBtn.classList.toggle('is-on', shuffle);
  };

  const repeatBtn = el('button', 'jb-btn jb-mode', 'ALL');
  repeatBtn.type = 'button';
  repeatBtn.setAttribute('aria-label', 'リピート切替');
  repeatBtn.onclick = () => {
    repeat = repeat === 'all' ? 'one' : 'all';
    repeatBtn.textContent = repeat === 'one' ? '1曲' : 'ALL';
    repeatBtn.classList.toggle('is-on', repeat === 'one');
  };
  transport.append(prevBtn, playBtn, nextBtn, shuffleBtn, repeatBtn);

  const volRow = el('label', 'jb-vol-row');
  volRow.append(el('span', 'jb-vol-label', 'VOL'));
  const volBar = doc.createElement('input');
  volBar.type = 'range';
  volBar.className = 'jb-vol';
  volBar.min = '0';
  volBar.max = '100';
  volBar.value = String(Math.round(volume * 100));
  volBar.setAttribute('aria-label', '音量');
  volBar.addEventListener('input', () => {
    volume = Number(volBar.value) / 100;
    applyGains();
  });
  volRow.append(volBar);

  const stemBox = el('div', 'jb-stems');
  const stemTitle = el('div', 'jb-section-label', 'STEMS  (クリック: ON/OFF ・ Shift+クリック: SOLO)');
  const stemRow = el('div', 'jb-stem-row');
  stemBox.append(stemTitle, stemRow);

  const filterRow = el('div', 'jb-filters');
  for (const f of FILTERS) {
    const b = el('button', 'jb-filter', f.label);
    b.type = 'button';
    b.dataset.filter = f.key;
    b.classList.toggle('is-on', f.key === filter);
    b.onclick = () => {
      filter = f.key;
      for (const child of filterRow.children) {
        child.classList.toggle('is-on', child.dataset.filter === filter);
      }
      renderList();
    };
    filterRow.append(b);
  }

  const listEl = el('div', 'jb-list');
  listEl.setAttribute('role', 'list');

  panel.append(top, nowCard, seekWrap, transport, volRow, stemBox, filterRow, listEl);

  function renderHeader() {
    const t = currentMeta();
    nowEra.textContent = ERA_LABELS[t.era] ?? t.era;
    nowLang.textContent = t.language.toUpperCase();
    nowBpm.textContent = `${Math.round(t.bpm)} BPM / ${t.key}`;
    nowTitle.textContent = t.title;
    nowGenre.textContent = t.genre;
    if (errorText) {
      nowStatus.textContent = errorText;
      nowStatus.dataset.kind = 'error';
    } else if (loading) {
      nowStatus.textContent = '音源を展開中…';
      nowStatus.dataset.kind = 'loading';
    } else if (playing) {
      nowStatus.textContent = '再生中 — AILIS LIVE';
      nowStatus.dataset.kind = 'playing';
    } else if (current) {
      nowStatus.textContent = '一時停止';
      nowStatus.dataset.kind = 'paused';
    } else {
      nowStatus.textContent = '▶ で再生';
      nowStatus.dataset.kind = 'idle';
    }
  }

  function renderStemBar() {
    stemRow.replaceChildren();
    const roles = current?.roles ?? ['vocals', 'bass', 'drums', 'other'];
    for (const role of roles) {
      const b = el('button', 'jb-stem', STEM_LABELS[role] ?? role.toUpperCase());
      b.type = 'button';
      b.dataset.role = role;
      b.onclick = event => {
        if (event.shiftKey) {
          solo = solo === role ? null : role;
        } else {
          if (solo !== null && solo !== role) {
            solo = null;
          } else if (solo === role) {
            solo = null;
          } else if (muted.has(role)) {
            muted.delete(role);
          } else {
            muted.add(role);
          }
        }
        applyGains();
      };
      stemRow.append(b);
    }
    updateStemButtons();
  }

  function updateStemButtons() {
    for (const b of stemRow.children) {
      const role = b.dataset.role;
      const isSolo = solo === role;
      const isAudible = stemGain(role) > 0;
      b.classList.toggle('is-solo', isSolo);
      b.classList.toggle('is-muted', !isAudible);
      b.setAttribute('aria-pressed', String(isAudible));
    }
  }

  function updateActiveTrack() {
    for (const [id, row] of trackButtons) {
      row.classList.toggle('is-active', id === selectedId);
    }
  }

  function renderList() {
    trackButtons.clear();
    listEl.replaceChildren();
    for (const t of visibleTracks()) {
      const row = doc.createElement('button');
      row.type = 'button';
      row.className = 'jb-track';
      row.classList.toggle('is-active', t.id === selectedId);
      const missing = available !== null && !available.has(t.id);
      row.classList.toggle('is-missing', missing);
      const main = el('span', 'jb-track-main');
      main.append(el('span', 'jb-track-title', t.title), el('span', 'jb-track-sub', `${ERA_LABELS[t.era] ?? t.era} ・ ${Math.round(t.bpm)} BPM ・ ${t.language.toUpperCase()}`));
      const len = el('span', 'jb-track-len', fmtClock(t.seconds));
      row.append(main, len);
      row.onclick = () => {
        if (t.id === selectedId && current) togglePlay();
        else void loadAndPlay(t.id, true);
      };
      trackButtons.set(t.id, row);
      listEl.append(row);
    }
  }

  function updateTransport() {
    playBtn.textContent = playing ? '⏸' : '▶';
    playBtn.disabled = loading;
    const dur = current?.duration ?? currentMeta().seconds;
    const pos = currentTimeSec();
    if (!seeking) {
      seekBar.value = dur > 0 ? String(Math.round((pos / dur) * 1000)) : '0';
    }
    timeNow.textContent = fmtClock(pos);
    timeEnd.textContent = fmtClock(dur);
  }

  function drawVisualizer(energy, beatPhase, era) {
    const dpr = Math.min(2, win.devicePixelRatio || 1);
    const cssW = Math.max(1, vizCanvas.clientWidth || win.innerWidth);
    const cssH = Math.max(1, vizCanvas.clientHeight || Math.min(200, win.innerHeight * 0.24));
    const width = Math.max(1, Math.floor(cssW * dpr));
    const height = Math.max(1, Math.floor(cssH * dpr));
    if (vizCanvas.width !== width || vizCanvas.height !== height) {
      vizCanvas.width = width;
      vizCanvas.height = height;
    }
    const g = vizCanvas.getContext('2d');
    if (!g) return;
    g.clearRect(0, 0, width, height);

    const [c1, c2, c3] = ERA_COLORS[era] ?? ERA_COLORS.y1980;
    const pulse = gentle ? 0.12 : 0.18 + 0.30 * energy * (1 - beatPhase * 0.5);

    // Subtle horizon glow
    const bg = g.createLinearGradient(0, 0, 0, height);
    bg.addColorStop(0, 'rgba(12, 16, 20, 0)');
    bg.addColorStop(1, `rgba(12, 16, 20, ${gentle ? 0.62 : 0.78})`);
    g.fillStyle = bg;
    g.fillRect(0, 0, width, height);

    const padX = Math.max(16, width * 0.025);
    const drawW = width - padX * 2;
    const baseY = height - 10 * dpr;
    const maxH = height * 0.72;
    const slotW = drawW / BARS;
    const barW = Math.max(2, slotW * 0.68);

    const grad = g.createLinearGradient(0, baseY, 0, baseY - maxH);
    grad.addColorStop(0, c1);
    grad.addColorStop(0.65, c2);
    grad.addColorStop(1, c3);

    const bins = freqData ? freqData.length : 0;
    for (let i = 0; i < BARS; i++) {
      let val = 0;
      if (bins > 0 && playing) {
        const lo = Math.floor(Math.pow(i / BARS, 1.45) * (bins * 0.56));
        const hi = Math.max(lo + 1, Math.floor(Math.pow((i + 1) / BARS, 1.45) * (bins * 0.56)));
        let sum = 0;
        for (let b = lo; b < hi && b < bins; b++) sum += freqData[b];
        const raw = (sum / Math.max(1, hi - lo)) / 255;
        val = Math.min(1, Math.pow(raw, 0.72) * 1.15);
      } else if (playing) {
        val = 0.08;
      } else {
        val = 0.03 + 0.025 * Math.sin(idleClock * 2.2 + i * 0.35);
      }
      if (val > peaks[i]) peaks[i] = val;
      else peaks[i] = Math.max(val, peaks[i] - (gentle ? 0.012 : 0.018));

      const x = padX + i * slotW + (slotW - barW) * 0.5;
      const h = Math.max(2 * dpr, val * maxH);
      g.fillStyle = grad;
      g.globalAlpha = gentle ? 0.72 : 0.90;
      g.fillRect(x, baseY - h, barW, h);

      // Peak cap
      const ph = peaks[i] * maxH;
      g.fillStyle = c3;
      g.globalAlpha = gentle ? 0.65 : 0.95;
      g.fillRect(x, baseY - ph - 3 * dpr, barW, 2 * dpr);
    }

    // Oscilloscope waveform ribbon
    if (waveData && waveData.length && playing) {
      g.beginPath();
      g.strokeStyle = c3;
      g.lineWidth = (gentle ? 1.5 : 2.2) * dpr;
      g.globalAlpha = pulse + 0.45;
      const midY = height * 0.52;
      const amp = height * (gentle ? 0.14 : 0.24);
      for (let i = 0; i < waveData.length; i += 2) {
        const x = padX + (i / (waveData.length - 1)) * drawW;
        const y = midY + ((waveData[i] - 128) / 128) * amp;
        if (i === 0) g.moveTo(x, y);
        else g.lineTo(x, y);
      }
      g.stroke();
    }
    g.globalAlpha = 1;
  }

  function handleKey(event) {
    if (!active) return;
    if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
    const tag = event.target?.tagName;
    if (event.code === 'Escape') {
      event.preventDefault();
      event.stopImmediatePropagation();
      close();
    } else if (event.code === 'Space' && tag !== 'BUTTON' && tag !== 'INPUT') {
      event.preventDefault();
      event.stopImmediatePropagation();
      if (!event.repeat) togglePlay();
    } else if (event.code === 'ArrowLeft' && tag !== 'INPUT') {
      event.preventDefault();
      event.stopImmediatePropagation();
      if (!event.repeat) nextTrack(-1);
    } else if (event.code === 'ArrowRight' && tag !== 'INPUT') {
      event.preventDefault();
      event.stopImmediatePropagation();
      if (!event.repeat) nextTrack(1);
    }
  }
  win.addEventListener('keydown', handleKey, true);

  function open(initialId) {
    if (active) return;
    active = true;
    if (initialId && tracks.some(t => t.id === initialId)) {
      selectedId = initialId;
    }
    panel.hidden = false;
    vizCanvas.hidden = false;
    gentle = Boolean(getGentle());
    waitPadRelease = true;
    padState = {};
    panel.dataset.era = currentMeta().era;
    lastNow = performance.now();
    renderHeader();
    renderStemBar();
    renderList();
    updateTransport();
    void refreshAvailable();
    onOpen?.();
    // Auto-start playback when opened from a user gesture (or show ▶ if blocked).
    void loadAndPlay(selectedId, true);
  }

  function close() {
    if (!active) return;
    active = false;
    ++loadSeq;
    loading = false;
    playing = false;
    stopSources();
    current = null;
    panel.hidden = true;
    vizCanvas.hidden = true;
    if (ctx && ctx.state === 'running') ctx.suspend().catch(() => {});
    onClose?.();
  }

  function tick(now) {
    const dt = Math.max(0, Math.min(0.1, (now - (lastNow || now)) / 1000));
    lastNow = now;
    idleClock += dt;
    if (!active) {
      return { active: false, era: 'y1980', beatPhase: 0, beatIndex: 0, mouth: 0, viseme: 5, energy: 0, playing: false };
    }

    let bassEnergy = 0;
    if (analyser && freqData && waveData && playing) {
      analyser.getByteFrequencyData(freqData);
      analyser.getByteTimeDomainData(waveData);
      let bass = 0;
      const bassBins = Math.min(18, freqData.length);
      for (let i = 0; i < bassBins; i++) bass += freqData[i];
      bassEnergy = bass / (bassBins * 255);
    }
    smoothEnergy += (bassEnergy - smoothEnergy) * Math.min(1, dt * 12);

    const t = currentMeta();
    const pos = currentTimeSec();
    const pos48 = pos * RATE;
    let beat = { index: 0, phase: 0 };
    let mouth = 0;
    let viseme = 5;
    if (current && playing) {
      beat = findBeat(current.meta.beats, pos48);
      if (stemGain('vocals') > 0 && current.vocalLevel?.length) {
        const rawLevel = current.vocalLevel[Math.floor(pos48 / 960)] ?? 0;
        mouth = Math.min(1, Math.sqrt((rawLevel / 255) * 2));
        viseme = current.visemes.length
          ? findViseme(current.visemes, pos48)
          : (mouth > 0.08 ? Math.floor(pos * 4.5) % 5 : 5);
      }
    } else {
      const bpm = t.bpm || 135;
      const beatsElapsed = (idleClock * bpm) / 60;
      beat = { index: Math.floor(beatsElapsed), phase: beatsElapsed % 1 };
    }

    updateTransport();
    drawVisualizer(smoothEnergy, beat.phase, t.era);

    return {
      active: true,
      era: t.era,
      beatPhase: beat.phase,
      beatIndex: beat.index >>> 0,
      mouth,
      viseme,
      energy: smoothEnergy,
      playing,
    };
  }

  function poll(pad) {
    if (!active) return;
    const next = padIntent(pad, padState);
    padState = next.state;
    if (waitPadRelease) {
      if (!Object.values(next.state).some(Boolean)) waitPadRelease = false;
      return;
    }
    if (next.intent === 'back') close();
    else if (next.intent === 'accept') togglePlay();
    else if (next.intent === 'left' || next.intent === 'up') nextTrack(-1);
    else if (next.intent === 'right' || next.intent === 'down') nextTrack(1);
  }

  return {
    open,
    close,
    poll,
    tick,
    get active() { return active; },
    destroy() {
      close();
      win.removeEventListener('keydown', handleKey, true);
      if (ctx && ctx.state !== 'closed') ctx.close().catch(() => {});
      panel.remove();
      vizCanvas.remove();
    },
  };
}
