//! Pure-Rust DSP primitives shared across all sound generators.
//!
//! Nothing here allocates, locks, or touches real time.
use std::f32::consts::{FRAC_PI_4, PI, TAU};

/// Subnormal flush threshold. Far below audibility while letting silent buses stay exact `0.0`.
pub const DENORMAL: f32 = 1.0e-18;

/// Clamps tiny subnormal values to exact `0.0`.
#[inline]
pub fn flush(x: f32) -> f32 {
    if x.abs() < DENORMAL { 0.0 } else { x }
}

/// Sanitizes a unit parameter into `0.0..=1.0`, replacing NaN with `fallback`.
#[inline]
pub fn sanitize_unit(x: f32, fallback: f32) -> f32 {
    if x.is_finite() {
        x.clamp(0.0, 1.0)
    } else if x.is_nan() {
        fallback.clamp(0.0, 1.0)
    } else if x.is_sign_positive() {
        1.0
    } else {
        0.0
    }
}

/// Sanitizes a stereo pan value into `-1.0..=1.0`.
#[inline]
pub fn sanitize_pan(pan: f32) -> f32 {
    if pan.is_finite() {
        pan.clamp(-1.0, 1.0)
    } else if pan.is_nan() {
        0.0
    } else if pan.is_sign_positive() {
        1.0
    } else {
        -1.0
    }
}

/// Sanitizes a non-negative value (e.g. speed or RPM), capping at `max`.
#[inline]
pub fn sanitize_nonneg(x: f32, fallback: f32, max: f32) -> f32 {
    if x.is_finite() {
        x.clamp(0.0, max)
    } else if x.is_nan() {
        fallback.clamp(0.0, max)
    } else if x.is_sign_positive() {
        max
    } else {
        0.0
    }
}

/// xorshift32 pseudo-random generator. Each voice/generator owns an independent stream.
#[derive(Clone, Copy, Debug)]
pub struct Rng(u32);

impl Rng {
    pub const fn new(seed: u32) -> Self {
        Self(if seed == 0 { 0x9e37_79b9 } else { seed })
    }

    #[inline]
    pub fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    /// Uniform value in `0.0..1.0`.
    #[inline]
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 8) as f32 * (1.0 / 16_777_216.0)
    }

    /// Uniform noise in `-1.0..1.0`.
    #[inline]
    pub fn noise(&mut self) -> f32 {
        self.next() as i32 as f32 * (1.0 / 2_147_483_648.0)
    }
}

/// Fast sine of a phase measured in turns (`0.0..1.0`), accurate to about -105 dB.
#[inline]
pub fn sine(turns: f32) -> f32 {
    let x = turns - ((turns + 512.5) as i32 as f32 - 512.0);
    let x = if x > 0.25 {
        0.5 - x
    } else if x < -0.25 {
        -0.5 - x
    } else {
        x
    };
    let z = x * TAU;
    let s = z * z;
    z * (1.0 + s * (-1.0 / 6.0 + s * (1.0 / 120.0 + s * (-1.0 / 5040.0 + s / 362_880.0))))
}

/// Band-limited sawtooth (polyBLEP). `phase` is in `0.0..1.0`.
#[inline]
pub fn saw(phase: f32, step: f32) -> f32 {
    let y = 2.0 * phase - 1.0;
    if phase < step {
        let t = phase / step;
        y - (t + t - t * t - 1.0)
    } else if phase > 1.0 - step {
        let t = (phase - 1.0) / step;
        y - (t * t + t + t + 1.0)
    } else {
        y
    }
}

/// Smooth soft saturation reaching `1.0` at input `3.0`.
#[inline]
pub fn soft(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    let s = x * x;
    x * (27.0 + s) / (27.0 + 9.0 * s)
}

#[inline]
pub fn wrap(phase: f32) -> f32 {
    if phase >= 1.0 { phase - 1.0 } else { phase }
}

#[inline]
pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Per-step decay factor that drops by 60 dB in `seconds`.
pub fn fall(seconds: f32, rate: f32) -> f32 {
    (-6.907_755 / (seconds.max(1.0e-4) * rate)).exp()
}

/// Per-step fraction of a one-pole smoothing filter with time constant `seconds`.
pub fn ease(seconds: f32, rate: f32) -> f32 {
    1.0 - (-1.0 / (seconds.max(1.0e-4) * rate)).exp()
}

/// Equal-power stereo panning gains (`pan` in `-1.0..=1.0`).
#[inline]
pub fn place(pan: f32) -> (f32, f32) {
    let a = (pan.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4;
    (a.cos(), a.sin())
}

/// Scales white noise amplitude so band-limited energy stays consistent across sample rates.
pub fn noise_scale(rate: f32) -> f32 {
    (rate / 48_000.0).sqrt()
}

/// Topology-preserving state variable filter (Cytomic SVF). Stable while cutoff moves.
#[derive(Clone, Copy, Debug)]
pub struct Svf {
    s1: f32,
    s2: f32,
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
}

impl Svf {
    pub const fn new() -> Self {
        Self {
            s1: 0.0,
            s2: 0.0,
            k: 1.0,
            a1: 1.0,
            a2: 0.0,
            a3: 0.0,
        }
    }

    pub fn at(freq: f32, q: f32, rate: f32) -> Self {
        let mut f = Self::new();
        f.tune(freq, q, rate);
        f
    }

    pub fn tune(&mut self, freq: f32, q: f32, rate: f32) {
        let g = (PI * (freq / rate).clamp(1.0e-4, 0.45)).tan();
        self.k = 1.0 / q.max(0.1);
        self.a1 = 1.0 / (1.0 + g * (g + self.k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }

    pub fn reset(&mut self) {
        self.s1 = 0.0;
        self.s2 = 0.0;
    }

    /// Returns `(lowpass, bandpass, highpass)` outputs.
    #[inline]
    pub fn run(&mut self, x: f32) -> (f32, f32, f32) {
        if x == 0.0 && self.s1 == 0.0 && self.s2 == 0.0 {
            return (0.0, 0.0, 0.0);
        }
        let v3 = x - self.s2;
        let v1 = self.a1 * self.s1 + self.a2 * v3;
        let v2 = self.s2 + self.a2 * self.s1 + self.a3 * v3;
        self.s1 = flush(2.0 * v1 - self.s1);
        self.s2 = flush(2.0 * v2 - self.s2);
        (v2, v1 * self.k, x - self.k * v1 - v2)
    }

    #[inline]
    pub fn low(&mut self, x: f32) -> f32 {
        self.run(x).0
    }

    #[inline]
    pub fn band(&mut self, x: f32) -> f32 {
        self.run(x).1
    }

    #[inline]
    pub fn high(&mut self, x: f32) -> f32 {
        self.run(x).2
    }
}

/// Smooth wandering `0.0..1.0` modulation without periodicity.
#[derive(Clone, Copy, Debug)]
pub struct Drift {
    rng: Rng,
    a: f32,
    b: f32,
    t: f32,
}

impl Drift {
    pub fn new(seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        for _ in 0..4 {
            rng.next();
        }
        let (a, b, t) = (rng.unit(), rng.unit(), rng.unit());
        Self { rng, a, b, t }
    }

    #[inline]
    pub fn step(&mut self, turns: f32) -> f32 {
        self.t += turns;
        if self.t >= 1.0 {
            self.t = (self.t - 1.0).min(0.999);
            self.a = self.b;
            self.b = self.rng.unit();
        }
        let t = self.t * self.t * (3.0 - 2.0 * self.t);
        mix(self.a, self.b, t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_matches_std() {
        for i in -4000..4000 {
            let x = i as f32 * 0.001;
            assert!((sine(x) - (x * TAU).sin()).abs() < 2.0e-5, "{x}");
        }
    }

    #[test]
    fn svf_stays_exact_zero_on_silence() {
        let mut f = Svf::at(1000.0, 0.7, 48_000.0);
        for _ in 0..1000 {
            assert_eq!(f.run(0.0), (0.0, 0.0, 0.0));
        }
    }

    #[test]
    fn soft_saturation_is_bounded() {
        let mut prev = -1.1;
        for i in -500..=500 {
            let y = soft(i as f32 * 0.01);
            assert!(y >= prev - 1.0e-6 && y.abs() <= 1.0 + 1.0e-6);
            prev = y;
        }
    }
}
