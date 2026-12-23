//! 線の上の検算。左右を止めて、中心線の上だけを走らせる。
//! 速さ、位置、ニトロ、ゲートは、ゲームと同じ計算を、毎秒60回回す。

use crate::car::{Car, Pedals};
use crate::envelope::Envelope;
use crate::lap::{Laps, Passage};
use crate::nitro;
use crate::track::{Era, Track};
use crate::tuning::Tuning;

/// 理想走行の運転。全開で走り、コーナーの上限を超える回だけ、上限に合わせて踏み替える。
pub struct Rail<'a> {
    tuning: &'a Tuning,
    track: &'a Track,
    era: Era,
    envelope: Envelope,
    pub car: Car,
    pub laps: Laps,
}

impl<'a> Rail<'a> {
    /// レースの始まりに置く。別の所から走らせるときは、`car` を入れ替える。
    pub fn new(tuning: &'a Tuning, track: &'a Track, era: Era) -> Self {
        Self {
            tuning,
            track,
            era,
            envelope: Envelope::new(tuning, track, era),
            car: Car::start(track, tuning),
            laps: Laps::default(),
        }
    }

    /// 1回進める。ゲートを通った回は結果を返し、自車は次の周の始まりに移る。
    pub fn step(&mut self, nitro: bool) -> Option<Passage> {
        if self.laps.finished() {
            return None;
        }
        let (tuning, track) = (self.tuning, self.track);
        if nitro {
            nitro::press(&mut self.car, tuning);
        }
        let boost = nitro::burn(&mut self.car, tuning);

        let before = self.car;
        let road = track.road(self.era, before.s);
        let drive = |pedals| {
            let v = before.next_speed(tuning, &road, pedals, boost);
            before.plan(tuning, &road, v, road.curvature)
        };
        let mut step = drive(Pedals::FULL_THROTTLE);
        let limit = self.envelope.speed(before.dist + step.ds);
        if step.v > limit {
            step = drive(before.pedals_for(tuning, &road, boost, limit));
        }
        self.car.apply(track, &step);

        let passage = self.laps.tick(tuning, track, &before, &self.car)?;
        self.car = passage.carry(tuning, track, &self.car);
        Some(passage)
    }
}
