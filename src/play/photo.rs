//! 停車中に外観を見る。カメラだけを動かし、時刻と自車の姿勢には触れない。
use crate::{start::Viewpoint, view::Camera};
use glam::{Mat4, Vec3};

const KEYS: [&str; 6] = [
    "ArrowLeft",
    "ArrowRight",
    "ArrowDown",
    "ArrowUp",
    "KeyS",
    "KeyW",
];

#[derive(Default)]
pub(super) struct Photo {
    held: [bool; 6],
    offset: Vec3,
}

impl Photo {
    pub fn key(&mut self, view: &mut Viewpoint, code: &str, down: bool) -> bool {
        if let Some(i) = KEYS.iter().position(|&key| key == code) {
            self.held[i] = down;
            return true;
        }
        let next = match code {
            "Digit1" | "Numpad1" => Viewpoint::Drive,
            "Digit2" | "Numpad2" => Viewpoint::Front,
            "Digit3" | "Numpad3" => Viewpoint::Side,
            "KeyR" => *view,
            _ => return false,
        };
        if down {
            *view = next;
            *self = Self::default();
        }
        true
    }
    pub fn release(&mut self) {
        self.held.fill(false);
    }
    pub fn advance(&mut self, dt: f32) {
        let axis = |i: usize| f32::from(self.held[i + 1]) - f32::from(self.held[i]);
        let t = dt.clamp(0., 0.1);
        self.orbit(axis(0) * 1.6 * t, axis(2) * 0.8 * t, axis(4) * 4.0 * t);
    }
    pub fn orbit(&mut self, yaw: f32, elevation: f32, zoom: f32) {
        let d = Vec3::new(yaw, elevation, zoom);
        if !d.is_finite() || d == Vec3::ZERO {
            return;
        }
        self.offset.x = (self.offset.x + yaw) % std::f32::consts::TAU;
        self.offset.y = (self.offset.y + elevation).clamp(-0.38, 1.24);
        self.offset.z = (self.offset.z + zoom).clamp(-2.5, 5.4);
    }
    pub fn camera(&self, car: Mat4, aspect: f32, fixed: Camera) -> Camera {
        if self.offset == Vec3::ZERO {
            return fixed;
        }
        let aim = Vec3::new(0., 0.75, -0.2);
        let from = car.inverse().transform_point3(fixed.eye) - aim;
        let yaw = from.x.atan2(from.z) + self.offset.x;
        let tilt = ((from.y / from.length()).asin() + self.offset.y).clamp(-0.025, 1.30);
        let radius = (from.length() - self.offset.z).clamp(3.35, 9.5);
        let (s, c) = yaw.sin_cos();
        let (up, flat) = tilt.sin_cos();
        let eye = aim + radius * Vec3::new(s * flat, up, c * flat);
        Camera::new(
            car.transform_point3(eye),
            car.transform_point3(aim),
            car.transform_vector3(Vec3::Y).normalize(),
            48.,
            aspect,
        )
    }
    pub fn state(&self, view: Viewpoint) -> serde_json::Value {
        serde_json::json!({"view":format!("{view:?}"), "offset":self.offset.to_array()})
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    #[test]
    fn only_the_camera_turns_and_reset_restores_the_same_shot() {
        let mut start = Start::load().unwrap();
        start.set("photo", "60").unwrap();
        start.set("view", "front").unwrap();
        start.mute = true;
        let mut play = Play::new(&mut Models::default(), start).unwrap();
        let camera = |p: &mut Play| p.picture(16. / 9.).camera;
        let front = camera(&mut play);
        let state = play.observe();
        assert!(play.key("ArrowRight", true));
        for _ in 0..20 {
            play.advance(1. / 60.);
        }
        assert_ne!(front.eye, camera(&mut play).eye);
        play.blur();
        let turned = camera(&mut play);
        play.advance(1.);
        assert_eq!(turned.eye, camera(&mut play).eye);
        play.orbit(0., 100., 100.);
        assert!(camera(&mut play).view.is_finite());
        play.key("Digit3", true);
        assert_ne!(front.eye, camera(&mut play).eye);
        play.key("Digit2", true);
        assert_eq!(front.view, camera(&mut play).view);
        play.orbit(f32::NAN, 0., 0.);
        play.begin();
        play.advance(3.);
        assert_eq!(state, play.observe());
    }

    #[test]
    fn race_keeps_its_controls() {
        let mut p = Play::new(&mut Models::default(), Start::load().unwrap()).unwrap();
        let eye = p.picture(1.).camera.eye;
        p.orbit(0.8, 0.4, 1.);
        assert_eq!(p.picture(1.).camera.eye, eye);
        assert!(p.key("KeyW", true));
        assert!(p.observe().get("photoCamera").is_none());
    }
}
