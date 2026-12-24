//! 超未来。宇宙に浮かぶ光ファイバーの道と、軌道エレベーター。形はすべて計算で作る。
use super::{BEACON, FIBER, Face, HULL, Mesh, PRISM, Paint, props::spots, vec3};
use glam::{Mat4, Vec2, Vec3};
use rally::track::{CrossSection, Era, Track};
use std::f32::consts::TAU;

const ERA: Era = Era::FarFuture;
/// 縁の虹の帯の幅(m)。
const RIM: f64 = 0.34;

const fn paint(rgb: [u8; 3], material: u8, glow: f32) -> Paint {
    Paint {
        rgb,
        material,
        glow,
    }
}
const HULL_PAINT: Paint = paint([150, 158, 178], HULL, 0.);

/// 色は、画像を使わない簡易描画のため。
const RIM_PAINT: (u8, [u8; 3]) = (PRISM, [190, 170, 255]);
const ROAD_PAINT: (u8, [u8; 3]) = (FIBER, [34, 42, 92]);

/// 路面。横の位置と、道に沿った長さ(m)を画像座標に入れる。
pub(super) fn surface(
    mesh: &mut Mesh,
    (a, b): (&CrossSection, &CrossSection),
    across: impl Fn([f64; 2]) -> [Vec3; 2],
) {
    let half = [a.half_width, b.half_width];
    let mut band = |left: [f64; 2], right: [f64; 2], (material, rgb): (u8, [u8; 3])| {
        let (l, r) = (across(left), across(right));
        let first = mesh.vertices.len();
        mesh.face(Face([l[0], r[0], r[1], l[1]]), paint(rgb, material, 0.));
        for (v, (n, s)) in mesh.vertices[first..].iter_mut().zip([
            (left[0], a.s),
            (right[0], a.s),
            (right[1], b.s),
            (left[1], b.s),
        ]) {
            v.attr = [n as f32, s as f32, 0.];
        }
    };
    let inner = half.map(|h| h - RIM);
    band(half, inner, RIM_PAINT);
    const LANES: usize = 6;
    let at = |k: usize| inner.map(|h| h * (1. - 2. * k as f64 / LANES as f64));
    for k in 0..LANES {
        band(at(k), at(k + 1), ROAD_PAINT);
    }
    band(inner.map(|h| -h), half.map(|h| -h), RIM_PAINT);
}

/// 道の縁を走る光の管と、道をくぐらせる光の輪。
pub(super) fn trim(
    track: &Track,
    mut mesh: impl FnMut(f64, &dyn Fn(&mut Mesh)),
    clear: impl Fn(f64, Vec3, f32, f32) -> bool,
) {
    let steps = (track.length() / 9.) as usize;
    let at = |i: usize| track.length() * i as f64 / steps as f64;
    for i in 0..steps {
        for side in [-1., 1.] {
            let p = |i: usize| {
                let s = track.wrap(at(i));
                let place = track.place(s, side * (track.road(ERA, s).half_width + 0.16));
                vec3(place.position) - vec3(place.up) * 0.22
            };
            let (a, b) = (p(i), p(i + 1));
            mesh(at(i), &|m| {
                m.beam(a, b, Vec2::splat(0.12), paint([118, 92, 255], BEACON, 1.5));
            });
        }
    }
    let hoops = (track.length() / 88.) as usize;
    for i in 0..hoops {
        let s = (i as f64 + 0.5) * track.length() / hoops as f64;
        let place = track.place(s, 0.);
        let (at, up) = (vec3(place.position), vec3(place.up));
        let radius = track.road(ERA, s).half_width as f32 + 5.;
        if !clear(s, at, at.y - radius, at.y + radius + 3.) {
            continue;
        }
        let left = vec3(place.left);
        let color = hue(i as f32 / hoops as f32);
        const SIDES: usize = 28;
        let p = |k: usize| {
            let t = (k as f32 + 0.5) / SIDES as f32 * TAU;
            at + up * (2. + radius * t.cos()) + left * radius * t.sin()
        };
        mesh(s, &|m| {
            for k in (0..SIDES).filter(|k| k % 7 != 3) {
                m.beam(p(k), p(k + 1), Vec2::splat(0.11), paint(color, BEACON, 1.9));
            }
        });
    }
}

/// 明るさのそろった虹の色。
fn hue(t: f32) -> [u8; 3] {
    [0., 0.33, 0.67].map(|shift| {
        let wave = 0.5 + 0.5 * ((t + shift) * TAU).cos();
        (70. + 185. * wave) as u8
    })
}

/// 筒の一節。画像座標は、周と高さ(m)。
fn tube(mesh: &mut Mesh, at: Vec3, radius: [f32; 2], low: f32, high: f32, paint: Paint) {
    const SIDES: usize = 18;
    let p = |k: usize, r: f32, y: f32| {
        let t = k as f32 / SIDES as f32 * TAU;
        at.with_y(y) + Vec3::new(t.sin() * r, 0., t.cos() * r)
    };
    for k in 0..SIDES {
        let arc = |k: usize| k as f32 / SIDES as f32 * TAU * radius[0];
        let face = Face([
            p(k, radius[0], low),
            p(k + 1, radius[0], low),
            p(k + 1, radius[1], high),
            p(k, radius[1], high),
        ]);
        mesh.panel(face, paint, [[arc(k), low], [arc(k + 1), high]]);
    }
}

pub(super) fn land(track: &Track) -> Mesh {
    let spots = spots(track, ERA);
    let low = spots.iter().fold(Vec3::MAX, |a, s| a.min(s.at));
    let high = spots.iter().fold(Vec3::MIN, |a, s| a.max(s.at));
    let room = |p: Vec3| {
        let gap = spots
            .iter()
            .map(|s| (s.at - p).with_y(0.).length() - s.reach);
        gap.fold(f32::MAX, f32::min)
    };
    // 道に囲まれた中で、いちばん広い所に塔を立てる。どの区間からも見える。
    let mut best = (0., Vec3::ZERO);
    for i in 0..40 {
        for j in 0..40 {
            let t = Vec3::new(i as f32 + 0.5, 0., j as f32 + 0.5) / 40.;
            let p = low + (high - low) * t;
            let inside = room(p);
            // 外側の空き地を選ばないように、四方に道があることを見る。
            let around = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z]
                .into_iter()
                .all(|way| {
                    spots
                        .iter()
                        .any(|s| (s.at - p).with_y(0.).normalize_or_zero().dot(way) > 0.8)
                });
            if around && inside > best.0 {
                best = (inside, p);
            }
        }
    }
    let (gap, at) = best;
    let mut mesh = Mesh::default();
    let radius = (gap * 0.2).clamp(3., 24.);
    const NODE: f32 = 76.;
    for k in -18..18 {
        let y = k as f32 * NODE;
        tube(&mut mesh, at, [radius * 0.72; 2], y, y + NODE, HULL_PAINT);
        let collar = radius * 1.05;
        tube(
            &mut mesh,
            at,
            [radius * 0.72, collar],
            y - 5.,
            y - 3.,
            HULL_PAINT,
        );
        tube(&mut mesh, at, [collar; 2], y - 3., y + 3., HULL_PAINT);
        tube(
            &mut mesh,
            at,
            [collar, radius * 0.72],
            y + 3.,
            y + 5.,
            HULL_PAINT,
        );
        let glow = paint(
            if k % 2 == 0 {
                [90, 190, 255]
            } else {
                [160, 110, 255]
            },
            BEACON,
            2.2,
        );
        tube(&mut mesh, at, [collar + 0.12; 2], y - 0.5, y + 0.5, glow);
    }
    for k in 0..4 {
        let t = k as f32 / 4. * TAU + 0.4;
        let foot = at + Vec3::new(t.sin(), 0., t.cos()) * (radius * 0.8);
        let line = |y: f32| foot.with_y(y);
        mesh.beam(
            line(-1300.),
            line(1300.),
            Vec2::splat(0.2),
            paint([120, 220, 255], BEACON, 1.4),
        );
    }
    // 塔を回る巨大な環。遠いので、粗い形で足りる。
    let tilt = Mat4::from_translation(at.with_y(300.))
        * Mat4::from_rotation_x(0.2)
        * Mat4::from_rotation_z(-0.14);
    const STEPS: usize = 180;
    let ring = |k: usize, r: f32, y: f32| {
        let t = (k % STEPS) as f32 / STEPS as f32 * TAU;
        tilt.transform_point3(Vec3::new(t.sin() * r, y, t.cos() * r))
    };
    let (r, w, h) = (900., 16., 34.);
    for k in 0..STEPS {
        let run = |k: usize| k as f32 / STEPS as f32 * TAU * r;
        let uv = [[run(k), 0.], [run(k + 1), h * 2.]];
        for (lo, hi) in [
            ((r - w, -h), (r - w, h)),
            ((r - w, h), (r + w, h)),
            ((r + w, h), (r + w, -h)),
            ((r + w, -h), (r - w, -h)),
        ] {
            let face = Face([
                ring(k + 1, lo.0, lo.1),
                ring(k, lo.0, lo.1),
                ring(k, hi.0, hi.1),
                ring(k + 1, hi.0, hi.1),
            ]);
            mesh.panel(face, HULL_PAINT, uv);
        }
        for y in [-h * 0.5, h * 0.5] {
            let face = Face([
                ring(k + 1, r - w - 0.5, y - 1.6),
                ring(k, r - w - 0.5, y - 1.6),
                ring(k, r - w - 0.5, y + 1.6),
                ring(k + 1, r - w - 0.5, y + 1.6),
            ]);
            mesh.face(face, paint([110, 190, 255], BEACON, 1.6));
        }
    }
    for k in 0..6 {
        let t = k as f32 / 6. * TAU;
        let way = Vec3::new(t.sin(), 0., t.cos());
        let (a, b) = (way * radius, way * (r - w));
        mesh.beam(
            tilt.transform_point3(a),
            tilt.transform_point3(b),
            Vec2::splat(2.2),
            HULL_PAINT,
        );
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_elevator_stands_inside_the_course_without_touching_it() {
        let track = Track::new(&rally::tuning::Tuning::load().unwrap()).unwrap();
        let mesh = land(&track);
        let triangles = mesh.indices.len() / 3;
        println!("orbit {triangles} triangles");
        assert!((2_000..20_000).contains(&triangles));
        let spots = spots(&track, ERA);
        let mut tower = 0;
        for v in &mesh.vertices {
            assert!(v.pos.iter().chain(&v.attr).all(|x| x.is_finite()));
            let p = Vec3::from(v.pos);
            // 環は、道よりずっと上を通る。
            if (-60. ..90.).contains(&p.y) {
                tower += 1;
                assert!(
                    spots
                        .iter()
                        .all(|s| (s.at - p).with_y(0.).length() > s.reach + 6.)
                );
            }
        }
        assert!(tower > 100);
    }
}
