//! カメラと、太陽の影の投影。
use glam::{Mat4, Vec3};

// 距離、高さ、視野の正は docs/features/camera-hud/design.md の「カメラ」。
const DISTANCE: f32 = 6.0;
const HEIGHT: f32 = 2.2;
/// 縦の視野(度)。
const FIELD: f32 = 70.;
/// 見る点。車の前へと、上へ(m)。文書に無い、仮の値。
const AIM: (f32, f32) = (4.0, 1.0);

/// 影の絵が覆う範囲の半分と、光の向きの奥行き(m)。仮の値。
const SHADE_REACH: f32 = 40.;
const SHADE_DEPTH: f32 = 200.;
/// 影の絵の、1辺の画素数。
pub const SHADE_SIZE: u32 = 2048;

/// 太陽への向き。
pub fn sun() -> Vec3 {
    Vec3::new(-0.50, 0.62, 0.42).normalize()
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub eye: Vec3,
    /// 世界の座標から、画面の座標へ。
    pub view: Mat4,
}
impl Camera {
    pub fn new(eye: Vec3, aim: Vec3, up: Vec3, aspect: f32) -> Self {
        let lens = Mat4::perspective_rh(FIELD.to_radians(), aspect, 0.1, 4000.);
        Self {
            eye,
            view: lens * Mat4::look_at_rh(eye, aim, up),
        }
    }
    /// 車の後ろから追う。`car` は、車の位置と向き(前が -Z、上が +Y)。
    pub fn chase(car: Mat4, aspect: f32) -> Self {
        Self::new(
            car.transform_point3(Vec3::new(0., HEIGHT, DISTANCE)),
            car.transform_point3(Vec3::new(0., AIM.1, -AIM.0)),
            car.transform_vector3(Vec3::Y),
            aspect,
        )
    }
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

    #[test]
    fn カメラは車の後ろの決めた所にあり_車が画面の中央にいる() {
        for (at, turn) in [(Vec3::ZERO, 0.), (Vec3::new(800., 30., -500.), 2.1)] {
            let car = Mat4::from_translation(at) * Mat4::from_rotation_y(turn);
            let camera = Camera::chase(car, 16. / 9.);
            let local = car.inverse().transform_point3(camera.eye);
            assert!(local.distance(Vec3::new(0., 2.2, 6.)) < 1e-3);
            let q = camera.view.project_point3(at + Vec3::Y * 0.6);
            assert!(q.x.abs() < 1e-3 && q.y.abs() < 0.5 && (0. ..1.).contains(&q.z));
        }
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
