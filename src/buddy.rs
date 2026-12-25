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
    pub beat_index: u32,
    pub dance: f32,
    pub energy: f32,
    pub turn: f32,
    pub mouth: f32,
    pub viseme: u8,
    pub startled: bool,
    pub blink: bool,
    pub ancient: bool,
    pub compact: bool,
}

impl Pose {
    /// 体が窓の外へ出ている量(0〜1)。出入りの始めと終わりはゆっくり動く。
    /// 驚いても1フレームで席へ跳ばない。`Show` が 0.3 秒で `lean` を戻す(クラッシュの瞬間だけは即座に 0)。
    pub fn out(&self) -> f32 {
        let t = self.lean.clamp(0., 1.);
        t * t * (3. - 2. * t)
    }
    /// 頭から見た、LIVE の小窓のカメラの位置。車内では窓側から、乗り出したら斜め前から顔を撮る。
    pub fn live_eye(&self) -> glam::Vec3 {
        glam::Vec3::new(0.74, 0.09, -0.43).lerp(glam::Vec3::new(0.40, 0.05, -0.80), self.out())
    }
}
