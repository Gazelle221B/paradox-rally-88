//! 進んだ距離、ゲートの補間、88 の判定、次の周への引き継ぎ(S-9)。

use rally::car::{Boost, Car, Pedals};
use rally::lap::{Laps, Passage, shown_mph};
use rally::nitro;
use rally::rail::Rail;
use rally::track::{Era, Track};
use rally::tuning::{MPH, Tuning};
use std::sync::LazyLock;

/// 何千回も通すので、作るのは1度だけにする。
static SHARED: LazyLock<(Tuning, Track)> = LazyLock::new(setup);

fn setup() -> (Tuning, Track) {
    let tuning = Tuning::load().unwrap();
    let track = Track::new(&tuning).unwrap();
    (tuning, track)
}

/// ゲートの手前 `before` m から、先 `after` m へ動いた回。
fn cross(laps: &mut Laps, before: (f64, f64), after: (f64, f64)) -> Option<Passage> {
    let (tuning, track) = &*SHARED;
    let from = Car::at(track, track.length() - before.0, before.1, 1.0);
    let to = Car::at(track, track.length() + after.0, after.1, 1.0);
    laps.tick(tuning, track, &from, &to)
}

/// 時計だけを `ticks` 回進める。
fn wait(laps: &mut Laps, ticks: u32) {
    let (tuning, track) = &*SHARED;
    let car = Car::at(track, 10.0, 0.0, 1.0);
    for _ in 0..ticks {
        assert_eq!(laps.tick(tuning, track, &car, &car), None);
    }
}

/// 期待する値は手で出した。0.3 m 手前から 0.1 m 先なら、割合は 0.75。
#[test]
fn s9_time_and_speed_are_interpolated_by_distance() {
    let mut laps = Laps::default();
    wait(&mut laps, 3000);
    let passage = cross(&mut laps, (0.3, 39.0), (0.1, 39.4)).unwrap();
    assert!((passage.seconds - 50.0125).abs() < 1e-9, "{passage:?}");
    assert!((passage.speed - 39.3).abs() < 1e-9, "{passage:?}");
    assert!([50_012, 50_013].contains(&passage.millis()));
    assert!(!passage.success);

    // 減速しながらでも、面での値を使う。通ったあとの速さが 88 未満でも成功。
    let mut laps = Laps::default();
    let passage = cross(&mut laps, (0.1, 39.5), (0.3, 39.1)).unwrap();
    assert!((passage.seconds - 0.25 / 60.0).abs() < 1e-12);
    assert!((passage.speed - 39.4).abs() < 1e-9);
    assert!(passage.success);
}

#[test]
fn s9_arriving_exactly_at_the_gate_counts_once() {
    let mut laps = Laps::default();
    wait(&mut laps, 59);
    let exact = 88.0 * MPH;
    let passage = cross(&mut laps, (0.6, 39.0), (0.0, exact)).unwrap();
    assert_eq!((passage.seconds, passage.speed), (1.0, exact));
    assert!(passage.success);
    assert_eq!((laps.number(), laps.ticks()), (2, 0));
    // 手前で止まった回は、まだ通っていない。
    let mut laps = Laps::default();
    assert_eq!(cross(&mut laps, (0.6, 39.0), (-1e-9, 39.0)), None);
}

/// 「88」と出る速さで必ず成功し、「87」で必ず未達になる。境目の前後は、f64 の1目盛りずつ。
#[test]
fn s9_the_shown_speed_and_the_result_always_agree() {
    let (tuning, _) = setup();
    let mut speeds: Vec<f64> = (0..=4000)
        .map(|i| (86.0 + f64::from(i) / 1000.0) * MPH)
        .collect();
    for around in [tuning.warp_speed, 88.0 * MPH, 87.0 * MPH, 89.0 * MPH] {
        let (mut up, mut down) = (around, around);
        for _ in 0..100 {
            speeds.extend([up, down]);
            (up, down) = (up.next_up(), down.next_down());
        }
    }
    for speed in speeds {
        for (before, after) in [(0.3, 0.1), (0.1, 0.5), (0.65, 0.0)] {
            let mut laps = Laps::default();
            let passage = cross(&mut laps, (before, speed), (after, speed)).unwrap();
            assert_eq!(passage.speed, speed);
            assert_eq!(passage.success, shown_mph(speed) >= 88, "{speed}");
        }
    }
    assert_eq!(shown_mph(tuning.warp_speed), 88);
    assert_eq!(shown_mph(tuning.warp_speed.next_down()), 87);
}

#[test]
fn the_shown_speed_drops_the_fraction() {
    assert_eq!(shown_mph(0.0), 0);
    for mph in 1..=200 {
        let speed = f64::from(mph) * MPH;
        assert_eq!(shown_mph(speed), mph);
        assert_eq!(shown_mph(speed.next_down()), mph - 1);
        assert_eq!(shown_mph(speed + 0.5 * MPH), mph);
        assert_eq!(shown_mph(speed + 0.999 * MPH), mph);
    }
}

/// 逆走で減り、周の始まりより後ろでは負になる。最大は減らず、逆向きの通過も数えない。
#[test]
fn progress_never_goes_back_and_the_gate_ignores_reversing() {
    let (tuning, track) = setup();
    let mut laps = Laps::default();
    let mut car = Car::at(&track, 0.0, 10.0, 1.0);
    let mut drive = |car: &mut Car, ticks: u32| {
        for _ in 0..ticks {
            let before = *car;
            let road = track.road(Era::Y1980, car.s);
            let step = car.plan(&tuning, &road, 10.0, road.curvature);
            car.apply(&track, &step);
            assert_eq!(laps.tick(&tuning, &track, &before, car), None);
            assert!(car.progress >= before.progress);
            assert!((0.0..track.length()).contains(&car.s));
        }
    };
    drive(&mut car, 60);
    assert!((car.progress - 10.0).abs() < 1e-9);

    car.psi = std::f64::consts::PI;
    drive(&mut car, 120);
    assert!((car.dist + 10.0).abs() < 1e-9, "{}", car.dist);
    assert!((car.s - (track.length() - 10.0)).abs() < 1e-9);
    assert!((car.progress - 10.0).abs() < 1e-9);

    // 前を向いて、もう一度ゲートの線を越えても、1周にはならない。
    car.psi = 0.0;
    drive(&mut car, 119);
    assert!((car.progress - 10.0).abs() < 1e-9);
    drive(&mut car, 2);
    assert!(car.progress > 10.1);
    assert_eq!(laps.ticks(), 301);
}

#[test]
fn progress_speed_is_from_the_last_tick_that_advanced() {
    let (tuning, track) = setup();
    let mut car = Car::at(&track, 210.0, 10.0, 0.0);
    let road = track.road(Era::Y1980, car.s);
    while car.v > 0.0 {
        let v = car.next_speed(&tuning, &road, Pedals::FULL_BRAKE, Boost::NONE);
        let step = car.plan(&tuning, &road, v, road.curvature);
        car.apply(&track, &step);
    }
    // 止まる回も、少し進む。そのあと止まっていても、値は変わらない。
    assert_eq!(car.progress_v, 0.0);
    let stopped = car;
    let step = car.plan(&tuning, &road, 0.0, 0.0);
    car.apply(&track, &step);
    assert_eq!(car, stopped);

    // 逆走中の速さは入らない。
    let mut car = Car::at(&track, 210.0, 10.0, 0.0);
    car.psi = std::f64::consts::PI;
    let step = car.plan(&tuning, &road, 25.0, 0.0);
    car.apply(&track, &step);
    assert_eq!((car.v, car.progress_v), (25.0, 10.0));
}

#[test]
fn the_result_decides_how_the_next_lap_starts() {
    let (tuning, track) = setup();
    let mut car = Car::at(&track, track.length() + 0.2, 40.0, 2.5);
    assert!(nitro::press(&mut car, &tuning));
    (car.n, car.psi) = (1.5, 0.1);
    for (speed, exit, gauge, penalty) in [(39.4, 88.0, 1.5, 0), (39.3, 50.0, 0.0, 3000)] {
        let mut laps = Laps::default();
        wait(&mut laps, 60);
        let passage = cross(&mut laps, (0.2, speed), (0.2, speed)).unwrap();
        assert_eq!((passage.lap, passage.last), (1, false));
        // 周のタイムに罰は入らず、合計にだけ入る。
        assert_eq!(passage.millis(), 1008);
        assert_eq!(passage.total_millis, 1008 + penalty);
        let next = passage.carry(&tuning, &track, &car);
        assert_eq!(next, Car::at(&track, 0.0, exit * MPH, gauge));
        assert_eq!((next.nitro_left, next.progress), (0, 0.0));
    }
}

#[test]
fn the_fifth_gate_is_judged_and_ends_the_race() {
    let (tuning, track) = setup();
    let mut laps = Laps::default();
    for lap in 1..=5 {
        wait(&mut laps, 60);
        let passage = cross(&mut laps, (0.2, 39.0), (0.2, 39.0)).unwrap();
        assert_eq!((passage.lap, passage.last), (lap, lap == 5));
        assert_eq!(passage.total_millis, u32::from(lap) * (1008 + 3000));
        assert_eq!(laps.total_millis(), passage.total_millis);
        if passage.last {
            let car = Car::at(&track, track.length() + 0.2, 39.0, 2.0);
            let end = passage.carry(&tuning, &track, &car);
            assert_eq!((end.dist, end.s), (track.length(), 0.0));
            assert_eq!((end.v, end.gauge), (passage.speed, 0.0));
        }
    }
    assert!(laps.finished());
    assert_eq!((laps.number(), laps.ticks()), (5, 0));
    assert_eq!(cross(&mut laps, (0.2, 39.0), (0.2, 39.0)), None);
    assert_eq!(laps.total_millis(), 5 * 4008);
}

/// 線の上を5周。2周目からも、同じ速さで出るので、同じタイムになる。
#[test]
fn a_whole_race_carries_over_lap_by_lap() {
    let (tuning, track) = setup();
    let race = || {
        let mut rail = Rail::new(&tuning, &track, Era::Y1980);
        let mut passages = Vec::new();
        while !rail.laps.finished() {
            passages.extend(rail.step(false));
        }
        assert_eq!(rail.step(true), None);
        (passages, rail.car)
    };
    let (passages, car) = race();
    assert_eq!(passages.len(), 5);
    for passage in &passages {
        assert!(passage.success);
        assert_eq!(passage.seconds, passages[0].seconds);
        assert_eq!(passage.speed, passages[0].speed);
    }
    assert_eq!(passages[4].total_millis, 5 * passages[0].millis());
    assert_eq!(car.gauge, tuning.gauge_start);
    assert_eq!(race(), (passages, car));
}
