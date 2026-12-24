//! 操作を受け、走りの計算を進め、補間した車と道を描く。
mod drive;
mod input;

use crate::{
    scene::{ModelId, Models, Picture, Stage, car, road::Course},
    start::Start,
    view::Camera,
};
use drive::Drive;
use glam::Vec3;

/// 影を集める中心を、車から前へずらす長さ(m)。
const SHADE_AHEAD: f32 = 22.;

pub struct Play {
    drive: Drive,
    course: Course,
    car_model: ModelId,
    stage: Stage,
}

impl Play {
    pub fn new(models: &mut Models, start: Start) -> Result<Self, String> {
        let drive = Drive::new(start)?;
        Ok(Self {
            course: Course::new(drive.race.track(), models),
            car_model: models.add(&car::mesh(), true),
            stage: Stage::default(),
            drive,
        })
    }

    pub fn key(&mut self, code: &str, down: bool) -> bool {
        self.drive.key(code, down)
    }

    pub fn pad(&mut self, axes: &[f32], buttons: &[f32]) {
        self.drive.input.pad(axes, buttons);
    }

    pub fn begin(&mut self) {
        self.drive.begin();
    }

    pub fn blur(&mut self) {
        self.drive.blur();
    }

    pub fn advance(&mut self, dt: f32) {
        self.drive.advance(dt);
    }

    pub fn running(&self) -> bool {
        self.drive.state() == "running"
    }

    pub fn paused(&self) -> bool {
        self.drive.paused
    }

    pub fn observe(&self) -> serde_json::Value {
        self.drive.observe()
    }

    pub fn picture(&mut self, aspect: f32) -> Picture<'_> {
        let track = self.drive.race.track();
        let mut ride = self.drive.ride();
        // 車体はドリフトでも横を向く。カメラは道を向いたままにする。
        let car = ride.pose(track);
        ride.psi = self.drive.race.car().psi;
        let camera = Camera::chase(track, &ride, aspect);
        let focus = car.transform_point3(Vec3::NEG_Z * SHADE_AHEAD);
        self.stage.clear();
        self.course
            .place(self.drive.race.era(), &camera, focus, &mut self.stage);
        self.stage.place(self.car_model, car);
        Picture {
            hud: self.drive.hud(),
            camera,
            focus,
            time: self.drive.elapsed,
            stage: &self.stage,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rally::track::Era;

    #[test]
    fn 両時代でカウント後の車を描ける() {
        for era in [Era::Y1980, Era::Ancient] {
            let mut start = Start::load().unwrap();
            start.era = era;
            let mut p = Play::new(&mut Models::default(), start).unwrap();
            assert_eq!(p.observe()["phase"], "ready");
            assert!(p.picture(16. / 9.).camera.view.is_finite());
            p.begin();
            for _ in 0..110 {
                p.advance(1. / 60.);
            }
            assert!(p.running());
            assert_eq!(p.observe()["era"], era.id());
            assert!(p.observe()["dist"].as_f64().unwrap() > 0.);
            assert!(p.picture(4. / 3.).camera.view.is_finite());
        }
    }
}
