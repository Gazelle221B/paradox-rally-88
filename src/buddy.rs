//! 助手席の人形。走りの判定や保存するデータには手を加えない。
pub(crate) mod doll;
pub(crate) mod paper;
pub(crate) mod rig;
mod show;
pub(crate) use show::{Heard, Show};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Pose {
    pub lean: f32,
    pub links: u8,
    pub beat: f32,
    pub turn: f32,
    pub mouth: f32,
    pub viseme: u8,
    pub startled: bool,
    pub blink: bool,
    pub ancient: bool,
    pub compact: bool,
}

impl Pose {
    /// 体が窓の外へ出ている量(0〜1)。驚いたときは、乗り出す合図が残っていても席へ戻る。
    pub fn out(&self) -> f32 {
        if self.startled {
            0.
        } else {
            self.lean.clamp(0., 1.)
        }
    }
    /// 頭から見た、LIVE の小窓のカメラの位置。車内では窓側から、乗り出したら斜め前から顔を撮る。
    pub fn live_eye(&self) -> glam::Vec3 {
        glam::Vec3::new(0.74, 0.09, -0.43).lerp(glam::Vec3::new(0.40, 0.05, -0.80), self.out())
    }
}
