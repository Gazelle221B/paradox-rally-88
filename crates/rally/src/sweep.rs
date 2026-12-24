//! 壁と縁との当たり。1回ぶんの移動を、`(s, n)` の平面の線でなぞって調べる。
//! 決まりの正は `docs/tech/simulation.md` の「壁と障害物」。障害物と残骸は hazards で扱う。

use crate::car::{Car, Move, corner_force, drift_force};
use crate::mishap::Cause;
use crate::track::{Edge, Era, Road, Track};
use crate::tuning::Tuning;
use libm::{cos, pow, sin, sqrt};
use std::f64::consts::PI;

/// これより小さい食い込み(m)と向きのずれ(ラジアン)は、丸めの差と見て、当たりに数えない。
const ROUNDING: f64 = 1e-9;

/// 車の中心が、中心線から `side`(左が 1、右が −1)の側へ離れられる限り(m)。
/// 壁では車の側面が、縁の無い所では車の中心が、縁に着いた所。
pub fn reach(tuning: &Tuning, road: &Road, side: f64) -> f64 {
    match road.edge(side) {
        Edge::Wall => road.half_width - tuning.car_width / 2.0,
        Edge::Verge => road.half_width + tuning.verge_width - tuning.car_width / 2.0,
        Edge::Void => road.half_width,
    }
}

/// いちばん手前の当たり。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// 左が 1、右が −1。
    pub side: f64,
    pub edge: Edge,
    /// 1回の移動のうち、当たるまでの割合。始めから越えていれば 0。
    pub part: f64,
    /// 面へ向かう速さ(m/s)。ほとんど平行に当たると、0 以下のこともある。
    pub speed: f64,
    /// 当たった所の道。
    road: Road,
}

/// `step` のとおりに動くと当たる物。状態は変えない。
pub fn trace(tuning: &Tuning, track: &Track, era: Era, car: &Car, step: &Move) -> Option<Hit> {
    let road = |part: f64| track.road(era, car.dist + step.ds * part);
    let bends = track.width_bends(car.s, step.ds);
    let mut first: Option<Hit> = None;
    for side in [1.0, -1.0] {
        // 壁までの残り。幅の折れ目と折れ目のあいだでは、まっすぐに変わる。
        let room = |part: f64| reach(tuning, &road(part), side) - side * (car.n + step.dn * part);
        let (mut from, mut left) = (0.0, room(0.0));
        for to in bends.into_iter().chain([1.0]) {
            let next = room(to);
            if left.min(next) >= -ROUNDING {
                (from, left) = (to, next);
                continue;
            }
            let left = left.max(0.0);
            let part = if left > 0.0 {
                from + (to - from) * left / (left - next)
            } else {
                from
            };
            if first.is_none_or(|hit| part < hit.part) {
                // 折れ目ちょうどで当たったときに、手前の傾きを使わないよう、少し先を見る。
                let road = road((part + to) / 2.0);
                let tilt = road.wall_tilt(side * reach(tuning, &road, side));
                first = Some(Hit {
                    side,
                    edge: road.edge(side),
                    part,
                    speed: car.pace(step) * sin(side * car.psi - tilt),
                    road,
                });
            }
            break;
        }
    }
    first
}

/// 車を1回動かす。壁では滑らせ、クラッシュか落下なら、当たった所で止めて、原因を返す。
/// 終わったとき、車は、走れる範囲の外にいない。
pub(crate) fn travel(
    car: &mut Car,
    tuning: &Tuning,
    track: &Track,
    era: Era,
    step: &Move,
) -> Option<Cause> {
    let cause = move_between_edges(car, tuning, track, era, step);
    car.remember_progress();
    cause
}

fn move_between_edges(
    car: &mut Car,
    tuning: &Tuning,
    track: &Track,
    era: Era,
    step: &Move,
) -> Option<Cause> {
    car.touching = false;
    let Some(hit) = trace(tuning, track, era, car, step) else {
        car.move_along(track, step);
        press(car, tuning, track, era);
        return None;
    };
    let cause = match hit.edge {
        Edge::Void => Some(Cause::Fall),
        Edge::Wall | Edge::Verge if hit.speed >= tuning.crash_speed => Some(Cause::Crash),
        Edge::Wall | Edge::Verge => None,
    };
    let mut ds = step.ds * hit.part;
    if cause.is_none() {
        // 残りの時間は、面に沿って滑る。
        let wall = hit.side * reach(tuning, &hit.road, hit.side);
        let tilt = hit.road.wall_tilt(wall);
        let rest = car.pace(step) / tuning.hz * (1.0 - hit.part);
        let along = rest * cos(hit.side * car.psi - tilt);
        ds += along * cos(tilt) / (1.0 - wall * hit.road.curvature);
    }
    let curvature = track.road(era, car.s).curvature;
    car.move_along(
        track,
        &Move {
            v: step.v,
            ds,
            dn: step.dn * hit.part,
            // 車が曲がった分は変えずに、道が曲がった分だけを、進んだ距離に合わせる。
            dpsi: step.dpsi + curvature * (step.ds - ds),
        },
    );
    let road = track.road(era, car.s);
    if cause.is_some() {
        // 当たったときの向きと速さは、残しておく。
        car.n = car
            .n
            .clamp(-reach(tuning, &road, -1.0), reach(tuning, &road, 1.0));
        limit_verge(car, tuning, &road);
        return cause;
    }
    car.n = hit.side * reach(tuning, &road, hit.side);
    car.touching = true;
    press(car, tuning, track, era);
    None
}

/// 道を出た回から、下り坂でも、ニトロ中でも路外の上限を守る。
pub(crate) fn limit_verge(car: &mut Car, tuning: &Tuning, road: &Road) {
    if car.off_road(road) {
        let depth = ((car.n.abs() - road.half_width) / tuning.verge_width).min(1.);
        car.v = car.v.min(tuning.verge_speed * (1. - depth * depth));
    }
}

/// 動いたあとの位置を範囲に収め、壁に着いたまま外を向いていれば、壁と平行に直す。
/// 壁へ切り続けている間は、線が壁を越えない回も、触れていると数える。
fn press(car: &mut Car, tuning: &Tuning, track: &Track, era: Era) {
    let road = track.road(era, car.s);
    for side in [1.0, -1.0] {
        let reach = reach(tuning, &road, side);
        if side * car.n < reach - ROUNDING {
            continue;
        }
        car.n = side * reach.min(side * car.n);
        if road.edge(side) == Edge::Void {
            continue;
        }
        // 左の壁は左へ、右の壁は右へ測った角度にそろえて、左右を同じ式で見る。
        let tilt = road.wall_tilt(side * reach);
        let outward = side * car.psi - tilt;
        let normal = sin(outward);
        if normal > ROUNDING {
            if road.curvature != 0. {
                // カーブで壁に向きを直してもらうほど、前へ進む勢いを失う。
                let impact = car.v * normal;
                car.v = (car.v * cos(outward).abs() - road.grip.longitudinal * impact).max(0.);
            }
            car.psi = side * (tilt + (outward / PI - 0.5).ceil() * PI);
            car.touching = true;
        }
    }
    limit_verge(car, tuning, &road);
    if car.touching {
        // 内側でも外側でも、実際に車が描く半径で上限を決める。
        if road.curvature != 0. {
            let radius = (1. - car.n * road.curvature) / road.curvature.abs();
            let mut force = corner_force(tuning, &road, road.curvature);
            if car.slip != 0. {
                force *= drift_force(tuning, &road);
            }
            car.v = car.v.min(sqrt(force * radius));
        }
        let kept = pow(
            1.0 - tuning.scrape_loss,
            1.0 / (tuning.scrape_time * tuning.hz),
        );
        car.v *= kept;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Controls;
    use crate::car::Boost;
    use crate::mishap;
    use crate::tuning::MPH;
    use std::f64::consts::{FRAC_PI_2, TAU};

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
    const COAST: Controls = Controls {
        throttle: 0.0,
        ..GAS
    };

    fn setup() -> (Tuning, Track) {
        let tuning = Tuning::load().unwrap();
        let track = Track::new(&tuning).unwrap();
        (tuning, track)
    }

    fn start(track: &Track, id: &str) -> f64 {
        track.sections().iter().find(|s| s.id == id).unwrap().start
    }

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} {b}");
    }

    fn assert_inside(tuning: &Tuning, track: &Track, era: Era, car: &Car) {
        let road = track.road(era, car.s);
        assert!(car.n <= reach(tuning, &road, 1.0), "{era:?} {car:?}");
        assert!(-car.n <= reach(tuning, &road, -1.0), "{era:?} {car:?}");
        for x in [car.s, car.n, car.psi, car.v, car.dist] {
            assert!(x.is_finite(), "{car:?}");
        }
    }

    /// 試験の場面を選ぶだけの乱数(0 以上 1 未満)。
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut x = self.0;
            x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((x ^ (x >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
        }

        fn below(&mut self, count: usize) -> usize {
            (self.roll() * count as f64) as usize
        }
    }

    /// 線を細かく刻んで、別のやり方で調べた、いちばん深い食い込み(m)。負なら、触れていない。
    fn deepest(tuning: &Tuning, track: &Track, era: Era, car: &Car, step: &Move) -> f64 {
        let depth = |i: u32| {
            let part = f64::from(i) / 2000.0;
            let road = track.road(era, car.dist + step.ds * part);
            let n = car.n + step.dn * part;
            (n - reach(tuning, &road, 1.0)).max(-n - reach(tuning, &road, -1.0))
        };
        (0..=2000).map(depth).fold(f64::MIN, f64::max)
    }

    /// 当たりを、線を刻んだ別の計算と比べながら、壁へ 4,000 回当てる。
    /// 時代、左右、角度、幅をつなぐ区間、止まった状態、逆走、こすり続ける場合を混ぜる。
    #[test]
    fn s8_no_car_ever_gets_through_a_wall() {
        let (tuning, track) = setup();
        let mut dice = Dice(88);
        let fastest = tuning.top_speed * tuning.nitro_speed;
        let boost = Boost {
            speed: tuning.nitro_speed,
            acceleration: tuning.nitro_acceleration,
        };
        let (mut crashes, mut falls, mut scrapes, mut longest) = (0, 0, 0, 0);
        let (mut joined, mut stopped, mut reversed) = (0, 0, 0);
        for case in 0..4000 {
            let era = Era::ALL[case % 7];
            let side = [1.0, -1.0][case / 7 % 2];
            // 3回に2回は、境目の前後 10 m の、幅をつなぐ区間。
            let section = &track.sections()[dice.below(21)];
            let dist = if case % 3 == 0 {
                section.start + dice.roll() * section.length
            } else {
                joined += 1;
                section.start + (dice.roll() * 2.0 - 1.0) * tuning.width_join
            };
            let v = [fastest, fastest, dice.roll() * fastest, 0.0][case / 14 % 4];
            let mut car = Car::at(&track, dist, v, 0.0);
            let gap = [0.0, 0.0001, dice.roll() * 0.8][case / 56 % 3];
            car.n = side * (reach(&tuning, &track.road(era, car.s), side) - gap);
            // 半分は浅い角度。残りは、逆走も含めて、どちらへでも。
            let toward = if case % 2 == 0 {
                (dice.roll() - 0.2) * 0.3
            } else {
                dice.roll() * TAU
            };
            car.psi = side * toward;
            stopped += u32::from(v == 0.0);
            reversed += u32::from(cos(car.psi) < 0.0);

            let controls = Controls {
                throttle: dice.roll().round(),
                steer: side * [1.0, 1.0, 0.0, -1.0][dice.below(4)],
                drift: dice.below(4) == 0,
                ..GAS
            };
            let mut run = 0;
            for _ in 0..40 {
                let before = car;
                let step = { car }.steer_for(&tuning, &track, era, &controls, boost);
                let v = step.v;
                let cause = car.advance(&tuning, &track, era, &controls, boost);
                assert_inside(&tuning, &track, era, &car);
                // 半径 24 m の内側の壁(古代の見えない壁)でも、これより速くは進まない。
                let depth = deepest(&tuning, &track, era, &before, &step);
                let hit = trace(&tuning, &track, era, &before, &step);
                if depth > 1e-6 {
                    assert!(hit.is_some(), "見落とし {depth} {before:?}");
                } else if depth < -1e-6 {
                    assert!(hit.is_none(), "早とちり {depth} {before:?}");
                    assert_eq!(cause, None);
                }
                if let Some(hit) = hit {
                    assert!((0.0..=1.0).contains(&hit.part));
                    match hit.edge {
                        Edge::Void => assert_eq!(cause, Some(Cause::Fall)),
                        _ if hit.speed >= 12.0 => assert_eq!(cause, Some(Cause::Crash)),
                        _ => assert!(cause.is_none() && car.touching && car.v <= v),
                    }
                }
                // 当たっても、当たらなかったときより先へは進まない(道の内側ほど速く進む分は除く)。
                let bulge = [before.s, car.s]
                    .map(|s| track.road(era, s))
                    .map(|road| 1.0 / (1.0 - road.curvature.abs() * reach(&tuning, &road, 1.0)))
                    .into_iter()
                    .fold(1.0, f64::max);
                let path = before.v.max(v) / tuning.hz;
                assert!((car.dist - before.dist).abs() <= path * bulge + 1e-9);

                run = if car.touching { run + 1 } else { 0 };
                longest = longest.max(run);
                scrapes += u32::from(car.touching);
                crashes += u32::from(cause == Some(Cause::Crash));
                falls += u32::from(cause == Some(Cause::Fall));
                if let Some(cause) = cause {
                    mishap::settle(&mut car, &tuning, &track, cause);
                    assert_inside(&tuning, &track, era, &car);
                    break;
                }
            }
        }
        println!(
            "S-8 クラッシュ {crashes} / 落下 {falls} / こすった回 {scrapes}(続けて最長 {longest})\
             / つなぎ {joined} / 停止 {stopped} / 逆走 {reversed}"
        );
        for count in [crashes, falls, scrapes, joined, stopped, reversed] {
            assert!(count > 200, "{count}");
        }
        assert_eq!(longest, 40);
    }

    /// 幅をつなぐ区間が、左コーナーにかかる所。壁の傾きに曲率を入れないと、
    /// 壁を越えるのに、面へ向かう速さが負になる。
    #[test]
    fn s8_the_inner_wall_at_the_start_of_the_cutting() {
        let (tuning, track) = setup();
        for v in [15.0, 15.0_f64.next_up()] {
            let mut car = Car::at(&track, start(&track, "D"), v, 0.0);
            let road = track.road(Era::Y1980, car.s);
            let limit = reach(&tuning, &road, 1.0);
            (car.n, car.psi) = (limit - 0.0001, -0.081);
            let step = car.plan(&tuning, &road, v, 0.0);
            let hit = trace(&tuning, &track, Era::Y1980, &car, &step).unwrap();
            assert_eq!((hit.side, hit.edge), (1.0, Edge::Wall));
            assert!(hit.part < 0.2 && hit.speed > 0.0, "{hit:?}");
            assert!(sin(car.psi - road.half_width_slope.atan()) < 0.0);
            let over =
                car.n + step.dn - reach(&tuning, &track.road(Era::Y1980, car.dist + step.ds), 1.0);
            println!(
                "S-8 D の始まり: 食い込み {over:.6} m、面へ向かう速さ {:.4} m/s",
                hit.speed
            );
            assert!((0.0005..0.003).contains(&over), "{over}");

            assert_eq!(
                car.advance(&tuning, &track, Era::Y1980, &COAST, Boost::NONE),
                None
            );
            assert!(car.touching);
            let road = track.road(Era::Y1980, car.s);
            assert_eq!(car.n, reach(&tuning, &road, 1.0));
            assert_inside(&tuning, &track, Era::Y1980, &car);
        }
    }

    /// 面へ向かう速さが負でも、線が壁を越えれば、当たりのまま。
    #[test]
    fn s8_position_alone_decides_a_hit() {
        let (tuning, track) = setup();
        let mut car = Car::at(&track, 100.0, 20.0, 0.0);
        // 始めから越えている車が、内側を向いて戻りつつある。
        (car.n, car.psi) = (5.7, -0.05);
        assert_eq!(
            car.advance(&tuning, &track, Era::Y1980, &COAST, Boost::NONE),
            None
        );
        assert!(car.touching && car.v < 20.0);
        // 向きは、もう内側なので、変えない。
        assert_eq!((car.n, car.psi), (5.5, -0.05));
    }

    /// 境目は、ちょうど 12 m/s。1目盛り下は、こすり。左右も、逆走も同じ。
    #[test]
    fn a_crash_needs_the_full_speed_into_the_wall() {
        let (tuning, track) = setup();
        for side in [1.0, -1.0] {
            for (v, expected) in [
                (12.0, Some(Cause::Crash)),
                (12.0_f64.next_down(), None),
                (53.0, Some(Cause::Crash)),
            ] {
                let mut car = Car::at(&track, 100.0, v, 0.0);
                (car.n, car.psi) = (side * 5.45, side * FRAC_PI_2);
                let road = track.road(Era::Y1980, car.s);
                let step = car.plan(&tuning, &road, v, 0.0);
                let cause = travel(&mut car, &tuning, &track, Era::Y1980, &step);
                assert_eq!(cause, expected, "{side} {v}");
                assert_eq!(car.touching, expected.is_none());
                close(car.n, side * 5.5);
            }
            for (psi, along) in [(0.3, 0.0), (PI - 0.3, PI)] {
                let mut car = Car::at(&track, 100.0, 30.0, 0.0);
                (car.n, car.psi) = (side * 5.4, side * psi);
                let cause = car.advance(&tuning, &track, Era::Y1980, &GAS, Boost::NONE);
                assert_eq!((cause, car.n), (None, side * 5.5));
                close(car.psi, side * along);
            }
        }
    }

    /// 当たった点まで進み、残りの時間は、面に沿って滑る。
    #[test]
    fn a_scrape_spends_the_rest_of_the_step_along_the_wall() {
        let (tuning, track) = setup();
        let mut car = Car::at(&track, 100.0, 30.0, 0.0);
        (car.n, car.psi) = (5.45, 0.2);
        let road = track.road(Era::Y1980, car.s);
        let step = car.plan(&tuning, &road, 30.0, 0.0);
        let part = 0.05 / (0.5 * 0.2_f64.sin());
        assert_eq!(travel(&mut car, &tuning, &track, Era::Y1980, &step), None);
        // 直線では、滑る速さは、壁に平行な分。
        close(car.dist, 100.0 + 0.5 * 0.2_f64.cos());
        close(car.v, 30.0 * 0.85_f64.powf(1.0 / 30.0));
        assert_eq!((car.progress, car.progress_v), (car.dist, car.v));
        assert!(part < 1.0);
    }

    /// 壁へ切り続けると、0.5 秒で 15% 落ちる。途切れずに触れている。
    #[test]
    fn half_a_second_of_scraping_costs_fifteen_percent() {
        let (tuning, track) = setup();
        for side in [1.0, -1.0] {
            let mut car = Car::at(&track, 50.0, 30.0, 0.0);
            car.n = side * 5.5;
            let controls = Controls {
                steer: side,
                ..COAST
            };
            let mut lost = 0.0;
            for _ in 0..30 {
                let road = track.road(Era::Y1980, car.s);
                let v = car.next_speed(&tuning, &road, crate::car::Pedals::RELEASED, Boost::NONE);
                lost += (v / car.v).ln();
                assert_eq!(
                    car.advance(&tuning, &track, Era::Y1980, &controls, Boost::NONE),
                    None
                );
                assert!(car.touching);
                assert_eq!((car.n, car.psi), (side * 5.5, 0.0));
            }
            assert!(((car.v / 30.0).ln() - lost - 0.85_f64.ln()).abs() < 1e-9);

            // 離れれば、その回から触れていない。壁と平行に走るだけでは、触れない。
            car.advance(&tuning, &track, Era::Y1980, &COAST, Boost::NONE);
            assert!(!car.touching && car.n == side * 5.5);
        }
    }

    /// 壁と平行に走って、狭まる区間へ入る。壁に沿ってこすり、外へは出ない。
    #[test]
    fn a_narrowing_wall_pushes_the_car_in() {
        let (tuning, track) = setup();
        // 頂上から落下へは広がるので、登り直線から切り通し(幅 11 → 8 m)を使う。
        let join = start(&track, "D") - tuning.width_join;
        for side in [1.0, -1.0] {
            let mut car = Car::at(&track, join - 3.0, 20.0, 0.0);
            car.n = side * 4.5;
            let (mut before, mut inside) = (0, 0);
            while car.dist < join + 9.0 {
                let wide = car.dist < join;
                assert_eq!(
                    car.advance(&tuning, &track, Era::Y1980, &COAST, Boost::NONE),
                    None
                );
                assert_inside(&tuning, &track, Era::Y1980, &car);
                if wide && car.dist < join {
                    before += u32::from(car.touching);
                } else {
                    inside += u32::from(car.touching);
                }
            }
            assert_eq!(before, 0);
            // 1度向きを直せば、壁と平行なので、もうこすらない。
            assert!(inside >= 1);
            assert!(car.psi * side < -0.05, "{car:?}");
        }
    }

    /// 古代は、縁を越えて外へ出られる。出ている間は、上限が 40 mph。その先に、見えない壁がある。
    #[test]
    fn the_verge_is_slow_and_ends_at_a_wall() {
        let (tuning, track) = setup();
        let cap = 40.0 * MPH;
        // 平らに近い A と、下りの G2。
        for (id, inside) in [("A", 100.0), ("G2", 10.0)] {
            let place = |v: f64, over: f64| {
                let mut car = Car::at(&track, start(&track, id) + inside, v, 0.0);
                car.n = track.road(Era::Ancient, car.s).half_width + over;
                car
            };
            let after = |mut car: Car, controls: Controls, boost: Boost, ticks: u32| {
                let home = car;
                for _ in 0..ticks {
                    car.advance(&tuning, &track, Era::Ancient, &controls, boost);
                    // 速さだけを見るので、同じ所へ戻す。
                    (car.s, car.n, car.psi, car.dist) = (home.s, home.n, 0.0, home.dist);
                }
                car.v
            };
            let nitro = Boost {
                speed: 1.2,
                acceleration: 1.5,
            };
            for boost in [Boost::NONE, nitro] {
                assert!(after(place(0.0, 0.5), GAS, boost, 3000) <= cap);
                assert!(after(place(0.0, 0.5), GAS, boost, 3000) > 0.9 * cap);
                for depth in [0.5, 3.0, 5.0] {
                    let limit = cap * (1. - (depth / tuning.verge_width).powi(2));
                    let one = after(place(88.0 * MPH, depth), GAS, boost, 1);
                    let settled = after(place(88.0 * MPH, depth), GAS, boost, 600);
                    assert!((one - limit).abs() < 1e-9, "{id} {depth} {one}");
                    assert!((settled - limit).abs() < 0.1, "{id} {settled}");
                }
            }
            // 路外へ出た回から上限を守り、ブレーキを踏めば、それ以下にも落とせる。
            let one = after(place(88.0 * MPH, 0.5), GAS, Boost::NONE, 1);
            assert!(one <= cap, "{one}");
            let braked = Controls { brake: 1.0, ..GAS };
            assert!(after(place(88.0 * MPH, 0.5), braked, Boost::NONE, 1) <= one);
            assert!(after(place(one, 0.5), braked, Boost::NONE, 1) < one);
            // 縁の上までは、道。
            let on_road = after(place(60.0 * MPH, 0.0), GAS, Boost::NONE, 60);
            assert!(on_road > 60.0 * MPH, "{on_road}");
        }

        let road = track.road(Era::Ancient, 100.0);
        close(reach(&tuning, &road, 1.0), 13.0 * 1.5 / 2.0 + 6.0 - 1.0);
        for side in [1.0, -1.0] {
            for (psi, expected) in [(0.2, None), (1.2, Some(Cause::Crash))] {
                let mut car = Car::at(&track, 100.0, 17.0, 0.0);
                (car.n, car.psi) = (side * 14.7, side * psi);
                assert!(car.off_road(&road));
                let cause = car.advance(&tuning, &track, Era::Ancient, &COAST, Boost::NONE);
                assert_eq!(cause, expected);
                close(car.n, side * 14.75);
            }
        }
    }

    /// 超未来は、車の中心が縁を越えたら、どんなに遅くても落ちる。越えるまでは、何も起きない。
    #[test]
    fn the_open_edge_drops_the_car() {
        let (tuning, track) = setup();
        for side in [1.0, -1.0] {
            let mut car = Car::at(&track, 100.0, 5.0, 0.0);
            (car.n, car.psi) = (side * 5.0, side * 0.3);
            let mut ticks = 0;
            let cause = loop {
                let cause = car.advance(&tuning, &track, Era::FarFuture, &COAST, Boost::NONE);
                assert!(!car.touching);
                ticks += 1;
                if cause.is_some() || ticks > 600 {
                    break cause;
                }
                assert!(car.n.abs() < 6.5 && !car.off_road(&track.road(Era::FarFuture, car.s)));
            };
            assert_eq!(cause, Some(Cause::Fall));
            close(car.n, side * 6.5);
        }
    }
}
