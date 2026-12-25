//! 操作を受け、走りの計算を進め、補間した車と道を描く。
mod drive;
mod embers;
mod input;
#[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
mod measure;
mod menu;
mod passenger;
mod photo;
mod wake;

use crate::{
    buddy::{doll::Doll, paper},
    scene::{
        Live, ModelId, Models, Picture, Stage, car,
        road::Course,
        skyway::{Rain, Skyway},
        traffic::Traffic,
    },
    start::Start,
    view::Camera,
};
use drive::Drive;
use glam::{Mat4, Vec3};
use rally::track::Era;

/// 影を集める中心を、車から前へずらす長さ(m)。
const SHADE_AHEAD: f32 = 22.;

#[derive(Clone, Copy, Debug)]
struct JukeboxState {
    active: bool,
    era: Era,
    beat_phase: f32,
    beat_index: u32,
    mouth: f32,
    viseme: u8,
    energy: f32,
    playing: bool,
}

impl Default for JukeboxState {
    fn default() -> Self {
        Self {
            active: false,
            era: Era::Y1980,
            beat_phase: 0.,
            beat_index: 0,
            mouth: 0.,
            viseme: 5,
            energy: 0.,
            playing: false,
        }
    }
}

pub struct Play {
    drive: Drive,
    course: Course,
    street: crate::scene::night::Street,
    skyway: Skyway,
    rain: Rain,
    detailed: bool,
    dom_menu: bool,
    jukebox: JukeboxState,
    jukebox_dt: f32,
    rider: Option<passenger::Rider>,
    basalt: Option<crate::scene::basalt::Field>,
    props: Vec<crate::scene::basalt::Prop>,
    photo: photo::Photo,
    cars: [ModelId; 2],
    doll: Doll,
    paper: ModelId,
    embers: embers::Embers,
    wake: wake::Wake,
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
            skyway: Skyway::new(drive.race.track(), models),
            rain: Rain::new(models),
            detailed: false,
            dom_menu: false,
            jukebox: JukeboxState::default(),
            jukebox_dt: 0.,
            rider: None,
            basalt: None,
            props: Vec::new(),
            photo: photo::Photo::default(),
            cars: [false, true].map(|open| models.add(&car::passenger(open), true)),
            doll: Doll::new(models),
            paper: paper::sheet(models),
            embers: embers::Embers::new(drive.race.track(), models),
            wake: wake::Wake::new(models),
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
        if self.jukebox.active {
            let step = if dt.is_finite() {
                dt.clamp(0., 0.25)
            } else {
                0.
            };
            self.drive.elapsed += step;
            self.drive.show.clock += f64::from(step);
            self.drive.show.sheets.tick(step);
            self.jukebox_dt = step;
            return;
        }
        if self.drive.start.visual.photo.is_none() {
            self.drive.advance(dt);
        } else {
            self.photo.advance(dt);
        }
    }
    pub fn jukebox_active(&self) -> bool {
        self.jukebox.active
    }
    #[allow(clippy::too_many_arguments)]
    pub fn set_jukebox(
        &mut self,
        active: bool,
        era: &str,
        beat_phase: f32,
        beat_index: u32,
        mouth: f32,
        viseme: u8,
        energy: f32,
        playing: bool,
    ) {
        let mapped = match era {
            "ancient" | "medieval" => Era::Ancient,
            "nearfut" => Era::NearFuture,
            "modern" | "earlymodern" => Era::Modern,
            "farfut" => Era::FarFuture,
            _ => Era::Y1980,
        };
        let was_active = self.jukebox.active;
        self.jukebox = JukeboxState {
            active,
            era: mapped,
            beat_phase: if beat_phase.is_finite() {
                beat_phase.rem_euclid(1.)
            } else {
                0.
            },
            beat_index,
            mouth: if mouth.is_finite() {
                mouth.clamp(0., 1.)
            } else {
                0.
            },
            viseme: viseme.min(19),
            energy: if energy.is_finite() {
                energy.clamp(0., 1.)
            } else {
                0.
            },
            playing,
        };
        if active && !was_active {
            self.drive.blur();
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
        self.skyway = Skyway::new(self.drive.race.track(), &mut models);
        self.rain = Rain::new(&mut models);
        if self.basalt.is_some() {
            self.basalt = Some(crate::scene::basalt::Field::new(self.drive.race.track()));
        }
        self.cars = [false, true].map(|open| models.add(&car::passenger(open), true));
        self.doll = Doll::new(&mut models);
        self.paper = paper::sheet(&mut models);
        self.embers = embers::Embers::new(self.drive.race.track(), &mut models);
        self.wake = wake::Wake::new(&mut models);
        self.traffic = Traffic::new(&mut models);
        Ok(Some(models))
    }

    pub fn picture(&mut self, aspect: f32) -> Picture<'_> {
        if self.jukebox.active {
            return self.jukebox_picture(aspect);
        }
        let overlay_menu = self.dom_menu && self.menu_state() != 0;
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
        let warp = self.drive.transition();
        let camera = if let Some(w) = warp {
            // The car stays on the cylinder's floor. Steering banks the cylinder around it.
            let angle = if w.gentle { 0. } else { w.angle.sin() * 0.24 };
            let at = |v| car.transform_point3(v);
            Camera::new(
                at(Vec3::new(angle, 1.65, 5.75)),
                at(Vec3::new(0., 0.88, -3.)),
                car.y_axis.truncate(),
                68.,
                aspect,
            )
        } else {
            self.photo.camera(car, aspect, camera)
        };
        self.props.clear();
        if warp.is_none()
            && self.drive.race.era() == Era::Ancient
            && let Some(field) = &self.basalt
        {
            field.visible(
                &camera,
                self.drive.elapsed,
                self.drive.start.visual.light,
                &mut self.props,
            );
        }
        if let Some(rider) = &mut self.rider {
            rider.apply(&self.drive, car);
        }
        // 自車は同じ一台。街路と照明だけを時代に合わせる。
        let night = self.detailed.then(|| {
            let mut frame = self.street.frame(
                track,
                ride.s,
                car,
                self.drive.race.car(),
                show.window(),
                self.drive.race.era(),
            );
            frame.props = &self.props;
            frame.volcanic = self.basalt.is_some() && frame.era == Era::Ancient && warp.is_none();
            if frame.era == Era::NearFuture {
                frame.lights = &self.skyway.lights;
            }
            let fleet = self.drive.race.fleet();
            frame.rainbow = f32::from(fleet.is_some_and(|f| f.train.overdrive));
            if warp.is_some() {
                frame.warp = true;
                frame.street = None;
                frame.lights = &[];
                frame.straight = false;
                frame.mirror_weight = 0.;
            }
            frame
        });
        let focus = car.transform_point3(Vec3::NEG_Z * SHADE_AHEAD);
        self.stage.clear();
        if warp.is_none() {
            self.course
                .place(self.drive.race.era(), &camera, focus, &mut self.stage);
            if self.drive.race.era() == Era::NearFuture {
                self.skyway.place(&mut self.stage);
                let ahead = -car.z_axis.truncate();
                let start = &self.drive.start;
                let drops = match (start.visual.light, start.gentle) {
                    (true, _) => 160,
                    (_, true) => 220,
                    _ => 520,
                };
                let (eye, time) = (camera.eye, self.drive.elapsed);
                self.rain.place(eye, ahead, time, drops, &mut self.stage);
            }
        }
        let model = self.cars[usize::from(show.window())];
        if let Some(frame) = &night {
            if let Some(street) = frame.street {
                street.place(&mut self.stage);
            }
            self.stage.kind = 1.;
            if self.rider.is_none() {
                self.doll.rider(&mut self.stage, car, show.pose);
            }
            self.stage.kind = 0.;
        } else {
            self.stage.place(model, car);
            self.doll.place(&mut self.stage, car, show.pose);
        }
        show.sheets.place(&mut self.stage, self.paper, car);
        let live = self.drive.on_air().then(|| {
            self.inset.clear();
            let mut camera = self.rider.as_ref().map_or_else(
                || Doll::live_camera(show.pose),
                |r| r.live_camera(show.pose),
            );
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
        let anchors = if warp.is_some() {
            [None; 4]
        } else {
            self.traffic.place(
                &self.drive.race,
                &camera,
                self.drive.elapsed,
                self.drive.start.gentle,
                &mut self.stage,
            )
        };
        if warp.is_none() && self.drive.race.era() == Era::Ancient && !self.drive.start.gentle {
            self.embers
                .place(&camera, self.drive.elapsed, &mut self.stage);
        }
        let mut hud = self.drive.hud();
        hud.overlay_menu = overlay_menu;
        if self.drive.state() == "running" && self.drive.start.visual.photo.is_none() {
            self.wake.place(
                &mut self.stage,
                car,
                hud.mph,
                self.drive.elapsed,
                hud.gentle,
            );
        }
        hud.traffic.project(&camera, aspect, anchors);
        Picture {
            night,
            warp,
            rider: self.rider.as_ref().map(|r| &r.animation),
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

    fn jukebox_picture(&mut self, aspect: f32) -> Picture<'_> {
        let jb = self.jukebox;
        let gentle = self.drive.start.gentle;
        let track = self.drive.race.track();
        let s = match jb.era {
            Era::Y1980 => 900.0,
            Era::Modern => 80.0,
            _ => 400.0,
        };
        let ride = crate::scene::car::Ride {
            s,
            ..Default::default()
        };
        let car = ride.pose(track);
        let beat_angle = jb.beat_phase * std::f32::consts::TAU;
        let half_angle = ((jb.beat_index % 2) as f32 + jb.beat_phase) * std::f32::consts::PI;
        let active_motion = if jb.playing && !gentle {
            0.5 + 0.5 * jb.energy
        } else {
            0.
        };
        let sway_x = half_angle.sin() * 0.08 * active_motion;
        let sway_y = beat_angle.sin().abs() * 0.03 * active_motion;
        let beat_zoom = beat_angle.sin().abs() * 1.4 * active_motion;
        let eye = car.transform_point3(Vec3::new(2.15 + sway_x, 1.42 + sway_y, -2.35));
        let aim = car.transform_point3(Vec3::new(1.22, 1.05, 0.08));
        let up = car.transform_vector3(Vec3::Y).normalize();
        let camera = Camera::new(eye, aim, up, 40. - beat_zoom, aspect);
        let pose = crate::buddy::Pose {
            lean: 1.0,
            links: 4,
            beat: jb.beat_phase,
            beat_index: jb.beat_index,
            dance: if jb.playing { 1.0 } else { 0.25 },
            energy: jb.energy,
            turn: 0.,
            mouth: jb.mouth,
            viseme: jb.viseme,
            startled: false,
            blink: (self.drive.show.clock + 0.4) % 3.7 < 0.10,
            ancient: jb.era == Era::Ancient,
            compact: false,
        };
        self.props.clear();
        if jb.era == Era::Ancient
            && let Some(field) = &self.basalt
        {
            field.visible(
                &camera,
                self.drive.elapsed,
                self.drive.start.visual.light,
                &mut self.props,
            );
        }
        if let Some(rider) = &mut self.rider {
            rider.apply_jukebox(self.jukebox_dt, pose, self.drive.elapsed);
        }
        let night = self.detailed.then(|| {
            let mut frame = self
                .street
                .frame(track, s, car, self.drive.race.car(), true, jb.era);
            frame.props = &self.props;
            frame.volcanic = self.basalt.is_some() && jb.era == Era::Ancient;
            if jb.era == Era::NearFuture {
                frame.lights = &self.skyway.lights;
            }
            frame.rainbow = if jb.playing && !gentle {
                0.55 * jb.energy
            } else {
                0.
            };
            frame
        });
        let focus = car.transform_point3(Vec3::NEG_Z * 4.);
        self.stage.clear();
        self.course.place(jb.era, &camera, focus, &mut self.stage);
        if jb.era == Era::NearFuture {
            self.skyway.place(&mut self.stage);
            let ahead = -car.z_axis.truncate();
            let drops = if self.drive.start.visual.light {
                160
            } else if gentle {
                220
            } else {
                520
            };
            self.rain.place(
                camera.eye,
                ahead,
                self.drive.elapsed,
                drops,
                &mut self.stage,
            );
        }
        if let Some(frame) = &night {
            if let Some(street) = frame.street {
                street.place(&mut self.stage);
            }
            self.stage.kind = 1.;
            if self.rider.is_none() {
                self.doll.rider(&mut self.stage, car, pose);
            }
            self.stage.kind = 0.;
        } else {
            self.stage.place(self.cars[1], car);
            self.doll.place(&mut self.stage, car, pose);
        }
        let mut hud = self.drive.hud();
        hud.overlay_menu = true;
        Picture {
            night,
            warp: None,
            rider: self.rider.as_ref().map(|r| &r.animation),
            photo: false,
            live: None,
            hud,
            camera,
            focus,
            time: self.drive.elapsed,
            flash: 0.,
            stage: &self.stage,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn 全部の時代でカウント後の車を描ける() {
        for era in crate::start::ERAS {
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
