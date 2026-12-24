//! 「この速さなら、先のコーナーを限界で抜けられる」という上限の表。
//! 検算(`tools/balance/track.py`)の `envelope` と同じ作り方で、自動ブレーキと自動運転も使う。

use crate::Controls;
use crate::car::{Boost, Car, Pedals, brake_force, corner_force};
use crate::track::{Era, Track};
use crate::tuning::Tuning;

/// 点の間隔の目安(m)。区間ごとに、ちょうど割り切れる間隔に直す。
const SPACING: f64 = 1.0;
/// 直線での上限(m/s)。どの車も届かない速さ。検算と同じ。
const OPEN: f64 = 99.0;

#[derive(Clone, Debug)]
pub struct Envelope {
    /// 位置と、そこでの上限の2乗。最後の点はゲート。
    points: Vec<(f64, f64)>,
}

impl Envelope {
    /// ゲートの先はトンネルなので、次の周の第1コーナーは見ない。
    pub fn new(tuning: &Tuning, track: &Track, era: Era) -> Self {
        Self::eased(tuning, track, era, 1.0, 1.0)
    }

    /// 限界に余裕を持たせた上限。`corner` はコーナーの速さに、`brake` は落とすのに使う
    /// ブレーキの強さに掛ける割合。
    pub fn eased(tuning: &Tuning, track: &Track, era: Era, corner: f64, brake: f64) -> Self {
        let (ease, force) = (corner * corner, brake);
        let mut next = OPEN * OPEN;
        let mut points = vec![(track.length(), next)];
        for section in track.sections().iter().rev() {
            let road = track.road(era, section.start + section.length / 2.0);
            let corner = if road.curvature == 0.0 {
                OPEN * OPEN
            } else {
                ease * corner_force(tuning, &road, road.curvature) / road.curvature.abs()
            };
            let brake = force * brake_force(tuning, &road) + tuning.gravity * road.grade;
            let count = (section.length / SPACING).round().max(1.0) as usize;
            let spacing = section.length / count as f64;
            for i in (0..count).rev() {
                next = corner.min(next + 2.0 * brake * spacing);
                points.push((section.start + i as f64 * spacing, next));
            }
        }
        points.reverse();
        Self { points }
    }

    /// この周に `dist` 進んだ所での上限(m/s)。点のあいだは、速さの2乗をまっすぐにつなぐ。
    pub fn speed(&self, dist: f64) -> f64 {
        let after = self.points.partition_point(|(at, _)| *at <= dist);
        if after == 0 {
            return self.points[0].1.sqrt();
        }
        let (start, here) = self.points[after - 1];
        match self.points.get(after) {
            Some((end, there)) => (here + (there - here) * (dist - start) / (end - start)).sqrt(),
            None => OPEN,
        }
    }

    /// 入力のとおりに1回進むと上限を超えるなら、上限の速さに合わせる踏み方を返す。
    /// `boost` は、この回に効く倍率。
    pub(crate) fn hold(
        &self,
        tuning: &Tuning,
        track: &Track,
        era: Era,
        car: &Car,
        controls: &Controls,
        boost: Boost,
    ) -> Option<Pedals> {
        let step = { *car }.steer_for(tuning, track, era, controls, boost);
        let limit = self.speed(car.dist + step.ds);
        let road = track.road(era, car.s);
        (step.v > limit).then(|| car.pedals_for(tuning, &road, boost, limit))
    }
}
