//! 画面全体に掛ける光はここを通す。色は仕上げ側の青白い光に限る。
use rally::{Event, EventKind};

#[derive(Clone, Copy)]
enum Pulse {
    Boost,
    Warp,
}

#[derive(Default)]
pub(crate) struct Flash {
    start: Option<(f32, Pulse)>,
    previous: Option<f32>,
}

impl Flash {
    pub fn events(&mut self, now: f32, events: &[Event]) {
        let mut pulse = None;
        for event in events {
            match event.kind {
                EventKind::Gate(p) if p.success && !p.last => {
                    pulse = Some(Pulse::Warp);
                    break;
                }
                EventKind::NitroFired => pulse = Some(Pulse::Boost),
                EventKind::Traffic(o) if o.overdrive == Some(true) => pulse = Some(Pulse::Boost),
                _ => {}
            }
        }
        if let Some(pulse) = pulse {
            self.request(now, pulse);
        }
    }

    fn request(&mut self, now: f32, pulse: Pulse) -> bool {
        // 重なる山は作らない。どの連続した1秒を取っても最大2回。
        if self.previous.is_some_and(|t| now - t < 1.)
            || self
                .start
                .is_some_and(|(t, active)| now - t < active.duration())
        {
            return false;
        }
        self.previous = self.start.map(|(t, _)| t);
        self.start = Some((now, pulse));
        true
    }

    pub fn strength(&self, now: f32, gentle: bool) -> f32 {
        let Some((start, pulse)) = self.start else {
            return 0.;
        };
        let age = now - start;
        let (peak, gain) = match pulse {
            Pulse::Warp => (0.3, 0.16),
            Pulse::Boost => (0.08, 0.075),
        };
        let envelope = (age / peak).min((pulse.duration() - age) / (pulse.duration() - peak));
        envelope.clamp(0., 1.) * gain * if gentle { 0.3 } else { 1. }
    }
}

impl Pulse {
    fn duration(self) -> f32 {
        match self {
            Self::Boost => 0.35,
            Self::Warp => 0.8,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bursts_from_several_effects_share_one_limit() {
        let mut flash = Flash::default();
        let mut accepted = Vec::new();
        for tick in 0..600 {
            let now = tick as f32 / 60.;
            for pulse in [Pulse::Boost, Pulse::Warp, Pulse::Boost] {
                if flash.request(now, pulse) {
                    accepted.push(now);
                }
            }
        }
        assert!(accepted.len() >= 10);
        assert!(accepted.windows(3).all(|w| w[2] - w[0] >= 1.));
    }

    #[test]
    fn warp_has_one_peak_and_can_be_dimmed() {
        let mut flash = Flash::default();
        assert!(flash.request(0., Pulse::Warp));
        assert_eq!(flash.strength(0., false), 0.);
        let peak = flash.strength(0.3, false);
        assert!(peak > flash.strength(0.2, false));
        assert!(peak > flash.strength(0.4, false));
        assert_eq!(flash.strength(0.3, true), peak * 0.3);
        assert_eq!(flash.strength(0.8, false), 0.);
    }
}
