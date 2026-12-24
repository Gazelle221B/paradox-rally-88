//! 道の外の、仮の景色。地面、箱の町(古代は岩)、遠くの稜線。1周ぶんを1回で描く。
use super::{
    Face, Mesh, Paint,
    look::{Look, look},
    props::{Spot, spots},
    road::GROUND,
};
use glam::{Mat4, Vec2, Vec3};
use rally::track::{Era, Surface, Track};
use std::f32::consts::TAU;

/// 地面の市松の、1ますと、並べる範囲の半分(m)。その外は、1色。
const TILE: f32 = 40.;
const TILES: i32 = 16;
const REACH: f32 = 2500.;
/// 箱と岩を置く、ますの大きさ(m)と、道の端から空ける距離。
const LOT: f32 = 34.;
const MARGIN: f32 = 14.;

/// 0〜1 の、決まった乱れ。見た目だけに使う。
pub(super) fn noise(i: usize) -> f32 {
    let mut x = (i as u32).wrapping_mul(0x9e37_79b9) ^ 0x88;
    x = (x ^ (x >> 15)).wrapping_mul(0x85eb_ca6b);
    x = (x ^ (x >> 13)).wrapping_mul(0xc2b2_ae35);
    (x >> 16) as f32 / 65535.
}

/// 道の縁から、路外の端までの幅。
pub(super) fn verge(track: &Track, era: Era, s: f64) -> f64 {
    let cut = track.cross_section(era, s);
    let widths = cut
        .strips
        .iter()
        .filter(|strip| strip.surface == Surface::Verge)
        .flat_map(|strip| &strip.points)
        .map(|p| p.n.abs() - cut.half_width);
    widths.fold(0., f64::max)
}

pub(super) fn mesh(track: &Track, era: Era) -> Mesh {
    match era {
        Era::Ancient => return super::basalt::mesh(track),
        Era::Modern => return super::touge::land(track),
        Era::NearFuture => return super::skyway::land(track),
        Era::FarFuture => return super::orbit::land(track),
        _ => {}
    }
    let look = look(era);
    let spots = spots(track, era);
    let low = spots.iter().fold(Vec3::MAX, |a, s| a.min(s.at));
    let high = spots.iter().fold(Vec3::MIN, |a, s| a.max(s.at));
    let center = ((low + high) / 2.).with_y(GROUND);
    let mut mesh = Mesh::default();
    ground(&mut mesh, center, look);
    blocks(&mut mesh, &spots, (low, high), era, look);
    for (i, (radius, tall)) in [(680., 75.), (1080., 210.)].into_iter().enumerate() {
        ridge(
            &mut mesh,
            center,
            radius,
            tall,
            i,
            Paint {
                material: 11,
                ..look.ridge[i]
            },
        );
    }
    mesh
}

fn ground(mesh: &mut Mesh, center: Vec3, look: &Look) {
    let mut flat = |x: [f32; 2], z: [f32; 2], paint| {
        let p = |x: f32, z: f32| center + Vec3::new(x, 0., z);
        let corners = [p(x[0], z[1]), p(x[1], z[1]), p(x[1], z[0]), p(x[0], z[0])];
        mesh.face(Face(corners), paint);
    };
    for i in -TILES..TILES {
        for j in -TILES..TILES {
            let span = |k: i32| [k as f32 * TILE, (k + 1) as f32 * TILE];
            flat(
                span(i),
                span(j),
                look.ground[(i + j).rem_euclid(2) as usize],
            );
        }
    }
    let inner = TILES as f32 * TILE;
    for (x, z) in [
        ([-REACH, REACH], [-REACH, -inner]),
        ([-REACH, REACH], [inner, REACH]),
        ([-REACH, -inner], [-inner, inner]),
        ([inner, REACH], [-inner, inner]),
    ] {
        flat(x, z, look.ground[0]);
    }
}

fn blocks(mesh: &mut Mesh, spots: &[Spot], (low, high): (Vec3, Vec3), era: Era, look: &Look) {
    let border = 150.;
    let across = |a: f32, b: f32| ((b - a + 2. * border) / LOT) as usize;
    let (columns, rows) = (across(low.x, high.x), across(low.z, high.z));
    for i in 0..columns * rows {
        let dice = |k: usize| noise(i * 8 + k);
        if dice(0) > 0.6 {
            continue;
        }
        let x = low.x - border + ((i % columns) as f32 + dice(1)) * LOT;
        let z = low.z - border + ((i / columns) as f32 + dice(2)) * LOT;
        let at = Vec3::new(x, GROUND - 0.1, z);
        let (size, tall, top, turn) = if era == Era::Ancient {
            let size = Vec2::new(2. + 5. * dice(3), 2. + 4. * dice(4));
            (size, 1.5 + 8. * dice(5) * dice(6), 0.55, dice(7) * TAU)
        } else {
            let size = Vec2::new(4. + 5. * dice(3), 4. + 5. * dice(4));
            (size, 5. + 20. * dice(5) * dice(6), 1., 0.)
        };
        let nearest = spots
            .iter()
            .map(|s| (s.at - at).with_y(0.).length() - s.reach)
            .fold(f32::MAX, f32::min);
        if nearest < size.length() + MARGIN {
            continue;
        }
        let pose = Mat4::from_translation(at) * Mat4::from_rotation_y(turn);
        mesh.taper(&pose, size, size * top, tall, 0., look.block[i % 3]);
    }
}

/// コースを囲む山並み。`layer` ごとに、形を変える。
fn ridge(mesh: &mut Mesh, center: Vec3, radius: f32, tall: f32, layer: usize, paint: Paint) {
    const STEPS: usize = 72;
    let point = |k: usize, out: f32, up: f32| {
        let turn = (k % STEPS) as f32 / STEPS as f32 * TAU;
        center + Vec3::new(turn.sin() * out, up, -turn.cos() * out)
    };
    let crest = |k: usize| {
        let k = k % STEPS;
        let turn = k as f32 / STEPS as f32 * TAU;
        let wave = (turn * 3. + layer as f32).sin() * 0.25 + (turn * 7.).cos() * 0.15;
        tall * (0.45 + wave + 0.4 * noise(k + layer * 500)).max(0.12)
    };
    for k in 0..STEPS {
        let foot = [k, k + 1].map(|k| point(k, radius - tall * 1.3, 0.));
        let waist = [k, k + 1].map(|k| {
            let jut = tall * (0.35 + 0.5 * noise(k % STEPS + 900));
            point(k, radius - jut, crest(k) * 0.55)
        });
        let top = [k, k + 1].map(|k| point(k, radius, crest(k)));
        mesh.face(Face([foot[0], foot[1], waist[1], waist[0]]), paint);
        mesh.face(Face([waist[0], waist[1], top[1], top[0]]), paint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rally::tuning::Tuning;

    #[test]
    fn 景色の面は_コースの側か上を向く() {
        let track = Track::new(&Tuning::load().unwrap()).unwrap();
        for era in super::super::road::ERAS {
            let mut mesh = Mesh::default();
            ground(&mut mesh, Vec3::ZERO, look(era));
            ridge(&mut mesh, Vec3::ZERO, 680., 75., 0, look(era).ridge[0]);
            assert!(mesh.vertices.iter().all(|v| v.normal[1] > 0));
            // 縦の縁の向きを取り違えると、路外が 0 になる。
            assert_eq!(verge(&track, era, 50.) > 1., era == Era::Ancient);
        }
    }
}
