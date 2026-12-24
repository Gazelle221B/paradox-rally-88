//! 雨上がりの最終直線。店の看板、街灯、歩道の人影を50mずつまとめる。
use super::{Mesh, Paint, pose};
use glam::{Mat4, Vec2, Vec3};
use rally::track::Track;

const METAL: Paint = Paint::matte([33, 39, 49]);
const PINK: Paint = Paint::light([255, 72, 135], 4.2);
const CYAN: Paint = Paint::light([66, 219, 244], 3.8);
const AMBER: Paint = Paint::light([255, 178, 77], 3.);
const CREAM: Paint = Paint::light([255, 228, 173], 1.8);
const VIOLET: Paint = Paint::light([121, 68, 255], 3.25);
const RED: Paint = Paint::light([255, 39, 54], 3.15);
const SIGN_POSITIONS: [(f64, f64, f32, &str, Paint); 16] = [
    (32., 1., 5.2, "月光", PINK),
    (42., -1., 6.2, "ラジオ", AMBER),
    (54., 1., 7.8, "ホテル", VIOLET),
    (58., -1., 4.6, "サクラ", CYAN),
    (68., -1., 8.7, "月光", PINK),
    (82., 1., 6.6, "ラジオ", AMBER),
    (91., -1., 5.6, "レコード", CYAN),
    (102., 1., 8.5, "サクラ", CYAN),
    (112., -1., 7.0, "月光", PINK),
    (130., 1., 5.0, "ホテル", RED),
    (142., -1., 5.9, "ラジオ", AMBER),
    (153., 1., 7.5, "レコード", VIOLET),
    (163., -1., 8.1, "サクラ", CYAN),
    (190., 1., 5.3, "月光", PINK),
    (218., -1., 4.5, "サクラ", CYAN),
    (242., 1., 6.0, "ラジオ", AMBER),
];
// 同じ表を、絵と点光源の両方が読む。
const LAMP_DISTANCES: [f64; 9] = [30., 56., 82., 108., 134., 160., 186., 212., 238.];

fn start(track: &Track) -> f64 {
    track
        .sections()
        .iter()
        .find(|s| s.zone.final_straight)
        .expect("final straight")
        .start
}
fn frame(track: &Track, s: f64, n: f64, y: f32) -> Mat4 {
    pose(&track.place(s, n)) * Mat4::from_translation(Vec3::Y * y)
}
fn at(track: &Track, s: f64, n: f64, y: f32) -> Vec3 {
    frame(track, s, n, y).transform_point3(Vec3::ZERO)
}
fn bar(mesh: &mut Mesh, frame: Mat4, a: [f32; 2], b: [f32; 2], width: f32, paint: Paint) {
    mesh.beam(
        frame.transform_point3(Vec3::new(a[0], a[1], 0.)),
        frame.transform_point3(Vec3::new(b[0], b[1], 0.)),
        Vec2::splat(width),
        paint,
    );
}
// 看板用に描いた字の筆順。単位正方形の中の端点を線で結ぶ。
fn glyph(c: char) -> &'static [[f32; 4]] {
    match c {
        '月' => &[
            [0.15, 0.1, 0.15, 0.9],
            [0.15, 0.9, 0.8, 0.9],
            [0.8, 0.9, 0.8, 0.1],
            [0.8, 0.1, 0.62, 0.15],
            [0.15, 0.65, 0.8, 0.65],
            [0.15, 0.4, 0.8, 0.4],
        ],
        '光' => &[
            [0.5, 0.95, 0.5, 0.55],
            [0.15, 0.86, 0.3, 0.67],
            [0.84, 0.86, 0.7, 0.67],
            [0.08, 0.55, 0.92, 0.55],
            [0.36, 0.55, 0.28, 0.2],
            [0.28, 0.2, 0.08, 0.06],
            [0.64, 0.55, 0.64, 0.12],
            [0.64, 0.12, 0.91, 0.12],
            [0.91, 0.12, 0.94, 0.28],
        ],
        'サ' => &[
            [0.08, 0.65, 0.93, 0.65],
            [0.3, 0.9, 0.3, 0.35],
            [0.72, 0.9, 0.72, 0.4],
            [0.72, 0.4, 0.55, 0.15],
            [0.55, 0.15, 0.27, 0.04],
        ],
        'ク' => &[
            [0.44, 0.9, 0.15, 0.52],
            [0.44, 0.9, 0.89, 0.9],
            [0.89, 0.9, 0.74, 0.47],
            [0.74, 0.47, 0.4, 0.13],
            [0.4, 0.13, 0.14, 0.04],
        ],
        'ラ' => &[
            [0.25, 0.9, 0.8, 0.9],
            [0.1, 0.66, 0.9, 0.66],
            [0.9, 0.66, 0.74, 0.3],
            [0.74, 0.3, 0.36, 0.07],
        ],
        'ジ' => &[
            [0.17, 0.73, 0.4, 0.6],
            [0.12, 0.49, 0.34, 0.37],
            [0.2, 0.06, 0.65, 0.3],
            [0.65, 0.3, 0.9, 0.68],
            [0.72, 0.95, 0.82, 0.82],
            [0.86, 0.98, 0.96, 0.85],
        ],
        'オ' => &[
            [0.08, 0.7, 0.92, 0.7],
            [0.67, 0.94, 0.67, 0.08],
            [0.67, 0.08, 0.47, 0.12],
            [0.64, 0.66, 0.39, 0.36],
            [0.39, 0.36, 0.08, 0.2],
        ],
        'ホ' => &[
            [0.07, 0.68, 0.93, 0.68],
            [0.5, 0.91, 0.5, 0.1],
            [0.5, 0.1, 0.33, 0.16],
            [0.26, 0.52, 0.09, 0.22],
            [0.73, 0.5, 0.91, 0.22],
        ],
        'テ' => &[
            [0.2, 0.86, 0.8, 0.86],
            [0.08, 0.59, 0.92, 0.59],
            [0.53, 0.58, 0.51, 0.28],
            [0.51, 0.28, 0.25, 0.08],
        ],
        'ル' => &[
            [0.32, 0.78, 0.28, 0.35],
            [0.28, 0.35, 0.1, 0.1],
            [0.56, 0.9, 0.56, 0.11],
            [0.56, 0.11, 0.78, 0.24],
            [0.78, 0.24, 0.92, 0.45],
        ],
        'レ' => &[
            [0.22, 0.88, 0.22, 0.11],
            [0.22, 0.11, 0.61, 0.26],
            [0.61, 0.26, 0.91, 0.58],
        ],
        'コ' => &[
            [0.15, 0.82, 0.83, 0.82],
            [0.83, 0.82, 0.83, 0.13],
            [0.13, 0.19, 0.83, 0.19],
        ],
        'ー' => &[[0.48, 0.88, 0.48, 0.12]],
        'ド' => &[
            [0.29, 0.9, 0.29, 0.09],
            [0.29, 0.62, 0.83, 0.39],
            [0.62, 0.9, 0.72, 0.77],
            [0.82, 0.93, 0.92, 0.8],
        ],
        _ => &[],
    }
}
fn sign(mesh: &mut Mesh, track: &Track, s: f64, side: f64, height: f32, text: &str, color: Paint) {
    let f = frame(track, s, side * 10.65, height)
        * Mat4::from_rotation_y(if side > 0. { -0.34 } else { 0.34 });
    let count = text.chars().count() as f32;
    // 縦の袖看板。走る向きと斜めに交わるので接近中に読める。
    mesh.cuboid(
        &f,
        Vec3::new(0.76, count * 0.67 + 0.24, 0.11),
        Paint::gloss([20, 24, 38]),
    );
    for panel in [f, f * Mat4::from_rotation_y(std::f32::consts::PI)] {
        let h = count * 0.67 + 0.14;
        for (a, b) in [
            ([-0.68, -h], [0.68, -h]),
            ([0.68, -h], [0.68, h]),
            ([0.68, h], [-0.68, h]),
            ([-0.68, h], [-0.68, -h]),
        ] {
            bar(
                mesh,
                panel * Mat4::from_translation(Vec3::Z * 0.14),
                a,
                b,
                0.019,
                color,
            );
        }
        for (i, c) in text.chars().enumerate() {
            let origin = Vec3::new(-0.56, (count / 2. - 1. - i as f32) * 1.34, 0.15);
            for &[x, y, u, v] in glyph(c) {
                bar(
                    mesh,
                    panel * Mat4::from_translation(origin),
                    [x * 1.12, y * 1.12],
                    [u * 1.12, v * 1.12],
                    0.025,
                    color,
                );
            }
        }
    }
    // 建物へ戻る金具。
    let mount = at(track, s, side * 11.8, height + 0.55);
    mesh.beam(
        f.transform_point3(Vec3::Y * 0.55),
        mount,
        Vec2::splat(0.045),
        METAL,
    );
}
fn lamp(mesh: &mut Mesh, track: &Track, s: f64, side: f64) {
    let base = at(track, s, side * 8.45, 0.12);
    let top = base + Vec3::Y * 6.5;
    let head = at(track, s, side * 7.8, 6.52);
    mesh.beam(base, top, Vec2::splat(0.055), METAL);
    mesh.beam(top, head, Vec2::splat(0.045), METAL);
    let f = frame(track, s, side * 7.8, 6.48);
    mesh.cuboid(&f, Vec3::new(0.21, 0.065, 0.45), Paint::matte([58, 64, 68]));
    mesh.cuboid(
        &(f * Mat4::from_translation(Vec3::NEG_Y * 0.075)),
        Vec3::new(0.17, 0.025, 0.36),
        CREAM,
    );
    mesh.cuboid(
        &frame(track, s, side * 8.45, 0.22),
        Vec3::new(0.14, 0.22, 0.14),
        METAL,
    );
}
fn person(mesh: &mut Mesh, track: &Track, s: f64, n: f64, index: usize) {
    let f = frame(track, s, n, 0.12) * Mat4::from_rotation_y(if n > 0. { -1.3 } else { 1.3 });
    let coat =
        Paint::matte([[105, 69, 63], [27, 69, 90], [191, 170, 132], [66, 75, 65]][index % 4]);
    let trousers = Paint::matte([29, 34, 44]);
    // 足をずらし、道へ向けて立つ人。小さく見える距離でも肩と頭が分かれる。
    for (x, z) in [(-0.12, -0.03), (0.12, 0.04)] {
        mesh.cuboid(
            &(f * Mat4::from_translation(Vec3::new(x, 0.39, z))),
            Vec3::new(0.075, 0.36, 0.09),
            trousers,
        );
    }
    mesh.taper(
        &(f * Mat4::from_translation(Vec3::Y * 0.73)),
        Vec2::new(0.2, 0.12),
        Vec2::new(0.25, 0.13),
        0.62,
        0.,
        coat,
    );
    mesh.cuboid(
        &(f * Mat4::from_translation(Vec3::Y * 1.52)),
        Vec3::new(0.115, 0.14, 0.11),
        Paint::matte([190, 142, 107]),
    );
    mesh.cuboid(
        &(f * Mat4::from_translation(Vec3::new(0., 1.65, 0.015))),
        Vec3::new(0.12, 0.055, 0.115),
        trousers,
    );
    for x in [-0.29, 0.29] {
        let arm = f.transform_point3(Vec3::new(x, 1.27, 0.));
        let hand = f.transform_point3(Vec3::new(x, 1.04, -0.2));
        mesh.beam(arm, hand, Vec2::splat(0.065), coat);
    }
}
// 軒先の照明。窓を残してひさしと蛍光管を付け、アーケードの切れ目を作る。
fn shop_lights(mesh: &mut Mesh, track: &Track, s: f64, side: f64, i: usize) {
    let color = [PINK, CYAN, AMBER, CYAN, RED, VIOLET, CREAM][i % 7];
    let width = if i.is_multiple_of(4) { 2.1 } else { 2.66 };
    let h = 3.05 + 0.24 * ((i * 5) % 3) as f32;
    mesh.cuboid(
        &frame(track, s, side * 11.23, h),
        Vec3::new(0.67, 0.11, width + 0.06),
        METAL,
    );
    for (dy, z_span, paint) in [
        (0.07, width, color),
        (-0.07, width * 0.98, color),
        (-0.15, width * 0.66, CREAM),
    ] {
        let n = if dy < -0.1 { 10.98 } else { 10.54 };
        mesh.cuboid(
            &frame(track, s, side * n, h + dy),
            Vec3::new(0.033, 0.027, z_span),
            paint,
        );
    }
    if i.is_multiple_of(3) {
        for d in [-2.3, 2.3] {
            let t = s + d;
            mesh.cuboid(
                &frame(track, t, side * 11.39, 1.52),
                Vec3::new(0.15, 1.39, 0.135),
                METAL,
            );
            mesh.cuboid(
                &frame(track, t, side * 11.21, 1.55),
                Vec3::new(0.037, 1.17, 0.043),
                color,
            );
        }
    }
}

pub(super) fn street(track: &Track) -> Vec<Mesh> {
    let base = start(track);
    let mut meshes = vec![Mesh::default(); 6];
    for (d, side, y, label, color) in SIGN_POSITIONS {
        sign(
            &mut meshes[(d / 50.) as usize],
            track,
            base + d,
            side,
            y,
            label,
            color,
        );
    }
    for side in [-1., 1.] {
        for j in 0..29 {
            let i = j + if side > 0. { 2 } else { 0 };
            if i % 5 == 2 {
                continue;
            }
            let d =
                32. + (j / 4) as f64 * 31.6 + (j % 4) as f64 * 8. + if side < 0. { 3. } else { 0. };
            shop_lights(&mut meshes[(d / 50.) as usize], track, base + d, side, i);
        }
    }
    for (i, d) in LAMP_DISTANCES.into_iter().enumerate() {
        let side = if i % 2 == 0 { 1. } else { -1. };
        let mesh = &mut meshes[(d / 50.) as usize];
        lamp(mesh, track, base + d, side);
        // 短い歩道柵。車道の外側に全体を収める。
        for offset in [0., 3., 6.] {
            let s = base + d + offset;
            mesh.beam(
                at(track, s, side * 8.05, 0.1),
                at(track, s, side * 8.05, 1.05),
                Vec2::splat(0.028),
                METAL,
            );
        }
        for y in [0.5, 1.] {
            mesh.beam(
                at(track, base + d, side * 8.05, y),
                at(track, base + d + 6., side * 8.05, y),
                Vec2::splat(0.022),
                METAL,
            );
        }
    }
    for (k, d) in [48., 94., 145., 204., 242.].into_iter().enumerate() {
        let side = if k % 2 == 0 { 1. } else { -1. };
        let mesh = &mut meshes[(d / 50.) as usize];
        for person_index in 0..3 {
            person(
                mesh,
                track,
                base + d + person_index as f64 * 0.75,
                side * (9.35 + (person_index % 2) as f64 * 0.4),
                k + person_index,
            );
        }
    }
    // 電線は上空だけ。50mの区切りごとに軽く垂らす。
    for (block, mesh) in meshes.iter_mut().enumerate().take(5).skip(1) {
        let d = block as f64 * 50.;
        for side in [-1., 1.] {
            let mut last = at(track, base + d, side * 10.1, 8.4);
            for i in 1..=8 {
                let t = i as f32 / 8.;
                let next = at(
                    track,
                    base + d + f64::from(t) * 48.,
                    side * 10.1,
                    8.4 - 4. * t * (1. - t) * 0.55,
                );
                mesh.beam(last, next, Vec2::splat(0.012), METAL);
                last = next;
            }
        }
    }
    // ゲートの両脇だけを飾る。走路と頭上の輪郭は既存ゲートを使う。
    let mesh = &mut meshes[3];
    for side in [-1., 1.] {
        let s = track.length() - 3.;
        mesh.cuboid(
            &frame(track, s, side * 9., 1.6),
            Vec3::new(0.27, 1.5, 0.23),
            METAL,
        );
        for y in [0.45, 1.05, 1.65, 2.25] {
            mesh.cuboid(
                &frame(track, s, side * 9., y),
                Vec3::new(0.29, 0.055, 0.25),
                CYAN,
            );
        }
    }
    meshes
        .into_iter()
        .filter(|m| !m.indices.is_empty())
        .collect()
}
pub(crate) fn lights(track: &Track) -> Vec<(Vec3, Vec3, f32)> {
    let base = start(track);
    let mut result = Vec::with_capacity(SIGN_POSITIONS.len() + LAMP_DISTANCES.len());
    for (i, d) in LAMP_DISTANCES.into_iter().enumerate() {
        let side = if i % 2 == 0 { 1. } else { -1. };
        result.push((
            at(track, base + d, side * 7.8, 6.35),
            Vec3::new(5.5, 3.7, 2.2),
            16.,
        ));
    }
    for (d, side, y, _, paint) in SIGN_POSITIONS {
        let rgb = Vec3::from_array(paint.rgb.map(|v| (f32::from(v) / 255.).powf(2.2))) * 11.;
        result.push((at(track, base + d, side * 9.3, y), rgb, 15.));
    }
    result
}
#[cfg(test)]
mod tests {
    use super::super::vec3;
    use super::*;
    use rally::tuning::Tuning;
    #[test]
    fn street_is_finite_deterministic_and_stays_in_budget() {
        let track = Track::new(&Tuning::load().unwrap()).unwrap();
        let a = street(&track);
        let b = street(&track);
        assert!(a.len() <= 6 && a.len() >= 5);
        let tris: usize = a.iter().map(|m| m.indices.len() / 3).sum();
        assert!(tris < 50_000, "{tris}");
        eprintln!("street {} batches, {tris} triangles", a.len());
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.indices, y.indices);
            assert_eq!(
                bytemuck::cast_slice::<_, u8>(&x.vertices),
                bytemuck::cast_slice::<_, u8>(&y.vertices)
            );
            for v in &x.vertices {
                assert!(v.pos.iter().chain(v.attr.iter()).all(|v| v.is_finite()));
                assert!(v.attr[2] >= 0.);
            }
            assert!(x.indices.iter().all(|i| (*i as usize) < x.vertices.len()));
        }
        let lights = lights(&track);
        assert_eq!(lights.len(), SIGN_POSITIONS.len() + LAMP_DISTANCES.len());
        assert!(
            SIGN_POSITIONS
                .iter()
                .all(|p| p.3.chars().all(|c| !glyph(c).is_empty()))
        );
        assert!(
            lights
                .iter()
                .all(|(p, c, r)| p.is_finite() && c.is_finite() && *r > 0.)
        );
    }
    #[test]
    fn roadside_props_leave_bridge_and_driving_corridor_clear() {
        assert!(SIGN_POSITIONS.iter().all(|p| p.0 >= 25. && p.0 <= 265.));
        assert!(LAMP_DISTANCES.iter().all(|s| *s >= 25.));
        let track = Track::new(&Tuning::load().unwrap()).unwrap();
        let base = start(&track);
        // 区間の端では前のカーブとの補間が入るため、直線上の点を基準にする。
        let origin = vec3(track.place(base + 30., 0.).position);
        let left = vec3(track.place(base + 30., 0.).left);
        for mesh in street(&track) {
            for v in mesh.vertices {
                let n = (Vec3::from_array(v.pos) - origin).dot(left);
                assert!(n.abs() > 7.15, "vertex inside road {n}");
            }
        }
    }
}
