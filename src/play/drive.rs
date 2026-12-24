//! 描く速さと走る速さを切り離す。機器や画面の時刻は rally に渡さない。
use super::input::Input;
use crate::buddy::Show;
use crate::conductor::{COUNT_SECONDS, Conductor};
use crate::{scene::car::Ride, start::Start};
use rally::{Phase, Race, car::Car, lap::shown_mph, tuning::MPH};
use serde_json::{Value, json};
#[cfg(test)]
mod endurance;
mod instruments;
#[cfg(test)]
mod passenger;
mod records;

pub(super) struct Drive {
    pub(super) book: rally::save::Book,
    pub(super) first_finish: bool,
    best: bool,
    #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
    measure: Option<super::measure::Measure>,
    #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
    pub(super) report: Option<String>,
    audio: Conductor,
    pub(super) show: Show,
    throttle: f64,
    pub race: Race,
    pub input: Input,
    pub ready: bool,
    pub paused: bool,
    pub count: u16,
    pub practice: bool,
    pub elapsed: f32,
    pub(super) flash: crate::scene::flash::Flash,
    pub(super) start: Start,
    #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
    pilot: Option<rally::pilot::Pilot>,
    previous: Car,
    sub_tick: f64,
    tunnel: u16,
    nitro: f32,
    warped: u32,
    comparison: Option<crate::hud::Comparison>,
    finish_time: f32,
    resuming: bool,
}

impl Drive {
    pub fn new(start: Start) -> Result<Self, String> {
        let audio = Conductor::new(start.mute || cfg!(test), start.measure_click);
        Self::with_audio(start, audio)
    }

    fn with_audio(start: Start, mut audio: Conductor) -> Result<Self, String> {
        let race = start.race()?;
        audio.setlist(start.seed, &race);
        Ok(Self {
            book: rally::save::Book::default(),
            first_finish: false,
            best: false,
            #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
            measure: start
                .measure_m1
                .then(|| super::measure::Measure::new(&start)),
            #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
            report: None,
            audio,
            show: Show::default(),
            throttle: 0.,
            previous: *race.car(),
            input: Input::default(),
            count: 0,
            sub_tick: 0.,
            elapsed: 0.,
            flash: Default::default(),
            tunnel: 0,
            nitro: 0.,
            warped: 0,
            comparison: None,
            finish_time: 0.,
            resuming: false,
            ready: true,
            paused: false,
            practice: start.adjusted,
            #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
            pilot: start.driver(),
            race,
            start,
        })
    }

    /// キー、クリック、またはパッドの Start。リトライでも調整値を引き継ぐ。
    pub fn begin(&mut self) {
        if self.race.phase() == Phase::Finished {
            self.start.first88 = false;
            self.restart();
        }
        if self.ready || self.paused {
            self.input.clear_triggers();
            self.resuming = self.paused;
            self.audio.begin(self.paused);
            self.ready = false;
            self.paused = false;
            self.count = (COUNT_SECONDS * self.race.tuning().hz).ceil() as u16;
            self.sub_tick = 0.;
        }
    }

    pub fn key(&mut self, code: &str, down: bool) -> bool {
        if self.session_key(code, down) {
            return true;
        }
        if code == "Enter" || code == "NumpadEnter" {
            if down {
                self.begin();
            }
            return true;
        }
        let used = self.input.key(code, down);
        if down && used && code != "Escape" && (self.ready || self.paused) {
            self.begin();
        }
        used
    }

    pub fn blur(&mut self) {
        self.input.blur();
        self.pause();
    }

    /// 手で止めるときは、保持中のボタンを離した扱いにしない。
    fn pause(&mut self) {
        self.input.clear_triggers();
        if !self.ready && self.race.phase() != Phase::Finished {
            self.paused = true;
            self.audio.pause();
        }
    }

    pub fn state(&self) -> &'static str {
        if self.ready {
            return "ready";
        }
        if self.paused {
            return "paused";
        }
        if self.count > 0 {
            return "countdown";
        }
        match self.race.phase() {
            Phase::Countdown => "countdown",
            Phase::Running => "running",
            Phase::Blackout => "blackout",
            Phase::Tunnel => "tunnel",
            Phase::Finished => "finished",
        }
    }

    pub fn advance(&mut self, dt: f32) {
        if self.paused && self.input.pad_retry() {
            self.session_key("KeyR", true);
        }
        if self.input.take_pause() {
            if self.ready || self.paused || self.race.phase() == Phase::Finished {
                self.begin();
            } else {
                self.pause();
            }
        }
        let dt = if dt.is_finite() {
            dt.clamp(0., 0.25)
        } else {
            0.
        };
        self.audio.update(
            dt,
            self.count > 0,
            &self.race,
            self.tunnel,
            self.start.audio_sync_ms,
        );
        if self.paused || self.ready {
            self.input.clear_triggers();
            return;
        }
        if self.race.phase() == Phase::Finished {
            self.finish_time += dt;
            if self.finish_time >= 2. {
                self.audio.stop();
            }
            return;
        }
        self.elapsed += dt;
        if self.count > 0
            && !self.start.mute
            && let Some(left) = self.audio.count_left()
        {
            // 音のカウントが終わるまでは、押し続けている入力だけを残す。
            self.input.take(self.race.tuning().pad_deadzone);
            self.count = (left.min(COUNT_SECONDS) * self.race.tuning().hz).ceil() as u16;
            if self.count == 0 && self.race.phase() == Phase::Countdown {
                self.race.release();
            }
            self.sub_tick = 0.;
            return;
        }
        // Audio cues select a display frame independently of fixed physics ticks.
        if self.race.phase() == Phase::Tunnel && self.audio.tunnel_left() == Some(0.) {
            self.leave_tunnel();
            self.sub_tick = 0.;
        }
        self.sub_tick += dt as f64 * self.race.tuning().hz;
        let steps = self.sub_tick.floor() as u32;
        self.sub_tick -= f64::from(steps);
        let limit = u32::from(self.race.tuning().max_steps);
        if steps > limit {
            self.practice = true;
        }
        for _ in 0..steps.min(limit) {
            self.tick();
            if self.race.phase() == Phase::Finished {
                break;
            }
        }
        if self.count == 0 {
            let paper = self.show.advance(dt, self.audio.passenger(), &self.race);
            self.audio.movement(self.show.pose.lean, paper);
        }
        self.audio.engine(&self.race, self.throttle);
    }

    fn tick(&mut self) {
        let controls = self.input.take(self.race.tuning().pad_deadzone);
        if self.count > 0 {
            self.count -= 1;
            if self.count == 0 && self.race.phase() == Phase::Countdown {
                self.race.release();
            }
            return;
        }

        self.previous = *self.race.car();
        let before = self.race.phase();
        let era = self.race.era();
        #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
        let controls = self
            .start
            .scene_input(&self.race)
            .or_else(|| self.pilot.as_mut().map(|p| p.controls(&self.race)))
            .unwrap_or(controls);
        self.race.step(controls);
        self.show.events(&self.race);
        self.flash.events(self.elapsed, self.race.events());
        #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
        if let Some(measure) = &mut self.measure {
            measure.step(&self.race);
        }

        self.throttle = controls.throttle;
        self.audio.events(&self.race, controls.horn);
        if before == Phase::Running
            && matches!(self.race.phase(), Phase::Tunnel | Phase::Finished)
            && let Some(p) = self.race.last_passage()
        {
            self.comparison = Some(crate::hud::Comparison::lap(
                era,
                p.millis(),
                self.book.best(era),
            ));
            if p.success {
                self.warped |= 1 << (p.lap - 1);
            }
        }
        // Settle only after capturing the old record for the last comparison.
        if self.race.phase() == Phase::Finished && before != Phase::Finished {
            self.end_race();
        }
        if before == Phase::Tunnel {
            self.tunnel = self.tunnel.saturating_add(1);
            if self.tunnel_left() == 0 {
                self.leave_tunnel();
            }
        }
        // ワープや復帰の前後で、道を巻き戻すような補間をしない。
        if before != self.race.phase() {
            self.previous = *self.race.car();
        }
        let target = if self.race.car().nitro_left > 0 {
            1.
        } else {
            0.
        };
        self.nitro += (target - self.nitro) * 0.15;
    }

    fn leave_tunnel(&mut self) {
        let success = self.race.last_passage().is_some_and(|p| p.success);
        self.audio.road_exit(self.race.laps().number(), success);
        self.race.release();
        self.previous = *self.race.car();
        self.tunnel = 0;
    }

    /// Initial launch and warp, excluding paused and resumed countdowns.
    pub(super) fn warp_info(&self) -> (f32, f32, bool) {
        if self.ready || self.paused || self.resuming && self.count > 0 {
            return (0., 0., false);
        }
        let hz = self.race.tuning().hz as f32;
        if self.count > 0 && self.race.phase() == Phase::Countdown {
            let left = f32::from(self.count) / hz;
            return ((COUNT_SECONDS as f32 - left).max(0.), left, true);
        }
        if self.race.phase() == Phase::Tunnel {
            return (
                f32::from(self.tunnel) / hz,
                f32::from(self.tunnel_left()) / hz,
                true,
            );
        }
        (0., 0., false)
    }

    pub(super) fn transition(&self) -> Option<crate::gpu::tunnel::Warp> {
        let (mut seconds, mut remaining, active) = self.warp_info();
        let launch = self.race.phase() == Phase::Countdown;
        if !active {
            match self.race.phase() {
                Phase::Finished if self.finish_time < 2. => {
                    seconds = self.finish_time;
                    remaining = 2. - seconds;
                }
                // Keep the same view underneath the pause overlay.
                Phase::Tunnel => {
                    let hz = self.race.tuning().hz as f32;
                    seconds = f32::from(self.tunnel) / hz;
                    remaining = f32::from(self.tunnel_left()) / hz;
                }
                _ => return None,
            }
        }
        Some(crate::gpu::tunnel::Warp {
            seconds,
            remaining,
            launch,
            angle: self.race.tunnel_angle() as f32,
            beat: self.show.pose.beat,
            tone: crate::start::ERAS
                .iter()
                .position(|&e| e == self.race.era())
                .unwrap_or(0) as u8,
            success: launch || self.race.last_passage().is_some_and(|p| p.success),
            gentle: self.start.gentle,
        })
    }

    pub(super) fn on_air(&self) -> bool {
        self.show.live && self.state() == "running"
    }

    pub(super) fn zoom(&self) -> f32 {
        if self.start.gentle {
            0.
        } else {
            self.show.zoom()
        }
    }

    pub fn ride(&self) -> Ride {
        let (a, b) = (&self.previous, self.race.car());
        // カウント中だけ、ゲートの手前から進んでくる。計測はゲートの上から始まる。
        if self.race.phase() == Phase::Countdown && b.dist == 0. {
            let remaining = if self.ready {
                COUNT_SECONDS
            } else {
                (f64::from(self.count) - self.sub_tick).max(0.) / self.race.tuning().hz
            };
            return Ride {
                s: -b.v * remaining,
                speed: b.v,
                ..Ride::default()
            };
        }
        let mix = |x: f64, y: f64| x + self.sub_tick * (y - x);
        Ride {
            s: self.race.track().wrap(mix(a.dist, b.dist)),
            n: mix(a.n, b.n),
            psi: mix(a.psi + a.slip, b.psi + b.slip),
            speed: mix(a.v, b.v),
            nitro: self.nitro,
        }
    }

    pub fn observe(&self) -> Value {
        let c = self.race.car();
        #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
        let pilot = self.pilot.is_some();
        #[cfg(all(target_arch = "wasm32", not(feature = "dev")))]
        let pilot = false;
        let laps = self.race.laps();
        let road = self.race.track().road(self.race.era(), c.s);
        let mut result = json!({
            "phase": self.state(), "lap": laps.number(),
            "countTicks": self.count,
            "pilot": pilot, "assist": match self.race.assist() {
                rally::assist::Assist::Easy => "easy",
                rally::assist::Assist::Normal => "normal",
                rally::assist::Assist::Off => "off",
            },
            "first88": self.start.first88 && self.race.assist() == rally::assist::Assist::Easy && laps.number() == 1,
            "warped": self.warped, "tunnelTurn": self.race.tunnel_angle(),
            "length": self.race.track().length(),
            "result": self.finish_time >= 2., "clockMillis": self.hud().total_millis,
            "laps": self.race.tuning().laps, "era": self.race.era().id(),
            "ticks": laps.ticks(), "millis": laps.total_millis(),
            "dist": c.dist, "progress": c.progress, "n": c.n, "psi": c.psi,
            "steer": c.steer, "slip": c.slip, "curvature": road.curvature,
            "speed": c.v, "mph": c.v / MPH, "shownMph": shown_mph(c.v),
            "gauge": c.gauge, "nitro": c.nitro_left, "practice": self.practice,
            "contact": c.touching, "blackout": c.blackout, "resetHint": self.race.reset_hint(),
            "mishap": self.race.last_mishap().map(|m| json!({
                "cause": format!("{:?}", m.cause), "lap": m.lap,
                "dist": m.before.dist, "mph": m.before.v / MPH,
            })),
            "gate": self.race.last_passage().map(|p| json!({
                "lap": p.lap, "success": p.success, "mph": p.speed / MPH,
                "seconds": p.seconds, "totalMillis": p.total_millis,
            })),
        });
        result["tunnelTicks"] = json!(self.tunnel);
        result["tunnelRemaining"] = json!(self.tunnel_left());
        result["warpVisual"] = json!(self.warp_info());
        result["links"] = json!(self.race.fleet().map_or(0, |f| f.train.links.len()));
        result["overdrive"] = json!(self.race.fleet().is_some_and(|f| f.train.overdrive));
        result["ghosts"] =
            json!(self.race.fleet().map(|f| std::array::from_fn::<_,4,_>(|id| {
            let g=f.cars[id];
            json!({"id":id, "state":format!("{:?}",g.state),"position":g.pos, "wait":g.wait,
                "source":self.race.ghost_source(id),"miss":g.miss_at,"energy":g.energy})
        })));
        result["peril"] = json!(self.race.peril());
        result["target"] = json!(self.race.nitro_hint());
        result["objects"] = json!(self.race.objects().len());
        result["records"] = json!(self.race.completed_runs().len());
        result["bestMillis"] = json!(self.book.best(self.race.era()));
        result["completed"] = json!(self.book.completed());
        result["newBest"] = json!(self.best);
        result["gentle"] = json!(self.start.gentle);
        result["audioSyncMs"] = json!(self.start.audio_sync_ms);
        let show = &self.show;
        result["companion"] = json!({
            "lean": show.pose.lean, "links": show.pose.links,
            "window": show.window(), "turn": show.pose.turn,
            "mouth": show.pose.mouth, "startled": show.pose.startled,
            "live": self.on_air(), "zoom": self.zoom(),
            "sheets": show.sheets.len(), "scatter": show.scatter_left,
        });
        self.audio.observe(&mut result);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DT: f32 = 1. / 60.;

    fn finished() -> Drive {
        let mut start = Start::load().unwrap();
        start.set("scene", "gate-40").unwrap();
        start.table.set("周回", 1.).unwrap();
        let mut d = Drive::new(start).unwrap();
        d.begin();
        for _ in 0..1200 {
            d.advance(DT);
        }
        assert_eq!(d.race.phase(), Phase::Finished);
        d
    }

    #[test]
    fn startを保持しても停止を保ち離して押し直した一回だけ再開する() {
        let mut d = running();
        let ticks = d.race.laps().ticks();
        let mut buttons = [0.; 16];
        for i in [2, 3, 5, 9, 10] {
            buttons[i] = 1.;
        }
        for _ in 0..12 {
            d.input.pad(&[0.], &buttons);
            d.advance(DT);
            assert_eq!(d.state(), "paused");
            assert_eq!(d.race.laps().ticks(), ticks);
        }
        buttons[9] = 0.;
        d.input.pad(&[0.], &buttons);
        d.advance(DT);
        assert!(d.paused);
        buttons[9] = 1.;
        d.input.pad(&[0.], &buttons);
        d.advance(DT);
        assert_eq!(d.state(), "countdown");
        d.input.pad(&[0.], &buttons);
        d.advance(DT);
        assert_eq!(d.state(), "countdown");
        let c = d.input.take(0.15);
        assert!(!c.nitro && !c.reset && !c.horn);
    }

    #[test]
    fn キーでポーズしても保持は残し単発操作を再開へ持ち越さない() {
        let mut d = running();
        d.key("Escape", true);
        for _ in 0..4 {
            d.advance(DT);
            assert!(d.paused);
        }
        assert_eq!(d.input.take(0.15).throttle, 1.);
        d.key("Escape", false);
        for code in ["ShiftLeft", "KeyR", "KeyH"] {
            d.input.key(code, true);
        }
        d.advance(DT);
        d.key("Escape", true);
        d.advance(DT);
        assert_eq!(d.state(), "countdown");
        let c = d.input.take(0.15);
        assert_eq!(c.throttle, 1.);
        assert!(!c.nitro && !c.reset && !c.horn);
        d.blur();
        let c = d.input.take(0.15);
        assert_eq!(c.throttle, 0.);
        assert!(d.paused);
    }

    #[test]
    fn リトライで保持したstartを再送しても即ポーズしない() {
        let mut d = finished();
        let mut buttons = [0.; 16];
        buttons[9] = 1.;
        buttons[7] = 0.8;
        d.input.pad(&[0.], &buttons);
        d.advance(DT);
        d.input.pad(&[0.], &buttons);
        d.advance(DT);
        assert_eq!(d.state(), "countdown");
        assert!(!d.paused);
        assert!((d.input.take(0.15).throttle - 0.8).abs() < 1e-6);
    }

    #[test]
    fn リトライで保持中のキーは残し単発操作だけ捨てる() {
        let mut d = finished();
        for code in ["KeyW", "Space", "ShiftLeft", "KeyR", "KeyH"] {
            d.key(code, true);
        }
        d.key("Enter", true);
        let controls = d.input.take(0.15);
        assert_eq!(controls.throttle, 1.);
        assert!(controls.drift);
        assert!(!controls.nitro && !controls.reset && !controls.horn);
        for code in ["ShiftLeft", "KeyR", "KeyH"] {
            d.key(code, true);
        }
        let repeated = d.input.take(0.15);
        assert!(!repeated.nitro && !repeated.reset && !repeated.horn);
    }

    fn running() -> Drive {
        let mut drive = Drive::new(Start::load().unwrap()).unwrap();
        drive.advance(DT);
        assert_eq!(drive.state(), "ready");
        drive.key("KeyW", true);
        while drive.count > 0 {
            drive.advance(DT);
        }
        assert_eq!(drive.state(), "running");
        assert_eq!(drive.race.laps().ticks(), 0);
        drive
    }

    #[test]
    fn 自動運転も入力だけで五周通り_やり直しに初回の上乗せは無い() {
        let mut start = Start::load().unwrap();
        start.set("pilot", "ideal").unwrap();
        let mut d = Drive::new(start).unwrap();
        assert_eq!(d.observe()["first88"], true);
        d.begin();
        for _ in 0..30000 {
            d.advance(DT);
            if d.race.phase() == Phase::Finished {
                break;
            }
        }
        assert_eq!(d.race.phase(), Phase::Finished);
        assert!(d.race.last_mishap().is_none());
        assert_eq!(d.warped, 31);
        d.begin();
        assert_eq!(d.race.laps().number(), 1);
        assert_eq!(d.observe()["first88"], false);
    }

    #[test]
    fn 描く回数が異なっても走りは同じ() {
        let (mut a, mut b) = (running(), running());
        for _ in 0..60 {
            a.advance(DT);
            b.advance(DT * 0.5);
            b.advance(DT * 0.5);
        }
        assert_eq!(a.race.car(), b.race.car());
        assert_eq!(a.race.laps().ticks(), 60);
        assert!(!a.practice);
    }

    #[test]
    fn 遅れは四回分まで取り戻し記録に印を付ける() {
        let mut d = running();
        for dt in [f32::INFINITY, -0.5, 0., f32::NAN] {
            d.advance(dt);
        }
        d.advance(0.25);
        assert_eq!(d.race.laps().ticks(), 4);
        assert!(d.practice);
        d.advance(DT);
        assert_eq!(d.race.laps().ticks(), 5);
    }

    #[test]
    fn フォーカスを失えば再開操作と三拍まで時計が止まる() {
        let mut d = running();
        d.advance(DT);
        let before = *d.race.car();
        d.blur();
        d.advance(0.25);
        assert_eq!(d.state(), "paused");
        d.begin();
        while d.count > 0 {
            d.advance(DT);
        }
        assert_eq!(d.race.car(), &before);
        assert_eq!(d.race.laps().ticks(), 1);
        d.advance(DT);
        assert!(d.race.car().dist > before.dist);
        assert!(d.race.car().v < before.v);
    }
}
