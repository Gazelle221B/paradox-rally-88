//! 固定障害物と、前の周のクラッシュが残した残骸。
use crate::{
    car::{Car, Move},
    mishap::Cause,
    sweep,
    track::{Era, Track},
    tuning::Tuning,
};
use libm::{cos, pow, sin};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Rock,
    Log,
    Taxi,
    Barrier,
    /// 近未来の、低く浮かぶ無人機。
    Drone,
    /// 現代の、峠の対向車。
    Oncoming,
    Wreck(u16),
    Sign(u16),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Object {
    pub s: f64,
    pub n: f64,
    pub half_length: f64,
    pub half_width: f64,
    pub kind: Kind,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    pub part: f64,
    pub index: usize,
    pub normal: [f64; 2],
}
#[derive(Clone, Debug)]
pub struct Field {
    objects: Vec<Object>,
    crashes: Vec<(u16, f64, f64)>,
    lap: u16,
}
impl Field {
    pub fn new(t: &Tuning, track: &Track, era: Era) -> Self {
        let mut f = Self {
            objects: Vec::new(),
            crashes: Vec::new(),
            lap: 1,
        };
        f.next_lap(t, track, era, 1);
        f
    }
    pub fn objects(&self) -> &[Object] {
        &self.objects
    }
    pub fn crash(&mut self, lap: u16, dist: f64, n: f64) {
        if !dist.is_finite() || !n.is_finite() {
            return;
        }
        // 同じ事故地点は新しい周の札にまとめる。
        self.crashes
            .retain(|&(_, s, x)| (s - dist).abs() > 4.5 || (x < 0.) != (n < 0.));
        self.crashes.push((lap, dist, n));
        if self.crashes.len() > 3 {
            self.crashes.remove(0);
        }
    }
    pub fn next_lap(&mut self, t: &Tuning, track: &Track, era: Era, lap: u16) {
        self.lap = lap;
        self.objects.clear();
        if matches!(
            era,
            Era::Y1980 | Era::Ancient | Era::Modern | Era::NearFuture
        ) {
            // 代表ラインにかかる3個と、路肩の5個。暗転明けの車が中央から動き出せる道を残す。
            for (i, (id, part, side, center)) in [
                ("E1", 0.55, 1., false),
                ("E3", 0.75, 1., era == Era::Ancient),
                ("E5", 0.5, 1., era != Era::Ancient),
                ("G1", 0.4, -1., era != Era::Ancient),
                ("G2", 0.5, 1., era == Era::Ancient),
                ("G3", 0.6, -1., false),
                ("G4", 0.65, 1., era != Era::Ancient),
                ("G5", 0.65, -1., era == Era::Ancient),
            ]
            .into_iter()
            .enumerate()
            {
                let sec = track
                    .sections()
                    .iter()
                    .find(|s| s.id == id)
                    .expect("固定区間");
                let s = sec.start + part * sec.length;
                let half_width = 0.35;
                let n = if center {
                    let avoid = if era == Era::Ancient { 1. } else { -1. };
                    avoid * (half_width + t.car_width / 2. + 0.25)
                } else {
                    side * (track.road(era, s).half_width - half_width - 0.3)
                };
                let kind = match (era, i % 2) {
                    (Era::Ancient, 0) => Kind::Rock,
                    (Era::Ancient, _) => Kind::Log,
                    (_, 0) => Kind::Barrier,
                    (Era::Modern, _) => Kind::Oncoming,
                    (Era::NearFuture, _) => Kind::Drone,
                    _ => Kind::Taxi,
                };
                self.objects.push(Object {
                    s,
                    n,
                    half_length: 0.65,
                    half_width,
                    kind,
                });
            }
        }
        for &(born, dist, n) in &self.crashes {
            if born >= lap {
                continue;
            }
            let s = track.wrap(dist);
            let road = track.road(era, s);
            // 残骸を端へ寄せて、車体の通れる幅を確保する。
            let width = 1.;
            let side = if n < 0. { -1. } else { 1. };
            let mut object = Object {
                s,
                n: side * (road.half_width - width / 2.),
                half_length: 2.25,
                half_width: width / 2.,
                kind: Kind::Wreck(born),
            };
            if road.zone.runway || 2. * road.half_width - width < t.wreck_clearance {
                object.kind = Kind::Sign(born);
                object.n = side * (road.half_width + 0.6);
            }
            self.objects.push(object);
        }
    }
    pub fn trace(&self, t: &Tuning, car: &Car, step: &Move) -> Option<Contact> {
        self.objects
            .iter()
            .enumerate()
            .filter(|(_, o)| !matches!(o.kind, Kind::Sign(_)))
            .filter_map(|(index, o)| {
                rectangle(
                    [car.s, car.n],
                    [step.ds, step.dn],
                    [o.s, o.n],
                    [
                        o.half_length + t.contact_length / 2.,
                        o.half_width + t.car_width / 2.,
                    ],
                )
                .map(|(part, normal)| Contact {
                    part,
                    index,
                    normal,
                })
            })
            .min_by(|a, b| a.part.total_cmp(&b.part))
    }
    pub fn travel(
        &mut self,
        car: &mut Car,
        t: &Tuning,
        track: &Track,
        era: Era,
        step: &Move,
    ) -> (Option<Cause>, Option<u16>) {
        let Some(hit) = self.trace(t, car, step) else {
            return (sweep::travel(car, t, track, era, step), None);
        };
        if sweep::trace(t, track, era, car, step).is_some_and(|wall| wall.part <= hit.part) {
            return (sweep::travel(car, t, track, era, step), None);
        }
        if let Kind::Wreck(lap) = self.objects[hit.index].kind {
            // 残骸を取り除いてから、減速後の残りの区間でも壁や障害物を調べる。
            let removed = self.objects.remove(hit.index);
            self.crashes.retain(|&(born, dist, n)| {
                born != lap
                    || (track.wrap(dist) - removed.s).abs() > 1e-9
                    || (n < 0.) != (removed.n < 0.)
            });
            let kept = 1. - t.wreck_loss;
            let v = step.v * kept;
            let segment = |part| Move {
                v,
                ds: step.ds * part,
                dn: step.dn * part,
                dpsi: step.dpsi * part,
            };
            car.move_along(track, &segment(hit.part));
            car.remember_progress();
            let rest = segment((1. - hit.part) * kept);
            return (self.travel(car, t, track, era, &rest).0, Some(lap));
        }
        let normal = hit.normal;
        let object = self.objects[hit.index];
        let speed = car.pace(step) * (cos(car.psi) * normal[0] + sin(car.psi) * normal[1]);
        let partial = Move {
            v: step.v,
            ds: step.ds * hit.part,
            dn: step.dn * hit.part,
            dpsi: step.dpsi * hit.part,
        };
        car.move_along(track, &partial);
        if hit.part == 0. {
            if normal[0] != 0. {
                car.dist +=
                    object.s - car.s - normal[0] * (object.half_length + t.contact_length / 2.);
                car.s = track.wrap(car.dist);
            } else {
                car.n = object.n - normal[1] * (object.half_width + t.car_width / 2.);
            }
        }
        if speed >= t.crash_speed {
            car.remember_progress();
            return (Some(Cause::Crash), None);
        }
        // 残った移動の法線成分を取り除き、面に沿う方向へ滑らせる。
        let rest = 1. - hit.part;
        let dot = step.ds * normal[0] + step.dn * normal[1];
        let slide = Move {
            v: step.v,
            ds: (step.ds - dot * normal[0]) * rest,
            dn: (step.dn - dot * normal[1]) * rest,
            dpsi: step.dpsi * rest,
        };
        let cause = sweep::travel(car, t, track, era, &slide);
        car.touching = true;
        car.v *= pow(1. - t.scrape_loss, 1. / (t.scrape_time * t.hz));
        if speed > 0. {
            car.psi = if normal[0] != 0. {
                if sin(car.psi) >= 0. {
                    std::f64::consts::FRAC_PI_2
                } else {
                    -std::f64::consts::FRAC_PI_2
                }
            } else {
                if cos(car.psi) >= 0. {
                    0.
                } else {
                    std::f64::consts::PI
                }
            };
        }
        car.remember_progress();
        (cause, None)
    }
}

// 線分と、車体の半分だけ広げた四角の slab 法。
fn rectangle(
    [s, n]: [f64; 2],
    [ds, dn]: [f64; 2],
    [x, y]: [f64; 2],
    [hx, hy]: [f64; 2],
) -> Option<(f64, [f64; 2])> {
    let (mut enter, mut leave, mut normal) = (0f64, 1f64, [0., 0.]);
    for (axis, (p, d, c, h)) in [(s, ds, x, hx), (n, dn, y, hy)].into_iter().enumerate() {
        if d == 0. {
            if p < c - h || p > c + h {
                return None;
            }
            continue;
        }
        let (a, b) = ((c - h - p) / d, (c + h - p) / d);
        let near = a.min(b);
        let far = a.max(b);
        if near > enter {
            enter = near;
            normal = [0., 0.];
            normal[axis] = d.signum();
        }
        leave = leave.min(far);
        if enter > leave {
            return None;
        }
    }
    if leave == 0. && (ds != 0. || dn != 0.) {
        return None;
    }
    if normal == [0., 0.] {
        // 面に沿って滑る次の回も、近い面からの接触。速度の大きい軸で
        // 選ぶと、側面のこすりが次の回に正面衝突へ変わってしまう。
        let axis = usize::from(hy - (n - y).abs() < hx - (s - x).abs());
        let edge = if axis == 0 { s - x } else { n - y };
        normal[axis] = if edge > 0. { -1. } else { 1. };
        let inward = normal[axis] * if axis == 0 { ds } else { dn };
        if inward <= 0. && (ds != 0. || dn != 0.) && edge.abs() >= [hx, hy][axis] - 1e-9 {
            return None;
        }
    }
    Some((enter, normal))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (Tuning, Track) {
        let t = Tuning::load().unwrap();
        let track = Track::new(&t).unwrap();
        (t, track)
    }
    #[test]
    fn boxes_are_swept_from_both_sides() {
        for sign in [-1., 1.] {
            let h = rectangle([-10. * sign, 0.], [20. * sign, 0.], [0., 0.], [1., 1.]).unwrap();
            assert!((h.0 - 0.45).abs() < 1e-12);
            assert_eq!(h.1, [sign, 0.]);
        }
        assert!(rectangle([-10., 2.], [20., 0.], [0., 0.], [1., 1.]).is_none());
        assert_eq!(
            rectangle([0., 0.], [0., 0.], [0., 0.], [1., 1.]).unwrap().0,
            0.
        );
    }
    #[test]
    fn rubbing_the_side_twice_does_not_turn_into_a_head_on_collision() {
        for side in [-1., 1.] {
            let start = [0., side];
            let inward = [0.5, -side * 0.01];
            let face = rectangle(start, inward, [0., 0.], [2., 1.]).unwrap();
            assert_eq!(face, (0., [0., -side]));
            for dn in [0., side * 0.01] {
                assert!(rectangle(start, [0.5, dn], [0., 0.], [2., 1.]).is_none());
            }
        }
    }
    #[test]
    fn wrecks_merge_on_the_same_shoulder_and_leave_the_opposite_one_alone() {
        let (t, track) = setup();
        let mut f = Field::new(&t, &track, Era::Y1980);
        for n in [0.1, 3.8, -3.8] {
            f.crash(1, 520., n);
        }
        f.next_lap(&t, &track, Era::Y1980, 2);
        assert_eq!(f.crashes.len(), 2);
        let mut car = Car::at(&track, 515., 20., 1.);
        car.n = 3.;
        let step = Move {
            v: 20.,
            ds: 4.,
            dn: 0.,
            dpsi: 0.,
        };
        assert_eq!(
            f.travel(&mut car, &t, &track, Era::Y1980, &step),
            (None, Some(1))
        );
        assert_eq!(f.crashes, vec![(1, 520., -3.8)]);
    }
    #[test]
    fn hitting_a_wreck_does_not_hide_the_wall_in_the_rest_of_the_tick() {
        let (t, track) = setup();
        let era = Era::Y1980;
        let mut f = Field::new(&t, &track, era);
        f.crash(1, 520., 3.);
        f.next_lap(&t, &track, era, 2);
        let mut car = Car::at(&track, 520., 40., 1.);
        car.n = sweep::reach(&t, &track.road(era, 520.), 1.) - 0.2;
        car.psi = std::f64::consts::FRAC_PI_2;
        let step = Move {
            v: 40.,
            ds: 0.,
            dn: 0.6,
            dpsi: 0.,
        };
        assert_eq!(
            f.travel(&mut car, &t, &track, era, &step),
            (Some(Cause::Crash), Some(1))
        );
    }
    #[test]
    fn fixed_objects_leave_the_runways_clear() {
        let (t, track) = setup();
        for era in [Era::Ancient, Era::Y1980, Era::Modern, Era::NearFuture] {
            let f = Field::new(&t, &track, era);
            assert_eq!(f.objects().len(), 8);
            for o in f.objects() {
                assert!(!track.road(era, o.s).zone.runway);
                assert!(
                    o.n.abs() > o.half_width + t.car_width / 2.,
                    "復帰した車が障害物と重なっている {era:?} {o:?}"
                );
                assert!(
                    2. * track.road(era, o.s).half_width - 2. * o.half_width >= t.wreck_clearance
                );
            }
        }
    }
    #[test]
    fn wrecks_wait_for_next_lap_and_keep_only_three() {
        let (t, track) = setup();
        let mut f = Field::new(&t, &track, Era::Y1980);
        for i in 0..4 {
            f.crash(1, 500. + f64::from(i) * 40., 0.);
        }
        assert_eq!(f.objects.len(), 8);
        f.next_lap(&t, &track, Era::Y1980, 2);
        assert_eq!(
            f.objects
                .iter()
                .filter(|o| matches!(o.kind, Kind::Wreck(_)))
                .count(),
            3
        );
        f.crash(2, 100., 0.);
        f.next_lap(&t, &track, Era::Y1980, 3);
        assert_eq!(
            f.objects
                .iter()
                .filter(|o| matches!(o.kind, Kind::Sign(_)))
                .count(),
            1
        );
    }
    #[test]
    fn wreck_hit_slows_without_crashing() {
        let (t, track) = setup();
        let mut f = Field::new(&t, &track, Era::Y1980);
        f.crash(1, 520., 0.);
        f.next_lap(&t, &track, Era::Y1980, 2);
        let o = *f
            .objects
            .iter()
            .find(|o| matches!(o.kind, Kind::Wreck(_)))
            .unwrap();
        let mut c = Car::at(&track, o.s - 5., 20., 1.);
        c.n = o.n.clamp(
            -sweep::reach(&t, &track.road(Era::Y1980, c.s), -1.),
            sweep::reach(&t, &track.road(Era::Y1980, c.s), 1.),
        );
        let step = Move {
            v: 20.,
            ds: 4.,
            dn: 0.,
            dpsi: 0.,
        };
        assert_eq!(
            f.travel(&mut c, &t, &track, Era::Y1980, &step),
            (None, Some(1))
        );
        assert!((c.v - 12.).abs() < 1e-12);
        assert!(!f.objects.iter().any(|o| matches!(o.kind, Kind::Wreck(_))));
    }
    #[test]
    fn obstacle_stops_a_fast_car_at_first_face() {
        let (t, track) = setup();
        let mut f = Field::new(&t, &track, Era::Y1980);
        let o = *f.objects.iter().find(|o| o.n.abs() < t.car_width).unwrap();
        let mut c = Car::at(&track, o.s - 4., 40., 1.);
        c.n = o.n;
        let step = Move {
            v: 40.,
            ds: 10.,
            dn: 0.,
            dpsi: 0.,
        };
        assert_eq!(
            f.travel(&mut c, &t, &track, Era::Y1980, &step).0,
            Some(Cause::Crash)
        );
        assert!(c.dist <= o.s - o.half_length - t.contact_length / 2. + 1e-9);
    }
    #[test]
    fn deleting_one_wreck_keeps_other_crashes_from_the_same_lap() {
        let (t, track) = setup();
        let mut f = Field::new(&t, &track, Era::Y1980);
        f.crash(1, 520., 0.);
        f.crash(1, 600., 0.);
        f.next_lap(&t, &track, Era::Y1980, 2);
        let mut car = Car::at(&track, 515., 20., 1.);
        car.n = 3.;
        assert_eq!(
            f.travel(
                &mut car,
                &t,
                &track,
                Era::Y1980,
                &Move {
                    v: 20.,
                    ds: 4.,
                    dn: 0.,
                    dpsi: 0.
                }
            )
            .1,
            Some(1)
        );
        f.next_lap(&t, &track, Era::Y1980, 3);
        assert_eq!(
            f.objects
                .iter()
                .filter(|o| matches!(o.kind, Kind::Wreck(_)))
                .count(),
            1
        );
        assert!(
            f.objects
                .iter()
                .any(|o| matches!(o.kind, Kind::Wreck(_)) && o.s == 600.)
        );
    }
    #[test]
    fn solid_face_cannot_be_crossed_by_a_slow_or_stopped_car() {
        let (t, track) = setup();
        for velocity in [0., 5., 11.9, 12., 40.] {
            let mut f = Field::new(&t, &track, Era::Y1980);
            let o = *f.objects.iter().find(|o| o.n.abs() < t.car_width).unwrap();
            let mut car = Car::at(&track, o.s - 4., velocity, 1.);
            car.n = o.n;
            let cause = f
                .travel(
                    &mut car,
                    &t,
                    &track,
                    Era::Y1980,
                    &Move {
                        v: velocity,
                        ds: 10.,
                        dn: 0.,
                        dpsi: 0.,
                    },
                )
                .0;
            assert_eq!(cause == Some(Cause::Crash), velocity >= t.crash_speed);
            assert!(car.dist <= o.s - o.half_length - t.contact_length / 2. + 1e-9);
        }
    }
    #[test]
    fn rectangles_do_not_tunnel_in_four_thousand_directions() {
        for i in 0..4000 {
            let angle = i as f64 * 0.017;
            let (x, y) = (10. * cos(angle), 10. * sin(angle));
            let (part, normal) = rectangle([x, y], [-2. * x, -2. * y], [0., 0.], [1., 1.]).unwrap();
            let p = [x - 2. * x * part, y - 2. * y * part];
            assert!(p[0].abs() <= 1. + 1e-9 && p[1].abs() <= 1. + 1e-9);
            assert!((p[0].abs() - 1.).abs() < 1e-9 || (p[1].abs() - 1.).abs() < 1e-9);
            assert!(normal[0] * (-x) + normal[1] * (-y) > 0.);
        }
        assert!(rectangle([-1., 0.], [-1., 0.], [0., 0.], [1., 1.]).is_none());
    }
}
