//! Tire-attached wakes. Geometry is independent of the unmodified vehicle.
use crate::scene::{Face, Mesh, ModelId, Models, Paint, Stage};
use glam::{Mat4, Vec3};
const SAMPLES: usize = 28;
const STEP: f32 = 0.02;
#[derive(Clone, Copy)]
struct Sample {
    at: f32,
    feet: [Vec3; 2],
    up: Vec3,
    burning: bool,
}
impl Default for Sample {
    fn default() -> Self {
        Self {
            at: f32::NEG_INFINITY,
            feet: [Vec3::ZERO; 2],
            up: Vec3::Y,
            burning: false,
        }
    }
}
pub(super) struct Wake {
    flame: ModelId,
    spark: ModelId,
    rear: [Vec3; 2],
    samples: [Sample; SAMPLES],
    next: usize,
    previous: Option<(f32, Vec3)>,
}
fn paint(rgb: [u8; 3], glow: f32) -> Paint {
    Paint {
        rgb,
        glow,
        material: 12,
    }
}
fn fire_mesh() -> Mesh {
    let mut m = Mesh::default();
    // Low amber sheath and a warm ivory core. Each tongue tapers toward its old end.
    for (width, height, y, col, glow) in [
        (1., 0.20, 0., [255, 80, 8], 2.7),
        (0.42, 0.105, 0.01, [255, 185, 48], 4.0),
    ] {
        m.face(
            Face([
                Vec3::new(-width, y, 0.),
                Vec3::new(width, y, 0.),
                Vec3::new(width * 0.1, y, 1.),
                Vec3::new(-width * 0.1, y, 1.),
            ]),
            paint(col, glow),
        );
        m.face(
            Face([
                Vec3::new(0., y, 0.),
                Vec3::new(0., y + height, 0.12),
                Vec3::new(0., y + height * 0.3, 0.72),
                Vec3::new(0., y, 1.),
            ]),
            paint(col, glow),
        );
    }
    m
}
fn spark_mesh() -> Mesh {
    let mut m = Mesh::default();
    let p = paint([255, 177, 49], 3.);
    m.face(
        Face([
            Vec3::new(-0.008, 0., 0.),
            Vec3::new(0.008, 0., 0.),
            Vec3::new(0.003, 0., 0.12),
            Vec3::new(-0.003, 0., 0.12),
        ]),
        p,
    );
    m.face(
        Face([
            Vec3::new(0., -0.008, 0.),
            Vec3::new(0., 0.008, 0.),
            Vec3::new(0., 0.003, 0.12),
            Vec3::new(0., -0.003, 0.12),
        ]),
        p,
    );
    m
}
impl Wake {
    pub(super) fn new(models: &mut Models) -> Self {
        let map: serde_json::Value =
            serde_json::from_str(include_str!("../../data/cars/car-2.json"))
                .expect("calibrated car map");
        let vector = |v: &serde_json::Value| {
            Vec3::new(
                v[0].as_f64().unwrap() as f32,
                v[1].as_f64().unwrap() as f32,
                v[2].as_f64().unwrap() as f32,
            )
        };
        let chassis = Mat4::from_translation(vector(&map["translation"]))
            * Mat4::from_rotation_y((map["yaw_degrees"].as_f64().unwrap() as f32).to_radians());
        let rear = [2, 3].map(|i| {
            let mut p = chassis.transform_point3(vector(&map["wheel_pivots"][i]));
            p.y = 0.018;
            p
        });
        Self {
            flame: models.add(&fire_mesh(), false),
            spark: models.add(&spark_mesh(), false),
            rear,
            samples: [Sample::default(); SAMPLES],
            next: 0,
            previous: None,
        }
    }
    pub(super) fn place(
        &mut self,
        stage: &mut Stage,
        car: Mat4,
        mph: u32,
        time: f32,
        gentle: bool,
    ) {
        if !time.is_finite() || !car.is_finite() {
            self.previous = None;
            self.samples.fill(Sample::default());
            return;
        }
        let position = car.w_axis.truncate();
        let reset = self
            .previous
            .is_none_or(|(t, p)| time < t || time - t > 0.15 || p.distance(position) > 12.);
        if reset || mph < 85 {
            self.samples.fill(Sample::default());
            self.next = 0;
        }
        self.previous = Some((time, position));
        if mph < 85 {
            return;
        }
        let up = car.transform_vector3(Vec3::Y).normalize_or_zero();
        let feet = self.rear.map(|p| car.transform_point3(p));
        let newest = (self.next + SAMPLES - 1) % SAMPLES;
        if reset || time - self.samples[newest].at >= STEP {
            self.samples[self.next] = Sample {
                at: time,
                feet,
                up,
                burning: mph >= 88,
            };
            self.next = (self.next + 1) % SAMPLES;
        }
        let kind = stage.kind;
        stage.kind = 5.;
        if mph >= 88 {
            let duration = if gentle { 0.12 } else { 0.48 };
            let mut head = Sample {
                at: time,
                feet,
                up,
                burning: mph >= 88,
            };
            for i in 0..SAMPLES {
                let tail = self.samples[(self.next + SAMPLES - 1 - i) % SAMPLES];
                let age = time - tail.at;
                if age > duration || age < 0. || !tail.burning {
                    break;
                }
                for side in 0..2 {
                    let d = tail.feet[side] - head.feet[side];
                    let length = d.length();
                    if !(0.015..=5.).contains(&length) {
                        continue;
                    }
                    let z = d / length;
                    let y = (head.up + tail.up).normalize_or_zero();
                    let x = y.cross(z).normalize_or_zero();
                    let fade = (1. - age / duration).max(0.);
                    let width = if gentle { 0.045 } else { 0.09 } * fade;
                    let pose = Mat4::from_cols(
                        (x * width).extend(0.),
                        y.extend(0.),
                        d.extend(0.),
                        head.feet[side].extend(1.),
                    );
                    stage.place(self.flame, pose);
                }
                head = tail;
            }
        }
        if !gentle {
            // A bounded deterministic shower. Continuous paths avoid frame-rate dependent spawning.
            for i in 0..14 {
                let seed = i as f32 * 0.618_034;
                let age = (time * 1.8 + seed).fract() * 0.34;
                let source = self
                    .samples
                    .iter()
                    .filter(|s| s.at <= time - age)
                    .max_by(|a, b| a.at.total_cmp(&b.at));
                let Some(source) = source else { continue };
                if time - source.at > 0.5 {
                    continue;
                }
                let side = i % 2;
                let outward = car.transform_vector3(Vec3::X) * if side == 0 { -1. } else { 1. };
                let drift = outward * (0.5 + seed.fract()) + up * (1.6 + seed.fract() * 2.0);
                let p = source.feet[side] + drift * age - up * (4.9 * age * age);
                if (p - source.feet[side]).dot(up) < 0. {
                    continue;
                }
                let direction = (drift - up * (9.8 * age)).normalize_or_zero();
                let forward = car.transform_vector3(Vec3::Z);
                let x = direction.cross(forward).normalize_or_zero();
                let y = direction.cross(x).normalize_or_zero();
                let scale = (1. - age / 0.34).max(0.1);
                let pose = Mat4::from_cols(
                    (x * scale).extend(0.),
                    (y * scale).extend(0.),
                    (direction * scale).extend(0.),
                    p.extend(1.),
                );
                stage.place(self.spark, pose);
            }
        }
        stage.kind = kind;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_rear_tires_and_thresholds() {
        let mut models = Models::default();
        let mut wake = Wake::new(&mut models);
        assert!((wake.rear[0].x.abs() - 0.778).abs() < 0.002);
        assert!(
            wake.rear
                .iter()
                .all(|p| (p.z - 1.270657).abs() < 0.001 && p.y == 0.018)
        );
        for mph in [84, 85, 87, 88, 95] {
            let mut stage = Stage::default();
            stage.kind = 2.;
            wake.place(&mut stage, Mat4::IDENTITY, mph, 0., false);
            for i in 1..12 {
                stage.clear();
                stage.kind = 2.;
                wake.place(
                    &mut stage,
                    Mat4::from_translation(Vec3::NEG_Z * i as f32),
                    mph,
                    i as f32 * 0.025,
                    false,
                );
            }
            assert_eq!(stage.kind, 2.);
            let mut instances = Vec::new();
            let mut batches = Vec::new();
            stage.gather(&mut instances, &mut batches);
            assert!(
                instances
                    .iter()
                    .all(|i| i.pose.is_finite() && i.props.y == 5.)
            );
            if mph < 85 {
                assert!(instances.is_empty())
            }
            if mph >= 88 {
                assert!(batches.iter().any(|b| b.model == wake.flame))
            }
        }
    }
    #[test]
    fn repeated_frame_is_stable_and_gentle_has_no_sparks() {
        let mut models = Models::default();
        let mut wake = Wake::new(&mut models);
        let mut stage = Stage::default();
        for i in 0..16 {
            stage.clear();
            wake.place(
                &mut stage,
                Mat4::from_translation(Vec3::NEG_Z * i as f32),
                90,
                i as f32 * 0.025,
                false,
            );
        }
        let mut a = Vec::new();
        let mut b = Vec::new();
        stage.gather(&mut a, &mut b);
        stage.clear();
        wake.place(
            &mut stage,
            Mat4::from_translation(Vec3::NEG_Z * 15.),
            90,
            15. * 0.025,
            false,
        );
        let mut c = Vec::new();
        let mut d = Vec::new();
        stage.gather(&mut c, &mut d);
        assert_eq!(a.len(), c.len());
        assert!(a.iter().zip(&c).all(|(a, c)| a.pose == c.pose));
        stage.clear();
        wake.place(
            &mut stage,
            Mat4::from_translation(Vec3::NEG_Z * 15.),
            90,
            15. * 0.025,
            true,
        );
        stage.gather(&mut c, &mut d);
        assert!(d.iter().all(|batch| batch.model != wake.spark));
    }
    #[test]
    fn teleport_and_pause_do_not_bridge_flames() {
        let mut models = Models::default();
        let mut wake = Wake::new(&mut models);
        let mut stage = Stage::default();
        wake.place(&mut stage, Mat4::IDENTITY, 90, 1., false);
        wake.place(
            &mut stage,
            Mat4::from_translation(Vec3::NEG_Z),
            90,
            1.03,
            false,
        );
        stage.clear();
        wake.place(
            &mut stage,
            Mat4::from_translation(Vec3::X * 100.),
            90,
            2.,
            true,
        );
        let mut instances = Vec::new();
        let mut batches = Vec::new();
        stage.gather(&mut instances, &mut batches);
        assert!(instances.is_empty());
    }
}
