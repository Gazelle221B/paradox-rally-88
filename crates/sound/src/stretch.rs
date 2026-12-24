//! Sequential WSOLA retiming of existing stereo samples using caller lookaround.
//! Feed this ahead of playback and cache the output when another processor needs
//! arbitrary output offsets. Source positions are always in 48 kHz units.

pub const GRAIN: usize = 1024;
pub const HOP: usize = GRAIN / 2;
pub const SEARCH: i32 = 400;
/// The first stereo pair drives the search. Other channels use exactly the
/// same offsets and overlap weights to preserve phase across stems.
pub struct Stretch<const N: usize = 2> {
    step: f64,
    frame: usize,
    warm: bool,
    output: Vec<[f32; N]>,
    tail: Vec<[f32; N]>,
    window: Vec<f32>,
    last_source: f64,
}

impl<const N: usize> Stretch<N> {
    pub fn new(rate: u32) -> Self {
        const { assert!(N >= 2) }
        Self {
            step: 48000.0 / rate.clamp(8_000, 384_000) as f64,
            frame: 0,
            warm: false,
            output: vec![[0.0; N]; GRAIN],
            tail: vec![[0.0; N]; HOP],
            window: (0..GRAIN)
                .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / GRAIN as f32).cos())
                .collect(),
            last_source: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.frame = 0;
        self.warm = false;
        self.output.fill([0.0; N]);
        self.tail.fill([0.0; N]);
    }

    /// Produce the next output frame, following the requested source position.
    /// The source callback may read up to roughly 1024 output frames ahead and
    /// 400 source frames to either side. It must interpolate fractional positions.
    /// Reset after discontinuous seeks. Ratio 1 bypasses alignment searches.
    pub fn process<F: FnMut(f64) -> [f32; N]>(
        &mut self,
        want_pos48: f64,
        mut source: F,
    ) -> [f32; N] {
        let want = if want_pos48.is_finite() {
            want_pos48
        } else {
            self.last_source
        };
        if !self.warm {
            // Previous grain supplies its falling half at the first output frame.
            for n in 0..HOP {
                let v = source(want + n as f64 * self.step);
                self.tail[n] = v;
                self.output[n] = v.map(|x| x * self.window[n + HOP]);
            }
            self.warm = true;
            self.last_source = want - HOP as f64 * self.step;
        }
        if self.frame.is_multiple_of(HOP) {
            let expected = self.last_source + HOP as f64 * self.step;
            let selected = if (want - expected).abs() <= f64::from(SEARCH) * 0.25 {
                // Preserve continuous PCM for sub-2.1 ms drift. For near-equal
                // tempi an alignment search on each hop adds work and jitter.
                expected
            } else {
                self.choose(want, &mut source)
            };
            for n in 0..GRAIN {
                let v = source(selected + n as f64 * self.step);
                let i = (self.frame + n) % GRAIN;
                for (c, &sample) in v.iter().enumerate() {
                    self.output[i][c] += sample * self.window[n];
                }
                if n >= HOP {
                    self.tail[n - HOP] = v;
                }
            }
            self.last_source = selected;
        }
        let i = self.frame % GRAIN;
        let result = self.output[i];
        self.output[i] = [0.0; N];
        self.frame = self.frame.wrapping_add(1);
        result
    }

    fn score<F: FnMut(f64) -> [f32; N]>(&self, position: f64, source: &mut F) -> f64 {
        let (mut dot, mut a2, mut b2) = (0.0_f64, 0.0_f64, 0.0_f64);
        for n in (0..HOP).step_by(4) {
            let a = self.tail[n];
            let b = source(position + n as f64 * self.step);
            for c in 0..2 {
                dot += a[c] as f64 * b[c] as f64;
                a2 += (a[c] as f64).powi(2);
                b2 += (b[c] as f64).powi(2);
            }
        }
        if a2 < 1e-18 || b2 < 1e-18 {
            0.0
        } else {
            dot / (a2 * b2).sqrt()
        }
    }

    fn choose<F: FnMut(f64) -> [f32; N]>(&self, want: f64, source: &mut F) -> f64 {
        let mut best = 0;
        let mut score = self.score(want, source);
        for offset in (-SEARCH..=SEARCH).step_by(8) {
            let candidate = self.score(want + offset as f64, source);
            // Prefer the requested position for equal/silent correlations.
            if candidate > score + 1e-9 {
                score = candidate;
                best = offset;
            }
        }
        let coarse = best;
        for offset in (coarse - 7).max(-SEARCH)..=(coarse + 7).min(SEARCH) {
            let candidate = self.score(want + offset as f64, source);
            if candidate > score + 1e-9 {
                score = candidate;
                best = offset;
            }
        }
        want + best as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paired_stems_follow_the_same_grain_at_different_tempi() {
        for ratio in [80. / 180., 180. / 80.] {
            let mut pair = Stretch::<4>::new(44100);
            let mut reference = Stretch::<2>::new(44100);
            let mut seen = false;
            for n in 0..8192 {
                let pos = n as f64 * ratio;
                let marker = |at: f64| {
                    let a = if (at - 1800.).abs() < 32. { 0.5 } else { 0. };
                    [a, -a]
                };
                let y = pair.process(pos, |at| {
                    let [a, b] = marker(at);
                    [a, b, b, a]
                });
                let [a, b] = reference.process(pos, marker);
                assert_eq!(y, [a, b, b, a]);
                seen |= a != 0.;
            }
            assert!(seen);
        }
    }

    #[test]
    fn native_speed_reconstructs_numeric_impulses_without_delay() {
        for rate in [44100, 48000] {
            let mut stretch = Stretch::new(rate);
            let source = |p: f64| {
                if (p - 137.0).abs() < 0.001 {
                    [0.5, -0.25]
                } else {
                    [0.0; 2]
                }
            };
            for i in 0..4096 {
                let position = i as f64 * 48000.0 / rate as f64;
                let y = stretch.process(position, source);
                let want = source(position);
                for c in 0..2 {
                    assert!((y[c] - want[c]).abs() < 1e-6, "{rate} frame {i}");
                }
            }
        }
    }

    #[test]
    fn silence_is_finite_across_supported_tempos_and_reset() {
        for bpm in [80.0, 100.0, 135.0, 180.0] {
            let mut stretch = Stretch::new(48000);
            for i in 0..4096 {
                assert_eq!(
                    stretch.process(i as f64 * bpm / 135.0, |_| [0.0; 2]),
                    [0.0; 2]
                );
            }
            stretch.reset();
            assert_eq!(stretch.process(12345.0, |_| [0.0; 2]), [0.0; 2]);
        }
    }

    #[test]
    fn search_never_exceeds_declared_source_window() {
        let mut stretch = Stretch::new(48000);
        for i in 0..2048 {
            let want = i as f64 * 1.2;
            stretch.process(want, |p| {
                assert!(p >= want - 400.0 - 0.001 && p <= want + GRAIN as f64 + 400.0);
                [0.0; 2]
            });
        }
    }

    #[test]
    fn correlation_finds_matching_numeric_window() {
        let mut stretch = Stretch::new(48000);
        let value = |p: f64| {
            let n = (p.round() as i64)
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let n = ((n as u64) ^ ((n as u64) >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            [((n >> 32) as i32) as f32 / i32::MAX as f32, 0.0]
        };
        for (n, sample) in stretch.tail.iter_mut().enumerate() {
            *sample = value(n as f64 + 24.0);
        }
        let selected = stretch.choose(0.0, &mut { value });
        assert_eq!(selected, 24.0);
    }
}
