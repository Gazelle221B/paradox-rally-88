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
