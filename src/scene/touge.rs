//! 現代の群馬の峠。森の山並み、湖畔の直線、杉林。形はすべて計算で作る。
use super::{
    FOLIAGE, Face, Mesh, Paint, WATER,
    land::noise,
    props::{Spot, spots},
    road::GROUND,
};
use glam::{Vec2, Vec3};
use rally::track::{Era, Track};
use std::f32::consts::TAU;

const ERA: Era = Era::Modern;
const GRID: i32 = 40;
const STEP: f32 = 36.;
const LOT: f32 = 26.;
const MAX_TREES: usize = 460;

const fn foliage(rgb: [u8; 3]) -> Paint {
    Paint {
        rgb,
        material: FOLIAGE,
        glow: 0.,
    }
}
const fn water(rgb: [u8; 3]) -> Paint {
    Paint {
        rgb,
        material: WATER,
        glow: 0.,
    }
}

/// 湖の中心と半径。最終直線・出口直線の脇で、どの道からも離れた広い場所を選ぶ。
fn lake_site(track: &Track, spots: &[Spot]) -> (Vec2, f32) {
    let mut best = (0_f32, Vec2::ZERO);
    let len = track.length();
    let samples = (0..10)
        .map(|i| 15. + i as f64 * 18.)
        .chain((0..8).map(|i| len - 155. + i as f64 * 18.));
    for s in samples {
        for side in [-1., 1.] {
            for off in [55., 85., 115., 145.] {
                let p = track.place(s, side * off).position;
                let at = Vec2::new(p[0] as f32, p[2] as f32);
                let gap = spots
                    .iter()
                    .map(|sp| (Vec2::new(sp.at.x, sp.at.z) - at).length() - sp.reach)
                    .fold(f32::MAX, f32::min);
                if gap > best.0 {
                    best = (gap, at);
                }
            }
        }
    }
    let radius = (best.0 - 16.).clamp(28., 95.);
    (best.1, radius)
}

const LAKE_Y: f32 = GROUND - 0.12;

/// 山の湖の中心、半径、水面高さ。平面反射に使う。
pub(super) fn lake_plane(track: &Track) -> (Vec2, f32, f32) {
    let spots = spots(track, ERA);
    let (at, radius) = lake_site(track, &spots);
    (at, radius, LAKE_Y)
}

/// 外を向く4角錐・角柱の側面(上下のふた無し)を足す。
fn frustum(mesh: &mut Mesh, base: Vec3, low: f32, high: f32, tall: f32, paint: Paint) {
    let p = |k: usize, r: f32, y: f32| {
        let a = k as f32 * (TAU / 4.) + 0.4;
        base + Vec3::new(a.cos() * r, y, a.sin() * r)
    };
    for k in 0..4 {
        let face = Face([
            p(k, low, 0.),
            p(k + 1, low, 0.),
            p(k + 1, high, tall),
            p(k, high, tall),
        ]);
        mesh.face(face, paint);
    }
}

fn cedar(mesh: &mut Mesh, at: Vec3, scale: f32, shade: f32) {
    let trunk_h = 2.6 * scale;
    frustum(
        mesh,
        at - Vec3::Y * 0.4,
        0.34 * scale,
        0.24 * scale,
        trunk_h + 0.4,
        foliage([84, 62, 46]),
    );
    let tone = |r: f32, g: f32, b: f32| {
        foliage([
            (r * shade).clamp(0., 255.) as u8,
            (g * shade).clamp(0., 255.) as u8,
            (b * shade).clamp(0., 255.) as u8,
        ])
    };
    frustum(
        mesh,
        at + Vec3::Y * (trunk_h * 0.8),
        3.1 * scale,
        1.1 * scale,
        4.6 * scale,
        tone(34., 68., 40.),
    );
    frustum(
        mesh,
        at + Vec3::Y * (trunk_h + 3.1 * scale),
        2.35 * scale,
        0.75 * scale,
        4.2 * scale,
        tone(42., 82., 46.),
    );
    frustum(
        mesh,
        at + Vec3::Y * (trunk_h + 6.0 * scale),
        1.55 * scale,
        0.12 * scale,
        3.9 * scale,
        tone(52., 96., 52.),
    );
}

fn ridge(mesh: &mut Mesh, center: Vec3, radius: f32, tall: f32, layer: usize, rgb: [u8; 3]) {
    const STEPS: usize = 72;
    let paint = foliage(rgb);
    let point = |k: usize, out: f32, up: f32| {
        let turn = (k % STEPS) as f32 / STEPS as f32 * TAU;
        center + Vec3::new(turn.sin() * out, up, -turn.cos() * out)
    };
    let crest = |k: usize| {
        let k = k % STEPS;
        let turn = k as f32 / STEPS as f32 * TAU;
        let wave = (turn * 3. + layer as f32).sin() * 0.28 + (turn * 7. + 1.1).cos() * 0.16;
        tall * (0.48 + wave + 0.36 * noise(k + layer * 500 + 20_000)).max(0.18)
    };
    for k in 0..STEPS {
        let foot = [k, k + 1].map(|k| point(k, radius - tall * 1.15, GROUND - 4.));
        let waist = [k, k + 1].map(|k| {
            let jut = tall * (0.35 + 0.45 * noise(k % STEPS + 900 + layer * 300));
            point(k, radius - jut, GROUND + crest(k) * 0.56)
        });
        let top = [k, k + 1].map(|k| point(k, radius, GROUND + crest(k)));
        mesh.face(Face([foot[0], foot[1], waist[1], waist[0]]), paint);
        mesh.face(Face([waist[0], waist[1], top[1], top[0]]), paint);
    }
}

pub(super) fn land(track: &Track) -> Mesh {
    let spots = spots(track, ERA);
    let low = spots.iter().fold(Vec3::MAX, |a, s| a.min(s.at));
    let high = spots.iter().fold(Vec3::MIN, |a, s| a.max(s.at));
    let center = ((low + high) * 0.5).with_y(GROUND);
    let (lake_at, lake_r) = lake_site(track, &spots);

    let height = |x: f32, z: f32| {
        let flat = Vec2::new(x, z);
        let dist = spots
            .iter()
            .map(|sp| (Vec2::new(sp.at.x, sp.at.z) - flat).length() - sp.reach)
            .fold(f32::MAX, f32::min);
        let radial = (flat - Vec2::new(center.x, center.z)).length();
        let wave = (x * 0.011 + z * 0.008).sin() * 0.55
            + (x * 0.023 - z * 0.017).cos() * 0.30
            + ((x - z) * 0.006).sin() * 0.25;
        let ramp = ((dist - 16.) / 85.).clamp(0., 1.);
        let hills = ramp * ramp * (18. + 48. * ((radial - 220.) / 320.).clamp(0., 1.));
        let mut h = GROUND + hills + ramp * wave * 14.;
        let to_lake = (flat - lake_at).length();
        if to_lake < lake_r * 1.35 {
            let t = ((to_lake - lake_r * 0.78) / (lake_r * 0.57)).clamp(0., 1.);
            let smooth = t * t * (3. - 2. * t);
            h = (GROUND - 1.9) * (1. - smooth) + h * smooth;
        }
        h
    };

    let mut mesh = Mesh::default();
    let point = |i: i32, j: i32| {
        let x = center.x + i as f32 * STEP;
        let z = center.z + j as f32 * STEP;
        Vec3::new(x, height(x, z), z)
    };
    for i in -GRID / 2..GRID / 2 {
        for j in -GRID / 2..GRID / 2 {
            let a = point(i, j);
            let b = point(i + 1, j);
            let c = point(i + 1, j + 1);
            let d = point(i, j + 1);
            let h_mid = (a.y + b.y + c.y + d.y) * 0.25;
            let tint = ((a.x * 0.009 + a.z * 0.011).sin() * 0.5 + 0.5) * 14.;
            let rgb = if h_mid < GROUND - 0.3 {
                [122, 118, 96]
            } else if h_mid > GROUND + 28. {
                [48 + tint as u8, 84 + tint as u8, 52]
            } else {
                [60 + tint as u8, 102 + tint as u8, 54]
            };
            mesh.face(Face([d, c, b, a]), foliage(rgb));
        }
    }

    // 湖畔の直線の脇に広がる山の湖。
    const RING: usize = 32;
    let water_y = LAKE_Y;
    let lake_paint = water([44, 112, 146]);
    for k in 0..RING {
        let edge = |idx: usize, r: f32| {
            let a = (idx % RING) as f32 / RING as f32 * TAU;
            let wobble = 1. + 0.08 * (a * 3.).sin() + 0.04 * (a * 5.).cos();
            Vec3::new(
                lake_at.x + a.cos() * r * wobble,
                water_y,
                lake_at.y + a.sin() * r * wobble,
            )
        };
        let inner = [edge(k, lake_r * 0.45), edge(k + 1, lake_r * 0.45)];
        let outer = [edge(k, lake_r * 1.06), edge(k + 1, lake_r * 1.06)];
        let mid = Vec3::new(lake_at.x, water_y, lake_at.y);
        mesh.face(Face([mid, mid, inner[1], inner[0]]), lake_paint);
        mesh.face(Face([inner[0], inner[1], outer[1], outer[0]]), lake_paint);
    }

    // 杉林。道と湖を避けて並べる。
    let border = 240.;
    let across = |a: f32, b: f32| ((b - a + 2. * border) / LOT) as usize;
    let (cols, rows) = (across(low.x, high.x), across(low.z, high.z));
    let mut planted = 0;
    for i in 0..cols * rows {
        if planted >= MAX_TREES {
            break;
        }
        let dice = |k: usize| noise(i * 13 + k + 70_000);
        if dice(0) > 0.56 {
            continue;
        }
        let x = low.x - border + ((i % cols) as f32 + 0.2 + 0.6 * dice(1)) * LOT;
        let z = low.z - border + ((i / cols) as f32 + 0.2 + 0.6 * dice(2)) * LOT;
        let flat = Vec2::new(x, z);
        if (flat - lake_at).length() < lake_r * 1.18 {
            continue;
        }
        let scale = 0.85 + 0.75 * dice(3);
        let canopy = 3.2 * scale;
        let clear = spots
            .iter()
            .all(|sp| (Vec2::new(sp.at.x, sp.at.z) - flat).length() > sp.reach + 4.8 + canopy);
        if !clear {
            continue;
        }
        let y = height(x, z);
        if y < GROUND - 0.25 {
            continue;
        }
        cedar(&mut mesh, Vec3::new(x, y, z), scale, 0.8 + 0.4 * dice(4));
        planted += 1;
    }

    ridge(&mut mesh, center, 720., 130., 0, [46, 86, 62]);
    ridge(&mut mesh, center, 1220., 290., 1, [62, 98, 118]);
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_pass_never_enters_the_road_and_stays_in_budget() {
        let track = Track::new(&rally::tuning::Tuning::load().unwrap()).unwrap();
        let mesh = land(&track);
        let triangles = mesh.indices.len() / 3;
        println!("touge {triangles} triangles");
        assert!((5_000..35_000).contains(&triangles), "{triangles}");
        let spots = spots(&track, ERA);
        for v in &mesh.vertices {
            assert!(v.pos.iter().chain(&v.attr).all(|x| x.is_finite()));
            assert_ne!(v.rgba[3], 11, "material 11 is discarded in pbr.wgsl");
            let p = Vec3::from(v.pos);
            assert!(
                spots.iter().all(|s| {
                    (s.at - p).with_y(0.).length() > s.reach + 0.8
                        || !(s.at.y - 0.4..s.at.y + 6.).contains(&p.y)
                }),
                "scenery entered road corridor at {p:?}"
            );
        }
    }
}
