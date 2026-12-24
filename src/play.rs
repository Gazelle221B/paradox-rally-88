//! 操作を受け、走りの計算を進め、補間した車と道を描く。
mod drive;
mod input;
#[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
mod measure;
mod photo;

use crate::{
    buddy::{doll::Doll, paper},
    scene::{Live, ModelId, Models, Picture, Stage, car, road::Course, traffic::Traffic},
    start::Start,
    view::Camera,
};
use drive::Drive;
use glam::{Mat4, Vec3};

/// 影を集める中心を、車から前へずらす長さ(m)。
const SHADE_AHEAD: f32 = 22.;

pub struct Play {
    drive: Drive,
    course: Course,
    street: crate::scene::night::Street,
    detailed: bool,
    photo: photo::Photo,
    cars: [ModelId; 2],
    doll: Doll,
    paper: ModelId,
    inset: Stage,
    stage: Stage,
    traffic: Traffic,
}

impl Play {
    pub fn new(models: &mut Models, start: Start) -> Result<Self, String> {
        Self::with_book(models, start, rally::save::Book::default())
    }

    pub fn with_book(
        models: &mut Models,
        mut start: Start,
        book: rally::save::Book,
    ) -> Result<Self, String> {
        start.restore(&book);
        let mut drive = Drive::new(start)?;
        drive.book = book;
        Ok(Self {
            course: Course::new(drive.race.track(), models),
            street: crate::scene::night::Street::new(drive.race.track(), models),
            detailed: false,
            photo: photo::Photo::default(),
            cars: [false, true].map(|open| models.add(&car::passenger(open), true)),
            doll: Doll::new(models),
            paper: paper::sheet(models),
            inset: Stage::default(),
            stage: Stage::default(),
            traffic: Traffic::new(models),
            drive,
        })
    }

    pub fn key(&mut self, code: &str, down: bool) -> bool {
        if self.visual().photo.is_some() {
            return self
                .photo
                .key(&mut self.drive.start.visual.view, code, down);
        }
        self.drive.key(code, down)
    }

    pub fn pad(&mut self, axes: &[f32], buttons: &[f32]) {
        self.drive.input.pad(axes, buttons);
    }

    pub fn begin(&mut self) {
        if self.visual().photo.is_none() {
            self.drive.begin();
        }
    }
    pub fn orbit(&mut self, yaw: f32, elevation: f32, zoom: f32) {
        if self.visual().photo.is_some() {
            self.photo.orbit(yaw, elevation, zoom);
        }
    }

    pub fn blur(&mut self) {
        self.photo.release();
        self.drive.blur();
    }

    pub fn advance(&mut self, dt: f32) {
        if self.drive.start.visual.photo.is_none() {
            self.drive.advance(dt);
        } else {
            self.photo.advance(dt);
        }
    }
    pub fn enable_night(&mut self) {
        self.detailed = true;
    }
    pub fn visual(&self) -> crate::start::Visual {
        self.drive.start.visual
    }

    pub fn running(&self) -> bool {
        self.drive.state() == "running"
    }

    pub fn paused(&self) -> bool {
        self.drive.paused
    }

    pub fn wants_save(&self) -> bool {
        self.drive.book.pending()
    }

    pub fn saves(&mut self) -> Vec<(String, Vec<u8>)> {
        self.drive.book.saves()
    }

    pub fn take_first_finish(&mut self) -> bool {
        std::mem::take(&mut self.drive.first_finish)
    }

    #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
    pub fn take_report(&mut self) -> Option<String> {
        self.drive.report.take()
    }

    #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
    pub fn has_report(&self) -> bool {
        self.drive.report.is_some()
    }

    pub fn observe(&self) -> serde_json::Value {
        let mut state = self.drive.observe();
        if self.visual().photo.is_some() {
            state["photoCamera"] = self.photo.state(self.visual().view);
        }
        state
    }

    #[cfg(any(feature = "dev", test))]
    pub fn table(&self) -> &rally::tuning::Table {
        &self.drive.start.table
    }

    /// 設定の差分を保存するのは、ファイルへ書き出す操作をしたときだけ。
    #[cfg(any(feature = "dev", test))]
    pub fn retune(&mut self, table: rally::tuning::Table) -> Result<Option<Models>, String> {
        if self.table() == &table {
            return Ok(None);
        }
        let redraw = self.drive.race.retune(table.tuning()?)?;
        self.drive.start.table = table;
        self.drive.start.adjusted = true;
        self.drive.practice = true;
        if !redraw {
            return Ok(None);
        }
        let mut models = Models::default();
        self.course = Course::new(self.drive.race.track(), &mut models);
        self.street = crate::scene::night::Street::new(self.drive.race.track(), &mut models);
        self.cars = [false, true].map(|open| models.add(&car::passenger(open), true));
        self.doll = Doll::new(&mut models);
        self.paper = paper::sheet(&mut models);
        self.traffic = Traffic::new(&mut models);
        Ok(Some(models))
    }

    pub fn picture(&mut self, aspect: f32) -> Picture<'_> {
        let track = self.drive.race.track();
        let mut ride = self.drive.ride();
        // 車体はドリフトでも横を向く。カメラは道を向いたままにする。
        let car = ride.pose(track);
        ride.psi = self.drive.race.car().psi;
        let show = &self.drive.show;
        let camera = Camera::passenger(
            track,
            &ride,
            aspect,
            self.drive.race.era(),
            show.pose.lean,
            self.drive.zoom(),
        );
        let camera =
            crate::view::portrait(car, aspect, self.drive.start.visual.view).unwrap_or(camera);
        let camera = self.photo.camera(car, aspect, camera);
        // 自車は同じ一台。街路と照明だけを時代に合わせる。
        let night = self.detailed.then(|| {
            self.street.frame(
                track,
                ride.s,
                car,
                self.drive.race.car(),
                show.window(),
                self.drive.race.era(),
            )
        });
        let focus = car.transform_point3(Vec3::NEG_Z * SHADE_AHEAD);
        self.stage.clear();
        self.course
            .place(self.drive.race.era(), &camera, focus, &mut self.stage);
        let model = self.cars[usize::from(show.window())];
        if let Some(frame) = &night {
            if let Some(street) = frame.street {
                street.place(&mut self.stage);
            }
            self.stage.kind = 1.;
            self.doll.rider(&mut self.stage, car, show.pose);
            self.stage.kind = 0.;
        } else {
            self.stage.place(model, car);
            self.doll.place(&mut self.stage, car, show.pose);
        }
        show.sheets.place(&mut self.stage, self.paper, car);
        let live = self.drive.on_air().then(|| {
            self.inset.clear();
            let mut camera = Doll::live_camera(show.pose);
            if self.detailed {
                // 車と相棒は本画面の姿勢を使う。車内のカメラだけを世界の座標へ移す。
                camera.eye = car.transform_point3(camera.eye);
                camera.view *= car.inverse();
            } else {
                self.inset.place(model, Mat4::IDENTITY);
                self.doll.place(&mut self.inset, Mat4::IDENTITY, show.pose);
            }
            Live {
                stage: &self.inset,
                camera,
                frame: (show.clock * 30.) as u64,
            }
        });
        let anchors = self.traffic.place(
            &self.drive.race,
            &camera,
            self.drive.elapsed,
            self.drive.start.gentle,
            &mut self.stage,
        );
        let mut hud = self.drive.hud();
        hud.traffic.project(&camera, aspect, anchors);
        Picture {
            night,
            photo: self.drive.start.visual.photo.is_some(),
            live,
            hud,
            camera,
            focus,
            time: self.drive.elapsed,
            flash: self.drive.flash.strength(self.drive.elapsed, hud.gentle),
            stage: &self.stage,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rally::track::Era;

    #[test]
    fn 走行中の調整は時計を巻き戻さず次の計算で効く() {
        let mut start = Start::load().unwrap();
        start.first88 = false;
        start.assist = rally::assist::Assist::Off;
        let mut play = Play::new(&mut Models::default(), start).unwrap();
        let mut table = play.table().clone();
        table
            .apply(r#"{"成功の出口の速度":50, "ゲージ・開始時":0, "加速":4}"#)
            .unwrap();
        assert!(play.retune(table.clone()).unwrap().is_none());
        assert_eq!(play.observe()["gauge"], 0.);
        assert!((play.observe()["mph"].as_f64().unwrap() - 50.).abs() < 1e-8);
        play.key("KeyW", true);
        for _ in 0..110 {
            play.advance(1. / 60.);
        }
        assert!(play.running());
        let speed = |p: &Play| p.drive.race.car().v;
        let before = speed(&play);
        play.advance(1. / 60.);
        let slow = speed(&play) - before;
        let current = play.observe();
        table.set("加速", 12.).unwrap();
        assert!(play.retune(table.clone()).unwrap().is_none());
        assert_eq!(play.observe(), current);
        let before = speed(&play);
        play.advance(1. / 60.);
        assert!(slow > 0. && speed(&play) - before > slow * 1.5);
        table.set("幅をつなぐ距離", 5.).unwrap();
        let car = play.observe();
        assert!(play.retune(table).unwrap().is_some());
        assert_eq!(play.observe(), car);
        assert!(play.picture(16. / 9.).camera.view.is_finite());
    }

    #[test]
    fn 既定に戻して再挑戦しても調整した起動として扱う() {
        let mut start = Start::load().unwrap();
        start.set("scene", "gate-40").unwrap();
        let mut play = Play::new(&mut Models::default(), start).unwrap();
        let default = play.table().clone();
        play.retune(default.clone()).unwrap();
        assert!(!play.drive.practice);
        let mut table = default.clone();
        table.set("周回", 1.).unwrap();
        play.retune(table).unwrap();
        play.begin();
        for _ in 0..800 {
            play.advance(1. / 60.);
        }
        assert_eq!(play.observe()["phase"], "finished");
        play.retune(default).unwrap();
        play.begin();
        assert!(play.drive.practice);
        assert_eq!(play.table().changes(), "{}");
    }

    #[test]
    fn live_keeps_the_same_view_in_car_space_without_drawing_a_second_car() {
        let mut start = Start::load().unwrap();
        start.set("first88", "off").unwrap();
        start.set("laps", "2").unwrap();
        start.pilot = Some(rally::pilot::Skill::Ideal);
        start.mute = true;
        start.seed = 88;
        let mut play = Play::new(&mut Models::default(), start).unwrap();
        play.begin();
        for _ in 0..3800 {
            play.advance(1. / 60.);
            if play.drive.on_air() && play.drive.show.pose.lean > 0.8 {
                break;
            }
        }
        assert!(play.drive.on_air());
        let mut items = Vec::new();
        let mut batches = Vec::new();
        let local = play.picture(16. / 9.).live.unwrap();
        local.stage.gather(&mut items, &mut batches);
        assert!(!items.is_empty());
        let reference = local.camera;
        play.enable_night();
        let p = play.picture(16. / 9.);
        let live = p.live.unwrap();
        let car = p.night.unwrap().car;
        live.stage.gather(&mut items, &mut batches);
        assert!(items.is_empty());
        assert!(
            live.camera
                .eye
                .distance(car.transform_point3(reference.eye))
                < 0.001
        );
        assert!((live.camera.view * car).abs_diff_eq(reference.view, 0.001));
        p.stage.gather(&mut items, &mut batches);
        assert!(items.iter().any(|i| i.props.y == 1.));
    }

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
