//! 近未来の重慶。何層も重なる高架、霧に沈むビル、立体広告。形はすべて計算で作る。
use super::{
    BEACON, FACADE, FLOW, Face, HOLO, Mesh, ModelId, Models, Paint, Stage,
    land::noise,
    pose,
    props::{Spot, clear, eighty_eight, posts, spots},
    vec3,
};
use glam::{Mat4, Vec2, Vec3};
use rally::track::{Era, Track};
use std::f32::consts::TAU;

/// ビルと柱の足元(m)。霧の下なので、地面は描かない。
pub(super) const DEEP: f32 = -64.;
const ERA: Era = Era::NearFuture;
/// ビルを置くますの大きさと、道や高架から空ける距離(m)。
const LOT: f32 = 38.;
const ROOM: f32 = 9.;
/// 立体広告の間隔(m)。
const SIGNS: f64 = 44.;

const ORANGE: [u8; 3] = [255, 142, 46];
const WARM: [u8; 3] = [255, 196, 130];
const TEAL: [u8; 3] = [46, 232, 214];
const ICE: [u8; 3] = [112, 176, 255];

const fn lit(rgb: [u8; 3], glow: f32) -> Paint {
    Paint {
        rgb,
        material: BEACON,
        glow,
    }
}
const fn custom(rgb: [u8; 3], material: u8, seed: f32) -> Paint {
    Paint {
        rgb,
        material,
        glow: seed,
    }
}
const CONCRETE: Paint = Paint::matte([58, 66, 76]);

/// 走らない高架の、1切れの長さ(m)。
const SPAN: f32 = 20.;

/// 上下に重なる、走らない高架。
struct Deck {
    points: Vec<Vec3>,
}
fn decks(center: Vec3) -> Vec<Deck> {
    // 向き、中心からのずれ、高さ、曲がり。道の高さは -1.5〜27 m。
    [
        (0.3, -40., -11., 0.00022),
        (1.25, 60., -18., -0.0003),
        (2.2, -90., -26., 0.0001),
        (0.9, 34., 47., -0.00025),
        (2.75, -26., 60., 0.0002),
    ]
    .into_iter()
    .map(|(turn, off, y, bend): (f32, f32, f32, f32)| {
        let along = Vec3::new(turn.cos(), 0., turn.sin());
        let side = Vec3::new(-turn.sin(), 0., turn.cos());
        let point = |k: i32| {
            let d = k as f32 * SPAN;
            center.with_y(y) + along * d + side * (off + bend * d * d)
        };
        Deck {
            points: (-27..=27).map(point).collect(),
        }
    })
    .collect()
}
fn viaduct(mesh: &mut Mesh, deck: &Deck) {
    let side = |i: usize| {
        let (a, b) = (i.max(1) - 1, (i + 1).min(deck.points.len() - 1));
        let along = (deck.points[b] - deck.points[a]).normalize();
        along.cross(Vec3::Y).normalize()
    };
    for i in 0..deck.points.len() - 1 {
        let (p, q) = (deck.points[i], deck.points[i + 1]);
        let (a, b) = (side(i) * 6.5, side(i + 1) * 6.5);
        let down = Vec3::NEG_Y * 1.8;
        let run = i as f32 * SPAN;
        mesh.panel(
            Face([p - a, p + a, q + b, q - b]),
            custom([60, 66, 78], FLOW, 0.),
            [[-6.5, run], [6.5, run + SPAN]],
        );
        mesh.face(
            Face([p + a + down, p - a + down, q - b + down, q + b + down]),
            CONCRETE,
        );
        mesh.face(Face([p + a + down, q + b + down, q + b, p + a]), CONCRETE);
        mesh.face(Face([q - b + down, p - a + down, p - a, q - b]), CONCRETE);
        // 裏の中央の灯り。上の高架を見上げたときに、道だと分かる。
        let slim = |v: Vec3| v * 0.05;
        let low = down + Vec3::NEG_Y * 0.05;
        mesh.face(
            Face([
                p + slim(a) + low,
                p - slim(a) + low,
                q - slim(b) + low,
                q + slim(b) + low,
            ]),
            lit(ICE, 0.7),
        );
        for (from, to) in [(p + a, q + b), (p - a, q - b)] {
            // 遠くにしか見えないので、欄干の灯りは表と裏の2枚で足りる。
            let (low, high) = (Vec3::Y * 0.4, Vec3::Y * 0.62);
            let paint = lit(if i / 6 % 2 == 0 { TEAL } else { ORANGE }, 1.1);
            mesh.face(Face([from + low, to + low, to + high, from + high]), paint);
            mesh.face(Face([to + low, from + low, from + high, to + high]), paint);
        }
        if i % 3 == 0 {
            let foot = p.with_y(DEEP);
            let half = Vec2::new(1.5, 1.5);
            mesh.taper(
                &Mat4::from_translation(foot),
                half,
                half,
                p.y - 1.8 - DEEP,
                0.,
                CONCRETE,
            );
        }
    }
}

/// 四方の壁に、m の目盛りの画像座標を付けた箱。
fn slab(mesh: &mut Mesh, at: Vec3, half: Vec2, tall: f32, turn: f32, paint: Paint) {
    let pose = Mat4::from_translation(at) * Mat4::from_rotation_y(turn);
    let p = |x: f32, y: f32, z: f32| pose.transform_point3(Vec3::new(x * half.x, y, z * half.y));
    for (a, b, wide) in [
        ([1., -1.], [-1., -1.], half.x),
        ([-1., 1.], [1., 1.], half.x),
        ([-1., -1.], [-1., 1.], half.y),
        ([1., 1.], [1., -1.], half.y),
    ] {
        let face = Face([
            p(a[0], 0., a[1]),
            p(b[0], 0., b[1]),
            p(b[0], tall, b[1]),
            p(a[0], tall, a[1]),
        ]);
        mesh.panel(face, paint, [[-wide, at.y], [wide, at.y + tall]]);
    }
    let roof = Face([
        p(-1., tall, 1.),
        p(1., tall, 1.),
        p(1., tall, -1.),
        p(-1., tall, -1.),
    ]);
    mesh.face(roof, CONCRETE);
}

pub(super) fn land(track: &Track) -> Mesh {
    let spots = spots(track, ERA);
    let low = spots.iter().fold(Vec3::MAX, |a, s| a.min(s.at));
    let high = spots.iter().fold(Vec3::MIN, |a, s| a.max(s.at));
    let decks = decks((low + high) / 2.);
    let mut mesh = Mesh::default();
    for deck in &decks {
        viaduct(&mut mesh, deck);
    }
    let border = 175.;
    let across = |a: f32, b: f32| ((b - a + 2. * border) / LOT) as usize;
    let (columns, rows) = (across(low.x, high.x), across(low.z, high.z));
    for i in 0..columns * rows {
        let dice = |k: usize| noise(i * 11 + k + 40_000);
        if dice(0) > 0.86 {
            continue;
        }
        let at = Vec3::new(
            low.x - border + ((i % columns) as f32 + 0.25 + 0.5 * dice(1)) * LOT,
            DEEP,
            low.z - border + ((i / columns) as f32 + 0.25 + 0.5 * dice(2)) * LOT,
        );
        let half = Vec2::new(7. + 6. * dice(3), 7. + 6. * dice(4));
        let gap = |p: Vec3| (p - at).with_y(0.).length() - half.length() - ROOM;
        let Some(near) = spots
            .iter()
            .min_by(|a, b| (gap(a.at) - a.reach).total_cmp(&(gap(b.at) - b.reach)))
        else {
            continue;
        };
        let over = decks.iter().flat_map(|d| &d.points).any(|&p| gap(p) < 6.5);
        if gap(near.at) < near.reach || over {
            continue;
        }
        tower(&mut mesh, at, half, near, &dice);
    }
    mesh
}

fn tower(mesh: &mut Mesh, at: Vec3, half: Vec2, near: &Spot, dice: &impl Fn(usize) -> f32) {
    let turn = if dice(5) > 0.7 { 0.4 } else { 0. };
    let top = 34. + 118. * dice(6) * dice(7);
    let tall = top - DEEP;
    let tint = [[70, 82, 96], [88, 80, 78], [62, 76, 84]][(dice(8) * 2.99) as usize];
    let facade = custom(tint, FACADE, dice(9));
    slab(mesh, at, half, tall, turn, facade);
    let crown = half * (0.5 + 0.3 * dice(10));
    let rise = 8. + 26. * dice(0);
    slab(mesh, at.with_y(top), crown, rise, turn, facade);
    let spin = Mat4::from_translation(at) * Mat4::from_rotation_y(turn);
    let tip = at.with_y(top + rise);
    if dice(3) > 0.45 {
        let mast = tip + Vec3::Y * (6. + 12. * dice(4));
        mesh.beam(tip, mast, Vec2::splat(0.25), CONCRETE);
        let lamp = Mat4::from_translation(mast);
        mesh.cuboid(&lamp, Vec3::splat(0.55), lit([255, 46, 30], 3.));
    }
    let color = if dice(2) > 0.5 { TEAL } else { ORANGE };
    if dice(7) > 0.55 {
        // 屋上を回る灯りと、角を上る灯り。
        for (x, z) in [(1., 1.), (-1., -1.)] {
            let p = |y: f32| spin.transform_point3(Vec3::new(x * half.x, y, z * half.y));
            mesh.beam(p(tall * 0.35), p(tall), Vec2::splat(0.22), lit(color, 1.7));
            let q = |x: f32, z: f32| {
                spin.transform_point3(Vec3::new(x * half.x, tall + 0.2, z * half.y))
            };
            mesh.beam(q(x, z), q(-x, z), Vec2::splat(0.2), lit(color, 1.7));
            mesh.beam(q(x, z), q(x, -z), Vec2::splat(0.2), lit(color, 1.7));
        }
    }
    // ビルより大きく見える立体広告。いちばん近い道の側を向く。
    if dice(1) > 0.42 {
        let way = (near.at - at).with_y(0.).normalize();
        let wide = half.min_element() * (0.8 + 0.5 * dice(10));
        let high = wide * (1.7 + 1.1 * dice(5));
        let middle = (near.at.y + 6. + 22. * dice(9)).min(top - high * 0.5);
        let centre = at.with_y(middle) + way * (half.length() + 1.2);
        let stand = Mat4::look_to_rh(centre, -way, Vec3::Y).inverse();
        board(mesh, &stand, wide, high, dice(4), dice(8));
    }
}

/// 立体広告1枚。`stand` の +Z が表。裏からも、左右を返した絵が見える。
fn board(mesh: &mut Mesh, stand: &Mat4, wide: f32, high: f32, hue: f32, seed: f32) {
    let color = match (hue * 3.) as u32 {
        0 => ORANGE,
        1 => TEAL,
        _ => ICE,
    };
    let half = high * 0.5;
    let p = |x: f32, y: f32, z: f32| stand.transform_point3(Vec3::new(x, y, z));
    let front = Face([
        p(-wide, -half, 0.05),
        p(wide, -half, 0.05),
        p(wide, half, 0.05),
        p(-wide, half, 0.05),
    ]);
    let back = Face([
        p(wide, -half, -0.05),
        p(-wide, -half, -0.05),
        p(-wide, half, -0.05),
        p(wide, half, -0.05),
    ]);
    // 横を 1 としたときの縦の長さを、画像座標に入れる。
    let uv = [[0., 0.], [1., high / (2. * wide)]];
    let paint = custom(color, HOLO, 0.05 + 0.9 * seed);
    mesh.panel(front, paint, uv);
    mesh.panel(back, paint, uv);
    for y in [-half, half] {
        mesh.beam(
            p(-wide, y, 0.),
            p(wide, y, 0.),
            Vec2::splat(0.09),
            lit(color, 1.8),
        );
    }
}

/// 道のすぐ脇の立体広告。濡れた最終直線の鏡にも映す。
pub(crate) struct Skyway {
    signs: Vec<ModelId>,
    pub lights: Vec<(Vec3, Vec3, f32)>,
}
impl Skyway {
    pub fn new(track: &Track, models: &mut Models) -> Self {
        let spots = spots(track, ERA);
        let linear = |c: [u8; 3]| Vec3::from(c.map(|v| (f32::from(v) / 255.).powf(2.2)));
        let mut lights = Vec::with_capacity(96);
        let mut meshes = vec![Mesh::default(); 7];
        let count = (track.length() / SIGNS) as usize;
        for i in 0..count {
            let s = (i as f64 + 0.5) * track.length() / count as f64;
            let side = if i % 2 == 0 { 1. } else { -1. };
            let (wide, high) = (2.3 + 1.2 * noise(i + 700), 8. + 5. * noise(i + 800));
            let out = track.road(ERA, s).half_width + 1.2 + f64::from(wide);
            let foot = vec3(track.place(s, side * out).position);
            if !clear(track, &spots, s, foot, foot.y - 2., foot.y + high + 3.) {
                continue;
            }
            let seen = vec3(track.place(s - 34., 0.).position) - foot;
            let centre = foot + Vec3::Y * (2.2 + high * 0.5);
            let stand = Mat4::look_to_rh(centre, -seen.with_y(0.).normalize(), Vec3::Y).inverse();
            let mesh = &mut meshes[i * 7 / count];
            let hue = noise(i + 900);
            board(mesh, &stand, wide, high, hue, noise(i + 950));
            mesh.beam(
                foot - Vec3::Y * 1.5,
                foot + Vec3::Y * 2.2,
                Vec2::splat(0.16),
                CONCRETE,
            );
            let color = linear([ORANGE, TEAL, ICE][(hue * 2.99) as usize]);
            lights.push((centre - Vec3::Y * high * 0.2, color * 10., 19.));
        }
        // 最終直線の上に渡した「88」。鏡に映り、遠くからも行き先が分かる。
        let start = track.sections().iter().find(|s| s.zone.final_straight);
        for (i, d) in [46., 104.].into_iter().enumerate() {
            let s = start.expect("最終直線").start + d;
            let at = pose(&track.place(s, 0.)) * Mat4::from_translation(Vec3::Y * (8.6 + i as f32));
            let p = |x: f32, y: f32| at.transform_point3(Vec3::new(x, y, 0.));
            let face = Face([p(-2.6, -1.5), p(2.6, -1.5), p(2.6, 1.5), p(-2.6, 1.5)]);
            let paint = lit([ORANGE, TEAL][i], 2.2);
            eighty_eight(&mut meshes[6], &face, paint);
            let wide = track.road(ERA, s).half_width as f32 + 0.4;
            for y in [-1.9, 1.9] {
                let ends = [-wide, wide].map(|x| p(x, y));
                meshes[6].beam(ends[0], ends[1], Vec2::splat(0.06), paint);
            }
        }
        for (s, side, _) in posts(track, ERA, &spots) {
            let at = track.place(s, side * (track.road(ERA, s).half_width - 1.7));
            lights.push((vec3(at.position) + Vec3::Y * 6.6, linear(WARM) * 11., 19.));
        }
        Self {
            signs: meshes.iter().map(|m| models.add(m, false)).collect(),
            lights,
        }
    }
    pub fn place(&self, stage: &mut Stage) {
        stage.kind = 2.;
        for &id in &self.signs {
            stage.place(id, Mat4::IDENTITY);
        }
        stage.kind = 0.;
    }
}

/// 降り続く細かい雨。カメラの周りの箱の中で、時刻だけから位置を決める。
pub(crate) struct Rain {
    model: ModelId,
}
impl Rain {
    pub fn new(models: &mut Models) -> Self {
        let mut mesh = Mesh::default();
        for x in [Vec3::X, Vec3::Z] {
            let (x, y) = (x * 0.0035, Vec3::Y * 0.34);
            let paint = custom([104, 128, 140], 12, 0.);
            mesh.face(Face([-x - y, x - y, x + y, -x + y]), paint);
            mesh.face(Face([x - y, -x - y, -x + y, x + y]), paint);
        }
        Self {
            model: models.add(&mesh, false),
        }
    }
    pub fn place(&self, eye: Vec3, ahead: Vec3, time: f32, count: usize, stage: &mut Stage) {
        const BOX: Vec3 = Vec3::new(26., 14., 26.);
        let kind = stage.kind;
        stage.kind = 5.;
        let middle = eye + ahead * 12.;
        for i in 0..count {
            let dice = Vec3::new(noise(i * 3), noise(i * 3 + 1), noise(i * 3 + 2));
            let fall = Vec3::new(1.5, -(13. + 4. * dice.x), 0.8) * time;
            let at = dice * BOX + fall - middle;
            let at = middle + at.rem_euclid(BOX) - BOX * 0.5;
            // 目の前の1粒が、画面を縦に割らないようにする。
            if at.distance_squared(eye) > 14. {
                stage.place(self.model, Mat4::from_translation(at));
            }
        }
        stage.kind = kind;
    }
}

/// 低く浮かぶ無人機。障害物の当たりと同じ、長さ 1.3 m、幅 0.7 m に収める。
pub(super) fn drone() -> Mesh {
    let mut mesh = Mesh::default();
    let at = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
    let shell = Paint::gloss([226, 150, 40]);
    let dark = Paint::gloss([28, 32, 40]);
    mesh.taper(
        &at(0., 0.72, 0.),
        Vec2::new(0.16, 0.3),
        Vec2::new(0.2, 0.42),
        0.18,
        0.,
        dark,
    );
    mesh.taper(
        &at(0., 0.9, 0.),
        Vec2::new(0.2, 0.42),
        Vec2::new(0.1, 0.24),
        0.16,
        0.,
        shell,
    );
    for (x, z) in [(-1., -1.), (1., -1.), (-1., 1.), (1., 1.)] {
        let hub = Vec3::new(x * 0.25, 0.98, z * 0.47);
        mesh.beam(
            Vec3::new(x * 0.1, 0.92, z * 0.2),
            hub,
            Vec2::splat(0.03),
            dark,
        );
        for k in 0..8 {
            let p = |k: i32| {
                let t = k as f32 / 8. * TAU;
                hub + Vec3::new(t.cos() * 0.1, 0.03, t.sin() * 0.17)
            };
            mesh.beam(p(k), p(k + 1), Vec2::splat(0.018), lit(TEAL, 1.8));
        }
    }
    // 前後の警告灯と、路面へ落ちる光。
    for z in [-0.44, 0.44] {
        mesh.cuboid(
            &at(0., 0.86, z),
            Vec3::new(0.12, 0.05, 0.02),
            lit([255, 60, 30], 3.),
        );
    }
    mesh.cuboid(
        &at(0., 0.03, 0.),
        Vec3::new(0.3, 0.012, 0.58),
        lit([255, 120, 30], 0.8),
    );
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_city_never_enters_the_road_and_stays_in_budget() {
        let track = Track::new(&rally::tuning::Tuning::load().unwrap()).unwrap();
        let mesh = land(&track);
        let triangles = mesh.indices.len() / 3;
        println!("skyway {triangles} triangles");
        assert!((3_000..45_000).contains(&triangles), "{triangles}");
        let spots = spots(&track, ERA);
        for v in &mesh.vertices {
            assert!(v.pos.iter().chain(&v.attr).all(|x| x.is_finite()));
            let p = Vec3::from(v.pos);
            // 路面の 1 m 下から 6 m 上までに、街の角が入らない。
            assert!(spots.iter().all(|s| {
                (s.at - p).with_y(0.).length() > s.reach + 1.
                    || !(s.at.y - 2.8..s.at.y + 6.).contains(&p.y)
            }));
        }
        let mut models = Models::default();
        let city = Skyway::new(&track, &mut models);
        assert!(city.lights.len() > 50 && city.signs.len() == 7);
        assert!(models.parts.iter().all(|p| !p.indices.is_empty()));
    }
    #[test]
    fn rain_is_repeatable_and_stays_around_the_camera() {
        let rain = Rain::new(&mut Models::default());
        let eye = Vec3::new(120., 9., -40.);
        let shot = |time| {
            let (mut stage, mut items, mut batches) = (Stage::default(), vec![], vec![]);
            rain.place(eye, Vec3::X, time, 200, &mut stage);
            stage.gather(&mut items, &mut batches);
            assert_eq!(batches.len(), 1);
            items
                .iter()
                .map(|i| i.pose.w_axis.truncate())
                .collect::<Vec<_>>()
        };
        let a = shot(431.7);
        assert_eq!(a, shot(431.7));
        assert!(a.len() > 180 && a.iter().all(|p| p.distance(eye) < 40.));
    }
    #[test]
    fn drone_fits_the_collision_box() {
        for v in drone().vertices {
            assert!(
                v.pos[0].abs() <= 0.38 && v.pos[2].abs() <= 0.67,
                "{:?}",
                v.pos
            );
        }
    }
}
