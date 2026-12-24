//! Streaming transitions of existing stereo PCM. No source material is generated.
//!
//! Lab uses caller-provided lookahead from decoded decks. All paths have zero
//! latency. Call prepare_lab at hop boundaries before process. Construction allocates scratch,
//! processing never resizes or allocates.

use std::f32::consts::PI;

pub const FFT_SIZE: usize = 2048;
pub const HOP: usize = FFT_SIZE / 4;
pub const LATENCY: usize = 0;
type Frame = [f32; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendKind {
    Lab,
    CutIn,
    Backspin,
    Failure,
    Light,
}

/// Shared drawing/audio mask. Below 200 Hz switches only at the exit.
pub mod spectral {
    pub fn mask(hz: f32, progress: f32) -> f32 {
        let p = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if p <= 0.0 {
            return 0.0;
        }
        if p >= 1.0 {
            return 1.0;
        }
        if hz < 200.0 {
            return 0.0;
        }
        // Descend from 20 kHz to 200 Hz in semitone steps.
        let semitone = ((hz.max(200.0) / 200.0).log2() * 12.0).floor();
        let threshold = (1.0 - p) * (100.0_f32.log2() * 12.0);
        let x = (semitone - threshold + 0.5).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }
}

#[derive(Clone, Copy, Default)]
struct Complex {
    re: f32,
    im: f32,
}

fn fft(x: &mut [Complex], inverse: bool) {
    let n = x.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            x.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = if inverse { 2.0 } else { -2.0 } * PI / len as f32;
        let (wi, wr) = angle.sin_cos();
        for start in (0..n).step_by(len) {
            let (mut re, mut im) = (1.0, 0.0);
            for k in 0..len / 2 {
                let a = x[start + k];
                let b = x[start + k + len / 2];
                let vr = b.re * re - b.im * im;
                let vi = b.re * im + b.im * re;
                x[start + k] = Complex {
                    re: a.re + vr,
                    im: a.im + vi,
                };
                x[start + k + len / 2] = Complex {
                    re: a.re - vr,
                    im: a.im - vi,
                };
                (re, im) = (re * wr - im * wi, re * wi + im * wr);
            }
        }
        len *= 2;
    }
    if inverse {
        for v in x {
            v.re /= n as f32;
            v.im /= n as f32;
        }
    }
}

pub struct Blend {
    rate: u32,
    kind: Option<BlendKind>,
    frame: usize,
    lab_warm: bool,
    output: Vec<Frame>,
    window: Vec<f32>,
    scratch: Vec<Complex>,
    history: Vec<Frame>,
    history_head: usize,
    history_count: usize,
    spin_origin: usize,
    spin_position: f64,
    spin_low: Frame,
    previous_beat: f64,
    elapsed: u64,
    first_beat: Option<f64>,
    low: [Frame; 2],
    mid: [Frame; 2],
    withdrawing: bool,
    echo: Vec<Frame>,
    echo_head: usize,
}

impl Blend {
    pub fn new(rate: u32) -> Self {
        let rate = rate.clamp(8_000, 384_000);
        Self {
            rate,
            kind: None,
            frame: 0,
            lab_warm: false,
            output: vec![[0.0; 2]; FFT_SIZE * 2],
            window: (0..FFT_SIZE)
                .map(|i| (0.5 - 0.5 * (2.0 * PI * i as f32 / FFT_SIZE as f32).cos()).sqrt())
                .collect(),
            scratch: vec![Complex::default(); FFT_SIZE],
            history: vec![[0.0; 2]; rate as usize * 6],
            history_head: 0,
            history_count: 0,
            spin_origin: 0,
            spin_position: 0.0,
            spin_low: [0.0; 2],
            previous_beat: 0.0,
            elapsed: 0,
            first_beat: None,
            low: [[0.0; 2]; 2],
            mid: [[0.0; 2]; 2],
            withdrawing: false,
            echo: vec![[0.0; 2]; rate as usize * 2],
            echo_head: 0,
        }
    }

    pub fn latency_frames(&self) -> usize {
        LATENCY
    }

    /// Call before process at each HOP boundary during Lab. Offsets refer to
    /// the frame about to be processed. First call reads -1536..2047, subsequent
    /// calls 0..2047. Both decks must be retimed to the same output beat grid.
    pub fn prepare_lab<F: FnMut(i32) -> (Frame, Frame)>(&mut self, progress: f32, mut read: F) {
        if self.kind != Some(BlendKind::Lab) {
            return;
        }
        let p = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if !self.lab_warm {
            for offset in [-3 * HOP as i32, -2 * HOP as i32, -(HOP as i32)] {
                self.spectral_window(offset, p, &mut read);
            }
            self.lab_warm = true;
        }
        self.spectral_window(0, p, &mut read);
    }

    /// Keep the outgoing bus history warm while no transition is running.
    /// process already calls this, so do not call both for the same frame.
    pub fn remember(&mut self, current: Frame) {
        self.history[self.history_head] = current;
        self.history_head = (self.history_head + 1) % self.history.len();
        self.history_count = (self.history_count + 1).min(self.history.len());
    }

    pub fn begin(&mut self, kind: BlendKind) {
        self.withdrawing = kind == BlendKind::Failure;
        self.first_beat = None;
        if self.withdrawing {
            // Keep the real outgoing mix (including FFT overlap and filter
            // history). Fade its contribution out before changing decks at Exit.
            return;
        }
        self.kind = Some(kind);
        self.lab_warm = false;
        self.output.fill([0.0; 2]);
        self.spin_origin = self.history_head;
        self.spin_position = 0.0;
        self.spin_low = [0.0; 2];
        self.elapsed = 0;
        self.echo.fill([0.0; 2]);
        self.echo_head = 0;
    }

    pub(crate) fn lab_active(&self) -> bool {
        self.kind == Some(BlendKind::Lab)
    }

    /// Return to current-PCM bypass. Continue feeding the newly active deck.
    pub fn finish(&mut self) {
        self.withdrawing = false;
        self.kind = None;
        self.output.fill([0.0; 2]);
        self.lab_warm = false;
    }

    /// Clear history after a seek.
    pub fn reset(&mut self) {
        self.withdrawing = false;
        self.kind = None;
        self.frame = 0;
        self.output.fill([0.0; 2]);
        self.lab_warm = false;
        self.history.fill([0.0; 2]);
        self.history_head = 0;
        self.history_count = 0;
        self.low = [[0.0; 2]; 2];
        self.mid = [[0.0; 2]; 2];
    }

    /// `beat` is the continuously increasing current deck beat (including phase).
    /// The caller aligns both decks and advances `progress` monotonically. Song
    /// retiming is outside this module. At progress 1 the exact next PCM wins.
    pub fn process(&mut self, a: Frame, b: Frame, progress: f32, beat: f64) -> Frame {
        let p = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let beat = if beat.is_finite() { beat } else { 0.0 };
        let start = *self.first_beat.get_or_insert(beat);
        let beats = (beat - start).max(0.0);
        let beat_step = (beat - self.previous_beat).clamp(0.0, 0.01);
        self.previous_beat = beat;

        let mut mixed = a;
        let low_a = 1.0 - (-2.0 * PI * 200.0 / self.rate as f32).exp();
        let mid_a = 1.0 - (-2.0 * PI * 2000.0 / self.rate as f32).exp();
        for (deck, value) in [a, b].iter().enumerate() {
            for (c, &v) in value.iter().enumerate() {
                self.low[deck][c] += low_a * (v - self.low[deck][c]);
                self.mid[deck][c] += mid_a * (v - self.mid[deck][c]);
            }
        }
        match self.kind {
            Some(BlendKind::Lab) => {}
            Some(BlendKind::Light) => {
                for c in 0..2 {
                    mixed[c] += (self.mid[1][c] - self.low[1][c] - self.mid[0][c] + self.low[0][c])
                        * spectral::mask(800.0, p)
                        + (b[c] - self.mid[1][c] - a[c] + self.mid[0][c])
                            * spectral::mask(6000.0, p);
                }
            }
            Some(BlendKind::CutIn) => {
                let phase = (beat * 2.0).rem_euclid(1.0) as f32;
                let edge = (beat_step as f32 * self.rate as f32 * 0.008).max(0.001);
                let gain = ((p - phase) / edge).clamp(0.0, 1.0) * (phase / edge).clamp(0.0, 1.0);
                for c in 0..2 {
                    mixed[c] = a[c] + (b[c] - a[c]) * gain;
                }
            }
            Some(BlendKind::Backspin) => {
                let t = self.elapsed as f32 / self.rate as f32;
                let speed = if t < 0.06 {
                    1.0 - t / 0.06
                } else if t < 0.16 {
                    -5.0 * (t - 0.06) / 0.10
                } else {
                    -5.0 + 4.7 * ((t - 0.16) / 0.79).clamp(0.0, 1.0)
                };
                self.spin_position += speed as f64;
                let reverse = self.history_at(self.spin_position);
                let echo_len = if beat_step > 0.0 {
                    (0.5 / beat_step)
                        .round()
                        .clamp(1.0, (self.echo.len() - 1) as f64) as usize
                } else {
                    (self.rate as usize / 4).max(1)
                };
                let read = (self.echo_head + self.echo.len() - echo_len) % self.echo.len();
                let wet = self.echo[read];
                for c in 0..2 {
                    self.spin_low[c] += low_a * (reverse[c] - self.spin_low[c]);
                    let high = reverse[c] - self.spin_low[c];
                    let wet_spin = high * (1.0 - t / 0.95).clamp(0.0, 1.0) + wet[c] * 0.55;
                    let entry = (t / 0.004).clamp(0.0, 1.0);
                    mixed[c] = a[c] + (wet_spin - a[c]) * entry;
                    if p > 0.8 {
                        mixed[c] += (b[c] - self.low[1][c]) * ((p - 0.8) * 5.0);
                    }
                }
                self.echo[self.echo_head] = mixed;
                self.echo_head = (self.echo_head + 1) % self.echo.len();
            }
            Some(BlendKind::Failure) | None => {}
        }
        if self.kind.is_some() && p >= 1.0 {
            mixed = b;
        }
        let result = mixed;
        let output_i = self.frame % self.output.len();
        let correction = self.output[output_i];
        self.output[output_i] = [0.0; 2];

        self.remember(a);
        self.elapsed = self.elapsed.saturating_add(1);
        self.frame = self.frame.wrapping_add(1);
        let wet = if p <= 0.0 || p >= 1.0 || self.kind != Some(BlendKind::Lab) {
            result
        } else {
            [result[0] + correction[0], result[1] + correction[1]]
        };
        if !self.withdrawing {
            return wet;
        }
        if beats >= 4.0 {
            self.finish();
            return a;
        }
        let t = (beats / 4.) as f32;
        std::array::from_fn(|c| wet[c] + (a[c] - wet[c]) * t)
    }

    fn history_at(&self, offset: f64) -> Frame {
        if self.history_count < 2 {
            return [0.0; 2];
        }
        let offset = offset.clamp(-(self.history_count.saturating_sub(1) as f64), -1.0);
        let position = (self.spin_origin as f64 + offset).rem_euclid(self.history.len() as f64);
        let i = position.floor() as usize;
        let f = (position - i as f64) as f32;
        let a = self.history[i];
        let b = self.history[(i + 1) % self.history.len()];
        [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
    }

    fn spectral_window<F: FnMut(i32) -> (Frame, Frame)>(
        &mut self,
        offset: i32,
        p: f32,
        read: &mut F,
    ) {
        for c in 0..2 {
            for n in 0..FFT_SIZE {
                let (a, b) = read(offset + n as i32);
                self.scratch[n] = Complex {
                    re: (b[c] - a[c]) * self.window[n],
                    im: 0.0,
                };
            }
            fft(&mut self.scratch, false);
            for (k, v) in self.scratch.iter_mut().enumerate() {
                let hz = k.min(FFT_SIZE - k) as f32 * self.rate as f32 / FFT_SIZE as f32;
                let gain = spectral::mask(hz, p);
                v.re *= gain;
                v.im *= gain;
            }
            fft(&mut self.scratch, true);
            for n in 0..FFT_SIZE {
                let relative = offset + n as i32;
                if relative >= 0 {
                    let i = (self.frame + relative as usize) % self.output.len();
                    self.output[i][c] += self.scratch[n].re * self.window[n] * 0.5;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_round_trip_numerical_impulse() {
        let mut x = vec![Complex::default(); FFT_SIZE];
        x[113].re = 0.75;
        x[117].re = -0.25;
        fft(&mut x, false);
        fft(&mut x, true);
        for (i, v) in x.iter().enumerate() {
            let expected = if i == 113 {
                0.75
            } else if i == 117 {
                -0.25
            } else {
                0.0
            };
            assert!((v.re - expected).abs() < 0.00001);
        }
    }

    #[test]
    fn bypass_is_bit_exact_after_declared_delay() {
        let mut x = Blend::new(48000);
        for i in 0..10000 {
            let v = if i == 21 { [0.75, -0.25] } else { [0.0; 2] };
            let expected = if i == 21 { [0.75, -0.25] } else { [0.0; 2] };
            assert_eq!(x.process(v, [0.0; 2], 0.4, i as f64 / 21000.0), expected);
        }
    }

    #[test]
    fn silent_inputs_stay_silent_for_all_transitions() {
        for kind in [
            BlendKind::Lab,
            BlendKind::Light,
            BlendKind::CutIn,
            BlendKind::Backspin,
            BlendKind::Failure,
        ] {
            let mut x = Blend::new(48000);
            x.begin(kind);
            for i in 0..8192 {
                assert_eq!(
                    x.process([0.0; 2], [0.0; 2], i as f32 / 8192.0, i as f64 / 100.0),
                    [0.0; 2]
                );
            }
        }
    }

    #[test]
    fn miss_retires_the_existing_mix_without_a_step_at_gate_or_fourth_beat() {
        for p in [0., 0.5] {
            let mut x = Blend::new(48000);
            let a = [0.5, -0.25];
            let b = [0.; 2];
            x.begin(BlendKind::CutIn);
            x.process(a, b, p, 0.124999);
            let before = x.process(a, b, p, 0.125);
            x.begin(BlendKind::Failure);
            assert_eq!(x.process(a, b, p, 0.125001), before);
            let last = x.process(a, b, p, 4.125);
            assert_eq!(x.process(a, b, p, 4.125001), a);
            assert!((last[0] - a[0]).abs() < 0.00001);
            assert_eq!(x.process(a, b, p, 4.5), a);
        }
    }

    #[test]
    fn mask_endpoints_and_low_band() {
        for k in 0..1024 {
            let f = k as f32 * 24.0;
            assert_eq!(spectral::mask(f, 0.0), 0.0);
            assert_eq!(spectral::mask(f, 1.0), 1.0);
        }
        for p in [0.1, 0.5, 0.999] {
            assert_eq!(spectral::mask(199.0, p), 0.0);
        }
        assert!(spectral::mask(10000.0, 0.5) > spectral::mask(500.0, 0.5));
    }

    #[test]
    fn lookahead_windows_reconstruct_an_impulse_without_delay() {
        let mut x = Blend::new(48000);
        x.begin(BlendKind::Lab);
        for i in 0..4096 {
            if i % HOP == 0 {
                x.prepare_lab(1.0, |offset| {
                    let v = if i as i32 + offset == 137 {
                        [0.5, -0.75]
                    } else {
                        [0.0; 2]
                    };
                    ([0.0; 2], v)
                });
            }
            // Inspect WOLA correction, with the mask deliberately fully open.
            let y = x.process([0.0; 2], [0.0; 2], 0.5, i as f64 / 21000.0);
            let expected = if i == 137 { [0.5, -0.75] } else { [0.0; 2] };
            for c in 0..2 {
                assert!((y[c] - expected[c]).abs() < 0.00001, "frame {i}: {y:?}");
            }
        }
    }

    #[test]
    fn transition_endpoints_are_exact_with_live_fft_state() {
        let mut x = Blend::new(44100);
        x.begin(BlendKind::Lab);
        x.prepare_lab(0.5, |_| ([0.25, -0.5], [-0.75, 0.125]));
        assert_eq!(
            x.process([0.25, -0.5], [-0.75, 0.125], 0.0, 0.0),
            [0.25, -0.5]
        );
        assert_eq!(
            x.process([0.25, -0.5], [-0.75, 0.125], 1.0, 0.0),
            [-0.75, 0.125]
        );
        x.finish();
        assert_eq!(
            x.process([0.125, -0.125], [0.0; 2], 0.5, 0.0),
            [0.125, -0.125]
        );
    }
}
