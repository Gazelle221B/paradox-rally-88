//! ペースノート。紙は車の後ろへ抜ける。判定にも、過去の走りにも残さない。
use crate::scene::{Mesh, ModelId, Models, Paint, Stage};
use glam::{Mat4, Vec3};

const LIFE: f32 = 1.12;
#[derive(Default)]
pub(crate) struct Sheets {
    // 先に出た4枚まで。いっぱいなら一番古い1枚を置き換える。
    pages: [Option<f32>; 4],
    next: usize,
}
impl Sheets {
    pub fn throw(&mut self) {
        self.pages[self.next] = Some(0.);
        self.next = (self.next + 1) % self.pages.len();
    }
    pub fn tick(&mut self, dt: f32) {
        for page in &mut self.pages {
            *page = page.map(|t| t + dt).filter(|t| *t < LIFE);
        }
    }
    pub fn len(&self) -> usize {
        self.pages.iter().flatten().count()
    }
    pub fn place(&self, stage: &mut Stage, model: ModelId, car: Mat4) {
        for (i, page) in self.pages.iter().enumerate() {
            let Some(t) = *page else { continue };
            let twist = i as f32 * 1.95;
            let p = Vec3::new(
                0.85 + t * (0.85 + twist.cos() * 0.67),
                1.08 + t * (3.7 - 4.1 * t) + t * 0.14 * (twist + 13. * t).sin(),
                0.32 + t * (2.4 + 1.25 * t),
            );
            let edge = ((LIFE - t) * 4.).min(1.);
            let local = Mat4::from_translation(p)
                * Mat4::from_rotation_z(twist + t * 5.7)
                * Mat4::from_rotation_x(10.2 * t + twist)
                * Mat4::from_scale(Vec3::splat(edge));
            stage.place(model, car * local);
        }
    }
}

pub(crate) fn sheet(models: &mut Models) -> ModelId {
    let mut mesh = Mesh::default();
    let mut block = |center, half, paint| {
        mesh.cuboid(&Mat4::from_translation(center), half, paint);
    };
    block(
        Vec3::ZERO,
        Vec3::new(0.105, 0.143, 0.002),
        Paint::light([255, 248, 211], 0.28),
    );
    for i in 0..4 {
        block(
            Vec3::new(0., 0.093 - i as f32 * 0.047, 0.),
            Vec3::new(0.069, 0.006, 0.003),
            Paint::matte(if i == 0 { [230, 61, 31] } else { [31, 52, 67] }),
        );
    }
    models.add(&mesh, false)
}
