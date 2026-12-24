// ブラウザの音を開く。もう半分は src/speakers/web.rs。
//
//   ページ    AudioContext を始め、機器の遅れを伝える
//   ワーカー  ミキサーを動かし、共有メモリのリングを満たす
//   Worklet   リングを鳴らす
//
// ワーカーは、wasm-bindgen-rayon と同じ方法でプログラムに加わる。計算のスレッドの忙しさに
// 左右されないように、別に1つ持つ。
const RATE = 48_000;
const FADE_MS = 120;
const LATENCY_MS = 1000;

const WORKER = `
let program;
self.onmessage = async ({ data: { module, main, memory } }) => {
  try {
    program ??= import(main).then(async wasm => {
      await wasm.default({ module_or_path: module, memory });
      return wasm;
    });
    (await program).speakersFeed();
  } catch (error) {
    self.postMessage(String(error));
  }
};`;

const pause = ms => new Promise(resolve => setTimeout(resolve, ms));

// ワーカーは1つを使い回す。wasm のスレッドは、返せない。
let worker;
let current;
let closing = Promise.resolve();

function feed(wasm, memory, onError) {
  if (!worker) {
    const script = URL.createObjectURL(new Blob([WORKER], { type: 'text/javascript' }));
    worker = new Worker(script, { type: 'module', name: 'pr88-sound' });
  }
  const broken = reason => {
    worker?.terminate();
    worker = undefined;
    onError(new Error(`ミキサーが止まった: ${reason}`));
  };
  worker.onmessage = ({ data }) => broken(data);
  worker.onerror = event => broken(event.message ?? 'ワーカーが始まらない');
  const [module, main] = wasm.speakersProgram();
  worker.postMessage({ module, main, memory });
}

function makeContext() {
  try {
    return new AudioContext({ latencyHint: 'interactive', sampleRate: RATE });
  } catch {
    return new AudioContext({ latencyHint: 'interactive' });
  }
}

async function open(wasm, memory, context, measure) {
  // 前の AudioContext が閉じ終わるまで、リングを替えられない。
  await Promise.all([context.audioWorklet.addModule(new URL('./audio-worklet.js', location.href).href), closing]);
  const frames = seconds => Math.ceil((seconds || 0) * context.sampleRate);
  const gulp = Math.max(128, frames(context.baseLatency));
  const [words, samples, length] = wasm.speakersOpen(context.sampleRate, gulp);
  // 再開直後は複数回ぶんの音をまとめて取る。ミキサーと同じ128フレーム単位で用意する。
  const prime = Math.min(length - 128, Math.ceil(frames(0.060) / 128) * 128);
  const timing = context.getOutputTimestamp ? new Uint32Array(new SharedArrayBuffer(16)) : undefined;
  const clocks = () => {
    if (!timing || ended || context.state !== 'running') return null;
    for (let attempt = 0; attempt < 3; attempt++) {
      const seq = Atomics.load(timing, 0);
      if (!seq || (seq & 1)) continue;
      const taken = Atomics.load(timing, 1), contextFrame = Atomics.load(timing, 2);
      const gaps = Atomics.load(timing, 3);
      if (seq !== Atomics.load(timing, 0)) continue;
      const { contextTime, performanceTime } = context.getOutputTimestamp();
      return { taken, contextFrame, contextTime, performanceTime, gaps, rate: context.sampleRate, state: context.state };
    }
    return null;
  };

  let node, timer, ended, wanted = true, rested = () => {};
  const rest = () => {
    const quiet = new Promise(resolve => { rested = resolve; });
    node.port.postMessage('rest');
    return context.state === 'running' ? Promise.race([quiet, pause(FADE_MS)]) : undefined;
  };

  /** 音量を下げてから止める。自動では戻らない。 */
  async function suspend() {
    if (ended) return;
    wanted = false;
    await rest();
    // 下げている間に resume() か close() が呼ばれていたら、止めない。
    if (!wanted && !ended) await context.suspend();
  }

  /** キーかクリックの処理の中で呼ぶ。 */
  async function resume() {
    if (ended) return;
    wanted = true;
    node.port.postMessage('play');
    await context.resume();
  }

  function close() {
    if (ended) return ended;
    current = undefined;
    closing = ended = (async () => {
      clearInterval(timer);
      if (node) {
        await rest();
        node.disconnect();
      }
      // これが済むまで、Worklet がリングを読むことがある。
      await context.close().catch(() => {});
      wasm.speakersClose();
    })();
    return ended;
  }

  try {
    node = new AudioWorkletNode(context, 'pr88-speakers', {
      numberOfInputs: 0,
      numberOfOutputs: 1,
      outputChannelCount: [2],
      processorOptions: { buffer: memory.buffer, words, samples, frames: length, prime, ...(timing ? { timing } : {}) },
    });
    node.port.onmessage = () => rested();
    const fail = error => { console.error(error); close(); };
    node.onprocessorerror = () => fail(new Error('AudioWorklet が止まった'));
    feed(wasm, memory, fail);
    node.connect(context.destination);
  } catch (error) {
    await close();
    throw error;
  }
  // 遅れは、鳴り始めてから分かる。無線のイヤホンに替わると、0.2 秒ほど変わる。
  timer = setInterval(() => {
    if (context.state === 'running') wasm.speakersDelay(frames(context.outputLatency || context.baseLatency));
  }, LATENCY_MS);

  return {
    sync() {
      const frame = presentedFrame(clocks(), performance.now());
      if (frame != null) wasm.speakersPresented(frame);
    },
    timing() {
      if (!measure || ended) return {};
      const stats = new Uint32Array(memory.buffer, words, 13);
      const count = index => ({
        frames: Atomics.load(stats, index),
        computeMs: Atomics.load(stats, index + 1) / 1000,
        maxChunkMs: Atomics.load(stats, index + 2) / 1000,
      });
      const producer = { normal: count(7), lab: count(10), gaps: Atomics.load(stats, 3) };
      return { producer, audioTiming: clocks() };
    },
    suspend,
    resume,
    close,
    /** 'running'、'suspended'、'interrupted'、'closed' のどれか。 */
    get state() { return ended ? 'closed' : context.state; },
  };
}

/**
 * 音を開く。計算のスレッドを用意したあと、キーかクリックの処理の中で、何も待たずに呼ぶ。
 * `wasm` は pkg/pr88.js の名前空間、`memory` はその `default()` が返したメモリ。
 * 開いている間にもう一度呼ぶと、止めていた音を再開し、同じ物を返す。
 */
export async function enableAudio(wasm, memory, measure = false) {
  if (current) {
    current.context.resume().catch(() => {});
    const handle = await current.handle;
    handle.resume().catch(() => {});
    return handle;
  }
  // 何かを待ったあとでは、ブラウザが始めさせてくれない。
  const context = makeContext();
  context.resume().catch(() => {});
  const mine = { context, handle: open(wasm, memory, context, measure) };
  current = mine;
  try {
    return await mine.handle;
  } catch (error) {
    if (current === mine) current = undefined;
    if (context.state !== 'closed') await context.close().catch(() => {});
    throw error;
  }
}

// Project the last reported output position onto the display's clock.
// Only the differences of the worklet's wrapping 32-bit counters matter.
export function presentedFrame(t, now) {
  if (!t || !(t.contextTime > 0) || !Number.isFinite(t.performanceTime)) return null;
  const age = now - t.performanceTime;
  if (age < -1 || age > 250) return null;
  const device = Math.round((t.contextTime + age / 1000) * t.rate);
  const delta = (device - t.contextFrame) | 0;
  if (Math.abs(delta) > t.rate / 2) return null;
  return (t.taken + delta) >>> 0;
}

// 起動と休止が前後しても、最後に受けた操作を優先する。
export function audioSwitch(wasm, memory, mute, measure = false) {
  let output, opening, resting = false, closed = false, trouble = null;
  function wake() {
    if (mute || closed || document.hidden || (output?.state === 'running' && !resting)) return;
    resting = false;
    if (opening) return;
    opening = enableAudio(wasm, memory, measure).then(handle => {
      output = handle;
      trouble = null;
      if (closed) return handle.close();
      if (resting) return handle.suspend();
    }).catch(error => {
      trouble = String(error);
      console.warn('音なしで続けます', error);
    }).finally(() => { opening = undefined; });
  }
  function rest() {
    if (resting) return;
    resting = true;
    output?.suspend().catch(error => { trouble = String(error); });
  }
  return {
    wake, rest,
    sync() { output?.sync(); },
    timing() { return output?.timing() ?? {}; },
    close() { closed = true; output?.close(); },
    get state() { return output?.state ?? (opening ? 'pending' : 'off'); },
    get trouble() { return trouble; },
  };
}
