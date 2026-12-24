//! 古代の溶岩から舞い上がる火の粉。時刻だけで位置が決まるので、同じ時刻には同じ絵になる。
use crate::{
    scene::{Face, Mesh, ModelId, Models, Paint, Stage, basalt},
    view::Camera,
};
use glam::{Mat4, Vec3};
use rally::track::Track;
use std::f32::consts::TAU;

const LIMIT: usize = 90;
const REACH: f32 = 60.;

pub(super) struct Embers {
    model: ModelId,
    cores: Vec<Vec3>,
}
fn mesh() -> Mesh {
    let mut mesh = Mesh::default();
    let hot = Paint {
        rgb: [255, 122, 26],
        glow: 4.,
        material: 12,
    };
    for (x, y) in [(Vec3::X, Vec3::Y), (Vec3::Z, Vec3::Y), (Vec3::X, Vec3::Z)] {
        mesh.face(Face([-x, -y, x, y]), hot);
    }
    mesh
}
impl Embers {
    pub fn new(track: &Track, models: &mut Models) -> Self {
        Self {
            model: models.add(&mesh(), false),
            cores: basalt::cores(track),
        }
    }
    pub fn place(&self, camera: &Camera, time: f32, stage: &mut Stage) {
        let kind = stage.kind;
        stage.kind = 5.;
        let mut left = LIMIT;
        for (i, core) in self.cores.iter().enumerate() {
            if core.distance_squared(camera.eye) > REACH * REACH || !camera.sees(*core, 6.) {
                continue;
            }
            for j in 0..2 {
                if left == 0 {
                    stage.kind = kind;
                    return;
                }
                left -= 1;
                let seed = (i * 2 + j) as f32 * 0.618_034;
                let turn = time / (2.1 + seed.fract() * 1.7) + seed * 7.;
                let age = turn.fract();
                let dice = ((turn.floor() + seed) * 0.754_878).fract();
                let sway = Vec3::new(
                    (dice * TAU + age * 5.).sin(),
                    0.,
                    (dice * 11. + age * 4.).cos(),
                );
                let at =
                    *core + sway * (1. + 1.6 * age) + Vec3::Y * (0.1 + 5.2 * age * (0.5 + dice));
                let size = (0.028 + 0.030 * dice) * (1. - age) * (age * 12.).min(1.);
                stage.place(
                    self.model,
                    Mat4::from_translation(at) * Mat4::from_scale(Vec3::splat(size.max(0.001))),
                );
            }
        }
        stage.kind = kind;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embers_are_bounded_finite_and_repeatable() {
        let track = Track::new(&rally::tuning::Tuning::load().unwrap()).unwrap();
        let embers = Embers::new(&track, &mut Models::default());
        assert!(embers.cores.len() > 200);
        let mut most = 0;
        for i in 0..60 {
            let ride = crate::scene::car::Ride {
                s: f64::from(i) * 24.,
                ..Default::default()
            };
            let camera = Camera::chase(&track, &ride, 16. / 9.);
            let shot = || {
                let (mut stage, mut items, mut batches) =
                    (Stage::default(), Vec::new(), Vec::new());
                embers.place(&camera, i as f32 * 0.7, &mut stage);
                stage.gather(&mut items, &mut batches);
                items
            };
            let (a, b) = (shot(), shot());
            assert!(a.len() <= LIMIT && a.iter().all(|x| x.pose.is_finite()));
            assert!(a.iter().zip(&b).all(|(x, y)| x.pose == y.pose));
            most = most.max(a.len());
        }
        assert!(most > 20, "{most}");
    }
}
