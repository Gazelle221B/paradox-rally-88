// ミキサーのワーカーが満たすリングを鳴らす。数の並びと、音量の上げ下げの決まりは、
// src/speakers/ring.rs と同じ。音を取ったら専用ワーカーを起こす。ここでは待たない。
const WRITTEN = 0, TAKEN = 1, BEATS = 2, GAPS = 3, CLOSED = 4, PRIME = 13;
const HEAD = 512;
const STEP = 1 / 128;

class Speakers extends AudioWorkletProcessor {
  constructor({ processorOptions: { buffer, words, samples, frames, timing, prime = 0 } }) {
    super();
    this.words = new Int32Array(buffer, words, prime ? PRIME + 1 : CLOSED + 1);
    this.prime = prime;
    this.beginning = prime > 0;
    if (this.beginning) Atomics.store(this.words, PRIME, prime);
    this.samples = new Float32Array(buffer, samples, frames * 2);
    this.mask = frames - 1;
    this.timing = timing;
    this.flowing = false;
    this.level = 0;
    // 止める前に、ページが 'rest' を送る。音量を下げ終えたら、1回だけ返事をする。
    this.resting = false;
    this.told = false;
    this.port.onmessage = ({ data }) => {
      this.resting = data === 'rest';
      this.told = false;
    };
  }

  process(_, [[left, right]]) {
    const { words, samples, mask, resting } = this;
    if (Atomics.load(words, CLOSED) !== 0) return false;
    Atomics.add(words, BEATS, 1);
    let taken = Atomics.load(words, TAKEN);
    let ready = (Atomics.load(words, WRITTEN) - taken) | 0;
    if (this.beginning && !resting) {
      // 無音のうちにまとめ読みの分を満たす。走行中や音切れ後の再開には足さない。
      if (ready < this.prime) return true;
      this.beginning = false;
      Atomics.store(words, PRIME, 0);
    }
    if (ready >= HEAD) this.flowing = true;
    const before = taken;
    for (let i = 0; i < left.length && this.flowing; i++) {
      if (resting && this.level <= 0) break;
      const next = this.level + (resting ? -STEP : STEP);
      this.level = Math.max(0, Math.min(next, ready * STEP, 1));
      const at = (taken & mask) * 2;
      left[i] = samples[at] * this.level;
      right[i] = samples[at + 1] * this.level;
      taken = (taken + 1) | 0;
      if (--ready === 0) {
        this.flowing = false;
        this.level = 0;
        Atomics.add(words, GAPS, 1);
      }
    }
    Atomics.store(words, TAKEN, taken);
    if (before !== taken) Atomics.notify(words, TAKEN, 1);
    if (this.timing && before !== taken) {
      // A sequence counter keeps the two clocks in the same worklet quantum.
      const t = this.timing;
      Atomics.add(t, 0, 1);
      Atomics.store(t, 1, before);
      Atomics.store(t, 2, currentFrame);
      Atomics.store(t, 3, Atomics.load(words, GAPS));
      Atomics.add(t, 0, 1);
    }
    if (resting && !this.told && this.level <= 0) {
      this.told = true;
      this.beginning = this.prime > 0;
      if (this.beginning) Atomics.store(words, PRIME, this.prime);
      this.port.postMessage('resting');
    }
    return true;
  }
}

registerProcessor('pr88-speakers', Speakers);
