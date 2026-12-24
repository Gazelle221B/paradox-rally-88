//! レースの段階、ゲートからトンネル、次の周への流れ、出来事、同じ入力なら同じ結果(S-7)。

use rally::car::{Car, steer_range};
use rally::envelope::Envelope;
use rally::lap::Passage;
use rally::mishap::{Cause, Mishap};
use rally::track::{Era, Track};
use rally::tuning::{MPH, Table, Tuning};
use rally::{Controls, Event, EventKind, Phase, Race};

const GAS: Controls = Controls {
    throttle: 1.0,
    brake: 0.0,
    steer: 0.0,
    analog: false,
    drift: false,
    nitro: false,
    reset: false,
    horn: false,
};

fn tuning() -> Tuning {
    Tuning::load().unwrap()
}

fn with_laps(laps: u16) -> Tuning {
    let mut table = Table::load().unwrap();
    table.set("周回", f64::from(laps)).unwrap();
    table.tuning().unwrap()
}

/// 最終直線の入口から `along` m に、`mph` で置く。
fn final_straight(tuning: Tuning, first: Era, along: f64, mph: f64) -> Race {
    let track = Track::new(&tuning).unwrap();
    let entry = track.sections().iter().find(|s| s.id == "J").unwrap().start;
    Race::at(tuning, first, entry + along, mph * MPH).unwrap()
}

fn kinds(events: &[Event]) -> Vec<EventKind> {
    events.iter().map(|event| event.kind).collect()
}

/// 全開で直線を走り、ゲートを通った回の出来事を返す。
fn to_the_gate(race: &mut Race) -> Vec<EventKind> {
    assert_eq!(race.phase(), Phase::Running);
    for _ in 0..60 * 60 {
        race.step(GAS);
        if race.phase() != Phase::Running {
            return kinds(race.events());
        }
    }
    panic!("1分たっても、ゲートに着かない");
}

/// 中心線を追う、試験だけの運転。人と同じ入力だけを出す。
struct Driver([(Era, Envelope); 2]);

impl Driver {
    fn new(race: &Race) -> Self {
        let envelope = |era| (era, Envelope::new(race.tuning(), race.track(), era));
        Self([Era::Y1980, Era::Ancient].map(envelope))
    }

    fn controls(&self, race: &Race) -> Controls {
        let (car, tuning) = (race.car(), race.tuning());
        let road = race.track().road(race.era(), car.s);
        let (_, envelope) = self.0.iter().find(|(era, _)| *era == race.era()).unwrap();
        let slow = car.v > 0.92 * envelope.speed(car.dist + car.v * 0.1);
        let curvature = road.curvature - 0.02 * car.n - 0.25 * car.psi;
        let angle = libm::atan(curvature * tuning.wheelbase);
        Controls {
            throttle: if slow { 0.0 } else { 1.0 },
            brake: if slow { 1.0 } else { 0.0 },
            steer: angle / (steer_range(tuning, car.v) * tuning.steer_angle),
            analog: true,
            ..Controls::default()
        }
    }
}

#[test]
fn nothing_moves_until_the_count_is_over() {
    let mut race = Race::new(tuning(), Era::Y1980).unwrap();
    let before = *race.car();
    assert_eq!(before, Car::start(race.track(), race.tuning()));
    let all = Controls {
        steer: 1.0,
        drift: true,
        nitro: true,
        reset: true,
        horn: true,
        ..GAS
    };
    for _ in 0..200 {
        assert!(race.step(all).is_empty());
    }
    assert_eq!((race.phase(), race.car()), (Phase::Countdown, &before));
    assert_eq!((race.laps().number(), race.laps().ticks()), (1, 0));
    assert_eq!(race.last_passage(), None);

    // カウントの間に押したニトロは、残らない。
    race.release();
    assert_eq!(race.phase(), Phase::Running);
    let started = EventKind::LapStarted {
        lap: 1,
        era: Era::Y1980,
    };
    assert_eq!(kinds(race.step(GAS)), [started]);
    assert_eq!((race.laps().ticks(), race.car().gauge), (1, 1.0));
    assert!(race.car().dist > 0.6);
    // 走っている間の合図は、何もしない。
    let running = bits(&race);
    race.release();
    assert_eq!(bits(&race), running);
    assert!(race.step(GAS).is_empty());
}

#[test]
fn eras_alternate_from_the_chosen_one_and_the_lap_count_is_a_setting() {
    for (first, second, laps) in [
        (Era::Y1980, Era::Ancient, 5),
        (Era::Ancient, Era::Y1980, 5),
        (Era::Y1980, Era::Ancient, 2),
        (Era::Ancient, Era::Y1980, 1),
    ] {
        let mut race = final_straight(with_laps(laps), first, 170.0, 90.0);
        let driver = Driver::new(&race);
        for lap in 1..=laps {
            race.release();
            let era = if lap % 2 == 1 { first } else { second };
            assert_eq!((race.laps().number(), race.era()), (lap, era));
            let mut seen = Vec::new();
            while race.phase() == Phase::Running {
                let controls = driver.controls(&race);
                seen.extend(kinds(race.step(controls)));
            }
            assert_eq!(seen[0], EventKind::LapStarted { lap, era });
            let passage = race.last_passage().unwrap();
            assert_eq!((passage.lap, passage.last), (lap, lap == laps));
            assert!(seen.contains(&EventKind::Gate(passage)));
            let last = [Phase::Tunnel, Phase::Finished][usize::from(lap == laps)];
            assert_eq!(race.phase(), last);
        }
    }
}

/// 舵とペダルだけで、既定の5周を、縁に触れずに走り切れる。
#[test]
fn a_whole_race_can_be_driven_with_the_controls() {
    let mut race = Race::new(tuning(), Era::Y1980).unwrap();
    let driver = Driver::new(&race);
    race.release();
    let mut events = Vec::new();
    for _ in 0..60 * 60 * 10 {
        let controls = driver.controls(&race);
        events.extend_from_slice(race.step(controls));
        let car = race.car();
        let half = race.track().road(race.era(), car.s).half_width;
        assert!(car.n.abs() < half - 1.0, "{car:?}");
        match race.phase() {
            Phase::Tunnel => race.release(),
            Phase::Finished => break,
            _ => {}
        }
    }
    assert_eq!(race.phase(), Phase::Finished);

    let mut passages: Vec<Passage> = Vec::new();
    let mut events = events.iter().enumerate().map(|(i, event)| {
        assert_eq!(event.number as usize, i);
        event.kind
    });
    for lap in 1..=5 {
        let era = [Era::Ancient, Era::Y1980][usize::from(lap % 2)];
        assert_eq!(events.next(), Some(EventKind::LapStarted { lap, era }));
        assert_eq!(events.next(), Some(EventKind::BowlEntered));
        assert_eq!(events.next(), Some(EventKind::FinalStraightEntered));
        let Some(EventKind::Gate(passage)) = events.next() else {
            panic!("{lap} 周目に、ゲートの知らせが無い");
        };
        println!(
            "{lap} 周目 {era:?} {:.3} 秒 {:.2} mph",
            passage.seconds,
            passage.speed / MPH
        );
        assert!(passage.success);
        passages.push(passage);
    }
    assert_eq!(events.next(), Some(EventKind::Finished));
    assert_eq!(events.next(), None);
    // 古代は滑るので、80年代より遅い。
    assert!(passages[1].seconds > passages[0].seconds + 4.0);
    let total: u32 = passages.iter().map(Passage::millis).sum();
    assert_eq!(race.laps().total_millis(), total);
}

#[test]
fn the_gate_leads_to_the_tunnel_and_the_tunnel_to_the_next_lap() {
    for (mph, success, exit) in [(55.0, true, 88.0), (10.0, false, 50.0)] {
        let mut race = final_straight(tuning(), Era::Y1980, 0.0, mph);
        race.release();
        let events = to_the_gate(&mut race);
        let passage = race.last_passage().unwrap();
        assert_eq!(passage.success, success);
        assert_eq!(events, [EventKind::Gate(passage)]);

        // 周の番号と時代は、もう次。車は、出口の速さで、次の周の始まりに居る。
        assert_eq!(race.phase(), Phase::Tunnel);
        assert_eq!((race.laps().number(), race.era()), (2, Era::Ancient));
        let gauge = if success { 1.0 } else { 0.0 };
        let waiting = Car::at(race.track(), 0.0, exit * MPH, gauge);
        assert_eq!(race.car(), &waiting);

        // 計測の外。ペダルもニトロも効かない。
        let busy = Controls {
            brake: 0.5,
            drift: true,
            nitro: true,
            reset: true,
            ..GAS
        };
        for _ in 0..500 {
            assert!(race.step(busy).is_empty());
        }
        assert_eq!((race.car(), race.laps().ticks()), (&waiting, 0));
        assert_eq!(race.laps().total_millis(), passage.total_millis);

        race.release();
        assert_eq!((race.phase(), race.car()), (Phase::Running, &waiting));
        let started = EventKind::LapStarted {
            lap: 2,
            era: Era::Ancient,
        };
        assert_eq!(kinds(race.step(GAS)), [started]);
        assert_eq!(race.laps().ticks(), 1);
        assert_eq!(race.last_passage(), Some(passage));
    }
}

/// S-14 のうち、いま在る物。変わるのは、出口の左右位置だけ。
#[test]
fn the_tunnel_only_changes_where_the_car_comes_out() {
    let mut at_gate = final_straight(tuning(), Era::Y1980, 100.0, 80.0);
    at_gate.release();
    to_the_gate(&mut at_gate);
    // 古代の出口直線は 13 × 1.5 m。車の幅 2 m を引いた半分まで。
    let reach = 13.0 * 1.5 / 2.0 - 1.0;
    let out = |turns: &[(f64, u32)]| {
        let mut race = at_gate.clone();
        for &(steer, ticks) in turns {
            for _ in 0..ticks {
                // 筒では、キーでも、押した回から同じ速さで回る。
                assert!(race.step(Controls { steer, ..GAS }).is_empty());
            }
        }
        race.release();
        let car = *race.car();
        assert_eq!(Car { n: 0.0, ..car }, *at_gate.car());
        assert_eq!(race.laps(), at_gate.laps());
        car.n / reach
    };
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} {b}");
    assert_eq!(out(&[]), 0.0);
    assert_eq!(out(&[(0.0, 400)]), 0.0);
    // 毎秒 120 度。45 回で左の壁、90 回で天井、135 回で右の壁、180 回でひと回り。
    near(out(&[(1.0, 15)]), 0.5);
    near(out(&[(1.0, 45)]), 1.0);
    near(out(&[(1.0, 90)]), 0.0);
    near(out(&[(1.0, 135)]), -1.0);
    near(out(&[(1.0, 180)]), 0.0);
    near(out(&[(-1.0, 15)]), -0.5);
    near(out(&[(0.5, 30), (0.0, 77)]), 0.5);
    near(out(&[(1.0, 20), (-1.0, 35)]), -0.5);
    // 範囲の外の入力で、速く回ることはない。
    near(out(&[(9.0, 15)]), 0.5);
    assert_eq!(out(&[(f64::NAN, 15)]), 0.0);
}

/// 角度は、トンネルごとに床から始まる。
#[test]
fn every_tunnel_starts_on_the_floor() {
    let mut race = final_straight(tuning(), Era::Y1980, 100.0, 80.0);
    let driver = Driver::new(&race);
    race.release();
    to_the_gate(&mut race);
    for _ in 0..45 {
        race.step(Controls { steer: 1.0, ..GAS });
    }
    assert!(race.tunnel_angle() > 1.5);
    race.release();
    while race.phase() == Phase::Running {
        let controls = driver.controls(&race);
        race.step(controls);
    }
    assert_eq!((race.phase(), race.tunnel_angle()), (Phase::Tunnel, 0.0));
}

#[test]
fn the_last_gate_finishes_without_a_tunnel() {
    let mut race = final_straight(with_laps(1), Era::Y1980, 0.0, 10.0);
    race.release();
    let events = to_the_gate(&mut race);
    let passage = race.last_passage().unwrap();
    assert_eq!(events, [EventKind::Gate(passage), EventKind::Finished]);
    assert!(passage.last && !passage.success);
    // 最後の周も判定し、未達の罰が入る。
    assert_eq!(race.laps().total_millis(), passage.millis() + 3000);

    let end = bits(&race);
    for _ in 0..100 {
        race.release();
        assert!(race.step(Controls { nitro: true, ..GAS }).is_empty());
    }
    assert_eq!(race.phase(), Phase::Finished);
    assert_eq!(bits(&race), end);
}

/// M0 の3つの条件を、線の上の検算ではなく、レースを通して見る。ニトロは入口から 110 m。
#[test]
fn the_three_gate_conditions_hold_in_the_race() {
    for era in [Era::Y1980, Era::Ancient] {
        for (mph, nitro, success) in [
            (40.0, false, true),
            (30.0, false, false),
            (30.0, true, true),
        ] {
            let mut race = final_straight(tuning(), era, 0.0, mph);
            let fire_at = race.car().dist + 110.0;
            race.release();
            let (mut fired, mut seen) = (false, Vec::new());
            while race.phase() == Phase::Running {
                let press = nitro && !fired && race.car().dist >= fire_at;
                fired |= press;
                let controls = Controls {
                    nitro: press,
                    ..GAS
                };
                seen.extend(kinds(race.step(controls)));
            }
            let passage = race.last_passage().unwrap();
            assert_eq!(passage.success, success, "{era:?} {mph} {nitro}");
            let mut expected = vec![EventKind::LapStarted { lap: 1, era }];
            if nitro {
                expected.push(EventKind::NitroFired);
            }
            expected.push(EventKind::Gate(passage));
            // 効いたままゲートに着いたニトロは、そこで切れる。
            if nitro {
                expected.push(EventKind::NitroEnded);
            }
            assert_eq!(seen, expected);
        }
    }
}

#[test]
fn nitro_reports_its_start_and_its_end_once() {
    let mut race = Race::at(tuning(), Era::Y1980, 10.0, 20.0).unwrap();
    race.release();
    race.step(GAS);
    let press = Controls { nitro: true, ..GAS };
    assert_eq!(kinds(race.step(press)), [EventKind::NitroFired]);
    for _ in 0..105 {
        assert!(race.step(press).is_empty());
    }
    assert_eq!(kinds(race.step(GAS)), [EventKind::NitroEnded]);
    // 空のゲージでは、焚けない。
    assert!(race.step(press).is_empty());
}

#[test]
fn a_scene_outside_the_lap_is_refused() {
    let length = Track::new(&tuning()).unwrap().length();
    for (dist, speed) in [
        (-1.0, 10.0),
        (length, 10.0),
        (f64::NAN, 10.0),
        (5.0, -1.0),
        (5.0, f64::NAN),
        (5.0, f64::INFINITY),
    ] {
        assert!(Race::at(tuning(), Era::Y1980, dist, speed).is_err());
    }
}

#[test]
fn broken_input_never_breaks_the_state() {
    let mut race = Race::new(tuning(), Era::Y1980).unwrap();
    race.release();
    let bad = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -7.0];
    for i in 0..3000 {
        let pick = |every: usize| bad[i / every % bad.len()];
        race.step(Controls {
            throttle: pick(1),
            brake: if i % 90 < 80 { f64::NAN } else { pick(2) },
            steer: pick(3),
            analog: i % 2 == 0,
            drift: i % 50 < 25,
            nitro: true,
            ..Controls::default()
        });
        let car = race.car();
        assert!((-1.0..=1.0).contains(&car.steer));
        for x in [car.s, car.n, car.psi, car.v, car.slip, car.dist] {
            assert!(x.is_finite(), "{car:?}");
        }
        race.release();
    }
}

// ---------------------------------------------------------------- S-7

fn passage_bits(passage: &Passage) -> Vec<u64> {
    let Passage {
        lap,
        seconds,
        speed,
        success,
        last,
        total_millis,
    } = *passage;
    vec![
        lap.into(),
        seconds.to_bits(),
        speed.to_bits(),
        success.into(),
        last.into(),
        total_millis.into(),
    ]
}

fn mishap_bits(mishap: &Mishap) -> Vec<u64> {
    let Mishap { cause, lap, before } = mishap;
    let mut bits = vec![*cause as u64, u64::from(*lap)];
    bits.extend(car_bits(before));
    bits
}

fn event_bits(events: &[Event]) -> Vec<u64> {
    let mut bits = Vec::new();
    for event in events {
        bits.extend([event.number, event.step].map(u64::from));
        match event.kind {
            EventKind::LapStarted { lap, era } => bits.extend([1, u64::from(lap), era as u64]),
            EventKind::NitroFired => bits.push(2),
            EventKind::NitroEnded => bits.push(3),
            EventKind::BowlEntered => bits.push(4),
            EventKind::FinalStraightEntered => bits.push(5),
            EventKind::Gate(passage) => {
                bits.push(6);
                bits.extend(passage_bits(&passage));
            }
            EventKind::Finished => bits.push(7),
            EventKind::ScrapeStarted => bits.push(8),
            EventKind::ScrapeEnded => bits.push(9),
            EventKind::Mishap(mishap) => {
                bits.push(10);
                bits.extend(mishap_bits(&mishap));
            }
            EventKind::Restarted => bits.push(11),
            EventKind::Targeted(_)
            | EventKind::Traffic(_)
            | EventKind::WreckHit(_)
            | EventKind::Notice { .. }
            | EventKind::Speed80 => panic!("単独の走りで過去車のある場面の出来事が出た"),
        }
    }
    bits
}

/// 小数は、ビットの並びのまま。`Car` に値を足すと、ここが通らなくなるので、忘れない。
fn car_bits(car: &Car) -> [u64; 13] {
    let Car {
        s,
        n,
        psi,
        v,
        slip,
        steer,
        dist,
        progress,
        progress_v,
        nitro_left,
        gauge,
        touching,
        blackout,
    } = *car;
    [
        s.to_bits(),
        n.to_bits(),
        psi.to_bits(),
        v.to_bits(),
        slip.to_bits(),
        steer.to_bits(),
        dist.to_bits(),
        progress.to_bits(),
        progress_v.to_bits(),
        gauge.to_bits(),
        nitro_left.into(),
        touching.into(),
        blackout.into(),
    ]
}

/// 動く状態の全部。
fn bits(race: &Race) -> Vec<u64> {
    let laps = race.laps();
    let mut bits = car_bits(race.car()).to_vec();
    bits.extend([
        laps.number().into(),
        laps.ticks().into(),
        laps.total_millis().into(),
        laps.finished().into(),
        race.phase() as u64,
        race.era() as u64,
        race.tunnel_angle().to_bits(),
        race.dropped_events().into(),
        race.reset_hint().into(),
    ]);
    bits.extend(race.last_mishap().iter().flat_map(mishap_bits));
    bits.extend(race.last_passage().iter().flat_map(passage_bits));
    bits
}

/// 1回の入力と、そのあとに `release` を呼ぶか。
type Script = Vec<(Controls, bool)>;

/// 5周ぶんの入力の列。ドリフト、ニトロ、復帰、キーとスティック、壁へ切る所、筒の中の舵を混ぜる。
fn script() -> Script {
    let mut race = Race::new(tuning(), Era::Y1980).unwrap();
    let driver = Driver::new(&race);
    let (mut script, mut held) = (Script::new(), 0);
    for i in 0..60 * 60 * 8 {
        let waiting = matches!(race.phase(), Phase::Countdown | Phase::Tunnel);
        held = if waiting { held + 1 } else { 0 };
        let mut controls = driver.controls(&race);
        controls.drift = i % 700 < 60;
        controls.nitro = i % 900 == 500;
        controls.reset = i % 1000 == 300;
        controls.horn = i % 77 == 0;
        if i % 400 < 150 {
            // キーは、切るか切らないか。
            controls.analog = false;
            controls.steer = controls.steer.signum() * f64::from(controls.steer.abs() > 0.05);
        }
        // 右の壁へ寄せてから、道の幅いっぱいを使って、左の壁へ切り込む。
        match i % 1900 {
            1700..1780 => controls.steer = -1.0,
            1780..1900 => controls.steer = 1.0,
            _ => {}
        }
        if waiting {
            controls.steer = [0.3, 1.0, -0.7][i % 3];
        }
        let release = held == 130;
        script.push((controls, release));
        race.step(controls);
        if release {
            race.release();
        }
        if race.phase() == Phase::Finished {
            script.extend([(controls, true); 5]);
            return script;
        }
    }
    panic!("8分で、5周が終わらない");
}

/// 1回ごとの、状態と出来事。
type Frames = Vec<(Vec<u64>, Vec<u64>)>;

fn play(race: &mut Race, script: &[(Controls, bool)]) -> Frames {
    let play = |&(controls, release): &(Controls, bool)| {
        let events = event_bits(race.step(controls));
        if release {
            race.release();
        }
        (bits(race), events)
    };
    script.iter().map(play).collect()
}

#[test]
fn s7_the_same_input_gives_the_same_bits_every_step() {
    let script = script();
    let fresh = || Race::new(tuning(), Era::Y1980).unwrap();
    let frames = play(&mut fresh(), &script);
    let again = play(&mut fresh(), &script);
    for (i, (a, b)) in frames.iter().zip(&again).enumerate() {
        assert_eq!(a, b, "{i} 回目");
    }
    // 入力の列に、見たい物が実際に入っている。
    let any = |wanted: &dyn Fn(&[u64]) -> bool| frames.iter().any(|(bits, _)| wanted(bits));
    for phase in [
        Phase::Countdown,
        Phase::Blackout,
        Phase::Tunnel,
        Phase::Finished,
    ] {
        assert!(any(&|bits| bits[17] == phase as u64), "{phase:?}");
    }
    assert!(any(&|bits| bits[11] != 0), "こすり");
    let caused = |cause: Cause| {
        let wanted = |events: &[u64]| events.get(2..4) == Some(&[10, cause as u64]);
        frames.iter().any(|(_, events)| wanted(events))
    };
    assert!(caused(Cause::Crash), "クラッシュ");
    assert!(caused(Cause::Reset), "復帰");
    assert!(any(&|bits| bits[10] > 0), "ニトロ");
    assert!(any(&|bits| f64::from_bits(bits[4]) != 0.0), "ドリフト");
    assert!(any(&|bits| f64::from_bits(bits[19]) != 0.0), "筒の中の舵");
}

/// 状態を取り出して入れ直しても、続きは1ビットも変わらない。取り出したあとに元を進めても、影響しない。
#[test]
fn s7_a_restored_state_continues_with_the_same_bits() {
    let script = script();
    let mut race = Race::new(tuning(), Era::Y1980).unwrap();
    let frames = play(&mut race.clone(), &script);
    // 半端な間隔で切り、カウント、走行、暗転、トンネルの途中を含める。
    let (mut done, mut cut) = (0, Vec::new());
    while done < script.len() {
        let next = (done + 97).min(script.len());
        cut.push(race.phase());
        let saved = race.clone();
        play(&mut race, &script[done..next]);
        race = saved;
        let resumed = play(&mut race, &script[done..next]);
        assert!(resumed == frames[done..next], "{done} 回目から");
        done = next;
    }
    for phase in [
        Phase::Countdown,
        Phase::Running,
        Phase::Blackout,
        Phase::Tunnel,
    ] {
        assert!(cut.contains(&phase), "{phase:?}");
    }
}
