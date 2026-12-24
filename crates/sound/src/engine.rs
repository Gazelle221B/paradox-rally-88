//! Placeholder M0 vehicle engine synthesizer.
//!
//! Produces a warm harmonic engine tone + subtle mechanical noise driven by RPM/speed
//! and throttle. All parameters glide per sample so sudden throttle or speed jumps
//! never cause abrupt volume spikes or clicks.
use crate::dsp::{
    Rng, Svf, ease, flush, mix, noise_scale, sanitize_nonneg, sanitize_unit, sine, soft, wrap,
};

/// Road surface type affecting tire sound character.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surface {
    #[default]
    Asphalt,
    Dirt,
    Ice,
    Offroad,
}

/// Continuous vehicle telemetry passed to the mixer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EngineState {
    /// Forward speed in meters per second (`0.0..=200.0`).
    pub speed_mps: f32,
    /// Optional explicit RPM. When `<= 0.0`, virtual 5-speed RPM is derived from `speed_mps`.
    pub rpm: f32,
    /// Throttle input in `0.0..=1.0`.
    pub throttle: f32,
    /// Lateral / drift tire slip in `0.0..=1.0`.
    pub slip: f32,
    /// Current surface under the tires.
    pub surface: Surface,
    /// Whether the vehicle audio (engine, tires, wind) is active.
    pub active: bool,
}

impl EngineState {
    pub fn sanitized(self) -> Self {
        Self {
            speed_mps: sanitize_nonneg(self.speed_mps, 0.0, 200.0),
            rpm: sanitize_nonneg(self.rpm, 0.0, 12_000.0),
            throttle: sanitize_unit(self.throttle, 0.0),
            slip: sanitize_unit(self.slip, 0.0),
            surface: self.surface,
            active: self.active,
        }
    }
}

/// Virtual 5-speed gearbox speed thresholds in m/s (100 mph ~= 44.7 m/s, 120 mph ~= 53.6 m/s).
const GEAR_MAX_MPS: [f32; 5] = [12.0, 21.0, 31.0, 41.0, 62.0];
const GEAR_MIN_RPM: [f32; 5] = [1000.0, 3400.0, 3900.0, 4300.0, 4600.0];
const GEAR_MAX_RPM: [f32; 5] = [6800.0, 7000.0, 7200.0, 7400.0, 8600.0];

pub(crate) struct Engine {
    rate: f32,
    goal: EngineState,
    gear: usize,
    rpm_now: f32,
    throttle_now: f32,
    gain_now: f32,
    phase: f32,
    sub_phase: f32,
    rng: Rng,
    body_filter: Svf,
    exhaust_filter: Svf,
    rpm_ease: f32,
    throttle_ease: f32,
    gain_ease_up: f32,
    gain_ease_down: f32,
    noise_gain: f32,
    tune_counter: u32,
}

impl Engine {
    pub fn new(rate: f32) -> Self {
        Self {
            rate,
            goal: EngineState::default(),
            gear: 0,
            rpm_now: 1000.0,
            throttle_now: 0.0,
            gain_now: 0.0,
            phase: 0.0,
            sub_phase: 0.0,
            rng: Rng::new(0x5241_4c59),
            body_filter: Svf::at(420.0, 0.75, rate),
            exhaust_filter: Svf::at(900.0, 1.1, rate),
            rpm_ease: ease(0.050, rate),
            throttle_ease: ease(0.060, rate),
            gain_ease_up: ease(0.080, rate),
            gain_ease_down: ease(0.090, rate),
            noise_gain: noise_scale(rate),
            tune_counter: 0,
        }
    }

    pub fn set_state(&mut self, state: EngineState) {
        self.goal = state.sanitized();
    }

    /// Immediately resets gain to zero (called after pause fade reaches exact silence).
    pub fn silence(&mut self) {
        self.gain_now = 0.0;
        self.body_filter.reset();
        self.exhaust_filter.reset();
    }

    /// Virtual 5-speed RPM with mild hysteresis to prevent shift chatter near boundaries.
    fn target_rpm(&mut self) -> f32 {
        if self.goal.rpm > 0.0 {
            return self.goal.rpm.clamp(700.0, 9500.0);
        }
        let v = self.goal.speed_mps;
        while self.gear < 4 && v > GEAR_MAX_MPS[self.gear] + 0.6 {
            self.gear += 1;
        }
        while self.gear > 0 && v < GEAR_MAX_MPS[self.gear - 1] - 0.6 {
            self.gear -= 1;
        }
        let lo = if self.gear == 0 {
            0.0
        } else {
            GEAR_MAX_MPS[self.gear - 1] - 0.6
        };
        let hi = GEAR_MAX_MPS[self.gear];
        let t = ((v - lo) / (hi - lo).max(1.0)).clamp(0.0, 1.0);
        let base = mix(GEAR_MIN_RPM[self.gear], GEAR_MAX_RPM[self.gear], t);
        // Idle rev responds subtly to throttle even at standstill.
        let idle_blip = if self.gear == 0 && v < 1.0 {
            self.goal.throttle * 1400.0
        } else {
            0.0
        };
        (base + idle_blip).clamp(900.0, 9500.0)
    }

    #[inline]
    pub fn sample(&mut self) -> (f32, f32) {
        let target_gain = if self.goal.active {
            // Keep overall loudness well-behaved across throttle/RPM changes so throttle
            // mostly enriches timbre & presence rather than causing abrupt volume jumps.
            let rpm_norm = ((self.rpm_now - 900.0) / 7600.0).clamp(0.0, 1.0);
            mix(0.075, 0.135, rpm_norm * 0.65 + self.throttle_now * 0.35)
        } else {
            0.0
        };

        let gain_k = if target_gain > self.gain_now {
            self.gain_ease_up
        } else {
            self.gain_ease_down
        };
        self.gain_now = flush(self.gain_now + (target_gain - self.gain_now) * gain_k);

        if !self.goal.active && self.gain_now < 1.0e-5 {
            self.gain_now = 0.0;
            return (0.0, 0.0);
        }

        let target_rpm = self.target_rpm();
        self.rpm_now += (target_rpm - self.rpm_now) * self.rpm_ease;
        self.throttle_now += (self.goal.throttle - self.throttle_now) * self.throttle_ease;

        // 4-cylinder 4-stroke firing frequency: 2 firings per revolution.
        let f0 = (self.rpm_now / 60.0) * 2.0;
        let step = (f0 / self.rate).clamp(1.0e-5, 0.20);
        self.phase = wrap(self.phase + step);
        self.sub_phase = wrap(self.sub_phase + step * 0.5);

        let p = self.phase;
        let h_sub = sine(self.sub_phase);
        let h1 = sine(p);
        let h2 = sine(wrap(p * 2.0));
        let h3 = sine(wrap(p * 3.0));
        let h4 = sine(wrap(p * 4.0));
        let h5 = sine(wrap(p * 5.0));

        // Throttle enriches upper harmonics while preserving stable total level.
        let th = self.throttle_now;
        let raw_tone = h_sub * 0.22
            + h1 * 0.48
            + h2 * mix(0.20, 0.36, th)
            + h3 * mix(0.09, 0.24, th)
            + h4 * mix(0.04, 0.15, th)
            + h5 * mix(0.02, 0.09, th);

        // Normalize harmonic weight so throttle modulates colour rather than jumping loudness.
        let norm = 1.0 / mix(1.05, 1.48, th);
        let driven = soft(raw_tone * norm * mix(1.05, 1.65, th));

        if self.tune_counter.is_multiple_of(16) {
            let rpm_norm = ((self.rpm_now - 900.0) / 7600.0).clamp(0.0, 1.0);
            let cut = mix(260.0, 1550.0, rpm_norm * 0.55 + th * 0.45);
            self.body_filter.tune(cut, 0.85, self.rate);
            let exhaust_cut = mix(420.0, 2100.0, rpm_norm * 0.6 + th * 0.4);
            self.exhaust_filter.tune(exhaust_cut, 1.2, self.rate);
        }
        self.tune_counter = self.tune_counter.wrapping_add(1);

        let body = self.body_filter.low(driven);
        let exhaust =
            self.exhaust_filter.band(self.rng.noise() * self.noise_gain) * mix(0.06, 0.18, th);
        let mono = (body * 0.90 + exhaust) * self.gain_now;

        // Slight stereo warmth: center-focused so vehicle stays grounded.
        (mono, mono)
    }
}
