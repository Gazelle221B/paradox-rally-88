//! Keep one pose for the chase camera, reflections and the in-car feed.
use super::{Camera, Drive, Mat4, Play, Vec3};
use crate::buddy::{Pose, rig::Animator};
use pak::buddy::Buddy;
use std::sync::Arc;

pub(super) struct Rider {
    model: Arc<Buddy>,
    pub animation: Animator,
    last: Option<(f32, Vec3, Vec3, rally::Phase)>,
}

impl Play {
    pub(crate) fn board(&mut self, model: Arc<Buddy>) -> Result<(), String> {
        let animation = Animator::new(&model)?;
        self.rider = Some(Rider {
            model,
            animation,
            last: None,
        });
        self.basalt = Some(crate::scene::basalt::Field::new(self.drive.race.track()));
        Ok(())
    }
}

impl Rider {
    pub(super) fn apply(&mut self, d: &Drive, car: Mat4) {
        let phase = d.race.phase();
        let now = d.elapsed;
        let pos = car.w_axis.truncate();
        let vel = car.transform_vector3(-Vec3::Z * d.race.car().v as f32);
        let mut step = 0.;
        let mut acceleration = Vec3::ZERO;
        let mut reset = true;
        if let Some((last, from, was, previous_phase)) = self.last {
            let dt = now - last;
            if dt == 0. && phase == previous_phase && pos.distance_squared(from) < 0.0001 {
                return;
            }
            if phase == previous_phase
                && (0.0001..=0.15).contains(&dt)
                && pos.distance_squared(from) < 144.
            {
                step = dt;
                acceleration = car.inverse().transform_vector3((vel - was) / dt);
                reset = false;
            }
        }
        self.animation
            .update(&self.model, d.show.pose, step, acceleration, reset);
        self.last = Some((now, pos, vel, phase));
    }

    pub(super) fn live_camera(&self, p: Pose) -> Camera {
        let head = self.animation.head();
        // Aim at the face from just inside the open passenger window.
        let outside = p.lean.clamp(0., 1.) * 0.16;
        Camera::new(
            head + Vec3::new(0.74, 0.09, -0.43 + outside),
            head + Vec3::new(0., 0.005, -0.035),
            Vec3::Y,
            35.,
            1.,
        )
    }
}
