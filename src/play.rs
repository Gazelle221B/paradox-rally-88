//! 遊びの状態と、それを絵にする所。いまは、車が中心線の上を、同じ速さで走り続けるだけ。
use crate::{
    scene::{
        ModelId, Models, Picture, Stage,
        car::{self, Ride},
        road::{Course, ERAS},
    },
    view::Camera,
};
use glam::Vec3;
use rally::{
    track::{Era, Track},
    tuning::Tuning,
};

/// 仮の走りの速さ(m/s)と、始める所。ゲートの 100 m 手前(最終直線)から、ゲートへ向かう。
const CRUISE: f64 = 35.;
const START: f64 = -100.;
/// 影を集める中心を、車から前へずらす長さ(m)。カメラの後ろの影は、見えない。
const SHADE_AHEAD: f32 = 22.;

pub struct Play {
    track: Track,
    era: Era,
    ride: Ride,
    time: f32,
    course: Course,
    car_model: ModelId,
    stage: Stage,
}
impl Play {
    /// 形を `models` に登録して始める。時代は、1970〜80年代。
    pub fn new(models: &mut Models) -> Self {
        // どちらも、ビルドのときに取り込んだデータ。壊れていれば、ここで止める。
        let tuning = Tuning::load().unwrap_or_else(|e| panic!("{e}"));
        let track = Track::new(&tuning).unwrap_or_else(|e| panic!("{e}"));
        Self {
            era: Era::Y1980,
            ride: Ride {
                s: track.wrap(START),
                speed: CRUISE,
                ..Ride::default()
            },
            time: 0.,
            course: Course::new(&track, models),
            car_model: models.add(&car::mesh(), true),
            stage: Stage::default(),
            track,
        }
    }
    pub fn track(&self) -> &Track {
        &self.track
    }
    pub fn era(&self) -> Era {
        self.era
    }
    /// 時代を替える。まだ形の無い時代([`ERAS`] の外)なら、替えずに `false` を返す。
    pub fn set_era(&mut self, era: Era) -> bool {
        let ready = ERAS.contains(&era);
        if ready {
            self.era = era;
        }
        ready
    }
    pub fn ride(&self) -> &Ride {
        &self.ride
    }
    /// 描く車の値を替える。
    pub fn set_ride(&mut self, ride: Ride) {
        self.ride = ride;
    }
    /// `dt` は秒。0〜0.25 の外と、数でない値は、収める。
    pub fn advance(&mut self, dt: f32) {
        let dt = if dt.is_finite() {
            dt.clamp(0., 0.25)
        } else {
            0.
        };
        self.time += dt;
        self.ride.s = self.track.wrap(self.ride.s + self.ride.speed * dt as f64);
    }
    pub fn picture(&mut self, aspect: f32) -> Picture<'_> {
        let camera = Camera::chase(&self.track, &self.ride, aspect);
        let car = self.ride.pose(&self.track);
        let focus = car.transform_point3(Vec3::NEG_Z * SHADE_AHEAD);
        self.stage.clear();
        self.course.place(self.era, &camera, focus, &mut self.stage);
        self.stage.place(self.car_model, car);
        Picture {
            camera,
            focus,
            time: self.time,
            stage: &self.stage,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn おかしな経過時間で時刻が壊れない() {
        let mut play = Play::new(&mut Models::default());
        for dt in [0.1, f32::NAN, f32::INFINITY, -3., 9.] {
            play.advance(dt);
        }
        assert!((play.time - 0.35).abs() < 1e-6);
    }

    #[test]
    fn 仮の走りは中心線の上を進み_1周して続く() {
        let mut play = Play::new(&mut Models::default());
        let lap = play.track().length();
        let start = play.ride().s;
        let frames = (lap / CRUISE * 60.).round() as usize;
        for _ in 0..frames {
            play.advance(1. / 60.);
            assert!((0. ..lap).contains(&play.ride().s));
        }
        assert_eq!(play.ride().n, 0.);
        assert!((play.ride().s - start).abs() < 0.5);
    }

    #[test]
    fn 形のある時代へだけ替わる() {
        let mut play = Play::new(&mut Models::default());
        assert!(play.set_era(Era::Ancient));
        assert!(!play.set_era(Era::Medieval));
        assert_eq!(play.era(), Era::Ancient);
        play.picture(1.);
    }
}
