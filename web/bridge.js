// 本体を起動し、フレームを回す。遊びの状態は、全部、本体が持つ。
import init, { Boot, initThreadPool } from './pkg/pr88.js';
import * as wasm from './pkg/pr88.js';
import { audioSwitch } from './audio.js';
import { loadMoreSongs, loadSongs, rotateRaceSongs } from './songs.js';
import { loadNight, renderSize } from './night.js';
import { readPad } from './pad.js';
import { openSave } from './save.js';
import { mountMenu } from './menu.js';
import { mountJukebox } from './jukebox.js';
import text from '../data/text/ja.json';
import credits from '../data/credits.json';

const canvas = document.getElementById('game');

export async function play(fail) {
  const params = new URLSearchParams(location.search);
  const light = __DEV__ && params.get('quality') === 'light';
  const size = () => {
    [canvas.width, canvas.height] = renderSize(innerWidth, innerHeight, devicePixelRatio, light);
  };
  const asked = Math.floor(Number(params.get('workers'))) || 8;
  const workers = Math.max(2, Math.min(8, navigator.hardwareConcurrency - 2, asked));
  let notified = false;
  const notify = message => {
    if (notified) return;
    notified = true;
    const note = document.createElement('div');
    note.id = 'save-notice';
    note.setAttribute('role', 'status');
    note.textContent = message;
    const close = document.createElement('button');
    close.type = 'button';
    close.textContent = '閉じる';
    close.addEventListener('click', () => note.remove());
    note.append(close);
    document.body.append(note);
  };
  const save = await openSave(notify);

  let memory;
  let game;
  let songs;
  let night;
  try {
    ({ memory } = await init());
    await initThreadPool(workers);
    songs = await loadSongs(wasm);
    if (songs.error) notify('曲を読み込めなかったため、拍の音で続けます。');
    size();
    const boot = new Boot(workers);
    await save.restore(boot);
    game = await boot.launch(canvas, JSON.stringify(Object.fromEntries(params)));
    night = await loadNight(game);
  }
  catch (error) { save.close(); throw error; }
  let writes = Promise.resolve();
  const photo = __DEV__ && params.has('photo');
  const sound = audioSwitch(wasm, memory, photo || params.has('mute'), __DEV__ && params.get('measure') === 'm2');
  const audioStart = document.getElementById('audio-start');
  const wake = () => {
    audioStart.hidden = true;
    sound.wake();
  };

  let menu, menuPhase = -1, menuPadHeld = false;
  let rotationWave = 1, racesFinished = 0, countedThisFinish = false, rotatedThisFinish = false, rotateTimer = null, moreRequested = false;
  const held = new Set();
  const emptyPad = new Float32Array();
  let jukebox;
  const ensureMoreSongs = () => {
    if (moreRequested || !songs.ids.length) return;
    moreRequested = true;
    void loadMoreSongs(wasm, { progress: more => { songs.more = more; } }).then(more => {
      rotationWave = (more.rotation ?? 0) + 1;
    });
  };
  const triggerRotation = () => {
    if (!songs.ids.length || !moreRequested) return;
    void rotateRaceSongs(wasm, rotationWave++).then(res => {
      if (songs.more) songs.more.rotated = res;
    });
  };
  const updateMenu = () => {
    if (!menu) return;
    if (jukebox?.active) return;
    const phase = game.menu_state();
    if (phase !== menuPhase) {
      const prev = menuPhase;
      menuPhase = phase;
      const view = JSON.parse(game.menu_view());
      menu.update(view);
      if (phase === 3 && !rotatedThisFinish) {
        if (!countedThisFinish) {
          countedThisFinish = true;
          racesFinished++;
        }
        if (racesFinished % 2 === 0) {
          clearTimeout(rotateTimer);
          rotateTimer = setTimeout(() => {
            rotateTimer = null;
            if (!rotatedThisFinish && !jukebox?.active && game.menu_state() === 3) {
              rotatedThisFinish = true;
              triggerRotation();
            }
          }, 2500);
        } else {
          rotatedThisFinish = true;
        }
      } else if (phase === 1 && prev === 3 && !rotatedThisFinish) {
        clearTimeout(rotateTimer);
        rotateTimer = null;
        rotatedThisFinish = true;
        triggerRotation();
      } else if (phase === 0) {
        clearTimeout(rotateTimer);
        rotateTimer = null;
        countedThisFinish = false;
        rotatedThisFinish = false;
      }
    }
  };
  jukebox = mountJukebox({
    wasm,
    getGentle: () => {
      try { return Boolean(JSON.parse(game.menu_view()).gentle); } catch { return false; }
    },
    onOpen: () => {
      sound.rest();
      for (const code of held) game.key(code, false);
      held.clear();
      game.jukebox_state(true, 'y1980', 0, 0, 0, 5, 0, false);
      menuPhase = -1;
      menu?.update({ phase: 'jukebox', paused: false });
    },
    onClose: () => {
      game.jukebox_state(false, 'y1980', 0, 0, 0, 5, 0, false);
      ensureMoreSongs();
      menuPhase = -1;
      updateMenu();
    },
  });
  // Photo views and instrumented trials keep their existing input surface.
  const menusEnabled = !photo && (params.get('menu') === '1' || (!params.has('instrument') && !params.has('dev') && !params.has('scene') && !params.has('pilot') && !params.has('measure')));
  if (menusEnabled) {
    game.use_menu();
    menu = mountMenu({ text, credits, initialSettings: JSON.parse(game.menu_view()), action: (name, value) => {
      try {
        if (name === 'jukebox') {
          jukebox.open(params.get('track') ?? undefined);
          return;
        }
        if (['begin', 'resume', 'retry'].includes(name)) wake();
        for (const code of held) game.key(code, false);
        held.clear();
        game.menu_action(name, JSON.stringify(value ?? null));
        // settings are already represented by the DOM; refresh on the next transition.
        if (name !== 'setting') updateMenu();
      } catch (error) { notify(String(error.message ?? error)); }
    }});
    updateMenu();
  }
  if (!photo && params.get('jukebox') === '1') {
    jukebox.open(params.get('track') ?? undefined);
  }

  // 起動を待つ間に窓の大きさが変わっていても、最初のフレームで合わせる。
  let resized = true;
  addEventListener('resize', () => { resized = true; });

  const key = (event, down) => {
    if (jukebox?.active) return;
    // ほかの操作中に押したキーを奪わない。修飾キーが後から押された場合も、離した通知は通す。
    if (down && (event.isComposing || event.ctrlKey || event.metaKey || event.altKey ||
      (event.target.closest?.('input, textarea, select, button, [contenteditable]') && !(event.code === 'KeyW' && menu?.active && !document.getElementById('race-menu')?.dataset.sheet)))) return;
    if (down && event.repeat) {
      if (held.has(event.code)) event.preventDefault();
      return;
    }
    if (!down && !held.delete(event.code)) return;
    if (game.key(event.code, down)) {
      if (down) {
        held.add(event.code);
        wake();
      }
      event.preventDefault();
    }
  };
  addEventListener('keydown', event => key(event, true));
  addEventListener('keyup', event => key(event, false));
  if (__DEV__ && photo) {
    canvas.style.cursor = 'grab';
    canvas.style.touchAction = 'none';
    let lastPoint;
    canvas.addEventListener('pointerdown', e => {
      if (e.button !== 0 || !e.isPrimary) return;
      canvas.setPointerCapture(e.pointerId);
      canvas.style.cursor = 'grabbing';
      lastPoint = e;
    });
    canvas.addEventListener('pointermove', e => {
      if (lastPoint?.pointerId !== e.pointerId || !canvas.hasPointerCapture(e.pointerId)) return;
      const scale = 4 / Math.max(1, canvas.clientHeight);
      game.orbit((lastPoint.clientX - e.clientX) * scale, (e.clientY - lastPoint.clientY) * scale, 0);
      lastPoint = e;
    });
    canvas.addEventListener('lostpointercapture', () => { lastPoint = null; canvas.style.cursor = 'grab'; });
    canvas.addEventListener('wheel', e => {
      if (e.ctrlKey || e.metaKey) return;
      e.preventDefault();
      const scale = e.deltaMode === 0 ? 0.006 : e.deltaMode === 1 ? 0.2 : 1;
      game.orbit(0, 0, -e.deltaY * scale);
    }, { passive: false });
  } else {
    canvas.addEventListener('click', () => { if (!jukebox?.active) { wake(); game.begin(); } });
  }
  let last;
  let connected = false, startHeld = false, waitForRelease = false;
  const leave = () => {
    held.clear();
    connected = false;
    waitForRelease = true;
    last = undefined;
    game.blur();
    sound.rest();
  };
  addEventListener('blur', leave);
  addEventListener('pagehide', event => {
    if (!event.persisted) { jukebox?.destroy(); sound.close(); save.close(); }
  });
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) leave();
  });

  const observe = () => ({
    ...JSON.parse(game.observe()),
    isolated: crossOriginIsolated,
    audioState: sound.state,
    audioFailure: sound.trouble,
    songs,
    jukeboxActive: Boolean(jukebox?.active),
    visualLoad: night.state,
    ...sound.timing(),
    wasmBytes: memory.buffer.byteLength,
    saveReadOnly: save.readOnly,
  });
  if (params.get('instrument') === 'on') {
    Object.defineProperty(window, 'observePr88', { value: observe });
  }
  let refresh;
  if (__DEV__ && params.has('dev')) {
    const link = document.createElement('link');
    link.rel = 'stylesheet';
    link.href = './dev.css';
    document.head.append(link);
    const { mountDev } = await import('./dev.js');
    refresh = mountDev(game, observe);
  }

  let shown = false, requestedDetail = false;
  requestAnimationFrame(function step(now) {
    try {
      if (resized) {
        resized = false;
        size();
        game.resize(canvas.width, canvas.height);
      }
      const active = !document.hidden && document.hasFocus();
      const pad = active ? readPad(navigator) : null;
      // 最初の Start がブラウザの操作に数えられないときは、無音で発進しない。
      // キーやクリックを受けた後も、押したままの Start はポーズに使わない。
      if (!waitForRelease && (pad?.buttons[9] > 0.5 || (menu?.active && pad?.buttons[0] > 0.5)) && !params.has('mute') &&
          sound.state === 'off' && !navigator.userActivation?.hasBeenActive) {
        audioStart.hidden = false;
        waitForRelease = true;
      }
      if (active && waitForRelease) {
        // タブを離れたまま押した Start で、戻った瞬間に勝手に再開しない。
        if (pad && (pad.buttons[9] > 0.5 || (menu?.active && pad.buttons[0] > 0.5))) {
          pad.buttons[9] = 0;
          if (menu?.active) pad.buttons[0] = 0;
        } else waitForRelease = false;
      }
      if (jukebox?.active) {
        jukebox.poll(pad);
        const jb = jukebox.tick(now);
        game.jukebox_state(jb.active, jb.era, jb.beatPhase, jb.beatIndex, jb.mouth, jb.viseme, jb.energy, jb.playing);
        game.pad(emptyPad, emptyPad);
      } else {
        const menuConsumed = menu?.poll(pad) ?? false;
        if (menuConsumed && pad && [0, 1, 9].some(i => pad.buttons[i] > .5)) menuPadHeld = true;
        if (menuPadHeld && (!pad || [0, 1, 9].every(i => !(pad.buttons[i] > .5)))) menuPadHeld = false;
        if (menuConsumed || menuPadHeld) game.pad(emptyPad, emptyPad);
        else if (pad) {
          if (pad.buttons[9] > 0.5 && !startHeld) wake();
          game.pad(pad.axes, pad.buttons);
        }
        else if (connected) game.pad(new Float32Array(), new Float32Array());
        startHeld = (pad?.buttons[9] ?? 0) > 0.5;
        connected = pad !== null;
        sound.sync();
      }
      const flags = game.frame(Math.max(0, now - (last ?? now)) / 1000);
      if (shown && !requestedDetail) {
        requestedDetail = true;
        // 残りの曲は、詳細な絵のあとで1曲ずつ。最初の2曲が無ければ、拍の音のまま。
        void night.upgrade().catch(error => notify(String(error.message ?? error))).then(() => {
          if (!jukebox?.active) ensureMoreSongs();
        });
      }
      if (flags & 1) {
        const entries = game.saves();
        writes = writes.then(() => save.write(entries)).catch(() => notify('記録を保存できませんでした。このまま遊べます。'));
      }
      if (flags & 16) void writes.then(() => save.persist()).catch(() => {});
      if (__DEV__ && (flags & 32)) {
        const report = game.report();
        if (report) {
          const url = URL.createObjectURL(new Blob([report], { type: 'application/json' }));
          const link = document.createElement('a');
          link.href = url;
          link.download = `pr88-m1-${Date.now()}.json`;
          link.textContent = '測定を保存';
          link.className = 'measurement-download';
          document.querySelector('.measurement-download')?.remove();
          document.body.append(link);
          link.click();
          setTimeout(() => { URL.revokeObjectURL(url); link.remove(); }, 60_000);
        }
      }
      updateMenu();
      refresh?.(now);
      if (flags & 4) sound.rest();
      canvas.classList.toggle('running', Boolean(flags & 8));
      if (!shown) {
        document.getElementById('loading').hidden = true;
        shown = true;
      }
      last = now;
      requestAnimationFrame(step);
    } catch (error) {
      sound.close();
      save.close();
      fail(error);
    }
  });
}
