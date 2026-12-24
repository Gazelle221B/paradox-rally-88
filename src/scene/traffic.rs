//! 過去車の絵だけを補間し、路面の帯と判定に一致する障害物を置く。
use super::{Mesh, ModelId, Models, Paint, Stage, car, pose};
use crate::view::Camera;
use glam::{DVec2, Mat4, Vec2, Vec3, Vec4};
use rally::{Race, ghosts::State, hazards::Kind, track::Era};

#[derive(Clone, Copy, Default)]
struct Motion {
    previous: Option<DVec2>,
    offset: DVec2,
    left: f32,
    reveal: f32,
    state: Option<State>,
}

impl Motion {
    // 道に沿った座標で寄せる。途中で列がまた詰まったときも、今見える位置から始める。
    fn follow(&mut self, at: DVec2, state: State, dt: f32) -> DVec2 {
        self.left = (self.left - dt).max(0.);
        self.reveal = (self.reveal - dt).max(0.);
        if self.state == Some(State::Behind) {
            self.reveal = 1.;
        }
        let remaining = |left: f32| f64::from(left * left * (3. - 2. * left));
        let delta = self.offset * remaining(self.left);
        if let Some(old) = self.previous
            && ((old.x - at.x).abs() > 3. + 65. * f64::from(dt)
                || self.state != Some(state) && state == State::Link)
        {
            self.offset = old + delta - at;
            self.left = 1.;
        }
        self.previous = Some(at);
        self.state = Some(state);
        at + self.offset * remaining(self.left)
    }
}

pub struct Traffic {
    car: ModelId,
    passenger: [ModelId; 2],
    blocks: [ModelId; 8],
    labels: [ModelId; 8],
    band: ModelId,
    motion: [Motion; 4],
    last: f32,
    lap: u16,
}
// 過去車は時代の色を使う影絵だけ。個人のモデルや音声は記録しない。
fn outline(lean: bool) -> Mesh {
    let mut m = Mesh::default();
    let mut patch = |x: f32, y: f32, w: f32, h: f32| {
        let at =
            |x: f32, y: f32| Vec3::new(x, y, if lean { 0.4 } else { 1.46 - (y - 0.77) * 0.78 });
        m.face(
            super::Face([at(x, y), at(x + w, y), at(x + w, y + h), at(x, y + h)]),
            Paint::matte([206, 216, 227]),
        );
    };
    if lean {
        patch(0.62, 0.93, 0.33, 0.26);
        patch(0.82, 1.19, 0.21, 0.2);
        patch(0.95, 1.08, 0.17, 0.06);
        patch(1.09, 1.14, 0.06, 0.18);
    } else {
        patch(0.17, 0.87, 0.26, 0.105);
        patch(0.217, 0.975, 0.166, 0.17);
    }
    m
}
impl Traffic {
    pub fn new(models: &mut Models) -> Self {
        let blocks = std::array::from_fn(|kind| {
            if kind == 6 {
                return models.add(&super::skyway::drone(), true);
            }
            if kind == 7 {
                // 現代の峠の対向車。白い車体と前照灯で遠くから見分けられる。
                let mut m = Mesh::default();
                m.cuboid(
                    &Mat4::from_translation(Vec3::Y * 0.6),
                    Vec3::new(1., 0.6, 1.),
                    Paint::gloss([232, 236, 242]),
                );
                m.cuboid(
                    &Mat4::from_translation(Vec3::new(0., 1.5, -0.08)),
                    Vec3::new(0.76, 0.3, 0.52),
                    Paint::gloss([24, 34, 44]),
                );
                for x in [-0.62, 0.62] {
                    m.cuboid(
                        &Mat4::from_translation(Vec3::new(x, 0.62, 1.02)),
                        Vec3::new(0.18, 0.16, 0.025),
                        Paint::light([255, 248, 224], 2.2),
                    );
                }
                return models.add(&m, true);
            }
            let mut m = Mesh::default();
            let color = match kind {
                0 => [132, 120, 97],
                1 => [130, 81, 38],
                2 => [235, 185, 41],
                3 => [235, 110, 24],
                4 => [82, 83, 92],
                _ => [36, 42, 54],
            };
            let paint = Paint::matte(color);
            if kind == 0 {
                m.taper(
                    &Mat4::IDENTITY,
                    Vec2::ONE,
                    Vec2::new(0.6, 0.7),
                    2.,
                    0.,
                    paint,
                );
            } else if kind == 2 || kind == 4 {
                m.cuboid(
                    &Mat4::from_translation(Vec3::Y * 0.6),
                    Vec3::new(1., 0.6, 1.),
                    paint,
                );
                m.cuboid(
                    &Mat4::from_translation(Vec3::new(0., 1.5, 0.1)),
                    Vec3::new(0.75, 0.3, 0.5),
                    Paint::gloss([25, 35, 45]),
                );
            } else {
                m.cuboid(&Mat4::from_translation(Vec3::Y), Vec3::ONE, paint);
            }
            if kind == 3 {
                for x in [-0.66, 0., 0.66] {
                    m.cuboid(
                        &Mat4::from_translation(Vec3::new(x, 1.5, 1.015)),
                        Vec3::new(0.16, 0.3, 0.015),
                        Paint::matte([250, 245, 213]),
                    );
                }
            }
            models.add(&m, true)
        });
        let labels = std::array::from_fn(|i| {
            let mut m = Mesh::default();
            let mask = [6u8, 91, 79, 102, 109, 125, 7, 127][i];
            for (bit, (x, y, horizontal)) in [
                (0., 0.85, true),
                (0.3, 0.6, false),
                (0.3, 0.1, false),
                (0., -0.15, true),
                (-0.3, 0.1, false),
                (-0.3, 0.6, false),
                (0., 0.35, true),
            ]
            .into_iter()
            .enumerate()
            {
                if mask & (1 << bit) != 0 {
                    m.cuboid(
                        &Mat4::from_translation(Vec3::new(x, y, 0.)),
                        if horizontal {
                            Vec3::new(0.25, 0.045, 0.015)
                        } else {
                            Vec3::new(0.045, 0.2, 0.015)
                        },
                        Paint::light([245, 208, 126], 0.6),
                    );
                }
            }
            models.add(&m, false)
        });
        let mut band = Mesh::default();
        band.face(
            super::Face([
                Vec3::new(-1., 0., -0.5),
                Vec3::new(1., 0., -0.5),
                Vec3::new(1., 0., 0.5),
                Vec3::new(-1., 0., 0.5),
            ]),
            Paint::light([100, 220, 255], 1.),
        );
        Self {
            car: models.add(&car::mesh(), false),
            passenger: [false, true].map(|lean| models.add(&outline(lean), false)),
            blocks,
            labels,
            band: models.add(&band, false),
            motion: [Motion::default(); 4],
            last: 0.,
            lap: 0,
        }
    }
    pub fn place(
        &mut self,
        race: &Race,
        camera: &Camera,
        time: f32,
        gentle: bool,
        stage: &mut Stage,
    ) -> [Option<Vec3>; 4] {
        let dt = (time - self.last).max(0.);
        if self.lap != race.laps().number() || time < self.last {
            self.motion = [Motion::default(); 4];
            self.lap = race.laps().number();
        }
        self.last = time;
        let track = race.track();
        for object in race.objects() {
            let p = pose(&track.place(object.s, object.n));
            if !camera.sees(p.w_axis.truncate(), 5.) {
                continue;
            }
            let (height, width, length) = match object.kind {
                Kind::Sign(_) => (1.1, 0.45, 0.08),
                Kind::Wreck(_) => (0.45, object.half_width as f32, object.half_length as f32),
                Kind::Rock => (0.8, object.half_width as f32, object.half_length as f32),
                // 実寸で作ってある。
                Kind::Drone => (1., 1., 1.),
                Kind::Log => (0.3, object.half_width as f32, object.half_length as f32),
                _ => (0.65, object.half_width as f32, object.half_length as f32),
            };
            let kind = match object.kind {
                Kind::Rock => 0,
                Kind::Log => 1,
                Kind::Taxi => 2,
                Kind::Barrier => 3,
                Kind::Wreck(_) => 4,
                Kind::Sign(_) => 5,
                Kind::Drone => 6,
                Kind::Oncoming => 7,
            };
            stage.place(
                self.blocks[kind],
                p * Mat4::from_scale(Vec3::new(width, height, length)),
            );
            if let Kind::Sign(lap) | Kind::Wreck(lap) = object.kind {
                let label =
                    p * Mat4::from_translation(Vec3::new(0., height * 2. + 0.5, length + 0.05));
                stage.place(
                    self.labels[usize::from(lap.saturating_sub(1)).min(7)],
                    label,
                );
            }
        }
        let mut anchors = [None; 4];
        let Some(fleet) = race.fleet() else {
            return anchors;
        };
        // 半秒を超えて外れたら、消し切らずに帯の明るさを上下させる。
        let outside = f32::from(fleet.train.outside) / race.tuning().hz as f32;
        let pulse = (std::f32::consts::TAU * (outside - 0.5).max(0.))
            .sin()
            .powi(2);
        let brightness = 1. - pulse * if gentle { 0.2 } else { 0.7 };
        // 各区間を1m以下に分けて坂とバンクへ沿わせる。
        let length = race.tuning().band_length;
        let count = length.ceil() as usize;
        for i in 0..count {
            let a = race.car().s + i as f64;
            let span = (length - i as f64).min(1.);
            let s = a + span / 2.;
            let Some(n) = race.band_n(s) else {
                break;
            };
            if race.objects().iter().any(|o| {
                !matches!(o.kind, Kind::Sign(_))
                    && (o.s - s).abs() < o.half_length + span / 2.
                    && (o.n - n).abs() < o.half_width + race.tuning().band_width
            }) {
                continue;
            }
            let p = pose(&track.place(s, n)) * Mat4::from_translation(Vec3::Y * 0.045);
            stage.glass(
                self.band,
                p * Mat4::from_scale(Vec3::new(race.tuning().band_width as f32, 1., span as f32)),
                Vec4::new(1., 0.115 * brightness, 0., 0.),
                false,
            );
            for side in [-1., 1.] {
                stage.glass(
                    self.band,
                    p * Mat4::from_translation(Vec3::X * side * race.tuning().band_width as f32)
                        * Mat4::from_scale(Vec3::new(0.035, 1., span as f32)),
                    Vec4::new(1., 0.48 * brightness, 0., 0.),
                    false,
                );
            }
        }
        let mut cars: [Option<(f32, Mat4, Vec4, bool)>; 4] = [None; 4];
        for (id, ghost) in fleet.cars.iter().enumerate() {
            if matches!(ghost.state, State::Behind | State::Gone) {
                self.motion[id] = Motion {
                    state: Some(ghost.state),
                    ..Default::default()
                };
                continue;
            }
            let m = &mut self.motion[id];
            let at = m.follow(
                DVec2::new(ghost.pos, race.ghost_n(id, ghost.pos)),
                ghost.state,
                dt,
            );
            if m.reveal >= 1. || (m.reveal > 0. && ghost.miss_at.is_some_and(|s| s <= ghost.pos)) {
                continue;
            }
            let p = pose(&track.place(at.x, at.y));
            if !camera.sees(p.w_axis.truncate(), 3.) {
                continue;
            }
            let anchor = p.transform_point3(Vec3::Y * 1.8);
            if m.reveal < 0.65 && !occluded(race, camera.eye, anchor, at.x) {
                anchors[id] = Some(anchor);
            }
            let noise = m.reveal > 0.15
                || race.objects().iter().any(|o| {
                    !matches!(o.kind, Kind::Sign(_))
                        && (o.s - at.x).abs() <= o.half_length + race.tuning().contact_length / 2.
                        && (o.n - at.y).abs() <= o.half_width + race.tuning().car_width / 2.
                });
            let ancient = matches!(
                race.ghost_era(id),
                Era::Ancient | Era::Medieval | Era::EarlyModern
            );
            let props = Vec4::new(
                1. + f32::from(noise),
                0.82 * (1. - m.reveal),
                f32::from(ancient),
                1. + f32::from(ghost.state == State::Target),
            );
            cars[id] = Some((
                camera.eye.distance_squared(p.w_axis.truncate()),
                p,
                props,
                ghost.state == State::Link && fleet.train.overdrive,
            ));
        }
        cars.sort_by(|a, b| b.map_or(-1., |x| x.0).total_cmp(&a.map_or(-1., |x| x.0)));
        for (_, p, props, lean) in cars.into_iter().flatten() {
            stage.glass(self.car, p, props, true);
            stage.glass(self.passenger[usize::from(lean)], p, props, true);
        }
        anchors
    }
}

// 上の印にも、車体と同じ遮蔽を近似する。判定の状態は変更しない。
fn occluded(race: &Race, eye: Vec3, target: Vec3, s: f64) -> bool {
    let track = race.track();
    for o in race.objects() {
        let transform = pose(&track.place(o.s, o.n)).inverse();
        let a = transform.transform_point3(eye);
        let b = transform.transform_point3(target);
        let height = match o.kind {
            Kind::Sign(_) => 2.2,
            Kind::Wreck(_) => 0.9,
            Kind::Rock => 1.6,
            Kind::Log => 0.6,
            _ => 1.3,
        };
        if box_between(
            a,
            b,
            Vec3::new(o.half_width as f32, height / 2., o.half_length as f32),
            Vec3::Y * height / 2.,
        ) {
            return true;
        }
    }
    let start = race.car().s - 6.;
    if s > start {
        for i in 1..32 {
            let part = i as f32 / 32.;
            let x = start + (s - start) * f64::from(part);
            let at = eye.lerp(target, part);
            let road = track.place(x, 0.);
            let center = super::vec3(road.position);
            let n = (at - center).dot(super::vec3(road.left)) as f64;
            if n.abs() > track.road(race.era(), x).half_width {
                continue;
            }
            let surface = super::vec3(track.place(x, n).position);
            if (at - surface).dot(super::vec3(road.up)) < -0.05 {
                return true;
            }
        }
    }
    false
}
fn box_between(a: Vec3, b: Vec3, half: Vec3, center: Vec3) -> bool {
    let a = a - center;
    let d = b - a - center;
    let (mut near, mut far) = (0_f32, 1_f32);
    for axis in 0..3 {
        if d[axis].abs() < 1e-6 {
            if a[axis].abs() > half[axis] {
                return false;
            }
            continue;
        }
        let x = (-half[axis] - a[axis]) / d[axis];
        let y = (half[axis] - a[axis]) / d[axis];
        near = near.max(x.min(y));
        far = far.min(x.max(y));
        if near > far {
            return false;
        }
    }
    near < 0.999 && far > 0.001
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jumps_keep_the_visible_position_and_settle_after_a_second() {
        let mut m = Motion::default();
        let point = |s| DVec2::new(s, 1.);
        assert_eq!(m.follow(point(30.), State::Wait, 0.), point(30.));
        assert_eq!(m.follow(point(24.), State::Link, 0.), point(30.));
        assert_eq!(m.follow(point(24.), State::Link, 0.5), point(27.));
        assert_eq!(m.follow(point(12.), State::Link, 0.), point(27.));
        assert_eq!(m.follow(point(12.), State::Link, 1.), point(12.));
        assert_eq!(m.follow(point(23.), State::Link, 0.2), point(23.));
    }
    #[test]
    fn marker_is_hidden_by_a_box_between_eye_and_roof() {
        assert!(box_between(
            Vec3::new(0., 1., 5.),
            Vec3::new(0., 1., -5.),
            Vec3::ONE,
            Vec3::Y
        ));
        assert!(!box_between(
            Vec3::new(2., 1., 5.),
            Vec3::new(2., 1., -5.),
            Vec3::ONE,
            Vec3::Y
        ));
        assert!(!box_between(
            Vec3::new(0., 4., 5.),
            Vec3::new(0., 4., -5.),
            Vec3::ONE,
            Vec3::Y
        ));
        assert!(!box_between(
            Vec3::new(0., 1., 5.),
            Vec3::new(0., 1., 2.),
            Vec3::ONE,
            Vec3::Y
        ));
    }
}
