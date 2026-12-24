//! 過去車の状態と、列。1回の順番(S-4)、検算との突き合わせ(S-5)、検算に無い物の単体試験。
//!
//! S-5 は、`python tools/balance/trace.py <フォルダ>` の出力を、環境変数 `PR88_TRACE_DIR` で渡したときだけ比べる。

use rally::Race;
use rally::ghosts::{CARS, Fleet, Frame, Ghost, Outcome, State};
use rally::nitro;
use rally::track::Era;
use rally::train::Break;
use rally::tuning::Tuning;
use serde_json::Value;

/// 接触しない、左右のずれ。
const APART: f64 = 100.0;
const LAP: f64 = 2000.0;

/// 決めた並びの過去車へ、1回ずつ入力を入れる場。過去車は、置くまで「消えた」。
struct Scene {
    t: Tuning,
    fleet: Fleet,
    gauge: f64,
    /// 次の回にも引き継ぐ入力。`progress` と `car_dist` は [`Scene::step`] が進める。
    frame: Frame,
}

impl Scene {
    fn new() -> Self {
        let t = Tuning::load().unwrap();
        let mut fleet = Fleet::new(&t, [None; CARS]);
        for car in &mut fleet.cars {
            car.state = State::Gone;
        }
        let frame = Frame {
            progress: 1000.0,
            car_dist: 1000.0,
            fit: [true; CARS],
            in_band: true,
            lateral: [APART; CARS],
            length: LAP,
            ..Frame::default()
        };
        Self {
            t,
            fleet,
            gauge: 0.0,
            frame,
        }
    }

    /// 自車の `ahead` m 前方に置く。連結なら、`ahead` は使わず、列の先頭に加える。
    fn put(&mut self, i: usize, state: State, ahead: f64) -> &mut Ghost {
        let mut pos = self.frame.progress + ahead;
        match state {
            State::Link => {
                self.fleet.train.links.push(i);
                pos = self.fleet.train.head(&self.t, self.frame.progress);
            }
            State::Wait => self.fleet.train.waiting.push(i),
            _ => {}
        }
        let car = &mut self.fleet.cars[i];
        car.state = state;
        car.pos = pos;
        car.arrived = !matches!(state, State::Approach);
        car
    }

    fn step(&mut self, d: f64) -> Outcome {
        self.frame.d = d;
        self.frame.progress += d;
        self.frame.car_dist += d;
        self.fleet.step(&self.t, self.frame, &mut self.gauge)
    }

    /// この回だけの入力で進める。
    fn once(&mut self, d: f64, change: impl FnOnce(&mut Frame)) -> Outcome {
        let keep = self.frame;
        change(&mut self.frame);
        let out = self.step(d);
        self.frame = Frame {
            progress: self.frame.progress,
            car_dist: self.frame.car_dist,
            ..keep
        };
        out
    }

    fn aim(&mut self) -> Option<usize> {
        self.fleet.target(&self.t, self.frame.progress)
    }

    fn state(&self, i: usize) -> State {
        self.fleet.cars[i].state
    }

    /// 自車から、前方へ何 m か。
    fn ahead(&self, i: usize) -> f64 {
        self.fleet.cars[i].pos - self.frame.progress
    }
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} と {b}");
}

#[test]
fn the_four_start_where_a_full_train_meets_them_at_the_arrival_points() {
    let t = Tuning::load().unwrap();
    let fleet = Fleet::new(&t, [None, Some(600.0), None, None]);
    let arrivals = [t.arrival_1, t.arrival_2, t.arrival_3, t.arrival_4];
    for (i, car) in fleet.cars.iter().enumerate() {
        // 前の過去車を全部連ねていれば、届く地点で、列の先頭の車間1つ前にいる。
        let place = arrivals[i] + (i + 1) as f64 * t.spacing;
        close(car.pos + t.ghost_rate * arrivals[i], place);
        assert_eq!((car.state, car.arrived), (State::Approach, false));
        assert_eq!((car.energy, car.respawns), (1.0, t.return_count as u8));
    }
    assert_eq!(fleet.cars[1].miss_at, Some(600.0));
    assert!(fleet.train.links.is_empty() && !fleet.train.overdrive);
}

// ---- S-4: 走りの文書の「1回の計算の順序」の例

#[test]
fn s4_waiting_counts_from_the_next_tick_and_energy_from_the_tick_after_linking() {
    let mut s = Scene::new();
    s.put(0, State::Approach, s.t.spacing);
    let out = s.step(0.5);
    assert_eq!((out.arrived, s.state(0)), (1, State::Wait));
    for tick in 1..s.t.link_ticks {
        assert_eq!(s.step(0.5).linked, None);
        assert_eq!(s.fleet.cars[0].wait, tick);
    }
    let out = s.step(0.5);
    assert_eq!((out.linked, out.links), (Some(0), Some(1)));
    assert_eq!((s.gauge, s.fleet.cars[0].energy), (0.0, 1.0));
    let out = s.step(0.5);
    assert_eq!((out.linked, out.links), (None, None));
    let part = 1.0 / (s.t.hz * s.t.energy_time);
    close(s.gauge, part);
    close(s.fleet.cars[0].energy, 1.0 - part);
}

#[test]
fn s4_nitro_on_the_linking_tick_takes_aim_and_one_tick_later_does_not() {
    let mut s = Scene::new();
    s.put(0, State::Wait, s.t.spacing).wait = s.t.link_ticks - 1;
    let mut later = Scene::new();
    later.put(0, State::Wait, later.t.spacing).wait = later.t.link_ticks - 1;

    assert_eq!(s.aim(), Some(0));
    assert!(s.fleet.train.waiting.is_empty());
    assert_eq!(s.once(0.5, |f| f.nitro = true).linked, None);
    assert_eq!((s.state(0), s.fleet.cars[0].wait), (State::Target, 0));

    assert_eq!(later.step(0.5).linked, Some(0));
    assert_eq!(later.aim(), None);
    assert_eq!(later.state(0), State::Link);
}

#[test]
fn s4_the_miss_point_wins_over_a_hit_on_the_same_tick() {
    // 当たる回の、狙いの位置。
    let mut clean = Scene::new();
    clean.frame.lateral[0] = 0.0;
    clean.put(0, State::Target, clean.t.contact_length + 0.1);
    assert_eq!(clean.step(0.5).smashed, Some(0));
    let hit = clean.fleet.cars[0].pos;
    assert_eq!(clean.gauge, 1.0);

    for (miss, smashed) in [(hit - 0.001, false), (hit, false), (hit + 0.001, true)] {
        let mut s = Scene::new();
        s.frame.lateral[0] = 0.0;
        s.put(0, State::Target, s.t.contact_length + 0.1).miss_at = Some(miss);
        let out = s.step(0.5);
        assert_eq!((out.smashes, out.vanished), (smashed as u8, !smashed as u8));
        assert_eq!(s.gauge, f64::from(smashed as u8));
        assert_eq!((s.state(0), s.fleet.cars[0].energy), (State::Gone, 0.0));
    }
}

#[test]
fn s4_a_ghost_arriving_as_the_train_breaks_needs_its_own_line() {
    for fit in [true, false] {
        let mut s = Scene::new();
        s.put(0, State::Link, 0.0);
        s.put(1, State::Approach, s.t.spacing + 0.02);
        s.fleet.train.outside = s.t.break_ticks - 1;
        s.frame.in_band = false;
        s.frame.fit[1] = fit;
        let out = s.step(0.5);
        assert_eq!((out.broke, out.links), (Some(Break::Outside), Some(0)));
        assert_eq!(out.arrived & 2, 2);
        assert_eq!(s.state(1), if fit { State::Wait } else { State::Pass });
    }
}

#[test]
fn s4_an_accident_frees_the_target_and_the_train_and_returns_nothing() {
    let mut s = Scene::new();
    s.frame.fit = [false; CARS];
    s.frame.lateral[1] = 0.0;
    s.put(0, State::Link, 0.0);
    // 事故が無ければ、この回に、列の先頭へ当たる位置。
    let touching = s.t.spacing + s.t.contact_length;
    s.put(1, State::Target, touching);
    let out = s.once(0.0, |f| {
        f.accident = true;
        f.nitro = true;
    });
    assert_eq!((out.broke, out.smashed), (Some(Break::Accident), None));
    assert_eq!((s.gauge, s.fleet.train.cooldown), (0.0, s.t.relink_ticks));
    // 位置はそのまま。1台目は、車間1つ前にいるので、同じ回にもう届く。
    close(s.ahead(0), s.t.spacing);
    close(s.ahead(1), touching);
    assert_eq!((s.state(0), s.state(1)), (State::Pass, State::Approach));
    assert_eq!(s.fleet.cars[1].energy, 1.0);
}

// ---- 狙い

#[test]
fn only_the_nearest_unlinked_ghost_ahead_of_the_train_is_a_candidate() {
    let mut s = Scene::new();
    s.put(0, State::Link, 0.0);
    let head = s.t.spacing;
    s.put(1, State::Pass, head - 1.0);
    s.put(2, State::Approach, head + s.t.smash_range);
    assert_eq!(s.fleet.candidate(&s.t, s.frame.progress), Some(2));
    s.put(3, State::Wait, head + s.t.spacing);
    assert_eq!(s.fleet.candidate(&s.t, s.frame.progress), Some(3));
    s.put(2, State::Approach, head + s.t.smash_range + 0.001);
    s.fleet.cars[3].state = State::Target;
    assert_eq!(s.fleet.candidate(&s.t, s.frame.progress), None);
    let before = s.fleet.clone();
    assert_eq!(s.aim(), None);
    assert_eq!(s.fleet, before);
}

#[test]
fn a_target_closes_at_its_own_speed_and_hits_within_the_box() {
    for (lateral, hit) in [(0.0, true), (2.5, true), (2.501, false)] {
        let mut s = Scene::new();
        s.frame.lateral[0] = lateral;
        s.put(0, State::Approach, s.t.smash_range).energy = 0.25;
        s.gauge = 0.5;
        assert_eq!(s.aim(), Some(0));
        // 25 m 先から 4.5 m まで、1回に 0.25 m。
        for _ in 0..81 {
            assert_eq!(s.step(0.6), Outcome::default());
        }
        let out = s.step(0.6);
        assert_eq!((out.smashed, out.smashes), (hit.then_some(0), hit as u8));
        close(s.gauge, if hit { 0.75 } else { 0.5 });
        if hit {
            assert_eq!(s.state(0), State::Gone);
            continue;
        }
        // 避けた狙いは、自車より後ろへ出た回に、通り過ぎる。
        let mut ticks = 0;
        while s.state(0) == State::Target {
            assert_eq!(s.fleet.cars[0].back_in, 0);
            ticks += 1;
            assert_eq!(s.step(0.6).passed, (s.state(0) == State::Behind) as u8);
        }
        assert_eq!(ticks, 18);
        assert_eq!(s.fleet.cars[0].back_in, s.t.return_ticks);
        close(s.fleet.cars[0].energy, 0.25);
    }
}

#[test]
fn a_smash_never_overfills_the_gauge() {
    let mut s = Scene::new();
    s.frame.lateral[0] = 0.0;
    s.gauge = s.t.gauge_max - 0.25;
    s.put(0, State::Target, s.t.contact_length);
    assert_eq!(s.step(0.5).smashed, Some(0));
    assert_eq!(s.gauge, s.t.gauge_max);
}

#[test]
fn a_target_outlives_the_train_and_then_aims_at_the_car() {
    let mut s = Scene::new();
    s.frame.lateral[1] = 0.0;
    s.frame.in_band = false;
    s.put(0, State::Link, 0.0);
    s.fleet.train.outside = s.t.break_ticks - 1;
    s.put(1, State::Target, s.t.spacing + s.t.contact_length + 0.5);
    assert_eq!(s.step(0.5).broke, Some(Break::Outside));
    assert_eq!(s.state(1), State::Target);
    // 列の先頭がいた所では、もう当たらない。
    s.frame.fit = [false; CARS];
    while s.ahead(1) > s.t.contact_length + 0.25 {
        assert_eq!(s.step(0.5).smashed, None);
    }
    assert_eq!(s.step(0.5).smashed, Some(1));
}

#[test]
fn a_wreck_breaks_the_train_but_not_the_aim() {
    let mut s = Scene::new();
    s.frame.fit = [false; CARS];
    s.put(0, State::Link, 0.0);
    s.put(1, State::Wait, 2.0 * s.t.spacing);
    s.put(2, State::Target, 40.0);
    let out = s.once(0.5, |f| f.wreck = true);
    assert_eq!((out.broke, out.links), (Some(Break::Wreck), Some(0)));
    // 1台目は、すぐ届き直して、合っていないので通過中になる。
    let states = [s.state(0), s.state(1), s.state(2)];
    assert_eq!(states, [State::Pass, State::Approach, State::Target]);
    assert_eq!(s.fleet.train.cooldown, s.t.relink_ticks);
}

// ---- プッシュ

#[test]
fn a_push_throws_the_ghost_one_gap_ahead_and_it_waits() {
    let mut s = Scene::new();
    s.frame.lateral[0] = s.t.push_width;
    s.put(0, State::Pass, s.t.contact_length - 0.2);
    s.gauge = 1.0;
    let out = s.once(0.5, |f| f.nitro = true);
    assert_eq!((out.pushed, out.pushes, out.smashed), (Some(0), 1, None));
    assert_eq!((s.state(0), s.fleet.cars[0].wait), (State::Wait, 0));
    close(s.ahead(0), s.t.spacing);
    assert_eq!((s.gauge, s.fleet.cars[0].energy), (1.0, 1.0));
    // 合っていれば、ふつうに連結する。並んだ次の回から数える。
    for _ in 1..s.t.link_ticks {
        assert_eq!(s.step(0.5).linked, None);
    }
    assert_eq!(s.step(0.5).linked, Some(0));

    // 合っていなければ、また近づいてくる。
    let mut s = Scene::new();
    s.frame.fit[0] = false;
    s.frame.lateral[0] = 0.0;
    s.put(0, State::Pass, 1.0);
    assert_eq!(s.step(0.5).pushed, Some(0));
    assert_eq!(s.state(0), State::Pass);
    assert!(s.fleet.train.waiting.is_empty());
    close(s.ahead(0), s.t.spacing);
    s.step(1.0);
    close(s.ahead(0), s.t.spacing - (1.0 - s.t.ghost_rate));
}

#[test]
fn nothing_is_pushed_from_a_train_or_outside_the_box() {
    // 列がある。
    let mut s = Scene::new();
    s.frame.lateral = [0.0; CARS];
    s.put(0, State::Link, 0.0);
    s.put(1, State::Pass, 2.0);
    assert_eq!(s.step(0.5).pushes, 0);
    assert_eq!(s.state(1), State::Pass);

    // 左右か前後が、わずかに外。
    for (lateral, ahead) in [(2.001, 1.0), (0.0, 4.6)] {
        let mut s = Scene::new();
        s.frame.fit[0] = false;
        s.frame.lateral[0] = lateral;
        s.put(0, State::Pass, ahead);
        assert_eq!(s.step(0.0).pushes, 0);
    }
    // 見えない過去車。
    let mut s = Scene::new();
    s.frame.lateral[0] = 0.0;
    s.put(0, State::Behind, -1.0).back_in = 10;
    assert_eq!(s.step(0.5), Outcome::default());
}

#[test]
fn contact_uses_the_body_but_everything_else_uses_the_progress() {
    // 逆走で、車体が 10 m 後ろにいる。
    let mut s = Scene::new();
    s.frame.car_dist -= 10.0;
    s.frame.fit[0] = false;
    s.frame.lateral[0] = 0.0;
    s.put(0, State::Pass, 1.0);
    assert_eq!(s.step(0.0).pushes, 0);
    s.frame.car_dist += 8.0;
    assert_eq!(s.step(0.0).pushed, Some(0));
    close(s.ahead(0), s.t.spacing);
}

#[test]
fn two_ghosts_pushed_together_link_one_after_the_other() {
    let mut s = Scene::new();
    s.frame.lateral = [0.0; CARS];
    s.put(0, State::Pass, 3.0);
    s.put(1, State::Pass, 2.0);
    let out = s.step(0.0);
    assert_eq!((out.pushed, out.pushes), (Some(1), 0b11));
    assert_eq!(s.fleet.train.waiting, [1, 0]);
    let mut linked = Vec::new();
    for _ in 0..2 * s.t.link_ticks {
        linked.extend(s.step(0.5).linked);
    }
    assert_eq!(linked, [1, 0]);
    close(s.ahead(0), 2.0 * s.t.spacing);
}

// ---- 列

#[test]
fn the_train_breaks_on_the_last_tick_of_grace_and_not_before() {
    let mut s = Scene::new();
    s.frame.fit = [false; CARS];
    s.put(0, State::Link, 0.0);
    for _ in 1..s.t.break_ticks {
        assert_eq!(s.once(0.5, |f| f.in_band = false).broke, None);
    }
    // 1回でも戻れば、数え直し。
    s.step(0.5);
    assert_eq!(s.fleet.train.outside, 0);
    s.frame.in_band = false;
    for _ in 1..s.t.break_ticks {
        assert_eq!(s.step(0.5).broke, None);
    }
    let out = s.step(0.5);
    assert_eq!((out.broke, out.links), (Some(Break::Outside), Some(0)));
    assert_eq!((s.fleet.train.outside, s.fleet.train.lead()), (0, None));
}

#[test]
fn the_aim_must_reach_the_real_car_after_a_gate_reset() {
    let mut s = Scene::new();
    s.frame.car_dist -= 60.;
    s.put(0, State::Target, 1.);
    s.frame.lateral[0] = 0.;
    for _ in 0..60 {
        assert_eq!(s.step(0.).passed, 0);
    }
    assert_eq!(s.state(0), State::Target);
    for _ in 0..240 {
        if s.step(0.).smashed == Some(0) {
            return;
        }
    }
    panic!("復帰地点まで狙いが届かない");
}

#[test]
fn a_broken_train_waits_out_the_cooldown_before_it_links_again() {
    let mut s = Scene::new();
    s.put(0, State::Link, 0.0);
    s.once(0.0, |f| f.wreck = true);
    assert_eq!(s.state(0), State::Wait);
    for _ in 0..s.t.relink_ticks {
        s.step(0.0);
        assert_eq!(s.fleet.cars[0].wait, 0);
    }
    for _ in 1..s.t.link_ticks {
        assert_eq!(s.step(0.0).linked, None);
    }
    assert_eq!(s.step(0.0).linked, Some(0));
}

#[test]
fn waiting_stands_still_during_nitro_and_outside_the_band() {
    let mut s = Scene::new();
    s.put(0, State::Link, 0.0);
    s.put(1, State::Wait, 2.0 * s.t.spacing);
    s.frame.fit = [false; CARS];
    s.step(0.5);
    s.once(0.5, |f| f.nitro = true);
    s.once(0.5, |f| f.in_band = false);
    assert_eq!(s.fleet.cars[1].wait, 1);
    s.step(0.5);
    assert_eq!((s.state(1), s.fleet.cars[1].wait), (State::Wait, 2));
}

#[test]
fn without_a_train_leaving_the_line_lets_the_ghost_pass_and_returning_starts_over() {
    let mut s = Scene::new();
    s.put(0, State::Wait, s.t.spacing).wait = 20;
    s.once(1.0, |f| f.fit[0] = false);
    assert_eq!((s.state(0), s.fleet.cars[0].wait), (State::Pass, 0));
    s.once(10.0, |f| f.fit[0] = false);
    close(s.ahead(0), s.t.spacing - 1.0);
    // 合わせ直した回に、距離はそのままで並ぶ。
    s.step(10.0);
    assert_eq!((s.state(0), s.fleet.cars[0].wait), (State::Wait, 0));
    close(s.ahead(0), s.t.spacing - 2.0);
    // 連結した回に、列の位置へ跳ぶ。
    while s.state(0) == State::Wait {
        s.step(0.5);
    }
    close(s.ahead(0), s.t.spacing);
}

#[test]
fn a_lost_lead_closes_the_ranks_and_holds_the_outside_count() {
    let mut s = Scene::new();
    s.put(0, State::Link, 0.0);
    s.put(1, State::Link, 0.0);
    s.put(2, State::Link, 0.0);
    s.fleet.cars[0].miss_at = Some(s.ahead(0) + s.frame.progress + 0.5);
    s.frame.in_band = false;
    s.fleet.train.outside = s.t.break_ticks - 1;
    let out = s.step(0.5);
    assert_eq!((out.vanished, out.links, out.broke), (1, Some(2), None));
    assert_eq!((s.state(0), s.fleet.cars[0].energy), (State::Gone, 0.0));
    assert_eq!((s.fleet.train.lead(), s.gauge > 0.0), (Some(1), true));
    close(s.ahead(1), s.t.spacing);
    close(s.ahead(2), 2.0 * s.t.spacing);
    assert_eq!(s.fleet.train.changing, s.t.lead_ticks);
    // 移りのあいだは数えない。終わった次の回に、続きから数えて切れる。
    for _ in 0..s.t.lead_ticks {
        assert_eq!(s.step(0.5).broke, None);
    }
    assert_eq!(s.fleet.train.changing, 0);
    assert_eq!(s.step(0.5).broke, Some(Break::Outside));
}

#[test]
fn losing_another_car_or_the_last_one_does_not_move_the_line() {
    let mut s = Scene::new();
    s.put(0, State::Link, 0.0);
    s.put(1, State::Link, 0.0).miss_at = Some(0.0);
    assert_eq!(s.step(0.5).vanished, 0b10);
    assert_eq!(s.fleet.train.changing, 0);
    s.fleet.cars[0].miss_at = Some(0.0);
    let out = s.step(0.5);
    assert_eq!((out.vanished, out.links, out.broke), (1, Some(0), None));
    assert_eq!((s.fleet.train.changing, s.fleet.train.cooldown), (0, 0));
}

#[test]
fn a_ghost_that_never_arrived_does_not_vanish_at_its_miss_point() {
    let mut s = Scene::new();
    s.put(0, State::Approach, 30.0).miss_at = Some(0.0);
    assert_eq!(s.step(0.5), Outcome::default());
    s.put(0, State::Approach, s.t.spacing).miss_at = Some(0.0);
    assert_eq!(s.step(0.5).arrived, 1);
    assert_eq!(s.step(0.5).vanished, 1);
    assert!(s.fleet.train.waiting.is_empty());
}

#[test]
fn energy_runs_dry_at_one_bar_and_spills_when_full() {
    let mut s = Scene::new();
    s.put(0, State::Link, 0.0);
    let ticks = (s.t.hz * s.t.energy_time) as usize;
    for _ in 0..ticks + 10 {
        s.step(0.0);
    }
    close(s.gauge, 1.0);
    assert!(s.fleet.cars[0].energy.abs() < 1e-9);

    let mut s = Scene::new();
    s.gauge = s.t.gauge_max;
    s.put(0, State::Link, 0.0);
    s.step(0.0);
    assert_eq!(s.gauge, s.t.gauge_max);
    assert!(s.fleet.cars[0].energy < 1.0);
}

#[test]
fn overdrive_starts_at_three_and_survives_a_short_loss() {
    let mut s = Scene::new();
    s.put(0, State::Link, 0.0);
    s.put(1, State::Link, 0.0);
    assert_eq!(s.step(0.5).overdrive, None);
    s.put(2, State::Link, 0.0);
    assert_eq!(s.step(0.5).overdrive, Some(true));
    assert_eq!(s.step(0.5).overdrive, None);

    let short = |s: &mut Scene, ticks: u16| {
        let last = s.fleet.train.links.pop().unwrap();
        for _ in 0..ticks {
            assert_eq!(s.step(0.5).overdrive, None);
            assert!(s.fleet.train.overdrive);
        }
        last
    };
    let grace = s.t.overdrive_ticks - 1;
    let last = short(&mut s, grace);
    s.fleet.train.links.push(last);
    assert_eq!(s.step(0.5).overdrive, None);
    // 3台へ戻ったので、数え直し。
    short(&mut s, grace);
    assert_eq!(s.step(0.5).overdrive, Some(false));
    assert!(!s.fleet.train.overdrive);
    assert_eq!(s.step(0.5).overdrive, None);
}

// ---- 現れ直し

/// 1台目を「通り過ぎた」で置いて、現れ直す回まで、止まったまま進める。
fn behind(s: &mut Scene) -> Outcome {
    let ticks = s.t.return_ticks;
    s.put(0, State::Behind, -1.0).back_in = ticks;
    for _ in 1..ticks {
        let out = s.step(0.0);
        assert_eq!((out.returned, out.expired), (0, 0));
    }
    s.step(0.0)
}

#[test]
fn a_passed_ghost_returns_ahead_of_the_train_while_the_car_stands_still() {
    let mut s = Scene::new();
    s.put(1, State::Link, 0.0);
    let out = behind(&mut s);
    assert_eq!((out.returned, s.state(0)), (1, State::Approach));
    assert_eq!(s.fleet.cars[0].respawns, s.t.return_count as u8 - 1);
    close(s.ahead(0), s.t.spacing + s.t.return_gap);
}

#[test]
fn a_returning_ghost_steps_past_every_unlinked_ghost_in_its_place() {
    let mut s = Scene::new();
    s.frame.fit = [false; CARS];
    let gap = s.t.return_gap;
    s.put(1, State::Approach, gap + 20.0);
    s.put(2, State::Approach, gap - 5.0);
    behind(&mut s);
    // 2つ目へよけた先(+7 m)が、もう1台(+20 m)から 13 m なので、そこで止まる。
    close(s.ahead(0), gap - 5.0 + s.t.spacing);

    let mut s = Scene::new();
    s.frame.fit = [false; CARS];
    s.put(1, State::Approach, gap + 10.0);
    s.put(2, State::Approach, gap - 5.0);
    behind(&mut s);
    close(s.ahead(0), gap + 10.0 + s.t.spacing);
}

#[test]
fn no_ghost_returns_near_the_gate_or_after_its_last_time() {
    let mut s = Scene::new();
    s.frame.progress = LAP - s.t.return_cutoff;
    s.frame.car_dist = s.frame.progress;
    assert_eq!(behind(&mut s).expired, 1);
    assert_eq!(s.state(0), State::Gone);

    let mut s = Scene::new();
    s.frame.progress = LAP - s.t.return_cutoff - 0.001;
    s.frame.car_dist = s.frame.progress;
    assert_eq!(behind(&mut s).returned, 1);

    let mut s = Scene::new();
    s.fleet.cars[0].respawns = 0;
    assert_eq!(behind(&mut s).expired, 1);
    assert_eq!(s.fleet.cars[0].energy, 1.0);
}

// ---- S-5: 検算との突き合わせ

/// 数を文字列に変えてから読む。
/// 既定の `serde_json` は、小数の最後の1ビットがずれることがあり、位置がちょうど同じになる場面で結果が変わる。
fn exact(json: &str) -> Value {
    let mut out = String::with_capacity(json.len() * 2);
    let (mut text, mut escaped, mut number) = (false, false, false);
    for c in json.chars() {
        let digit =
            !text && (c.is_ascii_digit() || "+-.".contains(c) || (number && "eE".contains(c)));
        if digit != number {
            out.push('"');
            number = digit;
        }
        out.push(c);
        if c == '"' && !escaped {
            text = !text;
        }
        escaped = text && c == '\\' && !escaped;
    }
    serde_json::from_str(&out).unwrap()
}

fn number(value: &Value) -> f64 {
    value.as_str().unwrap().parse().unwrap()
}

fn count(value: &Value) -> u16 {
    value.as_str().unwrap().parse().unwrap()
}

fn yes(value: &Value) -> bool {
    value.as_bool().unwrap()
}

fn indices(value: &Value) -> Vec<usize> {
    let items = value.as_array().unwrap().iter();
    items.map(|v| usize::from(count(v))).collect()
}

fn ghost(value: &Value) -> Ghost {
    Ghost {
        pos: number(&value["pos"]),
        state: match value["state"].as_str().unwrap() {
            "app" => State::Approach,
            "wait" => State::Wait,
            "pass" => State::Pass,
            "link" => State::Link,
            "tgt" => State::Target,
            "behind" => State::Behind,
            "gone" => State::Gone,
            other => panic!("知らない状態 {other}"),
        },
        wait: count(&value["wait"]),
        energy: number(&value["energy"]),
        respawns: count(&value["respawns"]) as u8,
        miss_at: (!value["miss_at"].is_null()).then(|| number(&value["miss_at"])),
        arrived: yes(&value["arrived"]),
        back_in: count(&value["back_in"]),
    }
}

fn ghosts(value: &Value) -> [Ghost; CARS] {
    let cars: Vec<Ghost> = value["cars"]
        .as_array()
        .unwrap()
        .iter()
        .map(ghost)
        .collect();
    cars.try_into().unwrap()
}

/// 位置は 0.001 mm、エネルギーは 0.000001 本まで。ほかは完全に一致。
fn same_ghosts(ours: &[Ghost; CARS], theirs: &[Ghost; CARS], at: &str) {
    for (i, (a, b)) in ours.iter().zip(theirs).enumerate() {
        let near = (a.pos - b.pos).abs() <= 1e-6 && (a.energy - b.energy).abs() <= 1e-6;
        let rest = Ghost {
            pos: b.pos,
            energy: b.energy,
            ..*a
        };
        assert!(near && rest == *b, "{at} 過去車 {i}\n  {a:?}\n  {b:?}");
    }
}

fn replay(scene: &Value) -> usize {
    let name = scene["name"].as_str().unwrap();
    let t = Tuning::load().unwrap();
    let race = Race::new(t, Era::Y1980).unwrap();
    let mut car = *race.car();
    let start = &scene["start"];
    let cars = ghosts(start);

    // 周の始めの状態は、ゲームが作る物とも比べる。検算が「いない」とした過去車だけは、消しておく。
    let mut fleet = Fleet::new(&t, cars.map(|c| c.miss_at));
    for (ours, theirs) in fleet.cars.iter_mut().zip(&cars) {
        if theirs.state == State::Gone {
            (ours.state, ours.energy) = (State::Gone, 0.0);
        }
    }
    same_ghosts(&fleet.cars, &cars, &format!("{name} 始め"));
    fleet.cars = cars;
    car.gauge = number(&start["gauge"]);
    car.nitro_left = count(&start["nitro_left"]);

    let ticks = scene["ticks"].as_array().unwrap();
    let mut progress = 0.0;
    for (tick, row) in ticks.iter().enumerate() {
        let (input, want) = (&row["in"], &row["out"]);
        let at = format!("{name} {tick} 回め");
        // 1. 入力
        if yes(&input["nitro"]) {
            assert!(nitro::press(&mut car, &t), "{at}: 焚けない");
            fleet.target(&t, progress);
        }
        // 2. 残りの回数だけを減らす。
        let burning = car.nitro_left > 0;
        nitro::burn(&mut car, &t);
        // 5〜10. 検算は左右を持たないので、狙いだけが重なる。
        progress = number(&input["progress"]);
        let fit: Vec<bool> = input["fit"].as_array().unwrap().iter().map(yes).collect();
        let frame = Frame {
            progress,
            d: number(&input["d"]),
            car_dist: progress,
            fit: fit.try_into().unwrap(),
            in_band: yes(&input["in_band"]),
            lateral: fleet
                .cars
                .map(|c| if c.state == State::Target { 0.0 } else { APART }),
            nitro: burning,
            length: race.track().length(),
            ..Frame::default()
        };
        fleet.step(&t, frame, &mut car.gauge);

        same_ghosts(&fleet.cars, &ghosts(want), &at);
        assert_eq!(fleet.train.links, indices(&want["train"]), "{at}: 列");
        assert_eq!(fleet.train.waiting, indices(&want["queue"]), "{at}: 待ち");
        let counts = [car.nitro_left, fleet.train.outside, fleet.train.cooldown];
        let wanted = ["nitro_left", "off", "relink_in"].map(|key| count(&want[key]));
        assert_eq!(counts, wanted, "{at}: ニトロ、外れ、連結し直し");
        let gauge = number(&want["gauge"]);
        assert!((car.gauge - gauge).abs() <= 1e-6, "{at}: ゲージ");
    }
    ticks.len()
}

#[test]
fn s5_every_tick_matches_the_balance_check() {
    let Some(dir) = std::env::var_os("PR88_TRACE_DIR") else {
        eprintln!("PR88_TRACE_DIR が無いので、検算とは比べていない");
        return;
    };
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("PR88_TRACE_DIR {dir:?}: {e}"))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    let mut total = 0;
    let mut sections = Vec::new();
    for path in &files {
        let scene = exact(&std::fs::read_to_string(path).unwrap());
        let name = scene["name"].as_str().unwrap();
        assert_eq!(path.file_stem().unwrap(), name);
        let ticks = replay(&scene);
        assert!(ticks > 0, "{name}: 回が無い");
        total += ticks;
        sections.push(name[..2].to_owned());
    }
    sections.dedup();
    assert_eq!(sections, ["12", "13", "15"], "場面の節が足りない");
    println!("{} 場面、{total} 回が一致", files.len());
}

#[test]
fn s5_numbers_are_read_to_the_last_bit() {
    let source = r#"{"a\"1":-1.5e-7,"b":[0.1,29.999999999999996],"c":"x 1.5","d":3}"#;
    let value = exact(source);
    assert_eq!(number(&value["a\"1"]), -1.5e-7);
    assert_eq!(number(&value["b"][1]), 29.999999999999996);
    assert_eq!(
        (value["c"].as_str(), count(&value["d"])),
        (Some("x 1.5"), 3)
    );
}
