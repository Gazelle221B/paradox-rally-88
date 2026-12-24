//! 自動運転。人と同じ入力だけで、`Race::step` を通して走る。

use rally::pilot::{Pilot, Skill};
use rally::track::Era;
use rally::tuning::{MPH, Tuning};
use rally::{Controls, Phase, Race};
use serde_json::Value;

fn race(first: Era) -> Race {
    Race::new(Tuning::load().unwrap(), first).unwrap()
}

/// 1回ごとの入力と、車の位置。
type Run = Vec<(Controls, f64, f64)>;

/// 最初の `laps` 周を走る。
fn drive(first: Era, skill: Skill, seed: u64, laps: u16) -> (Race, Run) {
    let (mut race, mut pilot) = (race(first), Pilot::new(skill, seed));
    let mut run = Run::new();
    race.release();
    for _ in 0..60 * 60 * 10 {
        let controls = pilot.controls(&race);
        race.step(controls);
        run.push((controls, race.car().dist, race.car().n));
        if race.phase() == Phase::Tunnel {
            if race.laps().number() > laps {
                return (race, run);
            }
            race.release();
        }
    }
    panic!("10分で、{laps} 周が終わらない: {skill:?} {seed}");
}

/// 検算の「理想走行」と同じ線と、同じタイム。
#[test]
fn the_ideal_pilot_matches_the_balance() {
    let source = include_str!("../../../tools/balance/track_out.json");
    let balance: Value = serde_json::from_str(source).unwrap();
    for era in Era::ALL {
        let (race, run) = drive(era, Skill::Ideal, 0, 1);
        let mut rows = balance["eras"].as_array().unwrap().iter();
        let row = rows.find(|row| row["id"] == era.id()).unwrap();
        let passage = race.last_passage().unwrap();
        let late = passage.seconds - row["ideal"].as_f64().unwrap();
        let widest = run.iter().map(|(.., n)| n.abs()).fold(0.0, f64::max);
        println!(
            "{era:?}: {:.3} 秒(検算との差 {late:+.3}) / {:.2} mph / 中心線から最大 {widest:.3} m",
            passage.seconds,
            passage.speed / MPH
        );
        assert!(late.abs() < 0.1 && widest < 0.3, "{era:?}");
        assert!(passage.success && race.last_mishap().is_none());
    }
}

#[test]
fn the_seed_decides_a_human_and_does_not_touch_the_ideal() {
    let run = |skill, seed| drive(Era::Y1980, skill, seed, 1).1;
    let human = Skill::Human(0.4);
    assert!(run(human, 3) == run(human, 3));
    assert!(run(human, 3) != run(human, 4));
    assert!(run(Skill::Ideal, 3) == run(Skill::Ideal, 4));
}

/// 途中で写しても、続きは同じ。別の時代へ移っても、上限を取り違えない。
#[test]
fn a_copied_pilot_continues_the_same_way() {
    let (mut race, mut pilot) = (race(Era::Ancient), Pilot::new(Skill::Human(0.6), 9));
    race.release();
    for _ in 0..1000 {
        race.step(pilot.controls(&race));
    }
    let (mut other, mut copy) = (race.clone(), pilot.clone());
    for _ in 0..60 * 100 {
        let controls = pilot.controls(&race);
        assert_eq!(copy.controls(&other), controls);
        race.step(controls);
        other.step(controls);
        race.release();
        other.release();
        assert_eq!(race.car(), other.car());
    }
    assert!(race.laps().number() > 1);
}

/// 腕前が上がるほど速い。どの腕前でも、周を終える。
#[test]
fn better_humans_are_faster_and_every_human_finishes() {
    for era in [Era::Y1980, Era::Ancient] {
        let mean = |level: f64| {
            let lap = |seed| {
                let (race, run) = drive(era, Skill::Human(level), seed, 1);
                for (controls, ..) in run {
                    assert!((0.0..=1.0).contains(&controls.throttle));
                    assert!((0.0..=1.0).contains(&controls.brake));
                    assert!((-1.0..=1.0).contains(&controls.steer));
                    assert!(!controls.nitro && !controls.drift);
                }
                race.last_passage().unwrap().seconds
            };
            (0..20).map(lap).sum::<f64>() / 20.0
        };
        let [novice, usual, expert] = [0.0, 0.5, 1.0].map(mean);
        println!("{era:?}: 平均 {novice:.2} / {usual:.2} / {expert:.2} 秒");
        assert!(novice > usual && usual > expert);
    }
    // 範囲の外の腕前は、端と同じ。
    let run = |level| drive(Era::Y1980, Skill::Human(level), 1, 1).1;
    assert!(run(7.0) == run(1.0) && run(f64::NAN) == run(0.0));
}

#[test]
fn nothing_is_pressed_unless_the_car_can_move() {
    let (mut race, mut pilot) = (race(Era::Y1980), Pilot::new(Skill::Human(0.5), 1));
    assert_eq!(pilot.controls(&race), Controls::default());
    race.release();
    assert_eq!(pilot.controls(&race).throttle, 1.0);
    race.step(Controls {
        reset: true,
        ..Controls::default()
    });
    assert_eq!(race.phase(), Phase::Blackout);
    assert_eq!(pilot.controls(&race), Controls::default());
}
