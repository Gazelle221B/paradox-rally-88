//! Synthesized one-shot sound effects (zero external files, zero runtime allocations).
use crate::dsp::{
    Rng, Svf, fall, flush, mix, noise_scale, place, sanitize_pan, sanitize_unit, saw, sine, soft,
    wrap,
};

const MAX_VOICES: usize = 32;

/// One-shot sound kinds available in M0 (plus M1-ready hooks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitKind {
    /// Sharp calibration click for latency measurement (exact onset at sample 0).
    MeterClick,
    /// Dual-tone car horn.
    Horn,
    /// Nitro ignition burst + rising sweep.
    Nitro,
    /// Wall scrape / brush.
    WallScrape,
    /// Hard wall crash.
    WallCrash,
    /// Gate pass success (>= 88 mph).
    GateSuccess,
    /// Gate pass miss (< 88 mph).
    GateMiss,
    /// Warp exit drop impact.
    WarpDrop,
    /// Count-in tick.
    CountTick,
    /// Train link chime (M1-ready).
    Link,
    /// Smash impact (M1-ready).
    Smash,
    /// Train break short static burst (M1/M2-ready).
    BreakNoise,
    /// Soft UI confirmation click.
    Ui,
}

impl HitKind {
    /// Returns `true` if this sound bypasses the race pause gate (calibration clicks and UI).
    #[inline]
    pub const fn bypasses_pause(self) -> bool {
        matches!(self, HitKind::MeterClick | HitKind::Ui)
    }
}

#[derive(Clone, Copy)]
struct Voice {
    active: bool,
    kind: HitKind,
    age: u32,
    length: u32,
    gain_l: f32,
    gain_r: f32,
    env: f32,
    decay: f32,
    phase: [f32; 3],
    freq: [f32; 3],
    freq_end: [f32; 3],
    freq_decay: f32,
    filter: Svf,
    rng: Rng,
}

impl Voice {
    const fn empty(seed: u32) -> Self {
        Self {
            active: false,
            kind: HitKind::Ui,
            age: 0,
            length: 0,
            gain_l: 0.0,
            gain_r: 0.0,
            env: 0.0,
            decay: 0.99,
            phase: [0.0; 3],
            freq: [0.0; 3],
            freq_end: [0.0; 3],
            freq_decay: 0.99,
            filter: Svf::new(),
            rng: Rng::new(seed),
        }
    }
}

pub(crate) struct Hits {
    rate: f32,
    noise_gain: f32,
    voices: [Voice; MAX_VOICES],
    seed_seq: u32,
}

impl Hits {
    pub fn new(rate: f32) -> Self {
        let mut voices = [Voice::empty(1); MAX_VOICES];
        for (i, v) in voices.iter_mut().enumerate() {
            *v = Voice::empty(0x9e37_79b9u32.wrapping_mul((i as u32) + 1));
        }
        Self {
            rate,
            noise_gain: noise_scale(rate),
            voices,
            seed_seq: 1,
        }
    }

    /// Triggers a one-shot sound with zero heap allocation.
    pub fn fire(&mut self, kind: HitKind, pan: f32, gain: f32) {
        let gain = sanitize_unit(gain, 0.0);
        if gain <= 0.0 {
            return;
        }
        let pan = sanitize_pan(pan);
        let (gl, gr) = place(pan);

        // Find free slot, else steal the oldest/quietest voice.
        let slot = self
            .voices
            .iter()
            .position(|v| !v.active)
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .max_by(|(_, a), (_, b)| a.age.cmp(&b.age))
                    .map_or(0, |(i, _)| i)
            });

        self.seed_seq = self.seed_seq.wrapping_add(0x7f4a_7c15);
        let rate = self.rate;
        let v = &mut self.voices[slot];
        v.active = true;
        v.kind = kind;
        v.age = 0;
        v.gain_l = gl * gain;
        v.gain_r = gr * gain;
        v.phase = [0.0; 3];
        v.env = 1.0;
        v.rng = Rng::new(self.seed_seq);
        v.filter = Svf::new();

        match kind {
            HitKind::MeterClick => {
                // Crisp 2 kHz cosine-phase pulse so sample 0 is immediately at full click peak.
                v.length = (0.012 * rate).max(8.0) as u32;
                v.freq = [2000.0, 4000.0, 0.0];
                v.freq_end = [2000.0, 4000.0, 0.0];
                v.decay = fall(0.008, rate);
                v.freq_decay = 1.0;
            }
            HitKind::Horn => {
                // Classic dual-tone car horn (F4 + A4 major third).
                v.length = (0.30 * rate) as u32;
                v.freq = [349.23, 440.0, 698.46];
                v.freq_end = v.freq;
                v.decay = fall(0.32, rate);
                v.freq_decay = 1.0;
                v.filter = Svf::at(1350.0, 1.4, rate);
            }
            HitKind::Nitro => {
                // Punch + rising turbine whoosh.
                v.length = (0.42 * rate) as u32;
                v.freq = [180.0, 360.0, 0.0];
                v.freq_end = [540.0, 1080.0, 0.0];
                v.decay = fall(0.38, rate);
                v.freq_decay = fall(0.28, rate);
                v.filter = Svf::at(500.0, 1.6, rate);
            }
            HitKind::WallScrape => {
                v.length = (0.16 * rate) as u32;
                v.freq = [1800.0, 3100.0, 0.0];
                v.freq_end = [1200.0, 2200.0, 0.0];
                v.decay = fall(0.14, rate);
                v.freq_decay = fall(0.12, rate);
                v.filter = Svf::at(2200.0, 2.2, rate);
            }
            HitKind::WallCrash => {
                v.length = (0.30 * rate) as u32;
                v.freq = [150.0, 290.0, 0.0];
                v.freq_end = [42.0, 80.0, 0.0];
                v.decay = fall(0.26, rate);
                v.freq_decay = fall(0.08, rate);
                v.filter = Svf::at(950.0, 0.9, rate);
            }
            HitKind::GateSuccess => {
                // Bright C5-E5-G5 chord shimmer.
                v.length = (0.46 * rate) as u32;
                v.freq = [523.25, 659.25, 783.99];
                v.freq_end = [523.25 * 1.5, 659.25 * 1.5, 783.99 * 1.5];
                v.decay = fall(0.42, rate);
                v.freq_decay = fall(0.25, rate);
                v.filter = Svf::at(2600.0, 0.9, rate);
            }
            HitKind::GateMiss => {
                // Downward glitch bend.
                v.length = (0.34 * rate) as u32;
                v.freq = [310.0, 329.0, 0.0];
                v.freq_end = [105.0, 118.0, 0.0];
                v.decay = fall(0.30, rate);
                v.freq_decay = fall(0.16, rate);
                v.filter = Svf::at(720.0, 1.8, rate);
            }
            HitKind::WarpDrop => {
                v.length = (0.32 * rate) as u32;
                v.freq = [180.0, 1046.5, 1567.98];
                v.freq_end = [46.0, 1046.5, 1567.98];
                v.decay = fall(0.28, rate);
                v.freq_decay = fall(0.09, rate);
                v.filter = Svf::at(2400.0, 0.8, rate);
            }
            HitKind::CountTick => {
                v.length = (0.055 * rate) as u32;
                v.freq = [1046.5, 2093.0, 0.0];
                v.freq_end = v.freq;
                v.decay = fall(0.045, rate);
                v.freq_decay = 1.0;
            }
            HitKind::Link => {
                v.length = (0.20 * rate) as u32;
                v.freq = [880.0, 1318.51, 1760.0];
                v.freq_end = v.freq;
                v.decay = fall(0.18, rate);
                v.freq_decay = 1.0;
            }
            HitKind::Smash => {
                v.length = (0.22 * rate) as u32;
                v.freq = [220.0, 660.0, 0.0];
                v.freq_end = [75.0, 1320.0, 0.0];
                v.decay = fall(0.19, rate);
                v.freq_decay = fall(0.07, rate);
                v.filter = Svf::at(1600.0, 1.2, rate);
            }
            HitKind::BreakNoise => {
                v.length = (0.09 * rate) as u32;
                v.freq = [2800.0, 0.0, 0.0];
                v.freq_end = [900.0, 0.0, 0.0];
                v.decay = fall(0.075, rate);
                v.freq_decay = fall(0.06, rate);
                v.filter = Svf::at(2400.0, 1.3, rate);
            }
            HitKind::Ui => {
                v.length = (0.03 * rate) as u32;
                v.freq = [1200.0, 1800.0, 0.0];
                v.freq_end = v.freq;
                v.decay = fall(0.025, rate);
                v.freq_decay = 1.0;
            }
        }
    }

    /// Clears all active race voices (preserving UI/MeterClick voices).
    pub fn silence_race(&mut self) {
        for v in &mut self.voices {
            if v.active && !v.kind.bypasses_pause() {
                v.active = false;
                v.env = 0.0;
            }
        }
    }

    /// Renders one stereo sample, returning `(race_l, race_r, direct_l, direct_r)`.
    #[inline]
    pub fn sample(&mut self) -> (f32, f32, f32, f32) {
        let mut race_l = 0.0f32;
        let mut race_r = 0.0f32;
        let mut direct_l = 0.0f32;
        let mut direct_r = 0.0f32;
        let rate = self.rate;
        let noise_gain = self.noise_gain;

        for v in &mut self.voices {
            if !v.active {
                continue;
            }
            let x = match v.kind {
                HitKind::MeterClick => {
                    // Cosine onset (`sine(phase + 0.25)`) guarantees immediate peak on sample 0.
                    let c1 = sine(wrap(v.phase[0] + 0.25));
                    let c2 = sine(wrap(v.phase[1] + 0.25));
                    v.phase[0] = wrap(v.phase[0] + v.freq[0] / rate);
                    v.phase[1] = wrap(v.phase[1] + v.freq[1] / rate);
                    (c1 * 0.72 + c2 * 0.28) * v.env * 0.34
                }
                HitKind::Horn => {
                    let attack_samples = (0.010 * rate).max(1.0);
                    let attack = (v.age as f32 / attack_samples).min(1.0);
                    let tail = if v.age > v.length.saturating_sub((0.05 * rate) as u32) {
                        ((v.length - v.age) as f32 / (0.05 * rate).max(1.0)).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let s0 = v.freq[0] / rate;
                    let s1 = v.freq[1] / rate;
                    v.phase[0] = wrap(v.phase[0] + s0);
                    v.phase[1] = wrap(v.phase[1] + s1);
                    let raw = saw(v.phase[0], s0) * 0.55 + saw(v.phase[1], s1) * 0.45;
                    let tone = v.filter.low(soft(raw * 1.4));
                    tone * attack * tail * 0.19
                }
                HitKind::Nitro => {
                    let attack = (v.age as f32 / (0.008 * rate).max(1.0)).min(1.0);
                    for k in 0..2 {
                        v.freq[k] = v.freq_end[k] + (v.freq[k] - v.freq_end[k]) * v.freq_decay;
                        v.phase[k] = wrap(v.phase[k] + v.freq[k] / rate);
                    }
                    if v.age.is_multiple_of(16) {
                        let sweep = mix(500.0, 3200.0, 1.0 - v.env);
                        v.filter.tune(sweep, 1.5, rate);
                    }
                    let n = v.filter.band(v.rng.noise() * noise_gain);
                    let tone = sine(v.phase[0]) * 0.45 + sine(v.phase[1]) * 0.25;
                    (tone * 0.5 + n * 0.85) * attack * v.env * 0.24
                }
                HitKind::WallScrape => {
                    if v.age.is_multiple_of(16) {
                        v.freq[0] = v.freq_end[0] + (v.freq[0] - v.freq_end[0]) * v.freq_decay;
                        v.filter.tune(v.freq[0], 2.0, rate);
                    }
                    let n = v.filter.band(v.rng.noise() * noise_gain);
                    n * v.env * 0.20
                }
                HitKind::WallCrash => {
                    v.freq[0] = v.freq_end[0] + (v.freq[0] - v.freq_end[0]) * v.freq_decay;
                    v.phase[0] = wrap(v.phase[0] + v.freq[0] / rate);
                    let thud = sine(v.phase[0]) * 0.65;
                    let crunch = v.filter.low(v.rng.noise() * noise_gain) * 0.75;
                    soft((thud + crunch) * 1.3) * v.env * 0.28
                }
                HitKind::GateSuccess => {
                    let attack = (v.age as f32 / (0.006 * rate).max(1.0)).min(1.0);
                    let mut sum = 0.0;
                    for k in 0..3 {
                        v.freq[k] = v.freq_end[k] + (v.freq[k] - v.freq_end[k]) * v.freq_decay;
                        v.phase[k] = wrap(v.phase[k] + v.freq[k] / rate);
                        sum += sine(v.phase[k]);
                    }
                    let air = v.filter.band(v.rng.noise() * noise_gain) * 0.25;
                    (sum * 0.30 + air) * attack * v.env * 0.22
                }
                HitKind::GateMiss => {
                    for k in 0..2 {
                        v.freq[k] = v.freq_end[k] + (v.freq[k] - v.freq_end[k]) * v.freq_decay;
                        let step = v.freq[k] / rate;
                        v.phase[k] = wrap(v.phase[k] + step);
                    }
                    let raw = saw(v.phase[0], v.freq[0] / rate) * 0.5
                        + saw(v.phase[1], v.freq[1] / rate) * 0.5;
                    let buzz = v.filter.low(raw);
                    let glitch = v.rng.noise() * noise_gain * 0.15;
                    (buzz * 0.85 + glitch) * v.env * 0.22
                }
                HitKind::WarpDrop => {
                    v.freq[0] = v.freq_end[0] + (v.freq[0] - v.freq_end[0]) * v.freq_decay;
                    for k in 0..3 {
                        v.phase[k] = wrap(v.phase[k] + v.freq[k] / rate);
                    }
                    let sub = sine(v.phase[0]) * 0.72;
                    let chime = (sine(v.phase[1]) + sine(v.phase[2]) * 0.6) * 0.24;
                    (sub + chime) * v.env * 0.25
                }
                HitKind::CountTick | HitKind::Ui => {
                    v.phase[0] = wrap(v.phase[0] + v.freq[0] / rate);
                    v.phase[1] = wrap(v.phase[1] + v.freq[1] / rate);
                    let scale = if matches!(v.kind, HitKind::CountTick) {
                        0.17
                    } else {
                        0.13
                    };
                    (sine(v.phase[0]) * 0.78 + sine(v.phase[1]) * 0.22) * v.env * scale
                }
                HitKind::Link => {
                    let mut sum = 0.0;
                    for k in 0..3 {
                        v.phase[k] = wrap(v.phase[k] + v.freq[k] / rate);
                        sum += sine(v.phase[k]) * [0.5, 0.32, 0.18][k];
                    }
                    sum * v.env * 0.18
                }
                HitKind::Smash => {
                    for k in 0..2 {
                        v.freq[k] = v.freq_end[k] + (v.freq[k] - v.freq_end[k]) * v.freq_decay;
                        v.phase[k] = wrap(v.phase[k] + v.freq[k] / rate);
                    }
                    let hit = sine(v.phase[0]) * 0.55 + sine(v.phase[1]) * 0.30;
                    let snap = v.filter.band(v.rng.noise() * noise_gain) * 0.45;
                    (hit + snap) * v.env * 0.24
                }
                HitKind::BreakNoise => {
                    if v.age.is_multiple_of(16) {
                        v.freq[0] = v.freq_end[0] + (v.freq[0] - v.freq_end[0]) * v.freq_decay;
                        v.filter.tune(v.freq[0], 1.4, rate);
                    }
                    v.filter.band(v.rng.noise() * noise_gain) * v.env * 0.19
                }
            };

            if v.kind.bypasses_pause() {
                direct_l += x * v.gain_l;
                direct_r += x * v.gain_r;
            } else {
                race_l += x * v.gain_l;
                race_r += x * v.gain_r;
            }

            v.age += 1;
            v.env = flush(v.env * v.decay);
            if v.age >= v.length || v.env < 1.0e-5 {
                v.active = false;
                v.env = 0.0;
            }
        }

        (race_l, race_r, direct_l, direct_r)
    }
}
