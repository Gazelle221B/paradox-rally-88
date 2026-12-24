//! 予告と、走りを変えない短時間の衝突予測。
use crate::{
    Controls,
    car::{Boost, Car},
    hazards::{Field, Kind},
    sweep,
    track::{Drift, Era, Track},
    tuning::Tuning,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Subject {
    Corner(Drift),
    Obstacle(Kind),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Notice {
    /// コーナーの入口、または障害物の手前の端。
    pub s: f64,
    /// 左は正、右は負、中央は0。
    pub side: f64,
    pub subject: Subject,
    pub train: bool,
}
#[derive(Clone, Debug, PartialEq)]
struct Item {
    notice: Notice,
    width: f64,
    state: u8,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Notes {
    items: Vec<Item>,
}
impl Notes {
    pub fn new(track: &Track, _era: Era, field: &Field) -> Self {
        let mut items = Vec::new();
        let mut direction = 0.;
        for section in track.sections() {
            let next = section.curvature.signum();
            if section.curvature != 0.
                && next != direction
                && let Some(drift) = section.zone.drift
            {
                items.push(Item {
                    notice: Notice {
                        s: section.start,
                        side: next,
                        subject: Subject::Corner(drift),
                        train: false,
                    },
                    width: 0.,
                    state: 0,
                });
            }
            direction = if section.curvature == 0. { 0. } else { next };
        }
        for object in field.objects() {
            if matches!(object.kind, Kind::Sign(_)) {
                continue;
            }
            items.push(Item {
                notice: Notice {
                    s: object.s - object.half_length,
                    side: object.n,
                    subject: Subject::Obstacle(object.kind),
                    train: false,
                },
                width: object.half_width,
                state: 0,
            });
        }
        items.sort_by(|a, b| a.notice.s.total_cmp(&b.notice.s));
        Self { items }
    }
    pub fn active(&self) -> impl Iterator<Item = &Notice> {
        self.items
            .iter()
            .filter(|item| item.state == 1)
            .map(|item| &item.notice)
    }
    pub fn step(
        &mut self,
        t: &Tuning,
        car: &Car,
        overdrive: bool,
        leader: impl Fn(f64) -> Option<f64>,
        mut emit: impl FnMut(bool, Notice),
    ) {
        let ahead = if overdrive {
            t.overdrive_note
        } else {
            t.note_time
        };
        for item in &mut self.items {
            let remaining = item.notice.s - car.dist;
            if remaining < 0. {
                if item.state == 1 {
                    emit(false, item.notice);
                }
                item.state = 2;
            } else if item.state == 0 && car.v > 0. && remaining / car.v < ahead {
                if matches!(item.notice.subject, Subject::Obstacle(_)) {
                    item.notice.train = leader(item.notice.s).is_some_and(|n| {
                        (n - item.notice.side).abs() <= item.width + t.car_width / 2.
                    });
                }
                item.state = 1;
                emit(true, item.notice);
            }
        }
    }
}

/// 実車の舵角とペダルを保って、車のコピーだけを進める。これから押すキーは使わない。
pub fn peril(
    t: &Tuning,
    track: &Track,
    era: Era,
    car: &Car,
    field: &Field,
    mut held: Controls,
    boost: Boost,
) -> bool {
    if car.blackout > 0 {
        return false;
    }
    held.steer = car.steer;
    held.analog = true;
    let mut future = *car;
    for _ in 0..t.peril_ticks {
        let extra = crate::nitro::burn(&mut future, t).and(boost);
        let step = future.steer_for(t, track, era, &held, extra);
        if sweep::trace(t, track, era, &future, &step).is_some()
            || field.trace(t, &future, &step).is_some()
        {
            return true;
        }
        let after = future.dist + step.ds;
        if after > future.dist
            && track.sections().iter().any(|s| {
                s.start > future.s
                    && s.start <= future.s + step.ds
                    && track.road(era, s.start + s.length / 2.).half_width * 2. <= t.narrow_width
            })
        {
            return true;
        }
        let road = track.road(era, future.s);
        future.move_along(track, &step);
        sweep::limit_verge(&mut future, t, &road);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (Tuning, Track, Field) {
        let t = Tuning::load().unwrap();
        let track = Track::new(&t).unwrap();
        let f = Field::new(&t, &track, Era::Y1980);
        (t, track, f)
    }
    fn coasting(t: &Tuning, track: &Track, era: Era, car: &Car, f: &Field) -> bool {
        peril(t, track, era, car, f, Controls::default(), Boost::NONE)
    }
    fn single(s: f64) -> Notes {
        Notes {
            items: vec![Item {
                notice: Notice {
                    s,
                    side: 0.,
                    subject: Subject::Obstacle(Kind::Rock),
                    train: false,
                },
                width: 0.5,
                state: 0,
            }],
        }
    }
    #[test]
    fn thresholds_and_overdrive_transitions() {
        let (t, track, _) = setup();
        let mut c = Car::at(&track, 0., 20., 0.);
        let s = 100.;
        let mut n = single(s);
        let mut events = Vec::new();
        c.dist = s - t.note_time * c.v;
        n.step(&t, &c, false, |_| None, |a, b| events.push((a, b)));
        assert!(events.is_empty());
        c.dist += 0.001;
        n.step(&t, &c, false, |_| Some(0.), |a, b| events.push((a, b)));
        assert_eq!(events.len(), 1);
        assert!(events[0].1.train);
        n.step(&t, &c, true, |_| None, |a, b| events.push((a, b)));
        assert_eq!(n.active().count(), 1);
        assert_eq!(events.len(), 1);
        c.dist = s + 0.001;
        n.step(&t, &c, true, |_| None, |a, b| events.push((a, b)));
        assert_eq!(events.len(), 2);
        assert!(!events[1].0);
        assert_eq!(n.active().count(), 0);
        let mut n = single(s);
        c.dist = s - 1.2 * c.v;
        n.step(&t, &c, true, |_| None, |_, _| panic!("短い予告"));
        n.step(&t, &c, false, |_| None, |a, _| assert!(a));
        assert_eq!(n.active().count(), 1);
        let mut n = single(s);
        c.dist = s - t.overdrive_note * c.v;
        n.step(&t, &c, true, |_| None, |_, _| panic!("境界"));
        c.dist += 0.001;
        n.step(&t, &c, true, |_| None, |a, _| assert!(a));
        assert_eq!(n.active().count(), 1);
    }
    #[test]
    fn stationary_and_marks_are_stable() {
        let (t, track, _) = setup();
        let mut c = Car::at(&track, 99., 0., 0.);
        let mut n = single(100.);
        n.step(&t, &c, false, |_| Some(0.), |_, _| panic!("停車"));
        assert_eq!(n.active().count(), 0);
        c.v = 20.;
        n.step(&t, &c, false, |_| Some(0.), |_, _| {});
        n.step(&t, &c, false, |_| Some(100.), |_, _| panic!("二度出ない"));
        assert!(n.active().next().unwrap().train);
    }
    #[test]
    fn field_is_sorted_and_signs_are_omitted() {
        let (_, track, f) = setup();
        let notes = Notes::new(&track, Era::Y1980, &f);
        assert!(
            notes
                .items
                .windows(2)
                .all(|x| x[0].notice.s <= x[1].notice.s)
        );
        assert_eq!(
            notes
                .items
                .iter()
                .filter(|x| matches!(x.notice.subject, Subject::Obstacle(_)))
                .count(),
            f.objects().len()
        );
    }
    #[test]
    fn prediction_is_read_only_and_detects_obstacles() {
        let (t, track, f) = setup();
        let o = f.objects()[0];
        let c = Car {
            n: o.n,
            ..Car::at(&track, o.s - 5., 20., 0.)
        };
        let original = c;
        assert!(coasting(&t, &track, Era::Y1980, &c, &f));
        assert_eq!(c, original);
        let safe = Car::at(&track, 0., 0., 0.);
        assert!(!coasting(&t, &track, Era::Y1980, &safe, &f));
    }

    #[test]
    fn wall_prediction_has_a_time_horizon() {
        let (t, track, f) = setup();
        let edge = track.road(Era::Y1980, 10.).half_width - t.car_width / 2.;
        let mut c = Car::at(&track, 10., 10., 0.);
        c.psi = std::f64::consts::FRAC_PI_2;
        c.n = edge - 1.;
        assert!(coasting(&t, &track, Era::Y1980, &c, &f));
        c.n = edge - 4.;
        assert!(!coasting(&t, &track, Era::Y1980, &c, &f));
    }

    #[test]
    fn held_pedals_and_remaining_nitro_change_only_the_forecast() {
        let (t, track, f) = setup();
        let era = Era::Y1980;
        let edge = track.road(era, 10.).half_width - t.car_width / 2.;
        let mut c = Car::at(&track, 10., 10., 0.);
        c.psi = std::f64::consts::FRAC_PI_2;
        // 等速ならちょうど予測の終わりに壁に届く。踏み続けた場合だけ届くこと。
        c.n = edge - c.v * f64::from(t.peril_ticks) / t.hz;
        let gas = Controls {
            throttle: 1.,
            steer: 1.,
            ..Controls::default()
        };
        let brake = Controls { brake: 1., ..gas };
        let predicted = |car: &Car, held| peril(&t, &track, era, car, &f, held, Boost::NONE);
        assert!(predicted(&c, gas));
        assert!(!predicted(&c, brake));
        // 実車の舵角は0のまま。コピーのニトロは残り回数を超えて効かない。
        let mut sustained = false;
        for _ in 0..200 {
            c.n -= 0.01;
            c.nitro_left = 1;
            if predicted(&c, gas) {
                continue;
            }
            c.nitro_left = t.peril_ticks;
            let before = c;
            sustained = predicted(&c, gas);
            assert_eq!(c, before);
            break;
        }
        assert!(sustained);
    }

    #[test]
    fn narrow_section_entry_has_a_time_horizon() {
        let (mut t, track, _) = setup();
        let era = Era::FarFuture;
        let f = Field::new(&t, &track, era);
        let pair = track
            .sections()
            .windows(2)
            .find(|p| p[1].width < p[0].width)
            .unwrap();
        let start = pair[1].start;
        t.narrow_width = track.road(era, start + pair[1].length / 2.).half_width * 2.;
        let near = Car::at(&track, start - 2., 10., 0.);
        let far = Car::at(&track, start - 5., 10., 0.);
        assert!(coasting(&t, &track, era, &near, &f));
        assert!(!coasting(&t, &track, era, &far, &f));
    }
}
