//! A single recorded voice, always advancing with the accompaniment.
//! Move between actual mix weights, including when a ramp is interrupted.
use crate::dsp::Svf;

type Frame = [f32; 2];
type Weights = [f32; 4]; // dry, distant, double, chorus
const PLUS_TWO: f32 = 1.258_925_4;
const MINUS_TWELVE: f32 = 0.251_188_64;

fn mix_for(n: u8) -> Weights {
    match n {
        0 => [0.; 4],
        1 => [0., MINUS_TWELVE, 0., 0.],
        2 => [1., 0., 0., 0.],
        3 => [PLUS_TWO, 0., 0.32, 0.],
        _ => [PLUS_TWO, 0., 0.32, 0.24],
    }
}

#[derive(Default)]
pub(crate) struct Vocal {
    pub links: u8,
    pub stage: u8,
    pub reward_until: u64,
    from: Weights,
    to: Weights,
    start: u64,
    end: u64,
}
impl Vocal {
    pub fn weights(&self, frame: u64) -> Weights {
        if frame >= self.end {
            return self.to;
        }
        let t = frame.saturating_sub(self.start) as f32 / (self.end - self.start) as f32;
        std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * t)
    }

    /// The caller computes the exact falling edge on the recorded beat grid.
    pub fn update(&mut self, frame: u64, beat: u64, rise: u64, fall: u64) -> Option<u8> {
        let stage = if beat < self.reward_until {
            2
        } else {
            self.links
        };
        if stage == self.stage {
            return None;
        }
        self.from = self.weights(frame);
        self.to = mix_for(stage);
        self.start = frame;
        self.end = if stage > self.stage {
            frame + rise
        } else {
            fall
        };
        self.stage = stage;
        Some(stage)
    }

    /// The last samples of the transition contain only the next backing.
    /// Even an unchanged stage needs a fresh attack on a different recording.
    pub fn enter_song(&mut self, frame: u64, rise: u64) {
        self.from = [0.; 4];
        self.to = mix_for(self.stage);
        self.start = frame;
        self.end = frame + rise;
    }

    /// On a pause the musical position stops. Do not let device time finish a ramp.
    pub fn rebase(&mut self, paused: u64, resumed: u64) {
        if self.end > paused {
            self.from = self.weights(paused);
            self.start = resumed;
            self.end = resumed.saturating_add(self.end - paused);
        }
    }
}

/// Short moving delay taps for doubling and a separate, diffuse feedback tail.
/// Construct outside the render callback. No oscillator contributes audio.
pub(crate) struct VoiceBus {
    rate: f32,
    high: [Svf; 2],
    history: Box<[Frame]>,
    tail: Box<[Frame]>,
    head: usize,
    reflection: usize,
    drift: f32,
}
impl VoiceBus {
    pub fn new(rate: u32) -> Self {
        Self {
            rate: rate as f32,
            high: [Svf::at(950., 0.7, rate as f32); 2],
            history: vec![[0.; 2]; rate as usize / 20].into_boxed_slice(),
            tail: vec![[0.; 2]; rate as usize * 109 / 1000].into_boxed_slice(),
            head: 0,
            reflection: 0,
            drift: 0.,
        }
    }
    pub fn reset(&mut self) {
        self.history.fill([0.; 2]);
        self.tail.fill([0.; 2]);
        for filter in &mut self.high {
            filter.reset();
        }
    }

    fn read(&self, delay: f32, ch: usize) -> f32 {
        let delta = delay * self.rate;
        let n = self.history.len();
        let i = (self.head + n - delta as usize) % n;
        let j = (i + n - 1) % n;
        self.history[i][ch] + (self.history[j][ch] - self.history[i][ch]) * delta.fract()
    }

    pub fn apply(&mut self, dry: Frame, w: Weights) -> Frame {
        self.history[self.head] = dry;
        let echoes = self.tail[self.reflection];
        let shift = (self.drift - 0.5).abs() * 0.008;
        let mut out = [0.; 2];
        for c in 0..2 {
            let high = self.high[c].high(dry[c]);
            self.tail[self.reflection][c] = high + 0.61 * echoes[1 - c];
            let side = if c == 0 { shift } else { 0.004 - shift };
            out[c] = dry[c] * w[0]
                + (high * 0.51 + echoes[c] * 0.68) * w[1]
                + self.read(0.013 + side, 1 - c) * w[2]
                + (self.read(0.024 - side, c) + self.read(0.036 + side, 1 - c)) * w[3];
        }
        self.drift = (self.drift + 0.57 / self.rate).fract();
        self.head = (self.head + 1) % self.history.len();
        self.reflection = (self.reflection + 1) % self.tail.len();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_song_fades_in_from_silence_at_every_previous_stage() {
        for links in 0..=4 {
            let mut v = Vocal {
                links,
                ..Vocal::default()
            };
            v.update(0, 0, 960, 48_000);
            v.reward_until = 12;
            v.update(50_000, 4, 960, 98_000);
            v.enter_song(50_000, 960);
            assert_eq!(v.weights(50_000), [0.; 4]);
            assert_eq!(v.weights(50_480), [0.5, 0., 0., 0.]);
            assert_eq!(v.weights(50_960), mix_for(2));
            assert_eq!((v.links, v.stage, v.reward_until), (links, 2, 12));
        }
    }

    #[test]
    fn interrupted_ramp_keeps_the_instantaneous_weights_and_exact_end() {
        let mut v = Vocal {
            links: 4,
            ..Vocal::default()
        };
        assert_eq!(v.update(10, 0, 960, 990), Some(4));
        assert_eq!(v.weights(970), mix_for(4));
        v.links = 0;
        v.update(4_000, 1, 960, 48_000);
        let here = v.weights(26_000);
        assert_eq!(here[0], PLUS_TWO / 2.);
        v.links = 2;
        v.update(26_000, 2, 960, 69_500);
        assert_eq!(v.weights(26_000), here);
        assert_eq!(v.weights(26_960), mix_for(2));
    }

    #[test]
    fn no_voice_or_old_tail_at_zero() {
        let mut fx = VoiceBus::new(44_100);
        for i in 0..20_000 {
            let x = if i == 0 { [1., -1.] } else { [0.; 2] };
            assert_eq!(fx.apply(x, mix_for(0)), [0.; 2]);
        }
        fx.reset();
        for stage in 0..=4 {
            assert_eq!(fx.apply([0.; 2], mix_for(stage)), [0.; 2]);
        }
    }
}
