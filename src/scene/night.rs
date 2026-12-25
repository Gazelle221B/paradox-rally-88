//! 最終直線の歩道と店の並び。見える範囲が変わっても、走る位置は Track が決める。
use super::{Mesh, ModelId, Models, Paint, Stage, neon, pose, vec3};
use glam::{Mat4, Vec3, Vec4};
use rally::track::{Era, Track};

pub(crate) struct Street {
    signs: Vec<ModelId>,
    pub blocks: Vec<Mat4>,
    pub lights: Vec<(Vec3, Vec3, f32)>,
    start: f64,
    lake: (glam::Vec2, f32, f32),
}
pub(crate) struct Frame<'a> {
    pub street: Option<&'a Street>,
    pub era: Era,
    /// 近い順に選んで使う、街の灯り。前照灯もこの時代だけ点ける。
    pub lights: &'a [(Vec3, Vec3, f32)],
    pub warp: bool,
    pub volcanic: bool,
    pub props: &'a [super::basalt::Prop],
    pub car: Mat4,
    pub steer: f32,
    pub spin: f32,
    pub open: bool,
    pub straight: bool,
    pub mirror_weight: f32,
    /// 超未来で、過去の車を3台つないだときの、路面の虹(0〜1)。
    pub rainbow: f32,
    pub plane: Vec4,
    pub sky: f32,
    pub mirror_bounds: Option<(Vec3, f32)>,
}
impl Street {
    pub fn new(track: &Track, models: &mut Models) -> Self {
        let start = track
            .sections()
            .iter()
            .find(|s| s.zone.final_straight)
            .expect("最終直線")
            .start;
        let mut street = neon::street(track);
        let mut blocks = Vec::new();
        for side in [1., -1.] {
            for j in 0..8 {
                let s = start + 29. + j as f64 * 31.6 + if side < 0. { 3. } else { 0. };
                let mut mesh = Mesh::default();
                let place = |d: f64, n: f64| pose(&track.place(s + d, side * n));
                let front = place(if side > 0. { 0. } else { 30. }, 11.8);
                let flip = if side > 0. {
                    Mat4::IDENTITY
                } else {
                    Mat4::from_rotation_y(std::f32::consts::PI)
                };
                blocks.push(front * Mat4::from_translation(Vec3::Y * 0.08) * flip);
                // 歩道の継ぎ目、排水溝、店の足元の明かり。
                for k in 0..10 {
                    let d = (f64::from(k) + 0.5) * 3.16;
                    let pavement = place(d, 10.) * Mat4::from_translation(Vec3::Y * -0.07);
                    mesh.cuboid(
                        &pavement,
                        Vec3::new(2.85, 0.15, 1.566),
                        Paint::matte([104, 101, 107]),
                    );
                    mesh.cuboid(
                        &(place(d, 7.27) * Mat4::from_translation(Vec3::Y * 0.084)),
                        Vec3::new(0.055, 0.013, 1.56),
                        Paint::matte([195, 187, 158]),
                    );
                }
                // 店の裏の、窓の明かりだけ見える建物。高さを左右で変える。
                for k in 0..2 {
                    let d = 6. + k as f64 * 16.;
                    let h = 9. + ((j * 3 + k * 5 + if side < 0. { 4 } else { 0 }) % 8) as f32;
                    let foot = place(d, 26.) * Mat4::from_translation(Vec3::Y * (h - 1.));
                    mesh.cuboid(
                        &foot,
                        Vec3::new(6., h, 7.2),
                        Paint {
                            material: 8,
                            ..Paint::matte([56, 63, 83])
                        },
                    );
                }
                street.push(mesh);
            }
        }
        let signs = street.iter().map(|m| models.add(m, true)).collect();
        Self {
            signs,
            blocks,
            lights: neon::lights(track),
            start,
            lake: super::touge::lake_plane(track),
        }
    }
    pub fn place(&self, stage: &mut Stage) {
        stage.kind = 2.;
        for &id in &self.signs {
            stage.place(id, Mat4::IDENTITY);
        }
        stage.kind = 0.;
    }
    pub fn frame(
        &self,
        track: &Track,
        s: f64,
        car: Mat4,
        state: &rally::car::Car,
        open: bool,
        era: rally::track::Era,
    ) -> Frame<'_> {
        let night = era == Era::Y1980;
        // 近未来の最終直線も、濡れた路面の鏡を使う。
        let wet = night || era == Era::NearFuture;
        let distance = track.wrap(s - self.start);
        let straight = distance < track.length() - self.start;
        let under = (1. - ((distance as f32 - 12.).abs() - 4.).max(0.) / 7.).clamp(0., 1.);
        let (plane, mirror_weight, mirror_bounds) = if era == Era::Modern {
            let car_xz = glam::Vec2::new(car.w_axis.x, car.w_axis.z);
            let dist = car_xz.distance(self.lake.0);
            let lake_weight = ((self.lake.1 + 185. - dist) / 75.).clamp(0., 1.);
            (
                Vec4::new(0., 1., 0., -self.lake.2),
                lake_weight,
                Some((
                    Vec3::new(self.lake.0.x, self.lake.2, self.lake.0.y),
                    self.lake.1 * 1.15,
                )),
            )
        } else {
            let at = track.place(s + 6., 0.);
            let up = vec3(at.up).normalize();
            let plane = up.extend(-up.dot(vec3(at.position)));
            // コーナーから入るときに環境画像から切り替え、下り坂では反射が急に消えないようにする。
            let approach = if distance > track.length() * 0.5 {
                distance - track.length()
            } else {
                distance
            };
            let entry = ((approach + 28.) / 28.).clamp(0., 1.) as f32;
            let exit = ((340. - approach) / 30.).clamp(0., 1.) as f32;
            let flat = ((up.y - 0.997) / 0.0025).clamp(0., 1.);
            (plane, if wet { entry * exit * flat } else { 0. }, None)
        };
        Frame {
            street: night.then_some(self),
            era,
            lights: if night { &self.lights } else { &[] },
            warp: false,
            volcanic: false,
            props: &[],
            rainbow: 0.,
            car,
            steer: state.steer as f32,
            spin: (state.dist / 0.295).rem_euclid(std::f64::consts::TAU) as f32,
            open,
            straight: night && straight,
            plane,
            sky: if night { 1. - under * 0.66 } else { 1. },
            mirror_weight,
            mirror_bounds,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reflection_plane_follows_road_and_drops_out_on_banks() {
        let track = Track::new(&rally::tuning::Table::load().unwrap().tuning().unwrap()).unwrap();
        let street = Street::new(&track, &mut Models::default());
        let race = crate::start::Start::load().unwrap().race().unwrap();
        let s = street.start + 65.;
        let frame = street.frame(
            &track,
            s,
            Mat4::IDENTITY,
            race.car(),
            false,
            rally::track::Era::Y1980,
        );
        assert!(frame.straight && frame.mirror_weight == 1.);
        let day = street.frame(
            &track,
            s,
            Mat4::IDENTITY,
            race.car(),
            false,
            rally::track::Era::Ancient,
        );
        assert!(day.street.is_none() && !day.straight && day.mirror_weight == 0.);
        assert_eq!(
            (frame.car, frame.spin, frame.steer),
            (day.car, day.spin, day.steer)
        );
        assert!(
            frame
                .plane
                .dot(vec3(track.place(s + 6., 0.).position).extend(1.))
                .abs()
                < 0.001
        );
        assert!(
            street
                .frame(
                    &track,
                    500.,
                    Mat4::IDENTITY,
                    race.car(),
                    false,
                    rally::track::Era::Y1980
                )
                .mirror_weight
                == 0.
        );
    }
    #[test]
    fn modern_lake_enables_planar_reflection_near_lake() {
        let track = Track::new(&rally::tuning::Table::load().unwrap().tuning().unwrap()).unwrap();
        let street = Street::new(&track, &mut Models::default());
        let race = crate::start::Start::load().unwrap().race().unwrap();
        let (lake_at, lake_r, water_y) = street.lake;
        let nearest = (0..200)
            .map(|i| track.length() * i as f64 / 200.)
            .min_by(|&a, &b| {
                let pa = vec3(track.place(a, 0.).position);
                let pb = vec3(track.place(b, 0.).position);
                glam::Vec2::new(pa.x, pa.z)
                    .distance(lake_at)
                    .total_cmp(&glam::Vec2::new(pb.x, pb.z).distance(lake_at))
            })
            .unwrap();
        let near_pos = vec3(track.place(nearest, 0.).position);
        let car = Mat4::from_translation(near_pos);
        let modern = street.frame(&track, nearest, car, race.car(), false, Era::Modern);
        assert!(modern.mirror_weight > 0.5, "{}", modern.mirror_weight);
        assert!(modern.mirror_bounds.is_some());
        assert!(
            modern
                .plane
                .dot(Vec4::new(lake_at.x, water_y, lake_at.y, 1.))
                .abs()
                < 0.001
        );
        let far_car = Mat4::from_translation(Vec3::new(
            lake_at.x + lake_r + 300.,
            water_y + 1.,
            lake_at.y,
        ));
        let far = street.frame(&track, nearest, far_car, race.car(), false, Era::Modern);
        assert_eq!(far.mirror_weight, 0.);
        let ancient = street.frame(&track, nearest, car, race.car(), false, Era::Ancient);
        assert_eq!(ancient.mirror_weight, 0.);
        assert!(ancient.mirror_bounds.is_none());
    }
}
