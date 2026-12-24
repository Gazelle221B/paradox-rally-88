//! クラッシュ、落下、復帰。車を戻る位置へ移し、暗転を数える。
//! 決まりの正は `docs/features/crash-wreck/design.md`。残骸は hazards で扱う。

use crate::car::Car;
use crate::track::Track;
use crate::tuning::Tuning;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// 壁に、面に垂直な速さ【クラッシュになる速さ】以上で当たった。
    Crash,
    /// 縁の無い所から落ちた。
    Fall,
    /// 復帰のボタンを押した。
    Reset,
}

impl Cause {
    /// 暗転の回数。
    pub fn blackout(self, tuning: &Tuning) -> u16 {
        match self {
            Cause::Crash => tuning.crash_blackout,
            Cause::Fall => tuning.fall_blackout,
            Cause::Reset => tuning.reset_blackout,
        }
    }
}

/// 起きた事故(復帰を含む)。戻ったあとの車は、`Race::car` にある。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mishap {
    pub cause: Cause,
    /// 起きた周。1 から。
    pub lap: u16,
    /// 戻す直前の車。壁に当たった所、縁を越えた所、復帰を押した所にいる。
    pub before: Car,
}

/// 戻ったときの速さ。進んだ距離の最大を、最後に伸ばした回の速さより、速くはならない。
pub fn restart_speed(car: &Car, tuning: &Tuning) -> f64 {
    car.progress_v.min(tuning.restart_speed)
}

/// 車を、戻る位置の中央へ、前を向けて移し、暗転に入れる。ニトロは切れ、ゲージはそのまま。
/// 進んだ距離の最大は、ゲートの手前へ戻しても減らない。
pub(crate) fn settle(car: &mut Car, tuning: &Tuning, track: &Track, cause: Cause) {
    let last = track.length() - tuning.restart_before_gate;
    *car = Car {
        progress: car.progress,
        progress_v: car.progress_v,
        blackout: cause.blackout(tuning),
        ..Car::at(track, car.progress.min(last), 0.0, car.gauge)
    };
}

/// 暗転を1回数える。終わった回に、戻ったときの速さを入れて `true` を返す。
pub(crate) fn wait(car: &mut Car, tuning: &Tuning) -> bool {
    car.blackout = car.blackout.saturating_sub(1);
    let back = car.blackout == 0;
    if back {
        car.v = restart_speed(car, tuning);
    }
    back
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::Boost;
    use crate::lap::Laps;
    use crate::track::Era;
    use crate::tuning::MPH;
    use crate::{Controls, EventKind, Phase, Race};
    use std::f64::consts::PI;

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
    const PRESS: Controls = Controls { reset: true, ..GAS };

    fn tuning() -> Tuning {
        Tuning::load().unwrap()
    }

    fn running(era: Era, dist: f64, speed: f64) -> Race {
        let mut race = Race::at(tuning(), era, dist, speed).unwrap();
        race.release();
        race
    }

    fn start(race: &Race, id: &str) -> f64 {
        let mut sections = race.track.sections().iter();
        sections.find(|s| s.id == id).unwrap().start
    }

    fn kinds(race: &mut Race, controls: Controls) -> Vec<EventKind> {
        race.step(controls).iter().map(|e| e.kind).collect()
    }

    /// 暗転が終わるまで進め、かかった回数を返す。
    fn wait_out(race: &mut Race) -> u32 {
        let mut ticks = 0;
        while race.phase == Phase::Blackout {
            race.step(GAS);
            ticks += 1;
        }
        ticks
    }

    /// 1回で、ゲートの 0.2 m 先まで進みながら、壁へも深く当たる場面。
    /// `gap` は、始めの車と壁のあいだ。
    fn gate_and_wall(gap: f64) -> Race {
        let length = Track::new(&tuning()).unwrap().length();
        let mut race = running(Era::Y1980, length - 0.2, 35.0);
        (race.car.n, race.car.psi) = (5.5 - gap, 0.6);
        race
    }

    #[test]
    fn s4_the_gate_comes_before_a_crash_in_the_same_step() {
        for reset in [false, true] {
            // ゲートを越えてから、壁に当たる。復帰を押していても、周は確定する。
            let mut race = gate_and_wall(0.25);
            let step = race.car.plan(
                &race.tuning,
                &race.track.road(Era::Y1980, race.car.s),
                35.0,
                0.0,
            );
            let hit = crate::sweep::trace(&race.tuning, &race.track, Era::Y1980, &race.car, &step)
                .unwrap();
            assert!(hit.speed > 12.0 && step.ds * hit.part > 0.2);

            let events = kinds(&mut race, Controls { reset, ..GAS });
            let passage = race.last_passage.unwrap();
            let lap = EventKind::LapStarted {
                lap: 1,
                era: Era::Y1980,
            };
            assert_eq!(events, [lap, EventKind::Gate(passage)]);
            assert_eq!((race.phase, race.last_mishap), (Phase::Tunnel, None));
            assert_eq!((race.laps.number(), race.car.blackout), (2, 0));
        }
        // 壁が先なら、ゲートには着いていない。
        let mut race = gate_and_wall(0.05);
        race.step(GAS);
        assert_eq!((race.phase, race.last_passage), (Phase::Blackout, None));
        assert_eq!(race.last_mishap.unwrap().cause, Cause::Crash);
        assert_eq!(race.car.dist, race.track.length() - 80.0);
        // 暗転の時間も周のタイムに入り、80 m を走り直して、ゲートを通る。
        assert_eq!(wait_out(&mut race), 90);
        while race.phase == Phase::Running {
            race.step(GAS);
        }
        let passage = race.last_passage.unwrap();
        assert!(
            !passage.success && passage.seconds > 1.5 + 3.0,
            "{passage:?}"
        );
    }

    #[test]
    fn s4_a_nitro_fired_in_the_crashing_step_is_spent() {
        for reset in [false, true] {
            let mut race = running(Era::Y1980, 100.0, 35.0);
            race.car.gauge = 2.5;
            if !reset {
                (race.car.n, race.car.psi) = (5.4, 1.0);
            }
            let events = kinds(
                &mut race,
                Controls {
                    nitro: true,
                    reset,
                    ..GAS
                },
            );
            let mishap = race.last_mishap.unwrap();
            assert_eq!(
                mishap.cause,
                [Cause::Crash, Cause::Reset][usize::from(reset)]
            );
            // 直前の車には、焚いたばかりのニトロが残っている。
            assert_eq!((mishap.before.nitro_left, mishap.before.gauge), (106, 1.5));
            assert_eq!(
                events[1..],
                [
                    EventKind::NitroFired,
                    EventKind::Mishap(mishap),
                    EventKind::NitroEnded
                ]
            );
            assert_eq!((race.car.nitro_left, race.car.gauge), (0, 1.5));
            // 暗転の間に押しても、使わない。押したことも残らない。
            let nitro = Controls { nitro: true, ..GAS };
            assert!(kinds(&mut race, nitro).is_empty());
            wait_out(&mut race);
            race.step(GAS);
            assert_eq!((race.car.nitro_left, race.car.gauge), (0, 1.5));
        }
    }

    /// 暗転の長さ、時計、戻る位置と速さ。3つとも同じ扱い。
    #[test]
    fn every_mishap_returns_to_the_furthest_point_after_its_blackout() {
        for (era, cause, ticks) in [
            (Era::Y1980, Cause::Crash, 90),
            (Era::Ancient, Cause::Crash, 90),
            (Era::FarFuture, Cause::Fall, 120),
            (Era::Y1980, Cause::Reset, 120),
        ] {
            for (v, back) in [(35.0, 30.0 * MPH), (12.6, 12.6)] {
                let mut race = running(era, 100.0, v);
                for _ in 0..10 {
                    race.step(GAS);
                }
                let mut press = GAS;
                match cause {
                    Cause::Reset => press.reset = true,
                    _ => {
                        let road = race.track.road(era, race.car.s);
                        race.car.n = crate::sweep::reach(&race.tuning, &road, 1.0) - 0.01;
                        (race.car.psi, race.car.v) = (PI / 2.0, v);
                    }
                }
                race.car.gauge = 0.7;
                let clock = race.laps.ticks();
                race.step(press);
                let mishap = race.last_mishap.unwrap();
                assert_eq!((mishap.cause, mishap.lap), (cause, 1));
                assert_eq!(race.phase, Phase::Blackout);
                let expected = Car {
                    progress_v: race.car.progress_v,
                    blackout: ticks,
                    ..Car::at(&race.track, race.car.progress, 0.0, 0.7)
                };
                assert_eq!(race.car, expected);
                assert!(race.car.progress >= mishap.before.dist);

                // 暗転の間は、何を押しても、合図が来ても、動かない。
                let all = Controls {
                    steer: 1.0,
                    nitro: true,
                    drift: true,
                    ..PRESS
                };
                for left in (1..ticks).rev() {
                    assert!(race.step(all).is_empty());
                    race.release();
                    assert_eq!(
                        race.car,
                        Car {
                            blackout: left,
                            ..expected
                        }
                    );
                }
                assert_eq!(kinds(&mut race, all), [EventKind::Restarted]);
                assert_eq!(race.phase, Phase::Running);
                assert_eq!(race.laps.ticks(), clock + 1 + u32::from(ticks));
                assert_eq!(race.car.v, race.car.progress_v.min(30.0 * MPH));
                assert!((race.car.v - back).abs() < 1.2, "{} {back}", race.car.v);
                race.step(GAS);
                assert!(race.car.dist > expected.dist);
            }
        }
    }

    /// 逆走してからぶつかっても、前へも後ろへも、最大だった所からずれない。
    #[test]
    fn a_reversing_car_returns_to_where_it_turned_back() {
        let mut race = running(Era::Y1980, 120.0, 20.0);
        race.step(GAS);
        let (furthest, speed) = (race.car.progress, race.car.v);
        race.car.psi = PI;
        for _ in 0..120 {
            race.step(GAS);
        }
        assert!(race.car.dist < furthest - 30.0 && race.car.v > speed);
        race.step(PRESS);
        assert_eq!((race.car.dist, race.car.progress), (furthest, furthest));
        assert_eq!(race.car.progress_v, speed);
        wait_out(&mut race);
        assert_eq!((race.car.v, race.car.psi), (30.0 * MPH, 0.0));
    }

    /// ゲートの手前 80 m より近くへは戻さない。進んだ距離の最大は、減らさない。
    #[test]
    fn the_last_eighty_metres_start_over() {
        let length = Track::new(&tuning()).unwrap().length();
        for before in [120.0, 80.5, 79.0, 1.0] {
            let mut race = running(Era::Y1980, length - before, 5.0);
            race.step(PRESS);
            let progress = race.car.progress;
            assert!(progress > length - before);
            assert_eq!(race.car.dist, progress.min(length - 80.0));
            assert_eq!(race.car.s, race.track.wrap(race.car.dist));
            // 戻った所から進み直す間も、時計は1周に1度だけ止まる。
            wait_out(&mut race);
            assert_eq!(race.car.progress, progress);
            while race.phase == Phase::Running {
                race.step(GAS);
            }
            assert_eq!((race.phase, race.laps.number()), (Phase::Tunnel, 2));
        }
    }

    /// `from` から 80 m 先に着くまでの秒。回と回のあいだは、距離の比で補う。
    fn eighty_metres(mut race: Race, press: bool, steer: impl Fn(&Race) -> f64) -> f64 {
        let to = race.car.dist + 80.0;
        for tick in 0..60 * 60 {
            let before = race.car.dist;
            race.step(Controls {
                reset: press && tick == 0,
                steer: steer(&race),
                ..GAS
            });
            assert!(!race.car.touching);
            if race.car.dist >= to {
                let part = (to - before) / (race.car.dist - before);
                return (f64::from(tick) + part) / 60.0;
            }
        }
        panic!("1分たっても、80 m 先に着かない");
    }

    /// `checks.py` の 7 と同じ、7時代 × 登り・平地・下り × 止まった状態と6つの速さの 147 通り。
    #[test]
    fn s6_a_reset_never_arrives_first() {
        let tuning = tuning();
        let course = Track::new(&tuning).unwrap();
        let grade = |id: &str| course.sections().iter().find(|s| s.id == id).unwrap().grade;
        let (mut cases, mut least, mut most) = (0, f64::MAX, f64::MIN);
        for grade in [grade("C"), 0.0, grade("G4")] {
            let track = Track::straight(&tuning, grade);
            for era in Era::ALL {
                for mph in [0.0, 10.0, 20.0, 30.0, 45.0, 60.0, 88.0] {
                    let mut race = running(era, 300.0, mph * MPH);
                    race.track = track.clone();
                    let late = eighty_metres(race.clone(), true, |_| 0.0)
                        - eighty_metres(race, false, |_| 0.0);
                    assert!(late >= 2.0 - 1e-9, "{era:?} {grade} {mph}: {late}");
                    if mph <= 20.0 {
                        assert!((late - 2.0).abs() < 1e-9, "{era:?} {grade} {mph}: {late}");
                    }
                    (least, most) = (least.min(late), most.max(late));
                    cases += 1;
                }
            }
        }
        println!("S-6 {cases} 通り: 復帰は {least:.3}〜{most:.3} 秒遅い");
        assert_eq!(cases, 147);
        // 検算の「2.00〜4.42 秒」。
        assert!((most - 4.42).abs() < 0.05, "{most}");
    }

    /// M0 の条件の場面。本物のコースの登り直線の入口で、走りを止めてから押す。
    #[test]
    fn s6_stopping_at_the_climb_and_resetting_does_not_pay() {
        for era in Era::ALL {
            let entry = start(&running(era, 0.0, 0.0), "C") + 1.0;
            let mut race = running(era, entry, 10.0);
            let brake = Controls {
                throttle: 0.0,
                brake: 1.0,
                ..GAS
            };
            while race.car.v > 0.0 {
                race.step(brake);
            }
            assert_eq!(race.car.progress_v, 0.0);
            let late =
                eighty_metres(race.clone(), true, |_| 0.0) - eighty_metres(race, false, |_| 0.0);
            assert!((late - 2.0).abs() < 1e-9, "{era:?} {late}");
        }
    }

    /// ゲートの手前 80 m へ戻った車は、進んだ距離の最大をまだ伸ばしていないので、
    /// 前の事故の前の速さで戻れる。そこで止まってもう1度押しても、走り出すより先には着かない。
    #[test]
    fn s6_resetting_again_before_the_gate_does_not_pay() {
        for era in Era::ALL {
            let length = Track::new(&tuning()).unwrap().length();
            let mut race = running(era, length - 5.0, 20.0);
            race.step(PRESS);
            wait_out(&mut race);
            race.car.v = 0.0;
            let to_the_gate = |press: bool| {
                let mut race = race.clone();
                race.step(Controls {
                    reset: press,
                    ..GAS
                });
                while race.phase != Phase::Tunnel {
                    race.step(GAS);
                }
                race.last_passage.unwrap()
            };
            let (reset, plain) = (to_the_gate(true), to_the_gate(false));
            assert!(reset.seconds > plain.seconds, "{era:?}");
            assert!(!reset.success);
        }
    }

    /// 切り通しのどこで戻っても、中心線を追う舵だけで、こすらずに抜けられる。
    #[test]
    fn a_restart_in_the_cutting_can_be_steered_out() {
        for era in [Era::Medieval, Era::Ancient, Era::Y1980] {
            let race = running(era, 0.0, 0.0);
            let (from, to) = (start(&race, "D"), start(&race, "E1"));
            let mut widest: f64 = 0.0;
            for i in 0..=39 {
                let mut race = running(era, from + f64::from(i), 20.0);
                race.step(PRESS);
                wait_out(&mut race);
                assert_eq!(race.car.v, 30.0 * MPH);
                while race.car.dist < to + 5.0 {
                    let car = race.car;
                    let road = race.track.road(era, car.s);
                    let bend = road.curvature - 0.02 * car.n - 0.25 * car.psi;
                    let angle = libm::atan(bend * race.tuning.wheelbase);
                    let range = crate::car::steer_range(&race.tuning, car.v);
                    race.step(Controls {
                        throttle: 0.0,
                        steer: angle / (range * race.tuning.steer_angle),
                        ..GAS
                    });
                    assert!(!race.car.touching && race.phase == Phase::Running);
                    widest = widest.max(race.car.n.abs());
                }
            }
            println!("{era:?}: 切り通しで戻ったとき、中心線から最大 {widest:.2} m");
        }
    }

    /// 止まるか逆走が3秒続くと、案内を出す。進むか、復帰すると消える。
    #[test]
    fn the_hint_appears_after_three_seconds_without_progress() {
        let still = Controls {
            throttle: 0.0,
            brake: 1.0,
            ..GAS
        };
        for psi in [0.0, PI] {
            let mut race = running(Era::Y1980, 100.0, 0.0);
            race.car.psi = psi;
            let controls = if psi == 0.0 { still } else { GAS };
            for _ in 0..179 {
                race.step(controls);
                assert!(!race.reset_hint());
            }
            race.step(controls);
            assert!(race.reset_hint());
            race.step(controls);
            assert!(race.reset_hint());
            let mut turned = race.clone();
            turned.car.psi = 0.0;
            turned.step(GAS);
            assert!(!turned.reset_hint());
            race.step(PRESS);
            assert!(!race.reset_hint());
        }
    }

    #[test]
    fn scraping_reports_its_start_and_its_end_once() {
        let mut race = running(Era::Y1980, 60.0, 25.0);
        race.step(GAS);
        race.car.n = 5.5;
        let into = Controls { steer: 1.0, ..GAS };
        assert_eq!(kinds(&mut race, into), [EventKind::ScrapeStarted]);
        for _ in 0..20 {
            assert!(kinds(&mut race, into).is_empty());
            assert!(race.car.touching);
        }
        let away = Controls { steer: -1.0, ..GAS };
        assert_eq!(kinds(&mut race, away), [EventKind::ScrapeEnded]);
        // 事故で終わったときも、終わりを知らせる。
        race.car.n = 5.5;
        race.car.psi = 0.0;
        assert_eq!(kinds(&mut race, into), [EventKind::ScrapeStarted]);
        let events = kinds(
            &mut race,
            Controls {
                reset: true,
                ..into
            },
        );
        let mishap = race.last_mishap.unwrap();
        assert!(mishap.before.touching && !race.car.touching);
        assert_eq!(events, [EventKind::Mishap(mishap), EventKind::ScrapeEnded]);
    }

    /// S-8 の鏡写し。入力とコースを左右で入れ替えると、結果も入れ替わる。事故も、トンネルも含む。
    #[test]
    fn s8_a_mirrored_course_gives_a_mirrored_race() {
        let tuning = tuning();
        let mirrored = Track::mirrored(&tuning);
        for era in Era::ALL {
            let mut right = running(era, 0.0, tuning.exit_speed);
            let mut left = right.clone();
            left.track = mirrored.clone();
            let (mut mishaps, mut scrapes) = (0, 0);
            for i in 0..60 * 120 {
                let road = right.track.road(right.era(), right.car.s);
                let sway = [0.0, 0.05, -0.12, 0.3, -0.4][i / 70 % 5];
                let bend = road.curvature - 0.02 * right.car.n - 0.2 * right.car.psi + 0.1 * sway;
                let controls = Controls {
                    throttle: f64::from(right.car.v < 22.0),
                    brake: f64::from(right.car.v > 26.0),
                    steer: (bend * 12.0).clamp(-1.0, 1.0),
                    analog: i / 200 % 2 == 0,
                    drift: i / 90 % 4 == 0,
                    nitro: i % 1100 == 400,
                    reset: i % 1700 == 900,
                    ..GAS
                };
                right.step(controls);
                left.step(Controls {
                    steer: -controls.steer,
                    ..controls
                });
                let (a, b) = (right.car, left.car);
                let flipped = Car {
                    n: -b.n,
                    psi: -b.psi,
                    slip: -b.slip,
                    steer: -b.steer,
                    ..b
                };
                assert_eq!(a, flipped, "{era:?} {i}");
                assert_eq!((right.phase, right.laps), (left.phase, left.laps));
                assert_eq!(right.reset_hint(), left.reset_hint());
                for event in &right.events {
                    mishaps += u32::from(matches!(event.kind, EventKind::Mishap(_)));
                    scrapes += u32::from(event.kind == EventKind::ScrapeStarted);
                }
                if right.phase == Phase::Tunnel && i % 60 == 0 {
                    right.release();
                    left.release();
                }
            }
            assert!(right.laps != Laps::default());
            assert!(mishaps >= 2, "{era:?} {mishaps}");
            println!(
                "{era:?}: 事故 {mishaps}、こすり {scrapes}、{} 周目",
                right.laps.number()
            );
        }
    }

    /// 事故のあとで戻した車を、そのまま動かしても、元の事故にはならない。
    #[test]
    fn a_settled_car_is_clear_of_the_wall() {
        let tuning = tuning();
        let track = Track::new(&tuning).unwrap();
        for era in Era::ALL {
            for i in 0..track.length() as u32 {
                let mut car = Car::at(&track, f64::from(i), 20.0, 0.0);
                car.n = 3.0;
                settle(&mut car, &tuning, &track, Cause::Crash);
                while !wait(&mut car, &tuning) {}
                let cause = car.advance(&tuning, &track, era, &GAS, Boost::NONE);
                assert_eq!((cause, car.touching), (None, false));
            }
        }
    }
}
