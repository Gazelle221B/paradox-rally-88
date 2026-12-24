//! 舵、ドリフト、曲がる力の上限、左右の動き。

use rally::car::{Boost, Car, Pedals, corner_force, drift_force, steer_range};
use rally::track::{Era, Track};
use rally::tuning::{MPH, Table, Tuning};
use rally::{Controls, Race};
use std::f64::consts::PI;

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
const NITRO: Boost = Boost {
    speed: 1.2,
    acceleration: 1.5,
};

fn setup() -> (Tuning, Track) {
    let tuning = Tuning::load().unwrap();
    let track = Track::new(&tuning).unwrap();
    (tuning, track)
}

fn start(track: &Track, id: &str) -> f64 {
    let section = track.sections().iter().find(|s| s.id == id);
    section.unwrap().start
}

/// 全開で、スティックを `steer` に倒す。
fn stick(steer: f64) -> Controls {
    Controls {
        steer,
        analog: true,
        ..GAS
    }
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} {b}");
}

/// 1回進めて、車が描いた線の曲率と、そのときの速さを返す。
fn turn(
    tuning: &Tuning,
    track: &Track,
    era: Era,
    car: &mut Car,
    controls: &Controls,
) -> (f64, f64) {
    let before = *car;
    let road = track.road(era, before.s);
    car.advance(tuning, track, era, controls, Boost::NONE);
    let v = (before.v + car.v) / 2.0;
    let turned = car.psi - before.psi + road.curvature * (car.dist - before.dist);
    (turned * tuning.hz / v, v)
}

#[test]
fn keys_move_the_wheel_over_time_and_a_stick_moves_it_at_once() {
    let (tuning, track) = setup();
    let mut car = Car::at(&track, 50.0, 20.0, 0.0);
    let mut hold = |steer: f64, analog: bool, ticks: u32| {
        let controls = Controls {
            steer,
            analog,
            ..GAS
        };
        for _ in 0..ticks {
            car.advance(&tuning, &track, Era::Y1980, &controls, Boost::NONE);
        }
        car.steer
    };
    // 0.12 秒は 7.2 回。
    close(hold(1.0, false, 1), 1.0 / 7.2);
    close(hold(1.0, false, 6), 7.0 / 7.2);
    assert_eq!(hold(1.0, false, 1), 1.0);
    // 右へ切り返すと、中央を通って、倍の時間がかかる。
    assert!(hold(-1.0, false, 14) > -1.0);
    assert_eq!(hold(-1.0, false, 1), -1.0);
    assert_eq!(hold(0.0, false, 8), 0.0);
    assert_eq!(hold(0.4, true, 1), 0.4);
    assert_eq!(hold(-1.0, true, 1), -1.0);
}

#[test]
fn the_wheel_reaches_less_at_speed() {
    let (tuning, _) = setup();
    assert_eq!(steer_range(&tuning, 0.0), 1.0);
    close(steer_range(&tuning, 44.0 * MPH), 0.65);
    close(steer_range(&tuning, 88.0 * MPH), 0.3);
    // ニトロで 88 mph を超えても、それより狭まらない。
    close(steer_range(&tuning, 130.0 * MPH), 0.3);
}

/// ゆっくりなら、自転車の形で決まる半径で曲がる。
#[test]
fn slow_turns_follow_the_wheel_angle() {
    let (tuning, track) = setup();
    for steer in [1.0, -1.0, 0.3] {
        let mut car = Car::at(&track, 100.0, 3.0, 0.0);
        let angle = steer * (1.0 - 0.7 * 3.0 / (88.0 * MPH)) * 32.0_f64.to_radians();
        let (curvature, _) = turn(&tuning, &track, Era::Y1980, &mut car, &stick(steer));
        close(curvature, angle.tan() / 2.6);
    }
}

/// 切り切っても、描く線は、GDD の限界速度の式で決まる半径より小さくならない。
#[test]
fn a_hard_turn_stops_at_the_corner_limit() {
    let (tuning, track) = setup();
    for era in [Era::Y1980, Era::Ancient] {
        for (id, steer) in [("B", 1.0), ("B", -1.0), ("I2", 1.0), ("I2", -1.0)] {
            let at = start(&track, id) + 20.0;
            let road = track.road(era, at);
            // バンク(右が低い)は、右へ曲がるときだけ助ける。
            let bank = if id == "I2" && steer < 0.0 {
                12.0
            } else {
                0.0_f64
            };
            let force = 9.81 * (road.grip.lateral * 1.15 + bank.to_radians().tan());
            let mut car = Car::at(&track, at, 25.0, 0.0);
            let (curvature, v) = turn(&tuning, &track, era, &mut car, &stick(steer));
            close(curvature * v * v, steer * force);
        }
    }
}

/// 逆走では、車の右がコースの左になる。バンクの内側は、コースの側で決まる。
#[test]
fn the_bank_helps_the_same_side_when_driving_backwards() {
    let (tuning, track) = setup();
    let at = start(&track, "I2") + 30.0;
    let road = track.road(Era::Y1980, at);
    for steer in [1.0, -1.0] {
        let mut car = Car::at(&track, at, 25.0, 0.0);
        car.psi = PI;
        let (curvature, v) = turn(&tuning, &track, Era::Y1980, &mut car, &stick(steer));
        close(
            curvature * v * v,
            steer * corner_force(&tuning, &road, -steer),
        );
    }
}

#[test]
fn drift_swings_the_body_in_and_lets_it_back() {
    let (tuning, track) = setup();
    let full = 28.0_f64.to_radians();
    for side in [1.0, -1.0] {
        let mut car = Car::at(&track, 50.0, 15.0, 0.0);
        let mut hold = |steer: f64, drift: bool, ticks: u32| {
            let controls = Controls {
                drift,
                ..stick(steer)
            };
            for _ in 0..ticks {
                car.advance(&tuning, &track, Era::Y1980, &controls, Boost::NONE);
            }
            car.slip
        };
        // ボタンだけ、舵だけでは、流れない。
        assert_eq!(hold(0.0, true, 10), 0.0);
        assert_eq!(hold(side, false, 10), 0.0);
        // 0.25 秒で 28 度、0.4 秒で戻る。
        close(hold(side, true, 5), side * full / 3.0);
        close(hold(side, true, 10), side * full);
        close(hold(side, true, 30), side * full);
        close(hold(side, false, 12), side * full / 2.0);
        close(hold(side, false, 12), 0.0);
        // 反対へ切れば、反対へ振り返す。
        hold(side, true, 20);
        close(hold(-side, true, 31), -side * full);
    }
}

/// 限界速度は、きついコーナーで +4%、ふつうと直線で変わらず、ゆるいコーナーで −5%。
#[test]
fn drift_changes_the_corner_limit_by_radius() {
    let (tuning, track) = setup();
    for (id, ratio) in [("D", 1.04), ("B", 1.0), ("E2", 0.95), ("C", 1.0)] {
        let at = start(&track, id) + 15.0;
        let road = track.road(Era::Y1980, at);
        close(drift_force(&tuning, &road), ratio * ratio);
        let side = if road.curvature < 0.0 { -1.0 } else { 1.0 };
        let controls = Controls {
            drift: true,
            ..stick(side)
        };
        let mut car = Car::at(&track, at, 25.0, 0.0);
        car.slip = side * tuning.drift_angle;
        // 横へ推す力が加わっても、上限は超えない。
        let (curvature, v) = turn(&tuning, &track, Era::Y1980, &mut car, &controls);
        let force = 9.81 * 0.8 * 1.15;
        close(curvature * v * v, side * force * ratio * ratio);
    }
}

/// アクセルとニトロは、車体の向きに推す。舵が中央でも、進む向きが車体の向きへ寄る。
#[test]
fn thrust_pulls_the_path_towards_the_body() {
    let (tuning, track) = setup();
    let slip = 0.2_f64;
    let run = |controls: Controls, boost: Boost| {
        let mut car = Car::at(&track, 50.0, 25.0, 0.0);
        car.slip = slip;
        car.advance(&tuning, &track, Era::Y1980, &controls, boost);
        car
    };
    let plain = run(GAS, Boost::NONE);
    // 舵が中央なので、角度は、この回に少し戻ってから効く。
    close(plain.slip, slip - 28.0_f64.to_radians() / 24.0);
    let road = track.road(Era::Y1980, 50.0);
    let thrust = 7.5 * (1.0 - (25.0_f64 / 44.704).powi(2));
    let gained = thrust * plain.slip.cos() - 9.81 * road.grade;
    close(plain.v, 25.0 + gained / 60.0);
    let v = (25.0 + plain.v) / 2.0;
    close(plain.psi * 60.0 * v, thrust * plain.slip.sin());
    assert!(run(GAS, NITRO).psi > plain.psi);
    // 推していなければ、向きは変わらない。
    let coasting = Controls {
        throttle: 0.0,
        ..GAS
    };
    let braking = Controls { brake: 1.0, ..GAS };
    assert_eq!(run(coasting, NITRO).psi, 0.0);
    assert_eq!(run(braking, NITRO).psi, 0.0);
}

#[test]
fn a_stopped_car_neither_spins_nor_breaks_the_numbers() {
    let (tuning, track) = setup();
    let mut car = Car::at(&track, 100.0, 0.0, 0.0);
    let turning = Controls {
        steer: 1.0,
        drift: true,
        ..GAS
    };
    let still = Controls {
        brake: 1.0,
        ..turning
    };
    for _ in 0..60 {
        car.advance(&tuning, &track, Era::Y1980, &still, Boost::NONE);
    }
    assert_eq!((car.v, car.n, car.psi, car.dist), (0.0, 0.0, 0.0, 100.0));
    // 動き出しでも、舵を切り切った半径より小さくは回らない。
    let tightest = 32.0_f64.to_radians().tan() / 2.6;
    for _ in 0..30 {
        let (curvature, _) = turn(&tuning, &track, Era::Y1980, &mut car, &turning);
        assert!(curvature > 0.0 && curvature < tightest + 1e-9);
    }
}

/// まっすぐな所では、入力を左右で入れ替えると、動きも左右で入れ替わる。
#[test]
fn left_and_right_mirror_each_other_on_a_straight() {
    let (tuning, track) = setup();
    for era in [Era::Y1980, Era::Ancient] {
        for analog in [false, true] {
            let mut left = Car::at(&track, 20.0, 20.0, 0.0);
            let mut right = left;
            for i in 0..240 {
                let controls = Controls {
                    steer: [0.6, 1.0, -0.4, 0.0, -1.0, 0.2][i / 20 % 6],
                    analog,
                    drift: i / 30 % 2 == 1,
                    ..GAS
                };
                let mirrored = Controls {
                    steer: -controls.steer,
                    ..controls
                };
                left.advance(&tuning, &track, era, &controls, Boost::NONE);
                right.advance(&tuning, &track, era, &mirrored, Boost::NONE);
                assert_eq!((left.dist, left.v), (right.dist, right.v));
                assert_eq!((left.n, left.psi), (-right.n, -right.psi));
                assert_eq!((left.slip, left.steer), (-right.slip, -right.steer));
            }
            assert!(left.dist < 200.0 && left.n != 0.0, "{left:?}");
        }
    }
}

#[test]
fn steering_left_moves_left() {
    let (tuning, track) = setup();
    for side in [1.0, -1.0] {
        let mut car = Car::at(&track, 20.0, 20.0, 0.0);
        let controls = Controls { steer: side, ..GAS };
        for _ in 0..15 {
            car.advance(&tuning, &track, Era::Y1980, &controls, Boost::NONE);
        }
        assert!(car.n * side > 0.0 && car.psi * side > 0.0, "{car:?}");
    }
}

/// 直線で舵を触らなければ、線の上の検算の進め方と、1ビットも違わない。
#[test]
fn without_steering_the_car_moves_as_on_the_rail() {
    let (tuning, track) = setup();
    let mut car = Car::at(&track, start(&track, "J"), 15.0, 0.0);
    let mut rail = car;
    while car.dist < track.length() {
        car.advance(&tuning, &track, Era::Ancient, &GAS, NITRO);
        let road = track.road(Era::Ancient, rail.s);
        let v = rail.next_speed(&tuning, &road, Pedals::FULL_THROTTLE, NITRO);
        let step = rail.plan(&tuning, &road, v, road.curvature);
        rail.apply(&track, &step);
        assert_eq!(car, rail);
    }
}

/// どう切り続けても、どの時代でも、走れる範囲の外で回が終わることはない。
#[test]
fn the_car_stays_on_the_drivable_width() {
    let (tuning, track) = setup();
    for era in Era::ALL {
        for (steer, drift) in [(1.0, false), (-1.0, false), (1.0, true), (0.0, false)] {
            let mut race = Race::new(tuning, era).unwrap();
            let controls = Controls {
                steer,
                drift,
                nitro: true,
                ..GAS
            };
            for _ in 0..60 * 60 {
                race.release();
                race.step(controls);
                let car = race.car();
                let limit = track.road(race.era(), car.s).half_width
                    + match race.era() {
                        Era::Ancient => 6.0 - 1.0,
                        Era::FarFuture => 0.0,
                        _ => -1.0,
                    };
                assert!(car.n.abs() <= limit, "{era:?} {car:?}");
                assert!(car.psi.is_finite() && car.dist.is_finite());
            }
            // 進まなくなることもない。
            assert!(race.car().progress > 100.0 || race.laps().number() > 1);
        }
    }
    // こすったら、来た向きのまま、壁と平行になる。A の途中は幅が変わらないので 0 度と 180 度。
    for (psi, along) in [(1.0, 0.0), (2.5, PI)] {
        for side in [1.0, -1.0] {
            let mut car = Car::at(&track, 100.0, 13.0, 0.0);
            (car.n, car.psi) = (side * 5.4, side * psi);
            let cause = car.advance(&tuning, &track, Era::Y1980, &GAS, Boost::NONE);
            assert_eq!((cause, car.touching), (None, true));
            assert_eq!((car.n, car.psi), (side * 5.5, side * along));
        }
    }
}

/// 調整値を変えれば、曲がり方も変わる(コードの中に、数値の写しが無い)。
#[test]
fn handling_follows_the_tuning() {
    let drive = |name: &str, value: f64| {
        let mut table = Table::load().unwrap();
        table.set(name, value).unwrap();
        let tuning = table.tuning().unwrap();
        let track = Track::new(&tuning).unwrap();
        let mut car = Car::at(&track, start(&track, "D"), 12.0, 0.0);
        for i in 0..40 {
            let controls = Controls {
                steer: if i < 5 { 0.1 } else { 0.8 },
                drift: i >= 10,
                ..GAS
            };
            car.advance(&tuning, &track, Era::Y1980, &controls, Boost::NONE);
        }
        car
    };
    let usual = drive("加速", 7.5);
    for (name, value) in [
        ("キーボードの舵・最大までの時間", 0.3),
        ("キーボードの舵・88 mph での範囲", 60.0),
        ("最大の舵角", 20.0),
        ("前後の車輪の間", 3.2),
        ("コーナーの限界", 1.0),
        ("ドリフト・きついコーナーの限界速度", 10.0),
        ("ドリフトの角度", 40.0),
        ("ドリフトの立ち上がり", 0.6),
    ] {
        assert_ne!(drive(name, value), usual, "{name}");
    }
}
