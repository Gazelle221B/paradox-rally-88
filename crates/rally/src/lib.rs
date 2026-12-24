//! 走りの計算。描画、音、ブラウザ、時刻、ファイルを知らない。
//!
//! 入口は [`Race`]。1/60 秒ごとに [`Race::step`] を呼び、カウントとトンネルは [`Race::release`] で出る。
#![forbid(unsafe_code)]

pub mod track;
pub mod tuning;

mod arcade;
pub use arcade::Trial;
pub mod assist;
pub mod car;
pub mod envelope;
pub mod ghosts;
pub mod hazards;
pub mod lap;
pub mod mishap;
pub mod nitro;
pub mod notes;
pub mod pilot;
pub mod rail;
pub mod record;
pub mod rng;
pub mod save;
pub mod setlist;
pub mod sweep;
pub mod train;
pub mod wire;

use assist::{Assist, Help};
use car::{Boost, Car, bounded};
use lap::{Laps, Passage};
use mishap::{Cause, Mishap};
use track::{Era, Track};
use tuning::Tuning;

/// 1回の計算で返す出来事の上限。
const MAX_EVENTS: usize = 32;

/// 1回ぶんの入力。
///
/// アクセル、ブレーキ、舵、ドリフトは、押している間じゅう `true` か、その値。
/// ニトロ、復帰、クラクションは、押した瞬間の1回だけ `true`。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    /// 0〜1。
    pub throttle: f64,
    /// 0〜1。
    pub brake: f64,
    /// −1〜1。左が正。
    pub steer: f64,
    /// 舵がスティックから来たとき `true`。キーと違い、時間をかけずに動く。
    pub analog: bool,
    pub drift: bool,
    pub nitro: bool,
    /// 走っている間だけ効く。
    pub reset: bool,
    /// 走りには効かない。
    pub horn: bool,
}

impl Controls {
    /// 範囲の外は端に、数でない値は 0 にする。
    fn bounded(self) -> Self {
        Self {
            throttle: bounded(self.throttle, 0.0, 1.0),
            brake: bounded(self.brake, 0.0, 1.0),
            steer: bounded(self.steer, -1.0, 1.0),
            ..self
        }
    }
}

/// レースの段階。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// 1周目の前。[`Race::release`] を待つ。
    Countdown,
    Running,
    /// クラッシュ、落下、復帰のあと。時計は進むが、入力は効かない。残りは [`Car::blackout`]。
    Blackout,
    /// 周のあいだ。時計は止まり、[`Race::release`] を待つ。周の番号と時代は、もう次の周の物。
    Tunnel,
    /// 最後の周のゲートを通った回から。
    Finished,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EventKind {
    /// 周の最初の回。
    LapStarted {
        lap: u16,
        era: Era,
    },
    NitroFired,
    /// 効き終わった。ゲートで捨てたときも出る。
    NitroEnded,
    Targeted(usize),
    Traffic(ghosts::Outcome),
    WreckHit(u16),
    Notice {
        start: bool,
        note: notes::Notice,
    },
    Speed80,
    /// すり鉢に入った。周に1度だけ。
    BowlEntered,
    /// 最終直線に入った。周に1度だけ。
    FinalStraightEntered,
    /// 壁に触れ始めた。触れている間は [`Car::touching`]。
    ScrapeStarted,
    /// 壁から離れた。事故とゲートで終わったときも出る。
    ScrapeEnded,
    /// クラッシュ、落下、復帰。車は、もう戻る位置にいて、暗転に入っている。
    Mishap(Mishap),
    /// 暗転が終わった。車には、戻ったときの速さが入っている。
    Restarted,
    Gate(Passage),
    /// ゴール。最後の周の `Gate` のすぐあとに出る。
    Finished,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    /// 通し番号。0 から。上限であふれた分は、番号が抜ける。
    pub number: u32,
    /// 何回目の [`Race::step`] か。1 から。
    pub step: u32,
    pub kind: EventKind,
}

/// 1レースの状態。外からは読むだけ。
///
/// `clone` した物に同じ入力を入れれば、同じ結果になる。
#[derive(Clone, Debug)]
pub struct Race {
    tuning: Tuning,
    track: Track,
    /// 周の順の時代。5周を超える開発用の走りは、頭の2つを交互に使う。
    eras: [Era; 5],
    arcade: Option<Box<arcade::Arcade>>,
    help: Help,
    car: Car,
    laps: Laps,
    phase: Phase,
    /// トンネルの筒の壁に沿った角度(ラジアン)。左が正で、床が 0。
    tunnel_angle: f64,
    last_passage: Option<Passage>,
    last_mishap: Option<Mishap>,
    /// 前へ進まない回が、続いている数。
    stuck: u16,
    steps: u32,
    events: Vec<Event>,
    next_event: u32,
    dropped_events: u32,
}

impl Race {
    /// カウントの前に置く。1周目が `first` で、もう1つの時代と交互に走る。周の数は調整値の【周回】。
    pub fn new(tuning: Tuning, first: Era) -> Result<Self, String> {
        let other = if first == Era::Y1980 {
            Era::Ancient
        } else {
            Era::Y1980
        };
        Self::tour(tuning, [first, other, first, other, first])
    }

    /// 周ごとの時代を決めて、カウントの前に置く。
    pub fn tour(tuning: Tuning, eras: [Era; 5]) -> Result<Self, String> {
        let track = Track::new(&tuning)?;
        Ok(Self {
            car: Car::start(&track, &tuning),
            tuning,
            track,
            eras,
            arcade: None,
            help: Help::OFF,
            laps: Laps::default(),
            phase: Phase::Countdown,
            tunnel_angle: 0.0,
            last_passage: None,
            last_mishap: None,
            stuck: 0,
            steps: 0,
            events: Vec::with_capacity(MAX_EVENTS),
            next_event: 0,
            dropped_events: 0,
        })
    }

    /// 開発と試験の場面。1周目を、`dist` m 進んだ所の道の中央から、速さ `speed` m/s で始める。
    pub fn at(tuning: Tuning, first: Era, dist: f64, speed: f64) -> Result<Self, String> {
        let mut race = Self::new(tuning, first)?;
        if !(0.0..race.track.length()).contains(&dist) {
            return Err(format!("始める位置 {dist} m が、1周の外"));
        }
        if !(speed.is_finite() && speed >= 0.0) {
            return Err(format!("始める速さ {speed} m/s が、0 以上の数でない"));
        }
        race.car = Car::at(&race.track, dist, speed, tuning.gauge_start);
        Ok(race)
    }

    /// 補助を選ぶ。`first88` は、最初のレースなら `true`(初回の88アシスト。「やさしい」だけに効く)。
    /// 選ばなければ、補助なし。カウントを出たあとは、何も変えずに `false` を返す。
    pub fn set_assist(&mut self, assist: Assist, first88: bool) -> bool {
        if self.phase != Phase::Countdown {
            return false;
        }
        self.help = Help::new(assist, first88, &self.tuning, &self.track, &self.eras);
        true
    }

    pub fn assist(&self) -> Assist {
        self.help.level
    }

    /// 開発用。道と補助を両方作れたときにだけ入れ替える。時計、周、走行位置は引き継ぐ。
    /// 戻り値は、描く道も作り直す必要があるか。
    pub fn retune(&mut self, tuning: Tuning) -> Result<bool, String> {
        let old = &self.tuning;
        if old == &tuning {
            return Ok(false);
        }
        if tuning.laps < self.laps.number() {
            return Err(format!(
                "周回は今の{}周目以上にしてください",
                self.laps.number()
            ));
        }
        let geometry = old.width_join != tuning.width_join
            || old.bank_join != tuning.bank_join
            || old.ancient_width != tuning.ancient_width
            || old.verge_width != tuning.verge_width;
        let track = Track::new(&tuning)?;
        let help = self.help.retune(&tuning, &track, &self.eras);
        let road = track.road(self.era(), self.car.s);
        // 調整で狭くなった分を、走行中の衝突として数えない。
        self.car.n = self.car.n.clamp(
            -sweep::reach(&tuning, &road, -1.),
            sweep::reach(&tuning, &road, 1.),
        );
        if self.phase == Phase::Countdown {
            self.car.gauge = tuning.gauge_start;
            if self.car.dist == 0. {
                self.car.v = tuning.exit_speed;
            }
        }
        self.car.gauge = self.car.gauge.min(tuning.gauge_max);
        self.track = track;
        self.tuning = tuning;
        self.help = help;
        Ok(geometry)
    }

    pub fn car(&self) -> &Car {
        &self.car
    }

    pub fn laps(&self) -> &Laps {
        &self.laps
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// いまの周の時代。トンネルの間は、これから出る時代。
    pub fn era(&self) -> Era {
        self.era_at(self.laps.number())
    }

    /// lap 周目の時代。1 から数える。
    pub fn era_at(&self, lap: u16) -> Era {
        if self.trial().fixed_ghosts {
            return self.eras[0];
        }
        let i = usize::from(lap.max(1)) - 1;
        self.eras.get(i).copied().unwrap_or(self.eras[i % 2])
    }

    pub fn track(&self) -> &Track {
        &self.track
    }

    pub fn tuning(&self) -> &Tuning {
        &self.tuning
    }

    /// 最後にゲートを通った結果。
    pub fn last_passage(&self) -> Option<Passage> {
        self.last_passage
    }

    /// 最後に起きたクラッシュ、落下、復帰。前の周の物も残る。
    pub fn last_mishap(&self) -> Option<Mishap> {
        self.last_mishap
    }

    /// 「R で復帰」を出すか。止まっているか逆走している時間が、【復帰の案内までの時間】続いたとき。
    pub fn reset_hint(&self) -> bool {
        self.stuck >= self.tuning.reset_hint_ticks
    }

    /// トンネルの筒の壁に沿った角度(ラジアン)。左が正で、床が 0。1回転しても巻き直さない。
    pub fn tunnel_angle(&self) -> f64 {
        self.tunnel_angle
    }

    /// 最後の [`Race::step`] で起きたこと。
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// 1回の上限であふれて、捨てた出来事の数。
    pub fn dropped_events(&self) -> u32 {
        self.dropped_events
    }

    /// カウントかトンネルを終えて、走り始める。ほかの段階では、何もしない。
    /// いつ呼ぶかは音の時計が決める。音が無いときは、【トンネルの長さ】か【未達のトンネル】の回数で呼ぶ。
    pub fn release(&mut self) {
        match self.phase {
            Phase::Countdown => {}
            Phase::Tunnel => {
                // 縁の無い時代でも、車の側面が道に収まる所へ出す。
                let half = self.track.road(self.era(), self.car.s).half_width;
                let reach = half - self.tuning.car_width / 2.0;
                self.car.n = libm::sin(self.tunnel_angle) * reach;
            }
            Phase::Running | Phase::Blackout | Phase::Finished => return,
        }
        if let Some(a) = &mut self.arcade {
            a.start(&self.track, &self.car, self.help.level);
        }
        self.phase = Phase::Running;
    }

    /// 1/60 秒進めて、この回に起きたことを返す。同じ中身は [`Race::events`] でも読める。
    pub fn step(&mut self, controls: Controls) -> &[Event] {
        self.events.clear();
        self.steps += 1;
        let controls = controls.bounded();
        match self.phase {
            Phase::Countdown | Phase::Finished => {}
            Phase::Running => self.run(&controls),
            Phase::Blackout => {
                // 車は動かないので、ゲートも通らない。
                let car = &self.car;
                self.laps.tick(&self.tuning, &self.track, car, car);
                self.traffic_step(self.car.progress, false, false, false, false);
                if mishap::wait(&mut self.car, &self.tuning) {
                    self.phase = Phase::Running;
                    self.emit(EventKind::Restarted);
                }
            }
            Phase::Tunnel => {
                self.tunnel_angle += controls.steer * self.tuning.tunnel_turn / self.tuning.hz;
            }
        }
        &self.events
    }

    /// 走っている1回。並びは `docs/features/driving/design.md` の「1回の計算の順序」のとおり。
    fn run(&mut self, controls: &Controls) {
        if self.laps.ticks() == 0 {
            let (lap, era) = (self.laps.number(), self.era());
            self.emit(EventKind::LapStarted { lap, era });
        }
        // 1. 入力
        let mut controls = *controls;
        controls.drift &= !self.trial().no_drift;
        self.press_nitro(controls.nitro);
        // 2. 自車を動かす
        let before = self.car;
        let era = self.era();
        let nitro = self.car.nitro_left > 0;
        let boost = nitro::burn(&mut self.car, &self.tuning)
            .and(self.first_boost())
            .and(self.draft());
        let (tuning, track) = (&self.tuning, &self.track);
        let helped = self
            .help
            .controls(tuning, track, era, &self.car, controls, boost);
        let mut movement = self.car.steer_for(tuning, track, era, &helped, boost);
        movement.dn += self.magnet();
        // ゲートより先の壁は、通過時刻や速度に影響しない。
        // 衝突で縮めた移動を1回全体として補間すると、88の判定も変わってしまう。
        let gate_first = lap::crossing(track.length(), before.dist, before.dist + movement.ds)
            .is_some_and(|part| {
                sweep::trace(tuning, track, era, &self.car, &movement)
                    .is_none_or(|hit| part <= hit.part)
                    && self
                        .arcade
                        .as_ref()
                        .and_then(|a| a.field.trace(tuning, &self.car, &movement))
                        .is_none_or(|hit| part <= hit.part)
            });
        let (struck, wreck) = if gate_first {
            self.car.move_along(track, &movement);
            // 次の周の壁は見ず、手前から続く路外の減速だけは落とさない。
            sweep::limit_verge(&mut self.car, tuning, &track.road(era, before.s));
            self.car.remember_progress();
            (None, None)
        } else if let Some(a) = &mut self.arcade {
            a.field.travel(&mut self.car, tuning, track, era, &movement)
        } else {
            (
                sweep::travel(&mut self.car, tuning, track, era, &movement),
                None,
            )
        };
        self.stuck = if self.car.dist > before.dist {
            0
        } else {
            self.stuck.saturating_add(1)
        };
        // 3. ゲート。通った回は、4 から 10 をしない。
        let tick = self.laps.ticks() + 1;
        let passage = self
            .laps
            .tick(&self.tuning, &self.track, &before, &self.car);
        if let Some(passage) = passage {
            if let Some(a) = &mut self.arcade {
                a.finish(&self.track, &self.car, tick, helped.drift, nitro, &passage);
            }
            self.pass_gate(passage);
            if !passage.last {
                self.prepare_traffic();
            }
        } else {
            self.enter_section(&before);
            // 4. クラッシュ、落下、復帰。復帰は入力の段で決まるので、同じ回の当たりより先。
            let asked = controls.reset.then_some(Cause::Reset);
            if let Some(cause) = asked.or(struck) {
                self.settle(cause);
            }
            if let Some(lap) = wreck {
                self.emit(EventKind::WreckHit(lap));
            }
            self.traffic_step(
                before.progress,
                helped.drift,
                nitro,
                asked.or(struck).is_some(),
                wreck.is_some(),
            );
        }
        // 11. 触れている間と、効いている間の、始めと終わり
        if self.car.touching && !before.touching {
            self.emit(EventKind::ScrapeStarted);
        }
        if before.touching && !self.car.touching {
            self.emit(EventKind::ScrapeEnded);
        }
        if before.nitro_left > 0 && self.car.nitro_left == 0 {
            self.emit(EventKind::NitroEnded);
        }
        let threshold = 80. * tuning::MPH;
        if self.arcade.is_some()
            && before.v < threshold
            && self.car.v >= threshold
            && passage.is_none()
        {
            self.emit(EventKind::Speed80);
        }
        if self.arcade.is_some() && self.phase == Phase::Running && passage.is_none() {
            self.forecast(helped);
        }
    }

    /// 初回の88アシストの、この回の倍率。
    pub(crate) fn first_boost(&self) -> Boost {
        let lap = self.laps.number();
        self.help.boost(&self.tuning, &self.track, lap, &self.car)
    }

    fn settle(&mut self, cause: Cause) {
        let mishap = Mishap {
            cause,
            lap: self.laps.number(),
            before: self.car,
        };
        if let Some(a) = &mut self.arcade {
            a.mishap(&self.track, &mishap);
        }
        mishap::settle(&mut self.car, &self.tuning, &self.track, cause);
        self.last_mishap = Some(mishap);
        self.stuck = 0;
        self.phase = Phase::Blackout;
        self.emit(EventKind::Mishap(mishap));
    }

    fn pass_gate(&mut self, passage: Passage) {
        self.stuck = 0;
        self.car = passage.carry(&self.tuning, &self.track, &self.car);
        self.last_passage = Some(passage);
        self.emit(EventKind::Gate(passage));
        if passage.last {
            self.phase = Phase::Finished;
            self.emit(EventKind::Finished);
        } else {
            self.phase = Phase::Tunnel;
            self.tunnel_angle = 0.0;
        }
    }

    /// 進んだ距離の最大で見るので、逆走して入り直しても、もう1度は出ない。
    fn enter_section(&mut self, before: &Car) {
        let zone = |car: &Car| self.track.section(car.progress).zone;
        let (from, to) = (zone(before), zone(&self.car));
        if to.bowl && !from.bowl {
            self.emit(EventKind::BowlEntered);
        }
        if to.final_straight && !from.final_straight {
            self.emit(EventKind::FinalStraightEntered);
        }
    }

    fn emit(&mut self, kind: EventKind) {
        let number = self.next_event;
        self.next_event += 1;
        if self.events.len() < MAX_EVENTS {
            self.events.push(Event {
                number,
                step: self.steps,
                kind,
            });
        } else {
            self.dropped_events += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_before_wall_uses_the_original_tick_time_and_speed() {
        for psi in [0.45, 0.1] {
            let tuning = Tuning::load().unwrap();
            let track = Track::new(&tuning).unwrap();
            let mut clear = Race::at(
                tuning,
                Era::Y1980,
                track.length() - 0.05,
                88.05 * tuning::MPH,
            )
            .unwrap();
            clear.car.psi = psi;
            clear.release();
            let mut wall = Race::at(
                tuning,
                Era::Y1980,
                track.length() - 0.05,
                88.05 * tuning::MPH,
            )
            .unwrap();
            wall.car.psi = psi;
            wall.car.n = sweep::reach(&tuning, &track.road(Era::Y1980, wall.car.s), 1.) - 0.04;
            wall.release();
            let controls = Controls {
                brake: 1.,
                ..Controls::default()
            };
            let mut planned = wall.car;
            let movement = planned.steer_for(&tuning, &track, Era::Y1980, &controls, Boost::NONE);
            let hit = sweep::trace(&tuning, &track, Era::Y1980, &planned, &movement).unwrap();
            assert!(hit.part > 0.05 / movement.ds && hit.part < 1.);
            assert_eq!(hit.speed >= tuning.crash_speed, psi > 0.4);
            clear.step(controls);
            wall.step(controls);
            let (a, b) = (clear.last_passage.unwrap(), wall.last_passage.unwrap());
            assert!((a.seconds - b.seconds).abs() < 1e-12, "{a:?} {b:?}");
            assert!((a.speed - b.speed).abs() < 1e-12, "{a:?} {b:?}");
            assert!(a.success && b.success);
            assert!(wall.last_mishap.is_none());
        }
    }

    #[test]
    fn wall_before_gate_does_not_create_a_passage() {
        let tuning = Tuning::load().unwrap();
        let track = Track::new(&tuning).unwrap();
        let mut race = Race::at(
            tuning,
            Era::Y1980,
            track.length() - 0.5,
            88.05 * tuning::MPH,
        )
        .unwrap();
        race.car.psi = 0.45;
        race.car.n = sweep::reach(&tuning, &track.road(Era::Y1980, race.car.s), 1.) - 0.04;
        race.release();
        race.step(Controls {
            brake: 1.,
            ..Controls::default()
        });
        assert!(race.last_passage.is_none());
        assert_eq!(race.phase, Phase::Blackout);
        assert_eq!(race.laps.ticks(), 1);
    }

    #[test]
    fn scraping_before_gate_still_affects_the_passage() {
        let tuning = Tuning::load().unwrap();
        let track = Track::new(&tuning).unwrap();
        let mut clear = Race::at(
            tuning,
            Era::Y1980,
            track.length() - 0.5,
            88.05 * tuning::MPH,
        )
        .unwrap();
        let mut wall = Race::at(
            tuning,
            Era::Y1980,
            track.length() - 0.5,
            88.05 * tuning::MPH,
        )
        .unwrap();
        clear.car.psi = 0.1;
        wall.car.psi = 0.1;
        wall.car.n = sweep::reach(&tuning, &track.road(Era::Y1980, wall.car.s), 1.) - 0.001;
        clear.release();
        wall.release();
        let controls = Controls {
            brake: 1.,
            ..Controls::default()
        };
        clear.step(controls);
        wall.step(controls);
        assert!(wall.last_mishap.is_none());
        let (a, b) = (clear.last_passage.unwrap(), wall.last_passage.unwrap());
        assert!(b.speed < a.speed, "{a:?} {b:?}");
        assert_eq!(wall.laps.number(), 2);
        assert_eq!(wall.laps.ticks(), 0);
    }

    fn race() -> Race {
        Race::new(Tuning::load().unwrap(), Era::Y1980).unwrap()
    }

    #[test]
    fn the_clock_runs_during_a_blackout_but_the_car_does_not() {
        let mut race = race();
        race.release();
        race.step(Controls {
            reset: true,
            ..Controls::default()
        });
        let car = race.car;
        let all = Controls {
            throttle: 1.0,
            steer: 1.0,
            nitro: true,
            ..Controls::default()
        };
        for _ in 0..90 {
            assert!(race.step(all).is_empty());
        }
        race.release();
        assert_eq!(
            Car {
                blackout: 120,
                ..race.car
            },
            car
        );
        assert_eq!((race.car.blackout, race.laps.ticks()), (30, 91));
        assert_eq!(race.phase, Phase::Blackout);
    }

    /// 進んだ距離の最大で見るので、逆走して入り直しても、もう1度は出ない。
    #[test]
    fn a_section_is_reported_once_a_lap() {
        let track = race().track;
        for (id, kind) in [
            ("I1", EventKind::BowlEntered),
            ("J", EventKind::FinalStraightEntered),
        ] {
            let start = track.sections().iter().find(|s| s.id == id).unwrap().start;
            let mut race = Race::at(race().tuning, Era::Y1980, start - 2.0, 10.0).unwrap();
            race.release();
            race.step(Controls::default());
            let mut seen = Vec::new();
            for psi in [0.0, std::f64::consts::PI, 0.0] {
                (race.car.psi, race.car.n) = (psi, 0.0);
                for _ in 0..40 {
                    race.car.v = 10.0;
                    seen.extend(race.step(Controls::default()).iter().map(|e| e.kind));
                }
            }
            assert!(race.car.dist > start, "{:?}", race.car);
            assert_eq!(seen, [kind]);
        }
    }
    #[test]
    fn too_many_events_keep_the_oldest_and_count_the_rest() {
        let mut race = race();
        for _ in 0..40 {
            race.emit(EventKind::NitroFired);
        }
        assert_eq!((race.events.len(), race.dropped_events), (32, 8));
        assert_eq!((race.events[0].number, race.events[31].number), (0, 31));
        race.step(Controls::default());
        assert!(race.events.is_empty());
        race.emit(EventKind::NitroEnded);
        assert_eq!((race.events[0].number, race.events[0].step), (40, 1));
    }
}
