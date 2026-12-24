// A-10 のブラウザの側。作り物の音の機器で、web/audio-worklet.js と web/audio.js を試す。
import assert from 'node:assert/strict';
import { resolveObjectURL } from 'node:buffer';
import { readFile } from 'node:fs/promises';
import test, { afterEach, beforeEach } from 'node:test';

const FRAMES = 16_384;
const WRITTEN = 0, TAKEN = 1, BEATS = 2, GAPS = 3, CLOSED = 4, PRIME = 13;
const settle = (ms = 5) => new Promise(resolve => setTimeout(resolve, ms));

// ---------------------------------------------------------------- Worklet

class Port {
  sent = [];
  postMessage(data) { this.sent.push(data); }
}
let Processor;
globalThis.AudioWorkletProcessor = class { port = new Port(); };
globalThis.registerProcessor = (name, type) => { Processor = { name, type }; };
await import('../web/audio-worklet.js');

/** リングの、本体の側。大きいメモリの途中に置く。 */
function makeRing(start = 0) {
  const buffer = new SharedArrayBuffer(1 << 18);
  const words = 1024, samples = 8192;
  const control = new Int32Array(buffer, words, PRIME + 1);
  const data = new Float32Array(buffer, samples, FRAMES * 2);
  control[WRITTEN] = control[TAKEN] = start;
  return {
    options: { buffer, words, samples, frames: FRAMES }, control,
    push(count, value) {
      for (let i = 0; i < count; i++) {
        const at = (control[WRITTEN] & (FRAMES - 1)) * 2;
        const x = typeof value === 'function' ? value(i) : value;
        data[at] = x;
        data[at + 1] = -x;
        control[WRITTEN]++;
      }
    },
    get filled() { return (control[WRITTEN] - control[TAKEN]) | 0; },
  };
}
function makeSpeakers(ring) {
  const node = new Processor.type({ processorOptions: ring.options });
  return {
    port: node.port,
    play(quanta) {
      const left = [], right = [];
      let alive = true;
      for (let i = 0; i < quanta; i++) {
        const out = [new Float32Array(128), new Float32Array(128)];
        alive = node.process([], [out], {});
        left.push(...out[0]);
        right.push(...out[1]);
      }
      return { left, right, alive };
    },
  };
}
const smooth = x => x.every((v, i) => i === 0 || Math.abs(v - x[i - 1]) < 0.01);

test('L-2 取り出し前の位置と同じ区間の機器時刻を対で渡す', () => {
  const ring = makeRing(-64);
  const timing = new Uint32Array(new SharedArrayBuffer(16));
  ring.options.timing = timing;
  const speakers = makeSpeakers(ring);
  try {
    globalThis.currentFrame = 0xffff_ff80;
    speakers.play(1);
    assert.deepEqual([...timing], [0, 0, 0, 0], '音を取らなかった回は無効');
    ring.push(512, 0);
    speakers.play(1);
    assert.deepEqual([...timing], [2, 0xffff_ffc0, 0xffff_ff80, 0]);
    globalThis.currentFrame += 128;
    speakers.play(1);
    assert.deepEqual([...timing], [4, 64, 0, 0]);
    speakers.play(2);
    assert.equal(timing[3], 1);
    const stopped = [...timing];
    speakers.play(2);
    assert.deepEqual([...timing], stopped);
  } finally {
    delete globalThis.currentFrame;
  }
});

test('L-2 画面の時刻へ換算し、古い時刻や機器が替わった直後の値を捨てる', async () => {
  const { presentedFrame } = await import('../web/audio.js');
  const clock = { taken: 0xffff_ffc0, contextFrame: 0xffff_ff80, rate: 48000,
    contextTime: 0x1_0000_0000 / 48000, performanceTime: 720 };
  assert.equal(presentedFrame(clock, 720), 64);
  assert.equal(presentedFrame(clock, 730), 544);
  assert.equal(presentedFrame(clock, 710), null);
  assert.equal(presentedFrame(clock, 971), null);
  assert.equal(presentedFrame({ ...clock, contextTime: 0 }, 720), null);
  assert.equal(presentedFrame({ ...clock, contextFrame: 60000 }, 720), null);
  assert.equal(presentedFrame(null, 720), null);
});

test('Worklet と本体で、数の並びと決まりがそろっている', async () => {
  const rust = await readFile(new URL('../src/speakers/ring.rs', import.meta.url), 'utf8');
  const js = await readFile(new URL('../web/audio-worklet.js', import.meta.url), 'utf8');
  for (const name of ['WRITTEN', 'TAKEN', 'BEATS', 'GAPS', 'CLOSED', 'HEAD', 'PRIME']) {
    const [, there] = rust.match(new RegExp(`const ${name}: \\w+ = (\\d+);`));
    const [, here] = js.match(new RegExp(`\\b${name} = (\\d+)`));
    assert.equal(here, there, name);
  }
  assert.match(rust, /const FRAMES: usize = 16_384;/);
  assert.match(rust, /const STEP: f32 = 1\.0 \/ 128\.0;/);
  assert.match(js, /const STEP = 1 \/ 128;/);
  assert.equal(Processor.name, 'pr88-speakers');
});

test('リングの端と、数のひと回りをまたいでも、順番に鳴る', () => {
  for (const start of [0, FRAMES - 100, 0x7fffffff - 100, -100]) {
    const ring = makeRing(start);
    const speakers = makeSpeakers(ring);
    assert.ok(speakers.play(2).left.every(x => x === 0));
    ring.push(1280, i => 1 + i);
    const { left, right } = speakers.play(5);
    assert.ok(left[0] > 0 && left[0] < 0.01, '小さく始まる');
    for (let i = 128; i < 640; i++) assert.ok(left[i] === 1 + i && right[i] === -1 - i);
    assert.equal(ring.filled, 640);
    assert.equal(ring.control[BEATS], 7);
    assert.equal(ring.control[GAPS], 0);
  }
});

test('A-10 空になると、gaps が1回増え、taken が止まり、続きの位置から鳴る', () => {
  const ring = makeRing();
  const speakers = makeSpeakers(ring);
  ring.push(700, 0.5);
  const { left } = speakers.play(8);
  assert.ok(left[400] === 0.5 && left[699] < 0.01 && left.slice(700).every(x => x === 0));
  assert.ok(smooth(left));
  assert.deepEqual([ring.control[GAPS], ring.control[TAKEN]], [1, 700]);
  ring.push(511, i => 701 + i);
  assert.ok(speakers.play(3).left.every(x => x === 0), '足りない間は待つ');
  assert.deepEqual([ring.control[GAPS], ring.control[TAKEN]], [1, 700]);
  ring.push(400, i => 1212 + i);
  const again = speakers.play(3).left;
  for (let i = 128; i < 384; i++) assert.equal(again[i], 701 + i);
  assert.deepEqual([ring.control[GAPS], ring.control[TAKEN]], [1, 700 + 384]);
});

test('読み取り位置が進んだあとだけミキサーを起こす', t => {
  const ring = makeRing(-128);
  const speakers = makeSpeakers(ring);
  const wake = [];
  t.mock.method(Atomics, 'notify', (words, index, count) => {
    assert.equal(words.buffer, ring.control.buffer);
    wake.push([index, count, Atomics.load(words, index)]);
    return 0;
  });
  speakers.play(1);
  assert.deepEqual(wake, []);
  ring.push(1024, 0.5);
  speakers.play(1);
  speakers.port.onmessage({ data: 'rest' });
  speakers.play(4);
  assert.deepEqual(wake, [[TAKEN, 1, 0], [TAKEN, 1, 128]]);
});

test('起動とポーズ明けはまとめ読みを待ち、走行中だけ通常の先読みに戻す', () => {
  const ring = makeRing();
  ring.options.prime = 2944;
  const speakers = makeSpeakers(ring);
  for (let i = 0; i < 2; i++) {
    const before = ring.control[TAKEN];
    assert.equal(ring.control[PRIME], 2944);
    ring.push(2816 - ring.filled, 0.5);
    assert.ok(speakers.play(6).left.every(x => x === 0));
    assert.equal(ring.control[TAKEN], before);
    ring.push(128, 0.5);
    assert.ok(speakers.play(16).left.at(-1) === 0.5);
    assert.equal(ring.control[PRIME], 0);
    assert.equal(ring.control[TAKEN], before + 2048);
    speakers.port.onmessage({ data: 'rest' });
    speakers.play(3);
    assert.equal(ring.control[GAPS], 0);
    speakers.port.onmessage({ data: 'play' });
  }
});

test('A-10 止めている間は、gaps も taken も変わらず、続きの位置から鳴る', () => {
  const ring = makeRing();
  const speakers = makeSpeakers(ring);
  ring.push(4000, 0.5);
  speakers.play(4);
  speakers.port.onmessage({ data: 'rest' });
  const { left, alive } = speakers.play(6);
  assert.ok(alive && smooth([0.5, ...left]) && left.slice(128).every(x => x === 0));
  assert.deepEqual(speakers.port.sent, ['resting'], '返事は1回');
  assert.equal(ring.filled, 4000 - 5 * 128);
  speakers.port.onmessage({ data: 'play' });
  const back = speakers.play(2).left;
  assert.ok(smooth([0, ...back]) && back.at(-1) === 0.5);
  assert.deepEqual([ring.control[GAPS], ring.control[TAKEN]], [0, 7 * 128]);
  Atomics.store(ring.control, CLOSED, 1);
  assert.equal(speakers.play(1).alive, false);
});

// ---------------------------------------------------------------- ページ

const page = {};
class FakeContext {
  state = 'suspended';
  baseLatency = 0.01;
  outputLatency = 0.2;
  destination = {};
  constructor(options = {}) {
    if (page.refuseRate && options.sampleRate) throw new Error('NotSupportedError');
    this.sampleRate = options.sampleRate ?? 44_100;
    page.contexts.push(this);
    page.log.push('context');
    this.audioWorklet = {
      addModule: async url => {
        page.log.push(`worklet ${url}`);
        if (page.noWorklet) throw new Error('no worklet');
      },
    };
  }
  async resume() { page.log.push('resume'); this.state = 'running'; }
  async suspend() { page.log.push('suspend'); this.state = 'suspended'; }
  async close() { page.log.push('close'); await settle(); this.state = 'closed'; page.log.push('closed'); }
}
class FakeNode {
  port = new Port();
  constructor(context, name, options) {
    Object.assign(this, { context, name, options });
    page.nodes.push(this);
    // 本物の Worklet は、自分のスレッドから返事をする。
    this.port.postMessage = data => {
      this.port.sent.push(data);
      if (data === 'rest') setTimeout(() => this.port.onmessage({ data: 'resting' }), 1);
    };
  }
  connect(target) { this.target = target; }
  disconnect() { this.target = undefined; }
}
class FakeWorker {
  sent = [];
  constructor(url, options) {
    if (page.noWorker) throw new Error('no worker');
    Object.assign(this, { url, options });
    page.workers.push(this);
  }
  postMessage(data) { this.sent.push(data); }
  terminate() { this.terminated = true; }
}
function makeWasm() {
  const calls = [];
  return {
    calls,
    speakersOpen(rate, gulp) {
      calls.push(['open', rate, gulp]);
      return Uint32Array.of(1024, 8192, FRAMES);
    },
    speakersProgram: () => ['the module', 'https://pr88.test/game/pkg/pr88.js'],
    speakersDelay: frames => calls.push(['delay', frames]),
    speakersClose() { calls.push(['close']); page.log.push('released'); },
  };
}
const memory = { buffer: new SharedArrayBuffer(1 << 18) };

let enableAudio, handle, number = 0;
beforeEach(async () => {
  Object.assign(page, {
    contexts: [], nodes: [], workers: [], log: [], noWorklet: false, noWorker: false, refuseRate: false,
  });
  globalThis.AudioContext = FakeContext;
  globalThis.AudioWorkletNode = FakeNode;
  globalThis.Worker = FakeWorker;
  globalThis.location = { href: 'https://pr88.test/game/index.html?quality=light' };
  // 試験ごとに、新しいページにする。
  ({ enableAudio } = await import(`../web/audio.js?${number++}`));
});
afterEach(async () => { await handle?.close(); handle = undefined; });

test('クリックの中で AudioContext を始め、両側を1つのリングにつなぐ', async () => {
  const wasm = makeWasm();
  const opening = enableAudio(wasm, memory);
  assert.deepEqual(page.log.slice(0, 2), ['context', 'resume'], '何かを待つ前');
  const twice = enableAudio(wasm, memory);
  handle = await opening;
  assert.equal(await twice, handle);
  assert.equal(page.contexts.length, 1);
  assert.equal(handle.state, 'running');
  assert.ok(page.log.includes('worklet https://pr88.test/game/audio-worklet.js'));
  assert.deepEqual(wasm.calls, [['open', 48_000, 480]]);
  const [node] = page.nodes;
  assert.equal(node.name, 'pr88-speakers');
  assert.equal(node.target, page.contexts[0].destination);
  assert.deepEqual(node.options.outputChannelCount, [2]);
  assert.deepEqual(node.options.processorOptions, { buffer: memory.buffer, words: 1024, samples: 8192, frames: FRAMES, prime: 2944 });
  const [worker] = page.workers;
  assert.equal(worker.options.type, 'module');
  assert.deepEqual(worker.sent, [{ module: 'the module', main: 'https://pr88.test/game/pkg/pr88.js', memory }]);
});

test('ワーカーはプログラムに1回だけ加わり、リングを順に満たす', async () => {
  handle = await enableAudio(makeWasm(), memory);
  const script = await resolveObjectURL(page.workers[0].url).text();
  const asModule = code => `data:text/javascript,${encodeURIComponent(code)}`;
  const main = asModule(`
    export default async options => { globalThis.heard.push(options); };
    export const speakersFeed = () => { globalThis.heard.push('feed'); if (globalThis.sink) throw Error('sunk'); };`);
  const heard = globalThis.heard = [];
  globalThis.self = { postMessage: data => heard.push(data) };
  try {
    await import(asModule(script));
    const join = { data: { module: 'm', main, memory: 'shared' } };
    await self.onmessage(join);
    await self.onmessage(join);
    assert.deepEqual(heard, [{ module_or_path: 'm', memory: 'shared' }, 'feed', 'feed']);
    globalThis.sink = true;
    await self.onmessage(join);
    assert.equal(heard.at(-1), 'Error: sunk');
  } finally {
    delete globalThis.self;
    delete globalThis.heard;
    delete globalThis.sink;
  }
});

test('機器の遅れを1秒ごとに伝える。申告が無ければ baseLatency を使い、止めている間は伝えない', async t => {
  t.mock.timers.enable({ apis: ['setInterval'] });
  const wasm = makeWasm();
  handle = await enableAudio(wasm, memory);
  const [context] = page.contexts;
  wasm.calls.length = 0;
  t.mock.timers.tick(1000);
  context.outputLatency = undefined;
  t.mock.timers.tick(1000);
  assert.deepEqual(wasm.calls, [['delay', 9600], ['delay', 480]]);
  await handle.suspend();
  t.mock.timers.tick(5000);
  assert.equal(wasm.calls.length, 2);
  await handle.close();
  t.mock.timers.tick(5000);
  assert.deepEqual(wasm.calls.slice(2), [['close']]);
});

test('音量を下げてから止め、頼まれるまで再開しない', async () => {
  handle = await enableAudio(makeWasm(), memory);
  const [context] = page.contexts, [node] = page.nodes;
  const stopping = handle.suspend();
  assert.deepEqual(node.port.sent, ['rest']);
  assert.equal(context.state, 'running', '下げている途中');
  await stopping;
  assert.equal(handle.state, 'suspended');
  await settle(20);
  assert.equal(handle.state, 'suspended');
  await handle.resume();
  assert.equal(handle.state, 'running');
  assert.equal(node.port.sent.at(-1), 'play');
  // 下げ終わる前に再開したら、止めない。
  const late = handle.suspend();
  await handle.resume();
  await late;
  assert.equal(handle.state, 'running');
  assert.equal(node.port.sent.at(-1), 'play');
  // 止めたあとに、もう一度開くと、同じ物を再開する。
  await handle.suspend();
  assert.equal(await enableAudio(makeWasm(), memory), handle);
  await settle();
  assert.equal(handle.state, 'running');
  assert.equal(page.contexts.length, 1);
});

test('閉じるときは、AudioContext のあとでリングを手放し、また開ける', async () => {
  const wasm = makeWasm();
  const first = await enableAudio(wasm, memory);
  const gone = first.close();
  assert.equal(first.close(), gone);
  const reopening = enableAudio(wasm, memory);
  assert.equal(page.contexts.length, 2, '次のクリックを無駄にしない');
  assert.deepEqual(wasm.calls.map(call => call[0]), ['open']);
  handle = await reopening;
  assert.notEqual(handle, first);
  assert.deepEqual(wasm.calls.map(call => call[0]), ['open', 'close', 'open']);
  assert.deepEqual(page.log.filter(entry => ['closed', 'released'].includes(entry)), ['closed', 'released']);
  assert.equal(first.state, 'closed');
  assert.equal(page.workers.length, 1, 'ワーカーは1つ');
  assert.equal(page.workers[0].sent.length, 2);
  // 閉じた物は、新しい音に触れない。
  await first.close();
  await first.suspend();
  await first.resume();
  assert.equal(page.contexts[0].state, 'closed');
  assert.equal(handle.state, 'running');
});

test('開くのに失敗したら何も残さず、やり直せる', async () => {
  const wasm = makeWasm();
  page.noWorklet = true;
  await assert.rejects(enableAudio(wasm, memory), /no worklet/);
  page.noWorklet = false;
  page.noWorker = true;
  await assert.rejects(enableAudio(wasm, memory), /no worker/);
  page.noWorker = false;
  assert.deepEqual(page.contexts.map(context => context.state), ['closed', 'closed']);
  assert.deepEqual(wasm.calls.map(call => call[0]), ['open', 'close']);
  page.refuseRate = true;
  handle = await enableAudio(wasm, memory);
  assert.deepEqual(wasm.calls.at(-1), ['open', 44_100, 441]);
});

test('ミキサーが壊れたら音を閉じ、次は新しいワーカーで始める', async t => {
  const errors = t.mock.method(console, 'error', () => {});
  const wasm = makeWasm();
  const first = await enableAudio(wasm, memory);
  page.workers[0].onmessage({ data: 'RuntimeError: unreachable' });
  assert.match(errors.mock.calls[0].arguments[0].message, /ミキサーが止まった: RuntimeError/);
  await first.close();
  assert.equal(first.state, 'closed');
  assert.ok(page.workers[0].terminated);
  handle = await enableAudio(wasm, memory);
  assert.equal(page.workers.length, 2);
});
