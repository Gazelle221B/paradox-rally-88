//! 画像なしの仮の相棒。関節ごとに同じ形を置き、車内と車外をつなぐ。
use super::Pose;
use crate::{
    scene::{Mesh, ModelId, Models, Paint, Stage},
    view::Camera,
};
use glam::{Mat4, Vec2, Vec3};

const INK: Paint = Paint::matte([26, 35, 43]);
const SKIN: Paint = Paint::light([255, 186, 126], 0.39);
const CREAM: Paint = Paint::light([255, 238, 199], 0.20);
const TEAL: Paint = Paint::matte([31, 192, 172]);
const GOLD: Paint = Paint::matte([236, 173, 48]);

pub(crate) struct Doll {
    seats: ModelId,
    suit: [ModelId; 2],
    head: ModelId,
    limb: [ModelId; 2],
    glove: ModelId,
    eye: ModelId,
    brow: ModelId,
    mouth: ModelId,
    note: ModelId,
}

fn at(v: Vec3) -> Mat4 {
    Mat4::from_translation(v)
}
fn box_at(mesh: &mut Mesh, p: [f32; 3], size: [f32; 3], color: Paint) {
    mesh.cuboid(&at(Vec3::from(p)), Vec3::from(size), color);
}

fn seats() -> Mesh {
    let mut m = Mesh::default();
    // 窓越しに見える内装。灰色の箱の車体はそのまま使う。
    box_at(&mut m, [0., 0.801, 0.4], [0.704, 0.016, 0.945], INK);
    box_at(
        &mut m,
        [0., 0.958, -0.27],
        [0.56, 0.15, 0.012],
        Paint::matte([33, 45, 54]),
    );
    for side in [-1., 1.] {
        box_at(
            &mut m,
            [side * 0.315, 0.88, 0.45],
            [0.23, 0.121, 0.045],
            INK,
        );
        box_at(
            &mut m,
            [side * 0.315, 0.99, 0.49],
            [0.204, 0.023, 0.022],
            Paint::matte([55, 77, 86]),
        );
    }
    box_at(&mut m, [-0.315, 1.077, 0.46], [0.104, 0.085, 0.04], INK);
    m
}

fn torso(color: Paint) -> Mesh {
    let mut m = Mesh::default();
    m.taper(
        &at(Vec3::new(0., -0.12, 0.)),
        Vec2::new(0.105, 0.065),
        Vec2::new(0.145, 0.075),
        0.24,
        0.,
        color,
    );
    // 胸の白い縦帯、ファスナー、肩の反射材。
    for x in [-0.073, 0.073] {
        box_at(&mut m, [x, 0.012, -0.077], [0.024, 0.096, 0.004], CREAM);
    }
    box_at(&mut m, [0., 0., -0.082], [0.007, 0.11, 0.004], INK);
    box_at(&mut m, [0.085, 0.047, -0.085], [0.023, 0.018, 0.004], GOLD);
    box_at(&mut m, [0., -0.105, -0.073], [0.108, 0.014, 0.009], INK);
    // 背中にも色の違う肩当てを置く。
    box_at(&mut m, [0., 0.067, 0.076], [0.125, 0.017, 0.004], CREAM);
    box_at(&mut m, [0., 0.016, 0.077], [0.044, 0.031, 0.004], INK);
    box_at(&mut m, [0., 0.016, 0.082], [0.018, 0.014, 0.002], GOLD);
    m
}

fn head() -> Mesh {
    let mut m = Mesh::default();
    m.taper(
        &at(Vec3::new(0., -0.09, 0.)),
        Vec2::new(0.075, 0.060),
        Vec2::new(0.10, 0.077),
        0.17,
        0.,
        SKIN,
    );
    // 小さな鼻。顔の正面は -Z。
    box_at(&mut m, [0., -0.012, -0.083], [0.017, 0.017, 0.020], SKIN);
    m.taper(
        &at(Vec3::new(0., 0.055, 0.)),
        Vec2::new(0.108, 0.086),
        Vec2::new(0.082, 0.066),
        0.066,
        0.,
        CREAM,
    );
    box_at(&mut m, [0., 0.09, -0.078], [0.018, 0.028, 0.009], TEAL);
    // 上げたゴーグルと、耳を覆う通信ヘッドセット。
    for x in [-0.052, 0.052] {
        box_at(&mut m, [x, 0.061, -0.090], [0.043, 0.025, 0.012], INK);
        box_at(&mut m, [x, 0.062, -0.104], [0.033, 0.016, 0.004], TEAL);
    }
    for x in [-0.112, 0.112] {
        box_at(&mut m, [x, 0., 0.], [0.019, 0.048, 0.047], INK);
        box_at(&mut m, [x * 1.12, 0., 0.], [0.008, 0.030, 0.030], GOLD);
    }
    m.beam(
        Vec3::new(0.125, -0.025, -0.02),
        Vec3::new(0.058, -0.059, -0.102),
        Vec2::splat(0.007),
        INK,
    );
    box_at(&mut m, [0.058, -0.059, -0.105], [0.018, 0.009, 0.009], INK);
    m
}

fn note() -> Mesh {
    let mut m = Mesh::default();
    box_at(&mut m, [0., 0., 0.], [0.080, 0.102, 0.006], INK);
    box_at(&mut m, [0., 0., -0.008], [0.073, 0.094, 0.003], CREAM);
    for i in 0..4 {
        box_at(
            &mut m,
            [-0.006, 0.056 - i as f32 * 0.031, -0.012],
            [0.048, 0.003, 0.002],
            INK,
        );
    }
    box_at(&mut m, [0.051, 0.050, -0.013], [0.007, 0.013, 0.002], TEAL);
    m
}

#[derive(Clone, Copy)]
struct Joints {
    torso: Mat4,
    head: Mat4,
    shoulder: [Vec3; 2],
    elbow: [Vec3; 2],
    hand: [Vec3; 2],
}

fn joints(p: Pose) -> Joints {
    let lean = p.lean.clamp(0., 1.);
    let d = p.dance.clamp(0., 1.);
    let energy = 0.55 + 0.45 * p.energy.clamp(0., 1.);
    let wave = (p.beat * std::f32::consts::TAU).sin();
    let sway = (((p.beat_index % 2) as f32 + p.beat) * std::f32::consts::PI).sin() * d * energy;
    let compact = if p.compact { 0.55 } else { 1. };
    let rise = ((lean - 0.48) / 0.52).max(0.);
    let nod = if p.links == 0 {
        0.
    } else {
        wave * (0.009 + 0.025 * d * energy)
    };
    let root = at(Vec3::new(
        0.36 + lean * 0.52 * compact + sway * 0.03,
        0.78 + rise * 0.26 * compact + nod.abs() * (1. + 1.5 * d),
        0.20,
    )) * Mat4::from_rotation_z(-lean * 0.42 + sway * 0.14);
    let looking = if d > 0.001 {
        -2.55
    } else {
        match p.links {
            0 => 0.12,
            1 => -1.3,
            _ => -1.9,
        }
    };
    let yaw = looking + (-2.65 - looking) * p.turn.clamp(0., 1.) * lean + sway * 0.18;
    let pitch = if p.links == 0 {
        -0.38
    } else {
        0.045 + nod * (6. + 8. * d)
    };
    let head = root
        * at(Vec3::new(0., 0.25 + rise * 0.035, 0.))
        * Mat4::from_rotation_y(yaw)
        * Mat4::from_rotation_x(pitch);
    let local = |v| root.transform_point3(v);
    let lift = if p.links >= 3 { lean } else { 0. };
    Joints {
        torso: root,
        head,
        shoulder: [
            local(Vec3::new(-0.13, 0.08, 0.)),
            local(Vec3::new(0.13, 0.08, 0.)),
        ],
        elbow: [
            local(Vec3::new(-0.16, -0.08 + 0.12 * d, -0.09)),
            local(Vec3::new(0.20 + 0.07 * lift, -0.06 + 0.25 * lift, -0.045)),
        ],
        hand: [
            local(Vec3::new(-0.09, -0.035 + (0.16 + sway * 0.08) * d, -0.22)),
            local(Vec3::new(
                0.18 + 0.09 * lift,
                -0.13 + (0.48 + wave * (0.045 + 0.09 * d * energy)) * lift,
                -0.13,
            )),
        ],
    }
}

impl Doll {
    pub(crate) fn new(models: &mut Models) -> Self {
        let suit = [TEAL, GOLD].map(|c| models.add(&torso(c), true));
        let limb = [TEAL, GOLD].map(|c| {
            let mut mesh = Mesh::default();
            mesh.cuboid(&Mat4::IDENTITY, Vec3::new(0.038, 0.038, 0.5), c);
            models.add(&mesh, true)
        });
        let mut part = |half: Vec3, color| {
            let mut mesh = Mesh::default();
            mesh.cuboid(&Mat4::IDENTITY, half, color);
            models.add(&mesh, true)
        };
        let glove = part(Vec3::new(0.045, 0.038, 0.045), CREAM);
        let eye = part(Vec3::new(0.018, 0.024, 0.004), INK);
        let brow = part(Vec3::new(0.023, 0.006, 0.004), INK);
        let mouth = part(Vec3::new(0.027, 0.024, 0.004), INK);
        Self {
            seats: models.add(&seats(), true),
            suit,
            limb,
            glove,
            eye,
            brow,
            mouth,
            head: models.add(&head(), true),
            note: models.add(&note(), true),
        }
    }

    pub(crate) fn place(&self, stage: &mut Stage, car: Mat4, p: Pose) {
        stage.place(self.seats, car);
        self.rider(stage, car, p);
    }
    pub(crate) fn rider(&self, stage: &mut Stage, car: Mat4, p: Pose) {
        let j = joints(p);
        let era = usize::from(p.ancient);
        stage.place(self.suit[era], car * j.torso);
        stage.place(self.head, car * j.head);
        for i in 0..2 {
            for (a, b) in [(j.shoulder[i], j.elbow[i]), (j.elbow[i], j.hand[i])] {
                let delta = b - a;
                let rotation = glam::Quat::from_rotation_arc(Vec3::Z, delta.normalize());
                stage.place(
                    self.limb[era],
                    car * Mat4::from_scale_rotation_translation(
                        Vec3::new(1., 1., delta.length()),
                        rotation,
                        (a + b) * 0.5,
                    ),
                );
            }
            stage.place(self.glove, car * at(j.hand[i]));
        }
        stage.place(
            self.note,
            car * at(j.hand[0] + Vec3::new(0., 0.045, -0.025)) * Mat4::from_rotation_x(-0.65),
        );
        for x in [-0.043, 0.043] {
            let closed = if p.blink {
                0.10
            } else if p.startled {
                1.12
            } else {
                0.70
            };
            stage.place(
                self.eye,
                car * j.head
                    * at(Vec3::new(x, 0.008, -0.080))
                    * Mat4::from_scale(Vec3::new(1., closed, 1.)),
            );
            stage.place(
                self.brow,
                car * j.head
                    * at(Vec3::new(x, if p.startled { 0.047 } else { 0.038 }, -0.083))
                    * Mat4::from_rotation_z(if p.startled { x.signum() * 0.25 } else { 0. }),
            );
        }
        let mouth = if p.startled {
            0.65
        } else {
            0.10 + p.mouth.clamp(0., 1.) * 0.90
        };
        stage.place(
            self.mouth,
            car * j.head
                * at(Vec3::new(0., -0.054, -0.074))
                * Mat4::from_scale(Vec3::new(1., mouth, 1.)),
        );
    }

    pub(crate) fn live_camera(p: Pose) -> Camera {
        let head = joints(p).head.w_axis.truncate();
        Camera::new(
            head + Vec3::new(0.98, 0.065, -0.18 + 0.76 * p.lean),
            head + Vec3::new(0.04, -0.055, 0.),
            Vec3::Y,
            32.,
            1.,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seated_head_stays_below_roof_and_lean_clears_the_window() {
        let seated = joints(Pose::default()).head.w_axis.truncate();
        assert!(seated.y + 0.121 < 1.23 && seated.x + 0.14 < 0.61);
        let out = joints(Pose {
            lean: 1.,
            links: 3,
            ..Pose::default()
        })
        .head
        .w_axis
        .truncate();
        assert!(out.x > 0.9 && out.y > 1.23, "{out}");
    }
    #[test]
    fn joint_lengths_are_nonzero_and_camera_contains_the_face() {
        for compact in [false, true] {
            for step in 0..=20 {
                let p = Pose {
                    lean: step as f32 / 20.,
                    turn: step as f32 / 20.,
                    links: 4,
                    beat: step as f32 / 20.,
                    compact,
                    ..Pose::default()
                };
                let j = joints(p);
                for i in 0..2 {
                    assert!(j.shoulder[i].distance(j.elbow[i]) > 0.05);
                    assert!(j.hand[i].distance(j.elbow[i]) > 0.05);
                }
                let camera = Doll::live_camera(p);
                let face = camera.view.project_point3(j.head.w_axis.truncate());
                assert!(
                    face.is_finite()
                        && face.x.abs() < 0.5
                        && face.y.abs() < 0.5
                        && (0. ..1.).contains(&face.z)
                );
            }
        }
    }
    #[test]
    fn meshes_have_finite_outward_vertices() {
        for m in [head(), torso(TEAL), note()] {
            for v in m.vertices {
                assert!(Vec3::from(v.pos).is_finite());
                assert!(v.normal[..3].iter().any(|&n| n != 0));
            }
        }
    }

    #[test]
    fn articulated_parts_are_finite_for_all_expressions_and_link_counts() {
        let doll = Doll::new(&mut Models::default());
        let mut stage = Stage::default();
        let mut instances = Vec::new();
        let mut batches = Vec::new();
        for links in 0..=4 {
            for compact in [false, true] {
                for step in 0..=20 {
                    let p = Pose {
                        lean: step as f32 / 20.,
                        links,
                        beat: step as f32 / 20.,
                        beat_index: step,
                        dance: 0.,
                        energy: 0.,
                        turn: step as f32 / 20.,
                        mouth: step as f32 / 20.,
                        viseme: 0,
                        startled: step % 2 == 0,
                        blink: step % 3 == 0,
                        ancient: step % 2 == 1,
                        compact,
                    };
                    stage.clear();
                    doll.place(&mut stage, Mat4::IDENTITY, p);
                    stage.gather(&mut instances, &mut batches);
                    assert_eq!(instances.len(), 15);
                    for part in &instances {
                        assert!(part.pose.is_finite());
                        assert!(part.pose.determinant() > 0.);
                    }
                }
            }
        }
    }
}
