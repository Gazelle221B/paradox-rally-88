//! 走行時の描画に使う相棒の値を読む。自動運転は人の試遊の代わりにはしない。
use super::*;
use rally::{EventKind, mishap::Cause, pilot::Skill};
const DT: f32 = 1. / 60.;

fn driver(skill: Skill, seed: u64) -> Drive {
    let mut start = Start::load().unwrap();
    start.set("first88", "off").unwrap();
    start.set("laps", "2").unwrap();
    start.pilot = Some(skill);
    start.seed = seed;
    if skill != Skill::Ideal {
        start.set("assist", "off").unwrap();
    }
    start.mute = true;
    let mut d = Drive::new(start).unwrap();
    d.begin();
    d
}

#[test]
fn pause_hides_live_freezes_the_doll_and_retry_forgets_the_first_closeup() {
    let mut d = driver(Skill::Ideal, 88);
    for _ in 0..3800 {
        d.advance(DT);
        if d.show.pose.lean > 0.8 {
            break;
        }
    }
    assert!(d.on_air() && d.show.pose.lean > 0.8);
    let (pose, clock) = (d.show.pose, d.show.clock);
    d.blur();
    for _ in 0..120 {
        d.advance(DT);
        assert_eq!(d.show.pose, pose);
        assert_eq!(d.show.clock, clock);
        assert!(!d.on_air());
    }
    d.begin();
    while d.count > 1 {
        d.advance(DT);
        assert_eq!(d.show.pose, pose);
        assert!(!d.on_air());
    }
    d.advance(DT);
    assert!(d.on_air());
    d.blur();
    d.key("KeyR", true);
    assert!(!d.on_air());
    assert_eq!(d.show.clock, 0.);
    assert_eq!(d.show.pose.lean, 0.);
    assert_eq!(d.show.sheets.len(), 0);
    let mut zoomed = false;
    for _ in 0..3200 {
        d.advance(DT);
        if d.zoom() > 0.99 {
            zoomed = true;
            break;
        }
    }
    assert!(zoomed);
    d.start.gentle = true;
    assert_eq!(d.zoom(), 0.);
}

#[test]
fn c10_retracts_on_both_open_edges_even_without_a_forecast() {
    // 遊べる2時代の路肩は閉じている。開いた区間だけ別に走らせる。
    let t = rally::tuning::Tuning::load().unwrap();
    for side in [-1., 1.] {
        let mut race = Race::at(t, rally::track::Era::FarFuture, 100., 24.).unwrap();
        race.release();
        let music = crate::buddy::Heard {
            serial: 5,
            links: 3,
            live: true,
            ..Default::default()
        };
        let mut show = Show::default();
        for _ in 0..40 {
            show.advance(DT, music, &race);
        }
        assert!(show.pose.lean > 0.99);
        for _ in 0..270 {
            race.step(rally::Controls {
                steer: side,
                throttle: 1.,
                ..Default::default()
            });
            show.events(&race);
            show.advance(DT, music, &race);
            if race.phase() == Phase::Blackout {
                break;
            }
        }
        assert_eq!(race.last_mishap().map(|e| e.cause), Some(Cause::Fall));
        assert_eq!(show.pose.lean, 0.);
        assert!(!show.live);
        assert_eq!(show.scatter(), 0.);
    }
}

#[test]
fn c10_never_shows_a_passenger_outside_at_a_mishap() {
    let cases = std::env::var("PR88_M3_CASES")
        .ok()
        .and_then(|n| n.parse::<u32>().ok())
        .unwrap_or(12);
    let (
        mut crashes,
        mut falls,
        mut resets,
        mut outside,
        mut lead,
        mut any,
        mut rear,
        mut started,
        mut frames,
    ) = (0, 0, 0, 0, 0, 0, 0, 0, 0u64);
    for seed in 0..cases {
        let mut d = driver(
            Skill::Human(f64::from(seed % 9) / 10.),
            u64::from(seed) + 88,
        );
        let horizon = usize::from(d.race.tuning().peril_ticks);
        let mut history = std::collections::VecDeque::with_capacity(horizon);
        // 一定間隔で運転を交代する。ブレーキの踏み忘れ、切りすぎ、
        // 反対方向への修正、ニトロと復帰を、実際のキーだけで起こす。
        let mut saved = None;
        let mut mistakes = 0;
        let mut next = 900 + (seed * 47) % 950;
        let mut release = 0;
        for i in 0..12_000 {
            if i >= next && d.state() == "running" && d.pilot.is_some() {
                saved = d.pilot.take();
                let mode = (seed + mistakes * 3) % 8;
                d.key("KeyW", true);
                if mode <= 4 {
                    d.key(if mode % 2 == 0 { "KeyA" } else { "KeyD" }, true);
                }
                if mode == 3 || mode == 4 {
                    d.key("ShiftLeft", true);
                }
                if mode == 7 {
                    d.key("KeyR", true);
                }
                release = i + if mode == 7 {
                    1
                } else {
                    65 + ((seed + mistakes) * 19) % 103
                };
                next = i + 410 + ((seed + mistakes * 19) * 31) % 135;
                mistakes += 1;
            } else if saved.is_some() && (i >= release || d.state() != "running") {
                for key in ["KeyA", "KeyD", "KeyW", "ShiftLeft", "KeyR"] {
                    d.key(key, false);
                }
                d.pilot = saved.take();
            }
            let before = d.show.pose.lean;
            let running = d.race.phase() == Phase::Running;
            d.advance(DT);
            frames += 1;
            if d.race.phase() == Phase::Finished {
                break;
            }
            started += u32::from(before == 0. && d.show.pose.lean > 0.);
            if !running {
                history.clear();
                continue;
            }
            for e in d.race.events() {
                if let EventKind::Mishap(m) = e.kind {
                    outside += u32::from(d.show.pose.lean != 0.);
                    assert_eq!(
                        d.show.pose.lean, 0.,
                        "seed={seed}, {:?}, {}",
                        m.cause, e.number
                    );
                    assert!(!d.on_air());
                    match m.cause {
                        Cause::Crash => {
                            crashes += 1;
                            lead += u32::from(
                                history.len() == horizon && history.front() == Some(&true),
                            );
                            any += u32::from(history.iter().any(|v| *v));
                            rear += u32::from(before > 0.);
                            assert!(d.show.scatter_left > 0.);
                        }
                        Cause::Fall => falls += 1,
                        Cause::Reset => resets += 1,
                    }
                }
            }
            if history.len() == horizon {
                history.pop_front();
            }
            history.push_back(d.race.peril());
        }
    }
    eprintln!(
        "C10/C11 cases={cases} frames={frames} starts={started} crashes={crashes} falls={falls} resets={resets} outside={outside} lean_before_crash={rear} predicted_at_horizon={lead} predicted_any_in_window={any}"
    );
    assert!(crashes > 0 && started > 0 && resets > 0);
    if cases >= 12 {
        assert!(rear > 0, "事故直前まで車外にいた試走が要る");
    }
}
