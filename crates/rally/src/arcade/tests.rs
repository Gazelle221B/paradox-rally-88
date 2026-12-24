use super::*;
use crate::{
    Controls,
    ghosts::State,
    wire::{self, CLEAN, Point},
};

fn arcade(trial: Trial) -> Race {
    let mut race = Race::new(Tuning::load().unwrap(), Era::Y1980).unwrap();
    let length = (race.track.length() * 1000.).round() as u32;
    let p = Point {
        dist: 0,
        tick: 0,
        side: 0,
        yaw: 0,
        flags: 0,
    };
    let mut guests = Vec::new();
    for era in [Era::Y1980, Era::Ancient] {
        for i in 0..5 {
            guests.push(Run {
                length,
                time: 60000,
                miss: (i == 4).then_some(900_000),
                era,
                car: 2,
                paint: 0,
                shade: 0,
                shade_color: i,
                assist: Assist::Off,
                marks: if i == 4 { 0 } else { CLEAN },
                wrecks: Vec::new(),
                points: vec![
                    p,
                    Point {
                        dist: length as i32,
                        tick: 3600,
                        ..p
                    },
                ],
            });
        }
    }
    race.enable_arcade(guests, trial).unwrap();
    race.release();
    race
}

fn fleet(race: &mut Race) -> &mut Fleet {
    &mut race.arcade.as_mut().unwrap().group.as_mut().unwrap().fleet
}

fn cross(race: &mut Race) {
    race.car = Car::at(&race.track, race.track.length() - 0.2, 42., race.car.gauge);
    race.step(Controls {
        throttle: 1.,
        ..Default::default()
    });
    assert_eq!(race.dropped_events(), 0);
}

#[test]
fn gate_skips_contacts_and_changes_guests_to_own_laps_newest_first() {
    let mut r = arcade(Trial::default());
    assert!(r.fleet().unwrap().cars[1].miss_at.is_some());
    assert_eq!(
        r.fleet()
            .unwrap()
            .cars
            .iter()
            .filter(|g| g.miss_at.is_some())
            .count(),
        1
    );
    for lap in 1..=5 {
        let prior = (lap - 1) as usize;
        for id in 0..4 {
            assert_eq!(
                r.ghost_source(id),
                (id < prior).then(|| (prior - id) as u16)
            );
        }
        assert_eq!(r.objects().len(), 8);
        for _ in 0..4 {
            r.step(Controls::default());
        }
        let len = r.track.length();
        fleet(&mut r).cars[0].pos = len + 0.1;
        cross(&mut r);
        assert!(
            r.events()
                .iter()
                .all(|e| !matches!(e.kind, EventKind::Traffic(_)))
        );
        let run = r.completed_runs().last().unwrap();
        assert_eq!(run.lap(), lap);
        assert_eq!(run.points.last().unwrap().tick, 5);
        assert_eq!(
            run.era,
            if lap % 2 == 1 {
                Era::Y1980
            } else {
                Era::Ancient
            }
        );
        if lap < 5 {
            assert_eq!(r.phase(), Phase::Tunnel);
            r.release();
        }
    }
    assert_eq!(r.phase(), Phase::Finished);
    let bytes = wire::encode(r.track(), r.completed_runs()).unwrap();
    assert_eq!(wire::decode(r.track(), &bytes).unwrap(), r.completed_runs());
}

#[test]
fn hint_and_aim_match_and_crash_cancels_the_reserved_bottle() {
    let mut r = arcade(Trial::default());
    r.car.gauge = 2.;
    fleet(&mut r).cars[0].pos = 20.;
    let mut input = Controls {
        nitro: true,
        ..Default::default()
    };
    assert_eq!(r.nitro_hint(), Some((0, false)));
    r.step(input);
    assert!(r.events().iter().any(|e| e.kind == EventKind::Targeted(0)));
    assert_eq!(r.fleet().unwrap().cars[0].state, State::Target);
    assert!(r.nitro_hint().is_none());
    r.car.nitro_left = r.tuning.reserve_ticks;
    fleet(&mut r).cars[1].pos = 22.;
    assert_eq!(r.nitro_hint(), Some((1, true)));
    input.reset = true;
    r.step(input);
    assert_eq!(r.phase(), Phase::Blackout);
    assert_eq!(r.car().gauge, 1.);
    assert!(!r.arcade.as_ref().unwrap().reserved);
    assert_ne!(r.fleet().unwrap().cars[0].state, State::Target);
    for _ in 0..=r.tuning.reset_blackout {
        r.step(Controls::default());
    }
    assert_eq!(r.car().nitro_left, 0);
    cross(&mut r);
    let run = &r.completed_runs()[0];
    assert!(!run.clean() && run.wrecks.is_empty());
    assert!(run.points.iter().any(|p| p.flags & 8 != 0));
}

#[test]
fn the_last_blackout_frame_is_still_protected_from_a_push() {
    let mut r = arcade(Trial::default());
    r.phase = Phase::Blackout;
    r.car.blackout = 1;
    r.car.progress_v = 25.;
    fleet(&mut r).cars[0].pos = 1.;
    let expected = crate::mishap::restart_speed(&r.car, &r.tuning);
    r.step(Controls::default());
    assert_eq!(r.phase, Phase::Running);
    assert_eq!(r.car.v, expected);
    assert!(
        r.events()
            .iter()
            .all(|e| !matches!(e.kind, EventKind::Traffic(o) if o.pushed.is_some()))
    );
}

#[test]
fn last_twelve_ticks_queue_once_and_aim_only_at_the_next_ignition() {
    for early in [false, true] {
        let mut r = arcade(Trial::default());
        r.car.nitro_left = r.tuning.reserve_ticks + u16::from(early);
        fleet(&mut r).cars[0].pos = 19.;
        r.step(Controls {
            nitro: true,
            ..Default::default()
        });
        assert_ne!(r.fleet().unwrap().cars[0].state, State::Target);
        while r.car.nitro_left > 0 {
            if !early {
                assert!(r.nitro_hint().is_none());
            }
            r.step(Controls::default());
        }
        assert_eq!(r.car.gauge, 1.);
        fleet(&mut r).cars[1].pos = r.car.progress + 14.;
        if !early {
            assert!(r.nitro_hint().is_none());
        }
        r.step(Controls::default());
        assert_eq!(
            r.events().iter().any(|e| e.kind == EventKind::Targeted(1)),
            !early
        );
        assert_eq!(r.car.gauge, if early { 1. } else { 0. });
    }
}

#[test]
fn an_expiring_leader_changes_the_body_used_for_smash_this_tick() {
    let mut r = arcade(Trial::default());
    r.car.n = 2.8;
    r.car.gauge = 0.;
    let f = fleet(&mut r);
    f.cars[0].state = State::Link;
    f.cars[0].arrived = true;
    f.cars[0].miss_at = Some(0.);
    f.train.links.push(0);
    f.cars[1].state = State::Target;
    f.cars[1].pos = 2.;
    r.step(Controls::default());
    assert_eq!(r.fleet().unwrap().cars[0].state, State::Gone);
    assert_ne!(r.fleet().unwrap().cars[1].state, State::Gone);
    assert_eq!(r.car.gauge, 0.);
}

#[test]
fn cost_alternates_without_replacing_the_four_clean_guests_or_the_course() {
    let mut r = arcade(Trial::cost());
    let objects = r.objects().to_vec();
    let input = Controls {
        drift: true,
        nitro: true,
        throttle: 1.,
        ..Default::default()
    };
    for lap in 1..=4 {
        assert_eq!(r.era(), Era::Y1980);
        assert_eq!(r.trial().ghosts_shown_only, lap % 2 == 0);
        assert_eq!(r.objects(), objects);
        assert!(r.fleet().unwrap().cars.iter().all(|c| c.miss_at.is_none()));
        assert!(r.ghost_source(0).is_none());
        fleet(&mut r).cars[0].pos = 3.;
        for _ in 0..=r.tuning.link_ticks {
            r.step(input);
        }
        assert_eq!(r.car.nitro_left, 0);
        assert_eq!(r.fleet().unwrap().train.links.len(), lap % 2);
        assert_eq!(r.draft(), Boost::NONE);
        cross(&mut r);
        r.release();
    }
}

#[test]
fn no_repeated_crash_at_the_first_step_after_a_reset() {
    let mut r = arcade(Trial::default());
    for era in [Era::Y1980, Era::Ancient] {
        assert_eq!(r.era(), era);
        // ここでは固定障害物への最初の衝突と復帰だけを見る。
        // 同じ位置に前周の残骸があると、手前の残骸のほうが先に砕ける。
        r.arcade.as_mut().unwrap().field = Field::new(&r.tuning, &r.track, era);
        for obj in r.objects().to_vec() {
            let start = obj.s - obj.half_length - r.tuning.contact_length / 2. - 0.10;
            r.car = Car::at(&r.track, start, 28., 1.);
            let road = r.track.road(era, start);
            let side = obj.n.signum();
            r.car.n = side
                * obj
                    .n
                    .abs()
                    .min(crate::sweep::reach(&r.tuning, &road, side) - 0.02);
            r.step(Controls::default());
            assert_eq!(r.phase, Phase::Blackout, "{era:?} {obj:?}");
            let mut count = 0;
            while r.phase == Phase::Blackout && count <= r.tuning.crash_blackout {
                r.step(Controls::default());
                count += 1;
            }
            assert_eq!(count, r.tuning.crash_blackout);
            r.step(Controls {
                throttle: 1.,
                ..Default::default()
            });
            assert_eq!(r.phase, Phase::Running, "{era:?} {obj:?}");
        }
        cross(&mut r);
        r.release();
    }
}
