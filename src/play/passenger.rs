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

    pub(super) fn apply_jukebox(
        &mut self,
        dt: f32,
        pose: Pose,
        now: f32,
        speed: f32,
        lateral_accel: f32,
    ) {
        let reset = self.last.is_none();
        let step = if reset {
            0.
        } else {
            self.last
                .map_or(dt, |(last, _, _, _)| (now - last).clamp(0., 0.15))
        };
        let beat_angle = pose.beat * std::f32::consts::TAU;
        let half_angle = ((pose.beat_index % 2) as f32 + pose.beat) * std::f32::consts::PI;
        let d = pose.dance.clamp(0., 1.);
        let energy = 0.55 + 0.45 * pose.energy.clamp(0., 1.);
        let groove =
            Vec3::new(half_angle.cos() * 4.5, (beat_angle * 2.).sin() * 2.0, 1.5) * d * energy;
        let drive = Vec3::new(
            (-lateral_accel * 0.5).clamp(-10., 10.),
            0.,
            -(speed * 0.35).clamp(0., 14.),
        );
        self.animation
            .update(&self.model, pose, step, groove + drive, reset);
        self.last = Some((now, Vec3::ZERO, Vec3::ZERO, rally::Phase::Countdown));
    }

    pub(super) fn live_camera(&self, p: Pose) -> Camera {
        let head = self.animation.head();
        Camera::new(
            head + p.live_eye(),
            head + Vec3::new(0., 0.005, -0.035),
            Vec3::Y,
            35.,
            1.,
        )
    }
}
