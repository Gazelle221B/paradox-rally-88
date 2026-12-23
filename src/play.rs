//! 遊びの状態と、それを絵にする所。いまは、灰色の地面に、止まった車が1台。
use crate::{
    scene::{GLOSS, MATTE, Mesh, ModelId, Models, Picture, Stage},
    view::Camera,
};
use glam::{Mat4, Vec3};

pub struct Play {
    /// 車の位置と向き。前が -Z、上が +Y、原点は路面の上。
    car: Mat4,
    time: f32,
    ground_model: ModelId,
    car_model: ModelId,
    stage: Stage,
}
impl Play {
    /// 形を `models` に登録して始める。
    pub fn new(models: &mut Models) -> Self {
        let mut ground = Mesh::default();
        let reach = 2500.;
        ground.quad(
            Vec3::ZERO,
            Vec3::Z * reach,
            Vec3::X * reach,
            [88, 89, 92],
            MATTE,
        );
        // 車の大きさは、仮の値(幅 1.8、高さ 1.2、長さ 4.2 m)。
        let half = Vec3::new(0.9, 0.6, 2.1);
        let mut car = Mesh::default();
        car.cuboid(Vec3::Y * half.y, half, [232, 98, 38], GLOSS);
        Self {
            car: Mat4::IDENTITY,
            time: 0.,
            ground_model: models.add(&ground, false),
            car_model: models.add(&car, true),
            stage: Stage::default(),
        }
    }
    /// `dt` は秒。0〜0.25 の外と、数でない値は、収める。
    pub fn advance(&mut self, dt: f32) {
        self.time += if dt.is_finite() {
            dt.clamp(0., 0.25)
        } else {
            0.
        };
    }
    pub fn picture(&mut self, aspect: f32) -> Picture<'_> {
        self.stage.clear();
        self.stage.place(self.ground_model, Mat4::IDENTITY);
        self.stage.place(self.car_model, self.car);
        Picture {
            camera: Camera::chase(self.car, aspect),
            focus: self.car.w_axis.truncate(),
            time: self.time,
            stage: &self.stage,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn おかしな経過時間で時刻が壊れない() {
        let mut play = Play::new(&mut Models::default());
        for dt in [0.1, f32::NAN, f32::INFINITY, -3., 9.] {
            play.advance(dt);
        }
        assert!((play.time - 0.35).abs() < 1e-6);
    }
}
