//! 補助の3段階(S-17)。どれも、本物の `Race::step` を通す。

use rally::assist::Assist;
use rally::car::Car;
use rally::envelope::Envelope;
use rally::pilot::{Pilot, Skill};
use rally::track::{Era, Track};
use rally::tuning::{MPH, Table, Tuning};
use rally::{Controls, EventKind, Phase, Race};
use serde_json::Value;

const GAS: Controls = Controls {
    throttle: 1.0,
    brake: 0.0,
    steer: 0.0,
    analog: true,
    drift: false,
    nitro: false,
    reset: false,
    horn: false,
};

fn tuning() -> Tuning {
    Tuning::load().unwrap()
}

fn start(id: &str) -> f64 {
    let track = Track::new(&tuning()).unwrap();
    let mut sections = track.sections().iter();
    sections.find(|s| s.id == id).unwrap().start
}

fn running(era: Era, dist: f64, mph: f64, assist: Assist, first88: bool) -> Race {
    let mut race = Race::at(tuning(), era, dist, mph * MPH).unwrap();
    assert!(race.set_assist(assist, first88));
    race.release();
    race
}

/// 検算の、理想の1周の秒。
fn ideal(era: Era) -> f64 {
    let source = include_str!("../../../tools/balance/track_out.json");
    let balance: Value = serde_json::from_str(source).unwrap();
    let mut rows = balance["eras"].as_array().unwrap().iter();
    let row = rows.find(|row| row["id"] == era.id()).unwrap();
    row["ideal"].as_f64().unwrap()
}

/// アクセルは踏んだまま、舵だけを自動運転に任せる。初回の88アシストは切る。
#[test]
fn s17_easy_reaches_88_with_the_throttle_held_and_only_the_wheel() {
    for (first, second) in [(Era::Y1980, Era::Ancient), (Era::Ancient, Era::Y1980)] {
        for skill in [Skill::Ideal, Skill::Human(1.0), Skill::Human(0.0)] {
            let mut race = Race::new(tuning(), first).unwrap();
            assert!(race.set_assist(Assist::Easy, false));
            let mut pilot = Pilot::new(skill, 17);
            race.release();
            for era in [first, second] {
                assert_eq!((race.phase(), race.era()), (Phase::Running, era));
                let (mut scrapes, mut widest) = (0, 0.0_f64);
                while race.phase() == Phase::Running {
                    let controls = Controls {
                        steer: pilot.controls(&race).steer,
                        ..GAS
                    };
                    for event in race.step(controls) {
                        scrapes += u32::from(event.kind == EventKind::ScrapeStarted);
                    }
                    widest = widest.max(race.car().n.abs());
                    // クラッシュも落下も、しない。
                    assert_eq!(race.last_mishap(), None, "{era:?} {skill:?}");
                }
                let passage = race.last_passage().unwrap();
                let slower = 100.0 * (passage.seconds / ideal(era) - 1.0);
                println!(
                    "S-17 {era:?} {skill:?}: {:.2} 秒(理想より {slower:+.1}%) / {:.2} mph / こすり {scrapes} / 中心線から最大 {widest:.2} m",
                    passage.seconds,
                    passage.speed / MPH,
                );
                assert!(passage.success, "{era:?} {skill:?} {passage:?}");
                if skill == Skill::Ideal {
                    // GDD の「4.1〜4.9% 遅い」。
                    assert!((4.0..5.1).contains(&slower), "{era:?} {slower}");
                    assert_eq!(scrapes, 0);
                }
                race.release();
            }
        }
    }
}

/// キーでも同じ。押すか離すかだけで、離している間はハンドル戻しが効く。
#[test]
fn s17_holds_with_keys_too() {
    for era in [Era::Y1980, Era::Ancient] {
        let mut race = running(era, 0.0, 88.0, Assist::Easy, false);
        let mut pilot = Pilot::new(Skill::Ideal, 0);
        let mut scrapes = 0;
        while race.phase() == Phase::Running {
            // いまの舵より足りなければ押し、足りていれば離す。
            let short = pilot.controls(&race).steer - race.car().steer;
            let controls = Controls {
                steer: if short.abs() > 0.05 {
                    short.signum()
                } else {
                    0.0
                },
                analog: false,
                ..GAS
            };
            for event in race.step(controls) {
                scrapes += u32::from(event.kind == EventKind::ScrapeStarted);
            }
            assert_eq!(race.last_mishap(), None, "{era:?}");
        }
        let passage = race.last_passage().unwrap();
        println!(
            "S-17 {era:?} キー: {:.2} 秒 / {:.2} mph / こすり {scrapes}",
            passage.seconds,
            passage.speed / MPH
        );
        assert!(passage.success);
    }
}

/// 補助が無ければ、同じ運転は、第1コーナーを曲がれない。
#[test]
fn without_help_the_held_throttle_hits_the_wall() {
    for assist in [Assist::Normal, Assist::Off] {
        let mut race = running(Era::Y1980, 0.0, 88.0, assist, true);
        let mut pilot = Pilot::new(Skill::Ideal, 0);
        let mut touched = false;
        while race.phase() == Phase::Running && !touched {
            let steer = pilot.controls(&race).steer;
            race.step(Controls { steer, ..GAS });
            touched = race.car().touching || race.last_mishap().is_some();
        }
        assert!(touched && race.car().progress < start("C"));
    }
}

/// 上限を超えない間は、何もしない。超える回に、アクセルを切り、上限に合わせる。
#[test]
fn the_automatic_brake_waits_for_the_limit_and_then_follows_it() {
    let tuning = tuning();
    let track = Track::new(&tuning).unwrap();
    let limit = Envelope::eased(&tuning, &track, Era::Y1980, 0.95, 0.80);
    let mut race = running(Era::Y1980, 0.0, 88.0, Assist::Easy, false);
    let mut plain = running(Era::Y1980, 0.0, 88.0, Assist::Off, false);
    let mut free = 0;
    let mut braked = 0;
    while race.car().dist < start("B") {
        let before = race.car().v;
        race.step(GAS);
        plain.step(GAS);
        if race.car() == plain.car() {
            free += 1;
            assert_eq!(braked, 0);
        } else {
            braked += u32::from(race.car().v < before);
        }
        assert!(race.car().v <= limit.speed(race.car().dist) + 1e-9);
    }
    println!("出口直線: そのまま {free} 回、ブレーキ {braked} 回");
    // 検算の「踏み始めるのはドロップの 2.5 秒後」。
    assert!((f64::from(free) / 60.0 - 2.5).abs() < 0.1, "{free}");
    assert!(braked > 60);
}

#[test]
fn the_stronger_brake_wins_and_light_braking_is_topped_up() {
    let at = start("B") - 40.0;
    let after = |assist, brake| {
        let mut race = running(Era::Y1980, at, 88.0, assist, false);
        race.step(Controls { brake, ..GAS });
        race.car().v
    };
    // 遅すぎるので、全力で踏む。人が軽く踏んでいても、同じ。
    let full = after(Assist::Off, 1.0);
    for brake in [0.0, 0.3, 1.0] {
        assert!((after(Assist::Easy, brake) - full).abs() < 1e-12);
    }
    // 上限より遅ければ、人のブレーキがそのまま効く。
    let slow = |assist| {
        let mut race = running(Era::Y1980, 20.0, 40.0, assist, false);
        race.step(Controls { brake: 0.4, ..GAS });
        *race.car()
    };
    assert_eq!(slow(Assist::Easy), slow(Assist::Off));
}

/// 向きのずれ `psi` で直線に置き、`ticks` 回あとの車を返す。
fn turned(psi: f64, analog: bool, assist: Assist, ticks: u32) -> (Car, Car) {
    // `psi` は外から書けないので、舵を切って作る。
    let mut race = running(Era::Y1980, start("J") + 5.0, 30.0, assist, false);
    while race.car().psi.abs() < psi.abs() {
        race.step(Controls {
            steer: 0.3 * psi.signum(),
            analog,
            ..GAS
        });
    }
    let before = *race.car();
    for _ in 0..ticks {
        race.step(Controls { analog, ..GAS });
    }
    assert!(!race.car().touching);
    (before, *race.car())
}

/// 舵から手を離すと、0.5 秒で、向きのずれが半分になる。左右も同じ。
#[test]
fn letting_go_of_the_wheel_straightens_the_car() {
    for side in [1.0, -1.0] {
        let (before, after) = turned(side * 0.1, true, Assist::Easy, 30);
        assert!((after.psi / before.psi - 0.5).abs() < 0.01, "{after:?}");
        // キーでは、切っていた舵が戻るまでのぶん、遅れて始まる。行き過ぎて、逆を向くことはない。
        let (before, after) = turned(side * 0.1, false, Assist::Easy, 90);
        assert!(after.psi * side > 0.0 && after.psi.abs() < 0.3 * before.psi.abs());
        for assist in [Assist::Normal, Assist::Off] {
            let (before, after) = turned(side * 0.1, true, assist, 30);
            assert_eq!(before.psi, after.psi);
        }
    }
}

/// 道なりに曲がる手伝いはしない。切らなければ、コーナーの外の壁に着く。
#[test]
fn letting_go_does_not_steer_around_a_corner() {
    let mut race = running(Era::Y1980, start("B") + 2.0, 40.0, Assist::Easy, false);
    while !race.car().touching && race.last_mishap().is_none() {
        race.step(GAS);
        assert!(race.car().dist < start("C"), "曲がり切った");
    }
    // 左コーナーなので、外は右。
    let car = race.last_mishap().map_or(*race.car(), |m| m.before);
    assert!(car.n < 0.0);
}

/// ドリフトのボタンだけを押しても、補助の舵で後ろが流れ出すことはない。
#[test]
fn the_drift_button_alone_does_not_start_a_slide() {
    let mut race = running(Era::Y1980, start("J"), 30.0, Assist::Easy, false);
    for i in 0..60 {
        race.step(Controls {
            steer: if i < 5 { 0.4 } else { 0.0 },
            drift: i >= 6,
            ..GAS
        });
    }
    assert!(race.car().psi > 0.0);
    assert_eq!(race.car().slip, 0.0);
}

/// 最終直線の入口から全開で走り、ゲートの結果を返す。
fn gate(era: Era, mph: f64, assist: Assist, first88: bool) -> rally::lap::Passage {
    let mut race = running(era, start("J"), mph, assist, first88);
    while race.phase() == Phase::Running {
        race.step(GAS);
    }
    race.last_passage().unwrap()
}

#[test]
fn the_first_gate_can_be_reached_from_a_standstill_only_with_the_first_help() {
    for era in [Era::Y1980, Era::Ancient] {
        assert!(gate(era, 0.0, Assist::Easy, true).success);
        let plain = gate(era, 0.0, Assist::Off, false);
        assert!(!plain.success);
        // 印だけ、段階だけでは、効かない。
        assert_eq!(gate(era, 0.0, Assist::Easy, false), plain);
        assert_eq!(gate(era, 0.0, Assist::Normal, true), plain);
        assert_eq!(gate(era, 0.0, Assist::Off, true), plain);
    }
}

/// 効くのは、最終直線の中だけ。2周目には効かない。
#[test]
fn the_first_help_ends_at_the_first_gate_and_stays_on_the_final_straight() {
    let pair =
        |dist, mph| [true, false].map(|first| running(Era::Y1980, dist, mph, Assist::Easy, first));
    let [mut helped, mut plain] = pair(start("C"), 30.0);
    for _ in 0..60 {
        helped.step(GAS);
        plain.step(GAS);
        assert_eq!(helped.car(), plain.car());
    }

    let mut pairs = pair(start("J") + 170.0, 88.0);
    let mut pilots = [0, 1].map(|_| Pilot::new(Skill::Ideal, 0));
    let mut seconds = [0.0; 2];
    for i in 0..2 {
        let (race, pilot) = (&mut pairs[i], &mut pilots[i]);
        for _ in 0..2 {
            while race.phase() == Phase::Running {
                race.step(pilot.controls(race));
            }
            race.release();
        }
        let passage = race.last_passage().unwrap();
        assert_eq!(passage.lap, 2);
        seconds[i] = passage.seconds;
    }
    assert_eq!(seconds[0], seconds[1]);
}

#[test]
fn the_help_is_off_unless_chosen_and_fixed_once_the_race_starts() {
    let mut race = Race::new(tuning(), Era::Y1980).unwrap();
    assert_eq!(race.assist(), Assist::Off);
    for assist in [Assist::Normal, Assist::Off, Assist::Easy] {
        assert!(race.set_assist(assist, true));
        assert_eq!(race.assist(), assist);
    }
    race.release();
    assert!(!race.set_assist(Assist::Off, false));
    assert_eq!(race.assist(), Assist::Easy);
}

/// 値は、調整値の表から来る。
#[test]
fn the_help_follows_the_tuning() {
    let lap = |name: &str, value: f64| {
        let mut table = Table::load().unwrap();
        table.set(name, value).unwrap();
        let mut race = Race::at(table.tuning().unwrap(), Era::Y1980, start("J"), 5.0).unwrap();
        race.set_assist(Assist::Easy, true);
        race.release();
        for i in 0..60 {
            let steer = if i < 10 { 0.1 } else { 0.0 };
            race.step(Controls { steer, ..GAS });
        }
        *race.car()
    };
    let usual = lap("ハンドル戻しの速さ", 0.5);
    assert_ne!(lap("ハンドル戻しの速さ", 1.0).psi, usual.psi);
    assert_ne!(lap("初回の88アシスト", 20.0).v, usual.v);
    let brake = |name: &str, value: f64| {
        let mut table = Table::load().unwrap();
        table.set(name, value).unwrap();
        let mut race = Race::new(table.tuning().unwrap(), Era::Y1980).unwrap();
        race.set_assist(Assist::Easy, false);
        race.release();
        while race.car().dist < start("B") {
            race.step(GAS);
        }
        race.laps().ticks()
    };
    let usual = brake("自動ブレーキ(やさしい)・コーナーの速さ", 95.0);
    assert!(brake("自動ブレーキ(やさしい)・コーナーの速さ", 80.0) > usual);
    assert!(brake("自動ブレーキ(やさしい)・ブレーキの強さ", 50.0) > usual);
}
