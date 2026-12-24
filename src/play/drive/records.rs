//! レースを終えたときにだけ記録を決める。ブラウザや窓へ書き出すのは外枠の役目。
use super::{Conductor, Drive, Phase};
use rally::{
    assist::Assist,
    save::{SYNC_MAX_MS, SYNC_MIN_MS, Settings},
};

impl Drive {
    pub(in crate::play) fn menu_finished_ready(&self) -> bool {
        self.finish_time >= 2.
    }

    pub(in crate::play) fn menu_stop(&mut self) {
        if self.race.phase() == Phase::Finished {
            // The finishing tick has already settled the race exactly once.
            self.start.first88 = false;
        } else {
            self.end_race();
        }
        self.audio.stop();
        self.input.blur();
        self.restart();
    }

    pub(super) fn end_race(&mut self) {
        let finished = self.race.phase() == Phase::Finished;
        let result = self.book.settle(
            self.race.track(),
            self.race.completed_runs(),
            finished.then(|| self.race.laps().total_millis()),
            self.practice,
            !self.start.recorded(),
        );
        self.first_finish |= result.first_finish;
        self.best = result.new_best;
        #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
        if let Some(measure) = self.measure.take() {
            self.report = Some(measure.finish(&self.race, self.practice));
        }
    }

    /// 音の機器、未書き出しの記録、キーの押しっぱなしを引き継ぐ。
    pub(super) fn restart(&mut self) {
        let audio = std::mem::replace(&mut self.audio, Conductor::new(true, false));
        let mut fresh = Self::with_audio(self.start.clone(), audio).expect("受け付けた開始条件");
        fresh.book = std::mem::take(&mut self.book);
        fresh.input = std::mem::take(&mut self.input);
        fresh.input.clear_triggers();
        fresh.first_finish = self.first_finish;
        #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
        {
            fresh.report = self.report.take();
        }
        *self = fresh;
    }

    pub(super) fn session_key(&mut self, code: &str, down: bool) -> bool {
        if self.paused && matches!(code, "KeyR" | "KeyQ") {
            if down {
                self.end_race();
                self.audio.stop();
                self.restart();
                if code == "KeyR" {
                    self.begin();
                }
            }
            return true;
        }
        if !(self.ready || self.paused)
            || !matches!(
                code,
                "KeyH" | "KeyL" | "KeyJ" | "KeyK" | "Digit0" | "Numpad0"
            )
        {
            return false;
        }
        if !down {
            return true;
        }
        if code == "KeyH" {
            if !self.ready || self.start.trial().fixed_ghosts {
                return true;
            }
            self.start.assist = match self.start.assist {
                Assist::Easy => Assist::Normal,
                Assist::Normal => Assist::Off,
                Assist::Off => Assist::Easy,
            };
            self.race.set_assist(self.start.assist, self.start.first88);
        } else if code == "KeyL" {
            self.start.gentle = !self.start.gentle;
        } else {
            let ms = self.start.audio_sync_ms;
            self.start.audio_sync_ms = match code {
                "KeyJ" => ms - 10,
                "KeyK" => ms + 10,
                _ => 0,
            }
            .clamp(SYNC_MIN_MS, SYNC_MAX_MS);
        }
        #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
        if self.ready && self.start.measure_m1 {
            self.measure = Some(super::super::measure::Measure::new(&self.start));
        }
        if self.start.recorded() {
            let previous = self.book.settings().unwrap_or_default();
            self.book.configure(Settings {
                assist: self.start.assist,
                gentle: self.start.gentle,
                audio_sync_ms: self.start.audio_sync_ms,
                first88: self.start.first88,
                ..previous
            });
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::start::Start;
    use rally::{
        pilot::{Pilot, Skill},
        save::Book,
        track::Era,
    };

    // 自動運転を起動すると保存が無効になる。ここではパッドの値だけ作って、
    // 通常の入力から全周を走らせる。実際の利用者の保存先には触れない。
    fn drive_until(d: &mut Drive, stop: impl Fn(&Drive) -> bool) {
        let mut pilot = Pilot::new(Skill::Ideal, 88);
        d.begin();
        for _ in 0..50_000 {
            if stop(d) {
                return;
            }
            if d.race.phase() == Phase::Running {
                let c = pilot.controls(&d.race);
                let dz = d.race.tuning().pad_deadzone;
                let axis = if c.steer == 0. {
                    0.
                } else {
                    -c.steer.signum() * (dz + (1. - dz) * c.steer.abs())
                };
                let mut buttons = [0.; 10];
                buttons[7] = c.throttle as f32;
                buttons[6] = c.brake as f32;
                buttons[0] = f32::from(c.drift);
                buttons[2] = f32::from(c.nitro);
                d.input.pad(&[axis as f32], &buttons);
            }
            d.advance(1. / 60.);
            if d.race.phase() != Phase::Finished {
                assert!(!d.book.pending(), "レースの途中に記録を書かない");
            }
        }
        panic!("目的の場面に着かない {:?}", d.observe());
    }

    fn load(d: &mut Drive) -> Book {
        let mut book = Book::default();
        for (key, bytes) in d.book.saves() {
            book.restore(d.race.track(), &key, &bytes).unwrap();
        }
        book
    }

    #[test]
    fn sync_is_limited_persistent_and_only_changes_at_rest() {
        let mut d = Drive::new(Start::load().unwrap()).unwrap();
        assert!(d.key("KeyK", true));
        assert!(d.key("KeyK", false));
        assert!(d.ready);
        assert_eq!(d.hud().audio_sync_ms, 10);
        for _ in 0..30 {
            d.key("KeyK", true);
        }
        let mut start = Start::load().unwrap();
        start.restore(&load(&mut d));
        assert_eq!(start.audio_sync_ms, 200);
        d.begin();
        assert!(!d.key("KeyJ", true));
        assert!(!d.key("Digit0", true));
        assert_eq!(d.hud().audio_sync_ms, 200);
        d.pause();
        for _ in 0..40 {
            d.key("KeyJ", true);
        }
        assert!(d.paused);
        assert_eq!(d.hud().audio_sync_ms, -100);
        assert_eq!(load(&mut d).settings().unwrap().audio_sync_ms, -100);
        d.key("KeyQ", true);
        assert_eq!(d.hud().audio_sync_ms, -100);
        d.key("Digit0", true);
        assert_eq!(d.hud().audio_sync_ms, 0);
        assert_eq!(load(&mut d).settings().unwrap().audio_sync_ms, 0);
    }

    #[test]
    fn normal_finish_round_trip_and_immediate_retry() {
        let mut d = Drive::new(Start::load().unwrap()).unwrap();
        assert!(d.key("KeyL", true));
        let mut read_back = load(&mut d);
        assert!(read_back.settings().unwrap().gentle);
        drive_until(&mut d, |d| d.race.phase() == Phase::Finished);
        assert_eq!(d.race.completed_runs().len(), 5);
        assert!(d.first_finish && d.best);
        let total = d.race.laps().total_millis();
        let order: Vec<_> = d.race.completed_runs().iter().map(|r| r.era).collect();
        for _ in 0..130 {
            d.advance(1. / 60.);
        }
        d.key("Enter", true);
        assert_eq!(d.state(), "countdown");
        assert!(!d.start.first88 && d.first_finish);
        for (key, bytes) in d.book.saves() {
            read_back.restore(d.race.track(), &key, &bytes).unwrap();
        }
        assert_eq!(read_back.total(&order), Some(total));
        assert!(read_back.best(Era::Y1980).is_some());
        assert!(read_back.completed());
        let mut next = Start::load().unwrap();
        next.restore(&read_back);
        assert!(!next.first88 && next.gentle);
    }

    #[test]
    fn a_retry_in_another_era_keeps_only_completed_laps() {
        let mut d = Drive::new(Start::load().unwrap()).unwrap();
        drive_until(&mut d, |d| {
            d.race.era() == Era::Ancient && d.race.phase() == Phase::Running
        });
        let first = d.race.completed_runs()[0].time;
        d.pause();
        d.input.pad(&[], &[0., 0., 0., 1.]);
        d.advance(1. / 60.);
        assert_eq!(d.state(), "countdown");
        assert_eq!(d.race.era(), Era::Y1980);
        assert_eq!(d.race.laps().number(), 1);
        assert!(!d.input.take(0.15).reset);
        let saved = load(&mut d);
        assert_eq!(saved.best(Era::Y1980), Some(first));
        assert_eq!(saved.best(Era::Ancient), None);
        assert_eq!(saved.total(&[Era::Y1980]), None);
        assert!(!saved.completed());
    }

    #[test]
    fn measure_captures_the_light_setting_at_the_start() {
        let mut start = Start::load().unwrap();
        start.set("measure", "m1").unwrap();
        let mut d = Drive::new(start).unwrap();
        d.key("KeyL", true);
        d.begin();
        d.pause();
        d.key("KeyQ", true);
        let report: serde_json::Value = serde_json::from_str(d.report.as_ref().unwrap()).unwrap();
        assert_eq!(report["settings"]["gentle"], true);
    }

    #[test]
    fn abandon_before_the_first_gate_and_keep_only_changes_to_settings() {
        let mut d = Drive::new(Start::load().unwrap()).unwrap();
        d.key("KeyH", true);
        d.begin();
        d.pause();
        d.key("KeyQ", true);
        assert_eq!(d.state(), "ready");
        let saved = load(&mut d);
        assert_eq!(saved.settings().unwrap().assist, Assist::Normal);
        assert_eq!(saved.best(Era::Y1980), None);
        assert!(!saved.completed());
    }
}
