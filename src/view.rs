//! カメラと、太陽の影の投影。
use crate::scene::{car::Ride, vec3};
use glam::{Mat4, Vec3};
use rally::{track::Track, tuning::MPH};

// 距離、高さ、視野の正は docs/features/camera-hud/design.md の「カメラ」。
const DISTANCE: f32 = 6.0;
const HEIGHT: f32 = 2.2;
/// 縦の視野(度)。止まっているとき、88 mph のとき、ニトロで足す分、上限。
const FIELD: f32 = 70.;
const FIELD_AT_88: f32 = 82.;
const FIELD_NITRO: f32 = 8.;
const FIELD_MOST: f32 = 90.;
/// 見る点。車の前へと、上へ(m)。文書に無い、仮の値。
const AIM: (f32, f32) = (4.0, 1.0);
/// カメラを、曲がる先へ向けるために見る、道の先(m)。仮の値。
const LEAD: f64 = 14.;

/// 影の絵が覆う範囲の半分と、光の向きの奥行き(m)。仮の値。
pub const SHADE_REACH: f32 = 40.;
const SHADE_DEPTH: f32 = 200.;
/// 影の絵の、1辺の画素数。
pub const SHADE_SIZE: u32 = 2048;

/// 太陽への向き。
pub fn sun() -> Vec3 {
    Vec3::new(-0.50, 0.62, 0.42).normalize()
}

/// 縦の視野(度)。`speed` は m/s、`nitro` は効き具合(0〜1)。
pub fn field(speed: f64, nitro: f32) -> f32 {
    let share = (speed / (88. * MPH)).clamp(0., 1.) as f32;
    let field = FIELD + (FIELD_AT_88 - FIELD) * share + FIELD_NITRO * nitro.clamp(0., 1.);
    field.min(FIELD_MOST)
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub eye: Vec3,
    /// 世界の座標から、画面の座標へ。
    pub view: Mat4,
}
impl Camera {
    /// `field` は、縦の視野(度)。
    pub fn new(eye: Vec3, aim: Vec3, up: Vec3, field: f32, aspect: f32) -> Self {
        let lens = Mat4::perspective_rh(field.to_radians(), aspect, 0.1, 4000.);
        Self {
            eye,
            view: lens * Mat4::look_at_rh(eye, aim, up),
        }
    }
    /// 車の後ろから、道に沿って追う。
    ///
    /// 位置は、車の後ろの道の上。曲がり角でも壁の外へ出ないので、車が隠れない。
    /// 向きは、道の先へ少し寄せる。上下の向きは、前後の道の高さから作り、勾配の折れ目で跳ねない。
    pub fn chase(track: &Track, ride: &Ride, aspect: f32) -> Self {
        Self::follow(track, ride, aspect, 0., 0.)
    }
    /// 外側の壁で車が隠れない幅に収める。カメラを寄せても操作と判定はそのまま。
    pub fn passenger(
        track: &Track,
        ride: &Ride,
        aspect: f32,
        era: rally::track::Era,
        lean: f32,
        zoom: f32,
    ) -> Self {
        let road = track.road(era, track.wrap(ride.s - DISTANCE as f64));
        let room = (road.half_width + ride.n - 0.25).max(0.) as f32;
        let shift = (0.5 + 0.4 * lean.clamp(0., 1.)).min(room);
        Self::follow(track, ride, aspect, shift, zoom.clamp(0., 1.))
    }
    fn follow(track: &Track, ride: &Ride, aspect: f32, shift: f32, zoom: f32) -> Self {
        let point = |s: f64| vec3(track.place(s, ride.n).position);
        let car = point(ride.s);
        let (back, ahead) = (point(ride.s - DISTANCE as f64), point(ride.s + LEAD));
        let left = vec3(track.place(ride.s, ride.n).left);
        let up = (ahead - back).cross(left).normalize();
        let level = |v: Vec3| v.reject_from_normalized(up).normalize();
        Self::new(
            car + level(back - car) * (DISTANCE - 0.82 * zoom) + up * (HEIGHT - 0.16 * zoom)
                - left * shift,
            car + level(ahead - car) * AIM.0 + up * AIM.1,
            up,
            field(ride.speed, ride.nitro),
            aspect,
        )
    }
    /// 球が、画面に入るか。入らない物を「入る」と言うことはあるが、逆は無い。
    pub fn sees(&self, center: Vec3, radius: f32) -> bool {
        let [x, y, z, w] = [0, 1, 2, 3].map(|i| self.view.row(i));
        [w + x, w - x, w + y, w - y, z].iter().all(|plane| {
            let distance = plane.dot(center.extend(1.));
            distance >= -radius * plane.truncate().length()
        })
    }
}

/// 比較撮影用。車の前は -Z、助手席は +X。Drive は通常の追走を使う。
pub fn portrait(car: Mat4, aspect: f32, view: crate::start::Viewpoint) -> Option<Camera> {
    use crate::start::Viewpoint;
    let eye = match view {
        Viewpoint::Drive => return None,
        Viewpoint::Front => Vec3::new(5.2, 1.25, -6.8),
        Viewpoint::Side => Vec3::new(7.8, 1.45, 2.8),
    };
    Some(Camera::new(
        car.transform_point3(eye),
        car.transform_point3(Vec3::new(0., 0.75, -0.2)),
        car.transform_vector3(Vec3::Y).normalize(),
        48.,
        aspect,
    ))
}

/// 太陽から見た投影。`focus` の周りを、影の絵の画素に合わせて動かす(影の縁が震えない)。
pub fn shade(focus: Vec3) -> Mat4 {
    let turn = Mat4::look_at_rh(sun(), Vec3::ZERO, Vec3::Y);
    let texel = 2. * SHADE_REACH / SHADE_SIZE as f32;
    let center = turn.transform_point3(focus);
    let snap = Vec3::new(
        (center.x / texel).round() * texel,
        (center.y / texel).round() * texel,
        center.z,
    );
    let r = SHADE_REACH;
    Mat4::orthographic_rh(-r, r, -r, r, -SHADE_DEPTH / 2., SHADE_DEPTH / 2.)
        * Mat4::from_translation(-snap)
        * turn
}

#[cfg(test)]
mod tests {
    use super::*;
    use rally::{track::Era, tuning::Tuning};

    fn track() -> Track {
        Track::new(&Tuning::load().unwrap()).unwrap()
    }

    #[test]
    fn 視野は速さとニトロで広がり_上限で止まる() {
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-3, "{a} {b}");
        near(field(0., 0.), 70.);
        near(field(44. * MPH, 0.), 76.);
        near(field(88. * MPH, 0.), 82.);
        near(field(120. * MPH, 0.), 82.);
        near(field(0., 1.), 78.);
        near(field(88. * MPH, 0.5), 86.);
        near(field(88. * MPH, 1.), 90.);
        near(field(200. * MPH, 5.), 90.);
    }

    #[test]
    fn 一周のどこでも_カメラは決めた距離にあり_車が画面の中央の近くにいる() {
        let track = track();
        for i in 0..1431 {
            let s = i as f64;
            for side in [-1., 0., 1.] {
                let ride = Ride {
                    s,
                    n: side * (track.road(Era::Y1980, s).half_width - 1.),
                    speed: 35.,
                    ..Ride::default()
                };
                let camera = Camera::chase(&track, &ride, 16. / 9.);
                let car = vec3(track.place(s, ride.n).position);
                let off = camera.eye - car;
                assert!((off.length() - 6_f32.hypot(2.2)).abs() < 1e-3, "{s}");
                let q = camera.view.project_point3(car + Vec3::Y * 0.6);
                assert!(q.x.abs() < 0.2, "{s} {side}: {q}");
                assert!((-0.5..0.).contains(&q.y) && (0. ..1.).contains(&q.z));
                // 後ろの道の幅から、出ない。
                let back = track.place(s - 6., 0.);
                let across = (camera.eye - vec3(back.position)).dot(vec3(back.left));
                let half = track.road(Era::Y1980, s - 6.).half_width as f32;
                assert!(across.abs() < half, "{s} {side}: {across} {half}");
            }
        }
    }

    /// 毎秒 35 m、60 fps で走ったとき、1フレームで向きが大きく変わらない。
    #[test]
    fn 走っても_カメラが跳ねない() {
        let track = track();
        let look = |s: f64| {
            let ride = Ride {
                s,
                speed: 35.,
                ..Ride::default()
            };
            let camera = Camera::chase(&track, &ride, 1.);
            let far = camera.view.inverse().project_point3(Vec3::new(0., 0., 0.5));
            (far - camera.eye).normalize()
        };
        let step = 35. / 60.;
        // 半径 24 m では、道そのものが、1フレームに 1.4 度曲がる。
        for i in 0..(track.length() / step) as usize {
            let s = i as f64 * step;
            let turn = look(s).angle_between(look(s + step)).to_degrees();
            assert!(turn < 1.8, "{s}: {turn}");
        }
    }

    #[test]
    fn portrait_frames_the_car_from_transformed_pose() {
        use crate::start::Viewpoint;
        let car = Mat4::from_rotation_y(0.7) * Mat4::from_translation(Vec3::new(18., 0.4, -52.));
        assert!(portrait(car, 16. / 9., Viewpoint::Drive).is_none());
        for view in [Viewpoint::Front, Viewpoint::Side] {
            let camera = portrait(car, 16. / 9., view).unwrap();
            for x in [-1., 1.] {
                for y in [0., 1.6] {
                    for z in [-2.4, 2.4] {
                        let p = camera
                            .view
                            .project_point3(car.transform_point3(Vec3::new(x, y, z)));
                        assert!(
                            p.x.abs() < 1. && p.y.abs() < 1. && (0. ..1.).contains(&p.z),
                            "{view:?} {p}"
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn 画面に入る球だけを選ぶ() {
        let camera = Camera::new(Vec3::ZERO, Vec3::NEG_Z, Vec3::Y, 70., 1.);
        assert!(camera.sees(Vec3::Z * -50., 1.));
        assert!(!camera.sees(Vec3::Z * 50., 1.));
        assert!(!camera.sees(Vec3::new(100., 0., -50.), 10.));
        assert!(camera.sees(Vec3::new(100., 0., -50.), 80.));
        assert!(camera.sees(Vec3::Z * 5., 6.));
    }

    #[test]
    fn 影の絵は車の周りを覆い_動いても画素がずれない() {
        let focus = Vec3::new(812.3, 14.2, -497.7);
        let a = shade(focus);
        for off in [Vec3::ZERO, Vec3::X * 30., Vec3::Z * -30., Vec3::Y * 10.] {
            let q = a.project_point3(focus + off);
            assert!(q.x.abs() < 1. && q.y.abs() < 1. && (0. ..1.).contains(&q.z));
        }
        let b = shade(focus + Vec3::new(0.37, 0., 1.91));
        let step = (b.project_point3(focus) - a.project_point3(focus)) * (SHADE_SIZE as f32 / 2.);
        assert!((step.x - step.x.round()).abs() < 0.01);
        assert!((step.y - step.y.round()).abs() < 0.01);
    }
}
