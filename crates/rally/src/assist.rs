//! 補助の3段階。決まりは `docs/features/driving/design.md`、作りは
//! `docs/tech/simulation.md` の「補助と自動運転」が正。
//! 連結の吸い付きは arcade で段2の移動に足す。

use crate::Controls;
use crate::car::{Boost, Car, wheel_for};
use crate::envelope::Envelope;
use crate::track::{Era, Track};
use crate::tuning::Tuning;
use libm::{exp2, remainder};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assist {
    /// 自動ブレーキ、ハンドル戻し、連結の吸い付き、初回の88アシスト。
    Easy,
    /// 連結の吸い付きだけ。過去車が無い間は、`Off` と同じ走りになる。
    Normal,
    Off,
}

/// 走り始める前に決め、レースの途中では変わらない設定。
#[derive(Clone, Debug)]
pub(crate) struct Help {
    pub level: Assist,
    /// 最初のレースか。
    first88: bool,
    /// 走る時代ごとの、自動ブレーキの上限。「やさしい」だけが持つ。
    limits: Vec<(Era, Envelope)>,
}

impl Help {
    pub const OFF: Self = Self {
        level: Assist::Off,
        first88: false,
        limits: Vec::new(),
    };

    pub fn new(level: Assist, first88: bool, tuning: &Tuning, track: &Track, eras: &[Era]) -> Self {
        let mut limits: Vec<(Era, Envelope)> = Vec::new();
        for &era in eras.iter().filter(|_| level == Assist::Easy) {
            if limits.iter().all(|(of, _)| *of != era) {
                let (corner, brake) = (tuning.auto_brake_corner, tuning.auto_brake_force);
                let limit = Envelope::eased(tuning, track, era, corner, brake);
                limits.push((era, limit));
            }
        }
        Self {
            level,
            first88: first88 && level == Assist::Easy,
            limits,
        }
    }

    pub fn retune(&self, tuning: &Tuning, track: &Track, eras: &[Era]) -> Self {
        Self::new(self.level, self.first88, tuning, track, eras)
    }

    /// 初回の88アシストの倍率。最初の周の、最終直線だけ。
    pub fn boost(&self, tuning: &Tuning, track: &Track, lap: u16, car: &Car) -> Boost {
        if !(self.first88 && lap == 1 && track.section(car.s).zone.final_straight) {
            return Boost::NONE;
        }
        Boost {
            speed: 1.0 + tuning.first_assist,
            acceleration: 1.0 + tuning.first_assist,
        }
    }

    /// 人の入力に、ハンドル戻しと自動ブレーキを足す。`boost` は、この回に効く倍率。
    pub fn controls(
        &self,
        tuning: &Tuning,
        track: &Track,
        era: Era,
        car: &Car,
        controls: Controls,
        boost: Boost,
    ) -> Controls {
        let Some((_, limit)) = self.limits.iter().find(|(of, _)| *of == era) else {
            return controls;
        };
        let mut helped = controls;
        // ドリフト中に舵を足すと、人が切っていない向きへ、後ろが流れ出す。
        if controls.steer == 0.0 && !controls.drift {
            helped.steer = straighten(tuning, car);
        }
        if let Some(pedals) = limit.hold(tuning, track, era, car, &helped, boost) {
            helped.throttle = 0.0;
            helped.brake = controls.brake.max(pedals.brake());
        }
        helped
    }
}

/// 向きのずれを、【ハンドル戻しの速さ】の秒数で半分にする舵。
/// 道の曲がりは足さないので、コーナーは、人が切らないと曲がれない。
fn straighten(tuning: &Tuning, car: &Car) -> f64 {
    let path = car.v / tuning.hz;
    let psi = remainder(car.psi, TAU);
    if path == 0.0 || psi == 0.0 {
        return 0.0;
    }
    let part = 1.0 - exp2(-1.0 / (tuning.straighten_time * tuning.hz));
    wheel_for(tuning, car.v, -psi * part / path)
}
