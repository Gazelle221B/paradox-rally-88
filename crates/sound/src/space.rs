//! Zero-latency stereo output stage: DC/rumble removal and smooth peak limiting.
//!
//! Because this stage has zero look-ahead latency and updates strictly per sample,
//! sounds scheduled at `Frame(n)` appear at exact output frame `n` and rendering is
//! bit-for-bit invariant across arbitrary chunk sizes.
use crate::dsp::{Svf, ease, flush, soft};

/// Output peaks never exceed this level (about -1 dBFS).
pub const CEILING: f32 = 0.89;

pub(crate) struct Output {
    rumble: [Svf; 2],
    env: f32,
    attack: f32,
    release: f32,
}

impl Output {
    pub fn new(rate: f32) -> Self {
        Self {
            rumble: [Svf::at(24.0, 0.7, rate); 2],
            env: 0.0,
            attack: ease(0.001, rate),
            release: ease(0.08, rate),
        }
    }

    /// Processes a single stereo frame: applies DC/rumble removal to the race bus before
    /// `race_gate` (so a 10 ms pause fade reaches exact `0.0` with zero filter tail), adds the
    /// direct bus (count-in / calibration click / UI), and applies zero-latency peak limiting.
    #[inline]
    pub fn process(
        &mut self,
        mut race_l: f32,
        mut race_r: f32,
        race_gate: f32,
        mut direct_l: f32,
        mut direct_r: f32,
        master: f32,
    ) -> (f32, f32) {
        if !race_l.is_finite() {
            race_l = 0.0;
        }
        if !race_r.is_finite() {
            race_r = 0.0;
        }
        if !direct_l.is_finite() {
            direct_l = 0.0;
        }
        if !direct_r.is_finite() {
            direct_r = 0.0;
        }
        let l = self.rumble[0].high(race_l) * race_gate + direct_l;
        let r = self.rumble[1].high(race_r) * race_gate + direct_r;

        let peak = l.abs().max(r.abs());
        let coeff = if peak > self.env {
            self.attack
        } else {
            self.release
        };
        self.env = flush(self.env + (peak - self.env) * coeff);

        let gain = if self.env > CEILING {
            CEILING / self.env
        } else {
            1.0
        };

        // Soft saturation guarantees strict peak ceiling with zero latency even on fast transients.
        let ol = (CEILING * soft((l * gain) / CEILING) * master).clamp(-CEILING, CEILING);
        let or = (CEILING * soft((r * gain) / CEILING) * master).clamp(-CEILING, CEILING);
        (flush(ol), flush(or))
    }

    pub fn reset_rumble(&mut self) {
        self.rumble[0].reset();
        self.rumble[1].reset();
    }
}
