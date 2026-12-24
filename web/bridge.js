// 本体を起動し、フレームを回す。遊びの状態は、全部、本体が持つ。
import init, { Boot, initThreadPool } from './pkg/pr88.js';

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

  // 起動を待つ間に窓の大きさが変わっていても、最初のフレームで合わせる。
  let resized = true;
  addEventListener('resize', () => { resized = true; });

  if (params.get('instrument') === 'on') {
    Object.defineProperty(window, 'observePr88', { value: () => ({
      ...JSON.parse(game.observe()),
      isolated: crossOriginIsolated,
      wasmBytes: memory.buffer.byteLength,
    }) });
  }

  let last;
  requestAnimationFrame(function step(now) {
    try {
      if (resized) {
        resized = false;
        size();
        game.resize(canvas.width, canvas.height);
      }
      game.frame(Math.min((now - (last ?? now)) / 1000, 0.25));
      if (last === undefined) document.getElementById('loading').hidden = true;
      last = now;
      requestAnimationFrame(step);
    } catch (error) {
      fail(error);
    }
  });
}
