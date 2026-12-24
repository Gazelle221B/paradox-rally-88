//! Tire (slip + surface-dependent noise) and wind (speed-dependent stereo rush) synthesizer.
use crate::dsp::{Drift, Rng, Svf, ease, flush, mix, noise_scale};
use crate::engine::{EngineState, Surface};

pub(crate) struct Road {
    rate: f32,
    goal: EngineState,
    speed_now: f32,
    slip_now: f32,
    active_gain: f32,
    rng_l: Rng,
    rng_r: Rng,
    drift_l: Drift,
    drift_r: Drift,
    tire_roll: Svf,
    tire_slip: [Svf; 2],
    wind_l: Svf,
    wind_r: Svf,
    speed_ease: f32,
    slip_ease: f32,
    active_ease: f32,
    noise_gain: f32,
    tune_counter: u32,
}

impl Road {
    pub fn new(rate: f32) -> Self {
        Self {
            rate,
            goal: EngineState::default(),
            speed_now: 0.0,
            slip_now: 0.0,
            active_gain: 0.0,
            rng_l: Rng::new(0x1357_9bdf),
            rng_r: Rng::new(0x2468_ace1),
            drift_l: Drift::new(0x1122_3344),
            drift_r: Drift::new(0x5566_7788),
            tire_roll: Svf::at(160.0, 0.7, rate),
            tire_slip: [Svf::at(1400.0, 2.5, rate), Svf::at(2600.0, 3.0, rate)],
            wind_l: Svf::at(420.0, 0.9, rate),
            wind_r: Svf::at(460.0, 0.9, rate),
            speed_ease: ease(0.06, rate),
            slip_ease: ease(0.04, rate),
            active_ease: ease(0.08, rate),
            noise_gain: noise_scale(rate),
            tune_counter: 0,
        }
    }

    pub fn set_state(&mut self, state: EngineState) {
        self.goal = state.sanitized();
    }

    pub fn silence(&mut self) {
        self.active_gain = 0.0;
        self.tire_roll.reset();
        self.tire_slip[0].reset();
        self.tire_slip[1].reset();
        self.wind_l.reset();
        self.wind_r.reset();
    }

    #[inline]
    pub fn sample(&mut self) -> (f32, f32) {
        let target_active = if self.goal.active { 1.0 } else { 0.0 };
        self.active_gain =
            flush(self.active_gain + (target_active - self.active_gain) * self.active_ease);
        if !self.goal.active && self.active_gain < 1.0e-5 {
            self.active_gain = 0.0;
            return (0.0, 0.0);
        }

        self.speed_now =
            flush(self.speed_now + (self.goal.speed_mps - self.speed_now) * self.speed_ease);
        self.slip_now = flush(self.slip_now + (self.goal.slip - self.slip_now) * self.slip_ease);

        let speed_norm = (self.speed_now / 45.0).clamp(0.0, 1.4);
        let speed_unit = speed_norm.min(1.0);
        let slip = self.slip_now;

        if self.tune_counter.is_multiple_of(16) {
            let turn = 16.0 / self.rate;
            let gust_l = self.drift_l.step(mix(0.35, 1.1, speed_unit) * turn);
            let gust_r = self.drift_r.step(mix(0.42, 1.25, speed_unit) * turn);

            let (roll_hz, slip_hz1, slip_q1, slip_hz2, slip_q2) = match self.goal.surface {
                Surface::Asphalt => (
                    mix(110.0, 260.0, speed_unit),
                    mix(950.0, 1650.0, slip),
                    3.2,
                    mix(1900.0, 2900.0, slip),
                    4.0,
                ),
                Surface::Dirt => (
                    mix(180.0, 420.0, speed_unit),
                    mix(520.0, 1100.0, slip),
                    1.1,
                    mix(1400.0, 2400.0, slip),
                    1.2,
                ),
                Surface::Ice => (
                    mix(240.0, 520.0, speed_unit),
                    mix(2400.0, 4200.0, slip),
                    1.8,
                    mix(3800.0, 5800.0, slip),
                    2.2,
                ),
                Surface::Offroad => (
                    mix(130.0, 320.0, speed_unit),
                    mix(380.0, 880.0, slip),
                    0.9,
                    mix(1100.0, 2100.0, slip),
                    1.0,
                ),
            };

            self.tire_roll.tune(roll_hz, 0.75, self.rate);
            self.tire_slip[0].tune(slip_hz1, slip_q1, self.rate);
            self.tire_slip[1].tune(slip_hz2, slip_q2, self.rate);

            self.wind_l.tune(
                mix(220.0, 820.0, speed_unit) * (0.85 + 0.30 * gust_l),
                1.1,
                self.rate,
            );
            self.wind_r.tune(
                mix(240.0, 860.0, speed_unit) * (0.85 + 0.30 * gust_r),
                1.1,
                self.rate,
            );
        }
        self.tune_counter = self.tune_counter.wrapping_add(1);

        let nl = self.rng_l.noise() * self.noise_gain;
        let nr = self.rng_r.noise() * self.noise_gain;
        let nm = (nl + nr) * 0.5;

        // Tire rolling hum + surface/slip layer.
        let roll_level = match self.goal.surface {
            Surface::Asphalt => 0.045,
            Surface::Dirt => 0.070,
            Surface::Ice => 0.035,
            Surface::Offroad => 0.080,
        } * speed_unit;
        let roll = self.tire_roll.low(nm) * roll_level;

        let slip_active = ((slip - 0.04) / 0.96).clamp(0.0, 1.0) * (speed_unit * 0.8 + 0.2);
        let slip_gain = match self.goal.surface {
            Surface::Asphalt => 0.075,
            Surface::Dirt => 0.085,
            Surface::Ice => 0.055,
            Surface::Offroad => 0.090,
        } * slip_active;
        let screech =
            (self.tire_slip[0].band(nl) * 0.6 + self.tire_slip[1].band(nr) * 0.4) * slip_gain;

        // Wind rush rises smoothly with speed (noticeable near 60..88+ mph).
        let wind_level = 0.075 * speed_norm.powf(1.5).min(1.5);
        let wl = self.wind_l.band(nl) * wind_level;
        let wr = self.wind_r.band(nr) * wind_level;

        let g = self.active_gain;
        ((roll + screech + wl) * g, (roll + screech + wr) * g)
    }
}
