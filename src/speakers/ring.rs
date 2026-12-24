//! ミキサーから機器へ音を渡すリング。書くのは1つ、読むのも1つで、どちらも待たない。
//!
//! ブラウザで読むのは `web/audio-worklet.js`。共有メモリの中の、この並びをそのまま使うので、
//! 数の順番と [`Tap`] の決まりは、2つのファイルでそろえる(tests/audio-worklet.test.mjs が見る)。
use std::sync::atomic::{
    AtomicU32,
    Ordering::{Acquire, Relaxed, Release},
};

/// 入る量。48 kHz で 340 ミリ秒。数がひと回りしても合うように、2 の累乗にする。
pub const FRAMES: usize = 16_384;
/// 鳴らし始めるとき(途切れたあとも)に、たまっているべき量。
pub const HEAD: u32 = 512;

/// 書いた数。
const WRITTEN: usize = 0;
/// 機器が取った数。
const TAKEN: usize = 1;
/// 機器が取りに来た回数。空でも増える。
#[cfg(not(target_arch = "wasm32"))]
const BEATS: usize = 2;
/// 空になった回数。
const GAPS: usize = 3;
/// 0 でなければ、どちらかが終えた。
const CLOSED: usize = 4;
/// 機器が1回に取る、いちばん多い量。
const GULP: usize = 5;
/// 取られてから耳に届くまでの、機器が申告する遅れ。
const DELAY: usize = 6;
/// Web の起動と再開で、最初の読み出しに備えて用意する量。走行中はゼロ。
const PRIME: usize = 13;

pub struct Ring {
    // Slots 7..13 contain dev-build timing counts for normal and Lab processing.
    words: [AtomicU32; PRIME + 1],
    /// 左と右を交互に。中身は `f32` のビット。
    samples: Box<[AtomicU32]>,
}

impl Ring {
    pub fn new() -> Self {
        Self {
            words: Default::default(),
            samples: (0..FRAMES * 2).map(|_| AtomicU32::new(0)).collect(),
        }
    }

    /// 左右交互の音を足す。入ることは、呼ぶ側が確かめておく。
    pub fn push(&self, chunk: &[f32]) {
        let mut written = self.words[WRITTEN].load(Relaxed);
        for frame in chunk.as_chunks::<2>().0 {
            let at = written as usize % FRAMES * 2;
            self.samples[at].store(frame[0].to_bits(), Relaxed);
            self.samples[at + 1].store(frame[1].to_bits(), Relaxed);
            written = written.wrapping_add(1);
        }
        self.words[WRITTEN].store(written, Release);
    }

    /// まだ取られていない量。
    pub fn filled(&self) -> usize {
        let taken = self.taken();
        self.written().wrapping_sub(taken) as usize
    }
    pub fn written(&self) -> u32 {
        self.words[WRITTEN].load(Acquire)
    }
    pub fn taken(&self) -> u32 {
        self.words[TAKEN].load(Acquire)
    }
    #[cfg(target_arch = "wasm32")]
    pub fn taken_address(&self) -> u32 {
        self.words[TAKEN].as_ptr() as u32
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn beats(&self) -> u32 {
        self.words[BEATS].load(Relaxed)
    }
    pub fn gaps(&self) -> u32 {
        self.words[GAPS].load(Relaxed)
    }
    pub fn gulp(&self) -> usize {
        self.words[GULP].load(Relaxed) as usize
    }
    pub fn prime(&self) -> usize {
        self.words[PRIME].load(Relaxed) as usize
    }
    #[cfg(test)]
    pub fn set_prime(&self, frames: u32) {
        self.words[PRIME].store(frames, Relaxed);
    }
    pub fn delay(&self) -> u32 {
        self.words[DELAY].load(Relaxed)
    }
    pub fn closed(&self) -> bool {
        self.words[CLOSED].load(Acquire) != 0
    }
    pub fn close(&self) {
        self.words[CLOSED].store(1, Release);
    }

    pub fn set_delay(&self, frames: u32) {
        self.words[DELAY].store(frames, Relaxed);
    }
    #[cfg(all(feature = "dev", target_arch = "wasm32"))]
    pub fn record(&self, lab: bool, frames: usize, elapsed_ms: f64) {
        let i = if lab { 10 } else { 7 };
        let micros = (elapsed_ms * 1_000.).round() as u32;
        self.words[i + 1].fetch_add(micros, Relaxed);
        self.words[i + 2].fetch_max(micros, Relaxed);
        self.words[i].fetch_add(frames as u32, Release);
    }
    #[cfg(target_arch = "wasm32")]
    pub fn set_gulp(&self, frames: u32) {
        self.words[GULP].store(frames, Relaxed);
    }
    /// 共有メモリの中の、数と音の番地。
    #[cfg(target_arch = "wasm32")]
    pub fn addresses(&self) -> [u32; 2] {
        [
            self.words.as_ptr() as usize as u32,
            self.samples.as_ptr() as usize as u32,
        ]
    }
}

/// 機器の呼び出しの中で読む側。割り当ても、鍵も、待つこともしない。
#[cfg(not(target_arch = "wasm32"))]
pub struct Tap {
    ring: std::sync::Arc<Ring>,
    flowing: bool,
    level: f32,
}

/// 1フレームで変える音量。鳴り始めと、空になる前の 128 フレームで、なめらかに上げ下げする。
#[cfg(not(target_arch = "wasm32"))]
const STEP: f32 = 1.0 / 128.0;

#[cfg(not(target_arch = "wasm32"))]
impl Tap {
    pub fn new(ring: std::sync::Arc<Ring>) -> Self {
        Self {
            ring,
            flowing: false,
            level: 0.0,
        }
    }

    /// WASAPI の最初の取得は空の機器バッファ全体。以後の取得量は空きだけ。
    /// 書いた末尾から聞こえる位置を戻す量は、その全長を保つ。
    pub fn set_delay(&self, frames: u32) {
        self.ring.set_delay(frames.max(self.ring.gulp() as u32));
    }

    /// `out` を満たす。足りない所は無音にし、その間は取った数を進めない。
    pub fn pour<T>(&mut self, out: &mut [T], channels: usize, cast: impl Fn(f32) -> T) {
        let words = &self.ring.words;
        words[BEATS].fetch_add(1, Relaxed);
        words[GULP].fetch_max((out.len() / channels.max(1)) as u32, Relaxed);
        let mut taken = words[TAKEN].load(Relaxed);
        let mut left = words[WRITTEN].load(Acquire).wrapping_sub(taken);
        self.flowing |= left >= HEAD;
        for frame in out.chunks_mut(channels.max(1)) {
            let (mut l, mut r) = (0.0, 0.0);
            if self.flowing {
                let at = taken as usize % FRAMES * 2;
                self.level = (self.level + STEP).min(left as f32 * STEP).min(1.0);
                l = f32::from_bits(self.ring.samples[at].load(Relaxed)) * self.level;
                r = f32::from_bits(self.ring.samples[at + 1].load(Relaxed)) * self.level;
                taken = taken.wrapping_add(1);
                left -= 1;
                if left == 0 {
                    self.flowing = false;
                    self.level = 0.0;
                    words[GAPS].fetch_add(1, Relaxed);
                }
            }
            match frame {
                [mono] => *mono = cast((l + r) * 0.5),
                [left, right, rest @ ..] => {
                    *left = cast(l);
                    *right = cast(r);
                    rest.iter_mut().for_each(|x| *x = cast(0.0));
                }
                [] => {}
            }
        }
        words[TAKEN].store(taken, Release);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn output_delay_keeps_the_whole_device_buffer() {
        let ring = Arc::new(Ring::new());
        let mut tap = Tap::new(ring.clone());
        for frames in [970, 441, 441] {
            ring.push(&steady(frames + 512));
            tap.pour(&mut vec![0.; frames * 2], 2, |x| x);
            tap.set_delay(frames as u32);
            assert_eq!(ring.delay(), 970);
        }
    }

    fn steady(frames: usize) -> Vec<f32> {
        [0.5, -0.25].repeat(frames)
    }

    #[test]
    fn what_goes_in_comes_out_in_order_across_the_seam() {
        let ring = Arc::new(Ring::new());
        // リングの端と、数のひと回りの、両方のすぐ手前から始める。
        for word in [WRITTEN, TAKEN] {
            ring.words[word].store(u32::MAX - 99, Relaxed);
        }
        let mut tap = Tap::new(ring.clone());
        let mut out = vec![0.0; 2 * 700];
        let wave: Vec<f32> = (0..2 * 900).map(|i| i as f32).collect();
        ring.push(&wave);
        assert_eq!(ring.filled(), 900);
        tap.pour(&mut out, 2, |x| x);
        assert_eq!(out[2 * 128..], wave[2 * 128..2 * 700]);
        assert!(out[0] == 0.0 && out[21] > 0.0 && out[21] < 21.0, "上げ始め");
        assert_eq!((ring.filled(), ring.gaps(), ring.beats()), (200, 0, 1));
        assert_eq!(ring.gulp(), 700);
    }

    #[test]
    fn running_dry_fades_out_and_waits_for_a_head_start() {
        let ring = Arc::new(Ring::new());
        let mut tap = Tap::new(ring.clone());
        let mut out = vec![9.0; 2 * 1000];
        tap.pour(&mut out, 2, |x| x);
        assert!(out.iter().all(|x| *x == 0.0));
        assert_eq!(ring.gaps(), 0, "まだ鳴っていない");
        ring.push(&steady(600));
        tap.pour(&mut out, 2, |x| x);
        assert_eq!((ring.filled(), ring.gaps()), (0, 1));
        let left: Vec<f32> = out.chunks(2).map(|f| f[0]).collect();
        assert!(left[300] == 0.5 && left[599] < 0.005 && left[600..].iter().all(|x| *x == 0.0));
        assert!(left.windows(2).all(|w| (w[0] - w[1]).abs() < 0.005));
        ring.push(&steady(511));
        tap.pour(&mut out, 2, |x| x);
        assert_eq!((ring.filled(), ring.gaps()), (511, 1));
        ring.push(&steady(1));
        tap.pour(&mut out[..2 * 64], 2, |x| x);
        assert_eq!(ring.filled(), 448);
    }

    #[test]
    fn every_layout_of_speakers_is_served() {
        for channels in [1, 2, 6] {
            let ring = Arc::new(Ring::new());
            let mut tap = Tap::new(ring.clone());
            ring.push(&steady(1000));
            let mut out = vec![0i16; channels * 400];
            tap.pour(&mut out, channels, |x| (x * 1000.0) as i16);
            let last = &out[channels * 399..];
            match channels {
                1 => assert_eq!(last, [125]),
                _ => assert!(last[..2] == [500, -250] && last[2..].iter().all(|x| *x == 0)),
            }
        }
    }
}
