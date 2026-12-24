//! 前後の式、ニトロ、線の上の検算(S-2、S-3)。

use rally::car::{Boost, Car, Pedals, brake_force, corner_force};
use rally::envelope::Envelope;
use rally::lap::Passage;
use rally::nitro;
use rally::rail::Rail;
use rally::track::{Era, Road, Track};
use rally::tuning::{MPH, Table, Tuning};
use serde_json::Value;

const RUN_UP: f64 = 100.0;

fn setup() -> (Tuning, Track) {
    let tuning = Tuning::load().unwrap();
    let track = Track::new(&tuning).unwrap();
    (tuning, track)
}

/// 検算の出力。期待する値は、ここから読む。
fn balance() -> Value {
    serde_json::from_str(include_str!("../../../tools/balance/track_out.json")).unwrap()
}

fn row<'a>(balance: &'a Value, table: &str, era: Era) -> &'a Value {
    let mut rows = balance[table].as_array().unwrap().iter();
    rows.find(|row| row["id"] == era.id()).unwrap()
}

/// 80年代の、平らでまっすぐな、グリップ 0.8 の道。
fn flat(track: &Track) -> Road {
    Road {
        grade: 0.0,
        ..track.road(Era::Y1980, 300.0)
    }
}

fn car(track: &Track, v: f64) -> Car {
    Car::at(track, RUN_UP, v, 0.0)
}

/// 1回の速さの変わり方を、加速度(m/s²)で返す。
fn rate(car: &Car, tuning: &Tuning, road: &Road, pedals: Pedals, boost: Boost) -> f64 {
    (car.next_speed(tuning, road, pedals, boost) - car.v) * 60.0
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} {b}");
}

#[test]
fn throttle_brake_and_overspeed_follow_the_formulas() {
    let (tuning, track) = setup();
    let road = flat(&track);
    let full = |v, boost| {
        rate(
            &car(&track, v),
            &tuning,
            &road,
            Pedals::FULL_THROTTLE,
            boost,
        )
    };
    let nitro = Boost {
        speed: 1.2,
        acceleration: 1.5,
    };
    // 止まっていると、路面の上限 0.75 × 0.8 × 9.81 で頭打ち。
    close(full(0.0, Boost::NONE), 5.886);
    close(full(0.0, nitro), 5.886 * 1.5);
    // 最高速の8割では 7.5 × 0.36。
    close(full(0.8 * 44.704, Boost::NONE), 2.7);
    close(full(0.96 * 44.704, nitro), 2.7 * 1.5);
    close(full(44.704, Boost::NONE), 0.0);
    // 1割超えると −30 × 0.1。
    close(full(1.1 * 44.704, Boost::NONE), -3.0);
    close(full(1.1 * 1.2 * 44.704, nitro), -3.0);

    let braking = rate(
        &car(&track, 30.0),
        &tuning,
        &road,
        Pedals::FULL_BRAKE,
        nitro,
    );
    close(braking, -(0.8 * 9.81 + 1.0));
    // 両方踏み切ったら、ブレーキが勝つ。
    let both = rate(
        &car(&track, 30.0),
        &tuning,
        &road,
        Pedals::new(1.0, 1.0),
        nitro,
    );
    close(both, braking);
}

/// 文書の「0→60 mph が4.7秒、80→88 mph が1.6秒」。
#[test]
fn acceleration_times_match_the_design() {
    let (tuning, track) = setup();
    let road = flat(&track);
    for (from, to, seconds) in [(0.0, 60.0, 4.7), (80.0, 88.0, 1.6)] {
        let mut car = car(&track, from * MPH);
        let mut ticks = 0;
        while car.v < to * MPH {
            car.v = car.next_speed(&tuning, &road, Pedals::FULL_THROTTLE, Boost::NONE);
            ticks += 1;
        }
        let taken = f64::from(ticks) / 60.0;
        assert!((taken - seconds).abs() < 0.05 + 1.0 / 60.0, "{taken}");
    }
}

#[test]
fn slopes_change_every_pedal_and_flip_when_driving_backwards() {
    let (tuning, track) = setup();
    let level = flat(&track);
    let climb = Road {
        grade: 0.1,
        ..level
    };
    let mut car = car(&track, 20.0);
    for pedals in [
        Pedals::FULL_THROTTLE,
        Pedals::RELEASED,
        Pedals::FULL_BRAKE,
        Pedals::new(0.4, 0.0),
    ] {
        car.psi = 0.0;
        let on_level = rate(&car, &tuning, &level, pedals, Boost::NONE);
        let forwards = rate(&car, &tuning, &climb, pedals, Boost::NONE);
        close(forwards, on_level - 0.981);
        car.psi = std::f64::consts::PI;
        let backwards = rate(&car, &tuning, &climb, pedals, Boost::NONE);
        close(backwards, on_level + 0.981);
    }
}

#[test]
fn released_pedals_coast_and_a_stopped_car_never_rolls_back() {
    let (tuning, track) = setup();
    let road = flat(&track);
    let released = |v| {
        rate(
            &car(&track, v),
            &tuning,
            &road,
            Pedals::RELEASED,
            Boost::NONE,
        )
    };
    close(released(20.0), -1.0);
    // 最高速を超えているときは、離しても、踏んでいるときより遅く落ちることはない。
    close(released(1.1 * 44.704), -3.0);

    let climb = Road {
        grade: 0.123,
        ..road
    };
    for pedals in [Pedals::RELEASED, Pedals::FULL_BRAKE] {
        for v in [0.0, 0.01] {
            let next = car(&track, v).next_speed(&tuning, &climb, pedals, Boost::NONE);
            assert_eq!(next, 0.0);
        }
    }
}

#[test]
fn pedals_stay_in_range() {
    assert_eq!(Pedals::new(f64::NAN, f64::NAN), Pedals::RELEASED);
    assert_eq!(Pedals::new(f64::INFINITY, -3.0), Pedals::FULL_THROTTLE);
    assert_eq!(Pedals::new(-0.1, 7.0), Pedals::FULL_BRAKE);
}

#[test]
fn chosen_pedals_reach_the_target_or_the_nearest_speed() {
    let (tuning, track) = setup();
    let next = |car: &Car, road: &Road, pedals| car.next_speed(&tuning, road, pedals, Boost::NONE);
    for grade in [-0.1, 0.0, 0.12] {
        let road = Road {
            grade,
            ..flat(&track)
        };
        for v in [5.0, 25.0, 40.0, 50.0, 60.0] {
            let car = car(&track, v);
            let fastest = next(&car, &road, Pedals::FULL_THROTTLE);
            // 最高速を3割超える 60 m/s では、離したときの減速が、ブレーキより強い。
            let slowest =
                next(&car, &road, Pedals::FULL_BRAKE).min(next(&car, &road, Pedals::RELEASED));
            for i in 0..=100 {
                let target = v + (f64::from(i) - 50.0) / 100.0;
                let pedals = car.pedals_for(&tuning, &road, Boost::NONE, target);
                let reached = next(&car, &road, pedals);
                close(reached, target.clamp(slowest, fastest));
                assert!(pedals.throttle() == 0.0 || pedals.brake() == 0.0);
            }
        }
    }
}

#[test]
fn a_move_follows_the_curve_of_the_road() {
    let (tuning, track) = setup();
    let corner = track.sections().iter().find(|s| s.id == "D").unwrap();
    let road = track.road(Era::Y1980, corner.start + 5.0);
    let mut car = Car::at(&track, corner.start + 5.0, 12.0, 0.0);

    // 中心線の上を、道と同じ曲率で曲がれば、中心線から離れない。
    let step = car.plan(&tuning, &road, 18.0, road.curvature);
    close(step.ds, 0.25);
    assert_eq!((step.dn, step.dpsi), (0.0, 0.0));

    // 半径 24 m の左コーナーで、4 m 内側にいれば、中心線では 24/20 倍進む。
    car.n = 4.0;
    let step = car.plan(&tuning, &road, 18.0, 1.0 / 20.0);
    close(step.ds, 0.3);
    close(step.dn, 0.0);
    close(step.dpsi, 0.0);

    // まっすぐ走れば、道のほうが左へ曲がるので、向きは右へずれる。
    car.n = 0.0;
    car.psi = 0.1;
    let step = car.plan(&tuning, &road, 18.0, 0.0);
    close(step.ds, 0.25 * 0.1_f64.cos());
    close(step.dn, 0.25 * 0.1_f64.sin());
    close(step.dpsi, -step.ds / 24.0);
}

#[test]
fn the_bank_helps_only_turns_towards_the_inside() {
    let (tuning, track) = setup();
    let bowl = track.sections().iter().find(|s| s.id == "I2").unwrap();
    let road = track.road(Era::Y1980, bowl.start + 30.0);
    let flat = 0.8 * 9.81 * 1.15;
    close(
        corner_force(&tuning, &road, -1.0),
        flat + 9.81 * 12.0_f64.to_radians().tan(),
    );
    close(corner_force(&tuning, &road, 1.0), flat);
    close(corner_force(&tuning, &road, 0.0), flat);
}

/// 上限の表に沿って減速すれば、どのコーナーも、限界以下で、間に合う。
#[test]
fn the_envelope_never_asks_for_more_than_the_car_has() {
    let (tuning, track) = setup();
    for era in Era::ALL {
        let envelope = Envelope::new(&tuning, &track, era);
        for i in 0..(track.length() * 10.0) as usize {
            let s = f64::from(i as u32) / 10.0;
            let road = track.road(era, s);
            let (here, there) = (envelope.speed(s), envelope.speed(s + 0.1));
            let slowing = (here * here - there * there) / 0.2;
            let brake = brake_force(&tuning, &road) + 9.81 * road.grade;
            // 区間の境目をまたぐ所だけ、隣の区間のブレーキが混ざる。
            if track.section(s).id == track.section(s + 0.1).id {
                assert!(slowing < brake + 1e-6, "{era:?} {s}: {slowing} {brake}");
            }
            let last_metre = track.section(s).id != track.section(s + 1.1).id;
            if road.curvature != 0.0 && !last_metre {
                let limit = corner_force(&tuning, &road, road.curvature) / road.curvature.abs();
                assert!(here * here < limit + 1e-6, "{era:?} {s}");
            }
        }
        // 周の外でも、数になる。
        assert_eq!(envelope.speed(-5.0), envelope.speed(0.0));
        assert!(envelope.speed(track.length() + 5.0) > 2.0 * tuning.top_speed);
    }
}

#[test]
fn one_nitro_uses_one_bar_and_lasts_its_ticks() {
    let (tuning, track) = setup();
    let mut car = Car::start(&track, &tuning);
    assert_eq!(car.gauge, 1.0);
    assert!(nitro::press(&mut car, &tuning));
    assert_eq!((car.gauge, car.nitro_left), (0.0, 107));
    // 押した回も1回に数える。
    let mut boosted = 0;
    while nitro::burn(&mut car, &tuning) != Boost::NONE {
        boosted += 1;
        assert_eq!(car.nitro_left, 107 - boosted);
    }
    assert_eq!(boosted, 107);
    assert!(!nitro::press(&mut car, &tuning), "空のゲージで焚けた");
    assert_eq!((car.gauge, car.nitro_left), (0.0, 0));
}

#[test]
fn a_press_that_cannot_fire_costs_nothing() {
    let (tuning, track) = setup();
    let mut car = Car::at(&track, 0.0, 30.0, 2.5);
    assert!(nitro::press(&mut car, &tuning));
    for _ in 0..107 {
        assert!(!nitro::press(&mut car, &tuning), "効いている間に焚けた");
        assert_eq!(car.gauge, 1.5);
        nitro::burn(&mut car, &tuning);
    }
    assert!(nitro::press(&mut car, &tuning));
    assert_eq!((car.gauge, car.nitro_left), (0.5, 107));

    // 1/1800 本ずつ 1800 回溜めた1本は、丸めで足りなくても使える。
    let mut car = Car::at(&track, 0.0, 30.0, 0.0);
    for _ in 0..1800 {
        car.gauge += 1.0 / 1800.0;
    }
    assert!(nitro::press(&mut car, &tuning));
    assert!((0.0..1e-9).contains(&car.gauge));
    car = Car::at(&track, 0.0, 30.0, 0.999);
    assert!(!nitro::press(&mut car, &tuning));
}

#[test]
fn boosts_multiply() {
    let train = Boost {
        speed: 1.1,
        acceleration: 1.1,
    };
    let nitro = Boost {
        speed: 1.2,
        acceleration: 1.5,
    };
    close(train.and(nitro).speed, 1.32);
    close(train.and(nitro).acceleration, 1.65);
}

/// ゲートを通るまで走る。`nitro_at` は、焚く位置。
fn run(rail: &mut Rail, nitro_at: Option<f64>) -> Passage {
    let mut nitro_at = nitro_at;
    for _ in 0..60 * 120 {
        let press = nitro_at.is_some_and(|at| rail.car.dist >= at);
        if press {
            nitro_at = None;
        }
        if let Some(passage) = rail.step(press) {
            return passage;
        }
        assert_eq!((rail.car.n, rail.car.psi), (0.0, 0.0));
    }
    panic!("2分たっても、ゲートに着かない");
}

#[test]
fn s2_the_ideal_lap_matches_the_balance_in_every_era() {
    let ((tuning, track), balance) = (setup(), balance());
    for era in Era::ALL {
        let row = row(&balance, "eras", era);
        let ideal = row["ideal"].as_f64().unwrap();
        let passage = run(&mut Rail::new(&tuning, &track, era), None);
        println!(
            "S-2 {:<9} {:.6} 秒 / 検算 {ideal:.6} 秒 / 差 {:+.4} 秒 / ゲート {:.4} mph",
            era.id(),
            passage.seconds,
            passage.seconds - ideal,
            passage.speed / MPH
        );
        assert!((passage.seconds - ideal).abs() < 0.05, "{era:?}");
        assert!(passage.success);
    }
}

#[test]
fn s3_the_three_gate_conditions_match_the_balance() {
    let ((tuning, track), balance) = (setup(), balance());
    let entry = track.sections().iter().find(|s| s.id == "J").unwrap().start;
    for era in [Era::Y1980, Era::Ancient] {
        let row = row(&balance, "m0", era);
        for (key, entry_mph, nitro_at) in [
            ("v40", 40.0, None),
            ("v30", 30.0, None),
            ("v30_nitro110", 30.0, Some(entry + 110.0)),
        ] {
            let expected = row[key].as_f64().unwrap();
            let mut rail = Rail::new(&tuning, &track, era);
            rail.car = Car::at(&track, entry, entry_mph * MPH, tuning.gauge_start);
            let passage = run(&mut rail, nitro_at);
            let speed = passage.speed / MPH;
            println!(
                "S-3 {:<7} {key:<12} {speed:.4} mph / 検算 {expected:.4} mph / 差 {:+.4} mph",
                era.id(),
                speed - expected
            );
            assert!((speed - expected).abs() < 0.1, "{era:?} {key}");
            assert_eq!(passage.success, expected >= 88.0, "{era:?} {key}");
            assert_eq!(rail.car.gauge, if key == "v40" { 1.0 } else { 0.0 });
        }
    }
}

/// 調整値を変えれば、走りも変わる(コードの中に、数値の写しが無い)。
#[test]
fn the_lap_follows_the_tuning() {
    let lap = |name: &str, value: f64| {
        let mut table = Table::load().unwrap();
        table.set(name, value).unwrap();
        let tuning = table.tuning().unwrap();
        let track = Track::new(&tuning).unwrap();
        run(&mut Rail::new(&tuning, &track, Era::Y1980), None).seconds
    };
    let usual = lap("加速", 7.5);
    assert!(lap("加速", 9.0) < usual - 0.1);
    assert!(lap("素の最高速", 110.0) < usual - 0.1);
    assert!(lap("コーナーの限界", 1.0) > usual + 0.1);
    assert!(lap("ブレーキ・上乗せ", 0.0) > usual + 0.05);
}
