// 本体を起動し、フレームを回す。遊びの状態は、全部、本体が持つ。
import init, { Boot, initThreadPool } from './pkg/pr88.js';
import * as wasm from './pkg/pr88.js';
import { audioSwitch } from './audio.js';
import { readPad } from './pad.js';

const canvas = document.getElementById('game');

// 4K より大きい画面でも、描く点の数は 4K までにする。
function size() {
  const ratio = Math.min(devicePixelRatio, Math.sqrt(3840 * 2160 / (innerWidth * innerHeight)));
  canvas.width = Math.max(1, Math.round(innerWidth * ratio));
  canvas.height = Math.max(1, Math.round(innerHeight * ratio));
}

export async function play(fail) {
  const params = new URLSearchParams(location.search);
  const asked = Math.floor(Number(params.get('workers'))) || 8;
  const workers = Math.max(2, Math.min(8, navigator.hardwareConcurrency - 2, asked));

  const { memory } = await init();
  await initThreadPool(workers);
  size();
  const game = await new Boot(workers).launch(canvas, JSON.stringify(Object.fromEntries(params)));
  const sound = audioSwitch(wasm, memory, params.has('mute'));
  const audioStart = document.getElementById('audio-start');
  const wake = () => {
    audioStart.hidden = true;
    sound.wake();
  };

  // 起動を待つ間に窓の大きさが変わっていても、最初のフレームで合わせる。
  let resized = true;
  addEventListener('resize', () => { resized = true; });

  const key = (event, down) => {
    // ほかの操作中に押したキーを奪わない。修飾キーが後から押された場合も、離した通知は通す。
    if (down && (event.isComposing || event.ctrlKey || event.metaKey || event.altKey ||
      event.target.closest?.('input, textarea, select, button, [contenteditable]'))) return;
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
  const held = new Set();
  addEventListener('keydown', event => key(event, true));
  addEventListener('keyup', event => key(event, false));
  canvas.addEventListener('click', () => { wake(); game.begin(); });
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
  addEventListener('pagehide', event => { if (!event.persisted) sound.close(); });
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) leave();
  });

  const observe = () => ({
    ...JSON.parse(game.observe()),
    isolated: crossOriginIsolated,
    audioState: sound.state,
    audioFailure: sound.trouble,
    wasmBytes: memory.buffer.byteLength,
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

  let shown = false;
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
      if (!waitForRelease && pad?.buttons[9] > 0.5 && !params.has('mute') &&
          sound.state === 'off' && !navigator.userActivation?.hasBeenActive) {
        audioStart.hidden = false;
        waitForRelease = true;
      }
      if (active && waitForRelease) {
        // タブを離れたまま押した Start で、戻った瞬間に勝手に再開しない。
        if (pad && pad.buttons[9] > 0.5) pad.buttons[9] = 0;
        else waitForRelease = false;
      }
      if (pad) {
        if (pad.buttons[9] > 0.5 && !startHeld) wake();
        game.pad(pad.axes, pad.buttons);
      }
      else if (connected) game.pad(new Float32Array(), new Float32Array());
      startHeld = (pad?.buttons[9] ?? 0) > 0.5;
      connected = pad !== null;
      const flags = game.frame(Math.max(0, now - (last ?? now)) / 1000);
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
      fail(error);
    }
  });
}
