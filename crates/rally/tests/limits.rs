//! M0 の試走で見つけた、壁や路外を使って制動を省ける走り。
//! 入力だけ変え、同じスタートから同じ地点までを比べる。
use rally::{
    Controls, Race,
    car::corner_force,
    pilot::{Pilot, Skill},
    track::Era,
    tuning::{MPH, Table},
};

fn start(era: Era) -> Race {
    let mut race = Race::new(Table::load().unwrap().tuning().unwrap(), era).unwrap();
    race.release();
    race
}

#[test]
fn 壁に沿って全開のまま曲がってもコーナーの限界を超えない() {
    for era in [Era::Y1980, Era::Modern] {
        let lap = |wall: bool| {
            let mut race = start(era);
            let mut pilot = Pilot::new(Skill::Ideal, 88);
            let mut touches = 0;
            for _ in 0..9000 {
                let k = race.track().road(era, race.car().s).curvature;
                let input = if wall {
                    Controls {
                        throttle: 1.,
                        steer: if k == 0. { 0. } else { k.signum() },
                        analog: true,
                        ..Controls::default()
                    }
                } else {
                    pilot.controls(&race)
                };
                race.step(input);
                if let Some(p) = race.last_passage() {
                    return (p.seconds, touches);
                }
                let car = race.car();
                let road = race.track().road(era, car.s);
                if car.touching && road.curvature != 0. {
                    touches += 1;
                    let radius = 1. / road.curvature.abs() - car.n * road.curvature.signum();
                    let max = (corner_force(race.tuning(), &road, road.curvature) * radius).sqrt();
                    assert!(
                        car.v <= max + 1e-9,
                        "{era:?} s={} 速度{} > 限界{} mph",
                        car.s,
                        car.v / MPH,
                        max / MPH
                    );
                }
            }
            panic!("{era:?} 1周を終えられない");
        };
        let (ideal, _) = lap(false);
        let (wall, touches) = lap(true);
        eprintln!("{era:?} 1周 理想 {ideal:.3} 秒 / 壁 {wall:.3} 秒");
        assert!(touches > 0);
        assert!(wall > ideal);
    }
}

#[test]
fn 古代の路外に高速で飛び出しても上限を超えず先に着かない() {
    for (approach, bend, goal) in [("A", "B", "D"), ("C", "D", "E2")] {
        let run = |skip_braking: bool| {
            let era = Era::Ancient;
            let mut race = start(era);
            let end = race
                .track()
                .sections()
                .iter()
                .find(|s| s.id == goal)
                .unwrap()
                .start;
            let mut pilot = Pilot::new(Skill::Ideal, 88);
            let mut maximum = 0.0_f64;
            for tick in 0..3600 {
                let car = race.car();
                if car.dist >= end {
                    return (f64::from(tick) / race.tuning().hz, maximum);
                }
                let road = race.track().road(era, car.s);
                if car.off_road(&road) {
                    maximum = maximum.max(car.v);
                    assert!(
                        car.v <= race.tuning().verge_speed,
                        "{bend} 路外 {} mph",
                        car.v / MPH
                    );
                }
                let section = &race.track().section(car.s).id;
                let mut input = pilot.controls(&race);
                if skip_braking && (section == approach || section == bend) {
                    input.throttle = 1.;
                    input.brake = 0.;
                }
                race.step(input);
            }
            panic!("{goal} まで進めない");
        };
        let (ideal, _) = run(false);
        let (rush, max) = run(true);
        eprintln!(
            "古代 {goal} 入口 理想 {ideal:.3} 秒 / 路外 {rush:.3} 秒、最高 {:.3} mph",
            max / MPH
        );
        assert!(max > 0.);
        assert!(rush > ideal);
    }
}
