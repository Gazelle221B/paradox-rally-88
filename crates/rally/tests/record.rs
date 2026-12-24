//! W-8。走りから取り出す線と、保存から取り出す線は同じ。
use rally::{
    assist::Assist,
    car::Car,
    lap::Passage,
    mishap::{Cause, Mishap},
    record::{Line, Recorder},
    track::{Era, Track},
    tuning::Tuning,
    wire::{self, MAX_POINTS, MISSED_GATE, REFERENCE, Run},
};
use std::f64::consts::TAU;

fn start() -> (Track, Recorder, Car) {
    let t = Tuning::load().unwrap();
    let track = Track::new(&t).unwrap();
    let car = Car::start(&track, &t);
    let r = Recorder::new(&track, Era::Y1980, Assist::Normal, &car);
    (track, r, car)
}

fn finish(r: Recorder, track: &Track, tick: u32) -> Run {
    let car = Car::at(track, track.length() + 0.3, 31., 0.);
    let last = r.endpoint(track, &car, tick, false, false);
    r.finish(
        last,
        &Passage {
            lap: 4,
            seconds: 61.123,
            speed: 31.,
            success: false,
            last: false,
            total_millis: 300_000,
        },
        true,
    )
}

#[test]
fn reverse_stop_scrape_and_gate_survive_round_trip() {
    let (track, mut r, _) = start();
    let at = |s, side| Car {
        n: track.road(Era::Y1980, s).half_width * side,
        ..Car::at(&track, s, 0., 0.)
    };
    for tick in 1..15 {
        r.sample(&track, &at(20., 0.5), tick, false, false);
    }
    r.sample(&track, &at(-track.length() * 1.1, -1.), 15, false, false);
    r.sample(&track, &at(10., -0.8), 18, false, false);
    let scrape = Car {
        touching: true,
        ..at(30., 0.9)
    };
    r.sample(&track, &scrape, 21, false, false);
    r.sample(&track, &at(40., -0.5), 24, true, true);
    let run = finish(r, &track, 26);
    assert_eq!(
        run.points.iter().map(|p| p.tick).collect::<Vec<_>>(),
        [0, 3, 12, 15, 18, 21, 24, 26]
    );
    assert_eq!(run.time, 61123);
    assert_eq!(run.lap(), 4);
    assert!(run.clean());
    assert_eq!(
        run.marks & (REFERENCE | MISSED_GATE),
        REFERENCE | MISSED_GATE
    );
    assert!(run.points[3].dist < -(run.length as i32));
    assert_eq!(run.points[6].flags, 6);
    assert_eq!(run.points.last().unwrap().dist, run.length as i32);
    let bytes = wire::encode(&track, std::slice::from_ref(&run)).unwrap();
    let read = wire::decode(&track, &bytes).unwrap();
    let line = Line::from_run(&run);
    assert_eq!(line, Line::from_run(&read[0]));
    assert_eq!(read, [run]);
    assert_eq!(line.ratio(10.), 0.25);
    assert_eq!(line.ratio(25.), 0.5);
    assert_eq!(line.ratio(35.), 0.);
    assert_eq!(line.ratio(100000.), 0.);
}

#[test]
fn short_way_around_and_clamp_at_the_walls() {
    let (track, mut r, mut car) = start();
    car.n = 1e5;
    for (tick, angle) in [(3, 127.), (6, 128.)] {
        car.dist = tick as f64;
        car.psi = TAU * (angle / 256. + 3.);
        r.sample(&track, &car, tick, false, false);
    }
    let run = finish(r, &track, 9);
    assert_eq!(run.points[1].side, i16::MAX);
    let pose = run.at_tick(4.5).unwrap();
    assert!((pose.yaw - TAU * 127.5 / 256.).abs() < 1e-12);
    assert_eq!(pose.dist, 4.5);
    let t = Tuning::load().unwrap();
    let line = Line::from_run(&run);
    for era in Era::ALL {
        let road = track.road(era, 4.5);
        assert_eq!(
            line.at(&t, &track, era, 4.5),
            rally::sweep::reach(&t, &road, 1.)
        );
    }
}

#[test]
fn first_mistake_and_only_the_first_eight_crashes() {
    let (track, mut r, _) = start();
    for i in 1..=12 {
        let cause = match i {
            1 => Cause::Reset,
            2 => Cause::Fall,
            _ => Cause::Crash,
        };
        let before = Car::at(&track, 120. * f64::from(i), 30., 2.);
        r.mishap(
            &track,
            &Mishap {
                lap: 4,
                cause,
                before,
            },
        );
    }
    let run = finish(r, &track, 2400);
    assert!(!run.clean());
    assert_eq!(run.miss_at(), Some(120.));
    assert_eq!(run.wrecks.len(), 8);
    assert_eq!(run.wrecks[0].dist, 360000);
    assert_eq!(run.wrecks[7].dist, 1200000);
    assert!(wire::encode(&track, &[run]).is_ok());
}

#[test]
fn overlong_still_produces_a_line_without_growing_while_reversing() {
    let (track, mut r, mut car) = start();
    for i in 1..=MAX_POINTS * 2 {
        car.dist = -(i as f64);
        r.sample(&track, &car, 3 * i as u32, false, false);
    }
    car.dist = 800.;
    car.n = 1.;
    r.sample(&track, &car, 100002, false, false);
    let run = finish(r, &track, 200000);
    assert!(!run.storable());
    assert!(run.points.len() <= MAX_POINTS + 3);
    assert!(Line::from_run(&run).ratio(800.) > 0.);
    assert!(wire::encode(&track, &[run]).is_err());
}
