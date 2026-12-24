//! Low-cost caldera shell and terrace strata. The drivable surface stays authoritative.
use super::super::{
    Face, Mesh, Paint,
    props::{Spot, spots},
    road::GROUND,
};
use glam::Vec3;
use rally::track::{Era, Track};
use std::f32::consts::TAU;

fn paint(rgb: [u8; 3], material: u8) -> Paint {
    Paint {
        rgb,
        material,
        glow: 0.,
    }
}
pub(crate) fn mesh(track: &Track) -> Mesh {
    let spots = spots(track, Era::Ancient);
    let low = spots.iter().fold(Vec3::MAX, |a, p| a.min(p.at));
    let high = spots.iter().fold(Vec3::MIN, |a, p| a.max(p.at));
    let center = ((low + high) * 0.5).with_y(GROUND);
    let mut mesh = Mesh::default();
    // Broad broken clinker around a calmer central basin, without checkerboard tiling.
    const N: i32 = 48;
    const STEP: f32 = 50.;
    let height = |x: f32, z: f32| {
        let dist = spots
            .iter()
            .map(|p| ((p.at.x - x).powi(2) + (p.at.z - z).powi(2)).sqrt() - p.reach)
            .fold(f32::MAX, f32::min);
        let radial = Vec3::new(x - center.x, 0., z - center.z).length();
        let wave = (x * 0.013 + z * 0.007).sin() * 0.45 + (x * 0.031 - z * 0.019).cos() * 0.25;
        let ramp = ((dist - 38.) / 100.).clamp(0., 1.);
        let shoulder = ((radial - 270.) / 240.).clamp(0., 1.) * (38. + wave * 22.);
        GROUND + ramp * shoulder
    };
    let point = |i: i32, j: i32| {
        let x = center.x + i as f32 * STEP;
        let z = center.z + j as f32 * STEP;
        Vec3::new(x, height(x, z), z)
    };
    for i in -N / 2..N / 2 {
        for j in -N / 2..N / 2 {
            let a = point(i, j);
            let b = point(i + 1, j);
            let c = point(i + 1, j + 1);
            let d = point(i, j + 1);
            let warm = ((a.x * 0.007 + a.z * 0.012).sin() * 0.5 + 0.5) * 17.;
            mesh.face(
                Face([d, c, b, a]),
                paint([111 + warm as u8, 105 + (warm * 0.65) as u8, 99], 6),
            );
        }
    }
    // Layered scoria walls frame the basin, with a gap that opens to the distant cone.
    const S: usize = 96;
    for band in 0..4 {
        for i in 0..S {
            let p = |k: usize, outer: bool| {
                let t = k as f32 / S as f32 * TAU;
                let r = 470. + band as f32 * 38. + if outer { 38. } else { 0. };
                let rough = (t * 7.).sin() * 8. + (t * 13.).cos() * 4.;
                let h = 18. + band as f32 * 17. + if outer { 15. } else { 0. };
                center
                    + Vec3::new(
                        t.sin() * (r + rough),
                        h + (t * 3.).sin() * 8.,
                        t.cos() * (r + rough),
                    )
            };
            let t = i as f32 / S as f32 * TAU;
            if (2.3..2.8).contains(&t) {
                continue;
            }
            let color = if band % 2 == 0 {
                [72, 64, 58]
            } else {
                [109, 81, 52]
            };
            mesh.face(
                Face([p(i, false), p(i + 1, false), p(i + 1, true), p(i, true)]),
                paint(color, 6),
            );
            let a = p(i, true);
            let b = p(i + 1, true);
            mesh.face(
                Face([a.with_y(a.y - 6.), b.with_y(b.y - 6.), b, a]),
                paint([39, 38, 39], 6),
            );
        }
    }
    let volcano = center + Vec3::new(650., 0., -690.);
    cone(&mut mesh, volcano);
    rivers(&mut mesh, track, &spots);
    lakes(&mut mesh, center, &spots);
    falls(&mut mesh, center, volcano);
    mesh
}
fn cone(mesh: &mut Mesh, center: Vec3) {
    const N: usize = 80;
    let rings = [
        (260., 0.),
        (165., 58.),
        (90., 145.),
        (42., 201.),
        (26., 187.),
    ];
    for b in 0..rings.len() - 1 {
        for k in 0..N {
            let p = |i: usize, ring: usize| {
                let t = i as f32 / N as f32 * TAU;
                let (r, h) = rings[ring];
                center + Vec3::new(t.sin() * r, h + (t * 9.).sin() * 3., t.cos() * r)
            };
            mesh.face(
                Face([p(k, b), p(k + 1, b), p(k + 1, b + 1), p(k, b + 1)]),
                paint(
                    if b % 2 == 0 {
                        [64, 58, 55]
                    } else {
                        [88, 66, 48]
                    },
                    6,
                ),
            );
        }
    }
    let hot = Paint {
        rgb: [255, 81, 12],
        material: 9,
        glow: 1.1,
    };
    for k in 0..N {
        let p = |i: usize| {
            let t = i as f32 / N as f32 * TAU;
            center + Vec3::new(t.sin() * 26., 186., t.cos() * 26.)
        };
        mesh.face(
            Face([
                center + Vec3::Y * 186.,
                p(k),
                p(k + 1),
                center + Vec3::Y * 186.,
            ]),
            hot,
        );
    }
}
/// 溶岩の川が流れる側と、ふくらみ(0〜1)。左右が入れ替わりながら、いつもどちらかが見える。
/// トリケラトプスが歩く側には流さない。
pub(super) fn river(track_length: f64, s: f64, side: f64) -> f32 {
    const PERIOD: f64 = 150.;
    const RUN: f64 = 120.;
    let herd = track_length * 0.41;
    if side > 0. && (herd - 25.0..herd + 60.).contains(&s) {
        return 0.;
    }
    let start = if side > 0. { 0. } else { PERIOD / 2. };
    let along = (s - start).rem_euclid(PERIOD);
    let ends = along.min(RUN - along) / 16.;
    ends.clamp(0., 1.) as f32
}
/// 端は冷えた殻、まん中は熱い。`glow` を頂点ごとに変えて、シェーダーが割れ目の多さを決める。
fn magma(mesh: &mut Mesh, corners: [Vec3; 4], glow: [f32; 4]) {
    let first = mesh.vertices.len();
    let hot = Paint {
        rgb: [255, 97, 14],
        material: 9,
        glow: 1.,
    };
    mesh.face(Face(corners), hot);
    for (v, glow) in mesh.vertices[first..].iter_mut().zip(glow) {
        v.attr[2] = glow;
    }
}
/// 溶岩の流れの芯。照り返しと火の粉が、同じ場所を使う。
pub(crate) fn cores(track: &Track) -> Vec<Vec3> {
    rivers(&mut Mesh::default(), track, &spots(track, Era::Ancient))
}
/// 溶岩に近い路面と岩へ、照り返しの強さ(0〜1)を入れる。
pub(in crate::scene) fn warm(mesh: &mut Mesh, cores: &[Vec3]) {
    for v in mesh.vertices.iter_mut().filter(|v| v.rgba[3] == 6) {
        let at = Vec3::from_array(v.pos);
        let near = cores
            .iter()
            .map(|c| c.distance_squared(at))
            .fold(f32::MAX, f32::min)
            .sqrt();
        let glow = (-(near - 4.).max(0.) / 3.).exp();
        v.attr[2] = if glow < 0.02 { 0. } else { glow };
    }
}
const CRUST: f32 = 0.12;
/// 道がこれより高い所には、土手を築かない。
const HIGH: f32 = 7.;
/// 土手の外側の裾が、どこまで広がるか。
fn skirt(top: f32) -> f32 {
    (top - GROUND) * 0.8 + 0.6
}
fn rivers(mesh: &mut Mesh, track: &Track, spots: &[Spot]) -> Vec<Vec3> {
    let n = spots.len();
    let mut cores = Vec::new();
    for side in [1f32, -1.] {
        // 内側の岸、流れの芯、外側の岸。
        let cut = |i: usize| -> Option<[Vec3; 3]> {
            let p = &spots[i % n];
            let along = spots[(i + 1) % n].at - spots[(i + n - 1) % n].at;
            let forward = along.with_y(0.).normalize_or_zero();
            let left = Vec3::new(forward.z, 0., -forward.x);
            let s = track.length() * (i % n) as f64 / n as f64;
            let swell = river(track.length(), s, f64::from(side));
            if swell <= 0. {
                return None;
            }
            let t = s as f32;
            // 高架の区間は、見下ろせる所まで離した地面に、広く流す。
            let rise = p.at.y - GROUND;
            let high = rise > HIGH;
            let near = if high { (rise * 1.6).min(18.) } else { 0. }
                + p.reach
                + 1.5
                + (t * 0.21).sin() * 0.4
                + (t * 0.093 + side).cos() * 0.4;
            let wide = if high { 1.6 } else { 1. }
                * swell
                * (9. + (t * 0.071 + side * 2.).sin() * 2.2 + (t * 0.33).sin() * 0.7);
            // 道より低いと、路面に隠れて見えない。道の肩の高さに土手を築いて流す。
            let bank = if high { GROUND } else { p.at.y - 0.12 }.max(GROUND + 0.12);
            // ほかの枝の道と、曲がりの内側で近づく道には、土手の裾までかからない。狭い所では細くする。
            [1., 0.7, 0.45, 0.25].into_iter().find_map(|part| {
                let wide = wide * part;
                // 外側を高くして、面を道へ向ける。平らだと、低い目線からは線にしか見えない。
                let row = [0., 0.5, 1.].map(|k| {
                    let d = near + wide * k;
                    (p.at + left * side * d).with_y(bank + wide * k * 0.16)
                });
                let foot = row[2] + left * side * skirt(row[2].y);
                let clear = row.iter().chain([&foot]).all(|q| {
                    spots
                        .iter()
                        .all(|r| (r.at - *q).with_y(0.).length() > r.reach + 0.8)
                });
                clear.then_some(row)
            })
        };
        for i in 0..n {
            let (Some(a), Some(b)) = (cut(i), cut(i + 1)) else {
                continue;
            };
            // 土手の上と地面の川は、つながない。
            if (spots[i].at.y - GROUND > HIGH) != (spots[(i + 1) % n].at.y - GROUND > HIGH) {
                continue;
            }
            cores.push(a[1]);
            shore(mesh, [&a, &b], [i, (i + 1) % n], side);
            for k in 0..2 {
                let glow = if k == 0 { [CRUST, 1.] } else { [1., CRUST] };
                let mut quad = [a[k], b[k], b[k + 1], a[k + 1]];
                let mut heat = [glow[0], glow[0], glow[1], glow[1]];
                if (quad[1] - quad[0]).cross(quad[3] - quad[0]).y < 0. {
                    quad.reverse();
                    heat.reverse();
                }
                magma(mesh, quad, heat);
            }
            // 土手の両側。道の側は肩の下へ、外側は地面までゆるく下ろす。
            let foot = |row: &[Vec3; 3], outer: bool| {
                let away = (row[2] - row[0]).with_y(0.).normalize_or_zero();
                let top = if outer { row[2] } else { row[0] };
                let run = if outer { skirt(top.y) } else { -0.5 };
                [top, (top + away * run).with_y(GROUND - 0.1)]
            };
            for outer in [false, true] {
                let (p, q) = (foot(&a, outer), foot(&b, outer));
                let mut quad = [p[0], q[0], q[1], p[1]];
                if (quad[1] - quad[0]).cross(quad[3] - quad[0]).y < 0. {
                    quad.reverse();
                }
                let first = mesh.vertices.len();
                mesh.face(Face(quad), paint([58, 50, 47], 6));
                for (v, y) in mesh.vertices[first..].iter_mut().zip(quad.map(|q| q.y)) {
                    v.attr[2] = if y > GROUND { 0.75 } else { 0.2 };
                }
            }
        }
    }
    cores
}
/// 岸に積もった、冷えて割れた岩の縁。まっすぐな境目を隠す。
fn shore(mesh: &mut Mesh, rows: [&[Vec3; 3]; 2], ids: [usize; 2], side: f32) {
    for (outer, edge) in [(0usize, 0usize), (1, 2)] {
        let line = [0, 1].map(|k| {
            let (row, seed) = (
                rows[k],
                ids[k] * 6 + outer * 3 + usize::from(side > 0.) * 5000,
            );
            let into = row[1] - row[edge];
            let wide = into.with_y(0.).length();
            let into = into.normalize_or_zero();
            let dice = |j: usize| super::land::noise(seed + j);
            let tall = (0.10 + 0.42 * dice(0) * dice(1)) * (wide / 3.).min(1.);
            let run = wide * (0.10 + 0.30 * dice(2));
            [
                row[edge] - Vec3::Y * 0.06,
                row[edge] + into * run * 0.45 + Vec3::Y * tall,
                row[edge] + into * run - Vec3::Y * 0.05,
            ]
        });
        for k in 0..2 {
            let mut quad = [line[0][k], line[1][k], line[1][k + 1], line[0][k + 1]];
            if (quad[1] - quad[0]).cross(quad[3] - quad[0]).y < 0. {
                quad.reverse();
            }
            let first = mesh.vertices.len();
            mesh.face(Face(quad), paint([46, 40, 39], 6));
            // 溶岩を向いた面ほど、赤く照らされる。
            for v in &mut mesh.vertices[first..] {
                v.attr[2] = if k == 1 { 1. } else { 0.3 };
            }
        }
    }
}
/// コースから離れた窪地にたまった溶岩。
fn lakes(mesh: &mut Mesh, center: Vec3, spots: &[Spot]) {
    const N: usize = 28;
    let mut made: Vec<(Vec3, f32)> = Vec::new();
    for k in 0..220 {
        let (turn, far) = (k as f32 * 2.399, (k as f32 / 220.).sqrt() * 330.);
        let at = (center + Vec3::new(turn.sin() * far, 0., turn.cos() * far)).with_y(GROUND + 0.1);
        let room = spots
            .iter()
            .map(|p| (p.at - at).with_y(0.).length() - p.reach)
            .fold(f32::MAX, f32::min);
        // 近くの地面は平ら。38 m より離れると、地面が上がり始める。
        let radius = (room - 14.).min(38. - room * 0.3).min(22.);
        if radius < 7. || room > 60. || made.iter().any(|(q, r)| q.distance(at) < r + radius + 25.)
        {
            continue;
        }
        made.push((at, radius));
        let ring = |i: usize, part: f32| {
            let a = (i % N) as f32 / N as f32 * TAU;
            let r = radius * part * (1. + 0.16 * (a * 3. + k as f32).sin());
            at + Vec3::new(a.sin() * r, 0., a.cos() * r)
        };
        for i in 0..N {
            magma(
                mesh,
                [
                    ring(i, 0.62),
                    ring(i, 1.),
                    ring(i + 1, 1.),
                    ring(i + 1, 0.62),
                ],
                [0.9, CRUST, CRUST, 0.9],
            );
            magma(
                mesh,
                [at, ring(i, 0.62), ring(i + 1, 0.62), at],
                [0.7, 0.9, 0.9, 0.7],
            );
        }
        if made.len() == 10 {
            break;
        }
    }
}
/// 火口の壁を落ちる溶岩と、遠い火山の肌を下る流れ。
fn falls(mesh: &mut Mesh, center: Vec3, cone: Vec3) {
    // 折れ線に沿って、左右にうねりながら幅も変わる流れを敷く。上は細く、下で広がる。
    let mut stream = |path: &[Vec3], width: f32, toward: Vec3, seed: usize| {
        const CUTS: usize = 7;
        let steps = (path.len() - 1) * CUTS;
        let row = |k: usize| {
            let (i, part) = ((k / CUTS).min(path.len() - 2), k as f32 / CUTS as f32);
            let part = part - i as f32;
            let run = path[i + 1] - path[i];
            let side = run.cross(toward).normalize_or_zero();
            let down = k as f32 / steps as f32;
            let dice = |j: usize| super::land::noise(seed * 977 + k * 3 + j);
            let bend = (down * 11. + seed as f32).sin() * width * 0.8 * (down * 6.).min(1.)
                + (dice(0) - 0.5) * width * 0.5;
            let wide = width * (0.45 + 0.75 * down) * (0.7 + 0.6 * dice(1));
            let middle = path[i] + run * part + side * bend;
            [middle - side * wide, middle, middle + side * wide]
        };
        for k in 0..steps {
            let (a, b) = (row(k), row(k + 1));
            for (j, glow) in [(0, [CRUST * 2., 1.2]), (1, [1.2, CRUST * 2.])] {
                let mut quad = [a[j], b[j], b[j + 1], a[j + 1]];
                let mut heat = [glow[0], glow[0], glow[1], glow[1]];
                if (quad[1] - quad[0]).cross(quad[3] - quad[0]).dot(toward) < 0. {
                    quad.reverse();
                    heat.reverse();
                }
                magma(mesh, quad, heat);
            }
        }
    };
    // 壁の段(mesh の Layered scoria)の面に沿って下ろす。
    for (seed, t) in [0.35f32, 1.1, 1.9, 3.4, 4.3, 5.4].into_iter().enumerate() {
        let out = Vec3::new(t.sin(), 0., t.cos());
        let rough = (t * 7.).sin() * 8. + (t * 13.).cos() * 4.;
        let at = |step: usize| {
            let k = step as f32;
            let h = 18. + k * 16.5 + (t * 3.).sin() * 8.;
            center + out * (470. + k * 38. + rough) + Vec3::Y * (h + 2.5)
        };
        let slope = (Vec3::Y * 2. - out).normalize();
        let path = [
            at(4),
            at(3),
            at(2),
            at(1),
            at(0),
            center + out * 425. + Vec3::Y * 6.,
        ];
        stream(&path, 7., slope, seed);
    }
    let home = (center - cone).with_y(0.).normalize_or_zero();
    for (seed, (turn, width)) in [(-0.62f32, 4.), (-0.2, 8.), (0.16, 5.), (0.55, 6.)]
        .into_iter()
        .enumerate()
    {
        // 火口の縁から、少しずつ向きを変えて下る。
        let at = |(r, h, more): (f32, f32, f32)| {
            let down = glam::Quat::from_rotation_y(turn * more) * home;
            cone + down * (r + 4.) + Vec3::Y * (h + 3.)
        };
        let path = [
            (27., 203., 0.6),
            (44., 203., 0.6),
            (94., 147., 0.8),
            (169., 60., 1.),
            (262., 2., 1.1),
        ]
        .map(at);
        stream(&path, width, (home + Vec3::Y).normalize(), seed + 20);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caldera_is_bounded_and_contains_basalt_and_lava() {
        let t = Track::new(&rally::tuning::Tuning::load().unwrap()).unwrap();
        let m = mesh(&t);
        assert!(m.indices.len() / 3 < 20_000, "{}", m.indices.len() / 3);
        assert!(
            m.vertices
                .iter()
                .all(|v| v.pos.iter().all(|x| x.is_finite()))
        );
        assert!(m.vertices.iter().any(|v| v.rgba[3] == 9));
        assert!(m.vertices.iter().any(|v| v.pos[1] > 150.));
    }
    #[test]
    fn lava_is_beside_most_of_the_course_and_never_on_it() {
        let t = Track::new(&rally::tuning::Tuning::load().unwrap()).unwrap();
        let m = mesh(&t);
        let spots = spots(&t, Era::Ancient);
        let near: Vec<_> = m
            .vertices
            .iter()
            .filter(|v| v.rgba[3] == 9)
            .map(|v| Vec3::from_array(v.pos))
            .collect();
        for p in &near {
            assert!(
                spots
                    .iter()
                    .all(|s| (s.at - *p).with_y(0.).length() > s.reach + 0.5)
            );
        }
        // 道の端から 10 m 以内(高架では 24 m 以内)に溶岩がある地点。
        let beside: Vec<bool> = spots
            .iter()
            .map(|s| {
                let room = if s.at.y - GROUND > HIGH { 24. } else { 10. };
                near.iter()
                    .any(|p| (s.at - *p).with_y(0.).length() < s.reach + room)
            })
            .collect();
        let n = beside.len();
        let share = beside.iter().filter(|x| **x).count() as f32 / n as f32;
        // この先 60 m のどこかに溶岩がある地点。走っていて目に入るかどうかの目安。
        let reach = (60. / t.length() * n as f64) as usize;
        let ahead = (0..n)
            .filter(|i| (0..=reach).any(|k| beside[(i + k) % n]))
            .count() as f32
            / n as f32;
        println!(
            "lava beside {share:.3}, ahead {ahead:.3}, {} vertices",
            near.len()
        );
        assert!(share > 0.5, "{share}");
        assert!(ahead > 0.75, "{ahead}");
        for i in 0..200 {
            let s = t.length() * f64::from(i) / 200.;
            assert!(river(t.length(), s, 1.) <= 1. && river(t.length(), s, -1.) <= 1.);
        }
        assert_eq!(river(t.length(), t.length() * 0.41 + 5., 1.), 0.);
    }
    /// 地形と道だけを、追走カメラから簡単に塗って PPM に書く。購入素材は使わない。
    #[test]
    #[ignore = "requires PR88_PORTRAITS output folder"]
    fn terrain_views_without_any_model() {
        let out = std::path::PathBuf::from(std::env::var_os("PR88_PORTRAITS").unwrap());
        let track = Track::new(&rally::tuning::Tuning::load().unwrap()).unwrap();
        let mut world = mesh(&track);
        // 道の面。
        let road = Paint::matte([96, 90, 82]);
        for p in spots(&track, Era::Ancient).windows(2) {
            let q = |s: &Spot, k: f32| {
                crate::scene::vec3(track.place(s.s, f64::from(s.reach * k)).position)
            };
            world.face(
                Face([q(&p[0], 1.), q(&p[1], 1.), q(&p[1], -1.), q(&p[0], -1.)]),
                road,
            );
            world.face(
                Face([q(&p[0], -1.), q(&p[1], -1.), q(&p[1], 1.), q(&p[0], 1.)]),
                road,
            );
        }
        const W: usize = 800;
        const H: usize = 450;
        for shot in 0..6 {
            let s = track.length() * f64::from(shot) / 6. + 40.;
            let at = |s: f64| crate::scene::vec3(track.place(s, 0.).position);
            let eye = at(s - 6.) + Vec3::Y * 2.2;
            let cam = crate::view::Camera::new(eye, at(s + 4.) + Vec3::Y, Vec3::Y, 80., 16. / 9.);
            let mut depth = vec![f32::MAX; W * H];
            let mut image = vec![[150u8, 128, 108]; W * H];
            for t in world.indices.as_chunks::<3>().0 {
                let v = t.map(|i| world.vertices[i as usize]);
                let c = v.map(|v| cam.view * Vec3::from_array(v.pos).extend(1.));
                // 近い面で切る。
                let mut poly: Vec<(glam::Vec4, f32)> = Vec::new();
                for i in 0..3 {
                    let (a, b) = (
                        (c[i], v[i].attr[2]),
                        (c[(i + 1) % 3], v[(i + 1) % 3].attr[2]),
                    );
                    if a.0.w > 0.2 {
                        poly.push(a);
                    }
                    if (a.0.w > 0.2) != (b.0.w > 0.2) {
                        let k = (0.2 - a.0.w) / (b.0.w - a.0.w);
                        poly.push((a.0.lerp(b.0, k), a.1 + (b.1 - a.1) * k));
                    }
                }
                for k in 1..poly.len().saturating_sub(1) {
                    let tri = [poly[0], poly[k], poly[k + 1]];
                    let p = tri.map(|(q, _)| {
                        glam::Vec2::new(
                            (q.x / q.w * 0.5 + 0.5) * W as f32,
                            (0.5 - q.y / q.w * 0.5) * H as f32,
                        )
                    });
                    let area = (p[1] - p[0]).perp_dot(p[2] - p[0]);
                    if area.abs() < 1e-6 {
                        continue;
                    }
                    let low = p[0].min(p[1]).min(p[2]).max(glam::Vec2::ZERO);
                    let high = p[0].max(p[1]).max(p[2]);
                    for y in low.y as usize..(high.y.max(0.) as usize + 1).min(H) {
                        for x in low.x as usize..(high.x.max(0.) as usize + 1).min(W) {
                            let q = glam::Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                            let w0 = (p[1] - q).perp_dot(p[2] - q) / area;
                            let w1 = (p[2] - q).perp_dot(p[0] - q) / area;
                            let w2 = 1. - w0 - w1;
                            if w0 < 0. || w1 < 0. || w2 < 0. {
                                continue;
                            }
                            let inv = w0 / tri[0].0.w + w1 / tri[1].0.w + w2 / tri[2].0.w;
                            let d = 1. / inv;
                            if d >= depth[y * W + x] {
                                continue;
                            }
                            depth[y * W + x] = d;
                            let glow = (w0 * tri[0].1 / tri[0].0.w
                                + w1 * tri[1].1 / tri[1].0.w
                                + w2 * tri[2].1 / tri[2].0.w)
                                * d;
                            let base = if v[0].rgba[3] == 9 {
                                [255. * (0.3 + glow * 0.7).min(1.), 130. * glow.min(1.2), 20.]
                            } else {
                                let n = v[0].normal.map(|x| f32::from(x) / 127.);
                                let lit = 0.45 + 0.4 * n[1].max(0.) + 0.15 * n[0];
                                [v[0].rgba[0], v[0].rgba[1], v[0].rgba[2]]
                                    .map(|c| f32::from(c) * lit)
                            };
                            let fog = 1. - (-(d - 18.).max(0.) * 0.0017).exp();
                            let mist = [150., 128., 108.];
                            image[y * W + x] = std::array::from_fn(|k| {
                                (base[k] * (1. - fog) + mist[k] * fog).clamp(0., 255.) as u8
                            });
                        }
                    }
                }
            }
            let mut ppm = format!("P6 {W} {H} 255\n").into_bytes();
            ppm.extend(image.as_flattened());
            std::fs::write(out.join(format!("terrain-{shot}.ppm")), ppm).unwrap();
        }
    }
}
