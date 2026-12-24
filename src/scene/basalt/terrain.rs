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
    cone(&mut mesh, center + Vec3::new(650., 0., -690.));
    fissures(&mut mesh, &spots);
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
fn fissures(mesh: &mut Mesh, spots: &[Spot]) {
    for (i, p) in spots.iter().enumerate().step_by(17) {
        let next = &spots[(i + 6) % spots.len()];
        let f = (next.at - p.at).with_y(0.).normalize_or_zero();
        let side = Vec3::new(f.z, 0., -f.x);
        let bank = if i % 2 == 0 { 1. } else { -1. };
        let start = p.at + side * bank * (p.reach + 12.);
        // A fissure must also clear all the other course branches.
        if spots
            .iter()
            .any(|s| (s.at - start).with_y(0.).length() < s.reach + 9.)
        {
            continue;
        }
        let lava = Paint {
            rgb: [255, 97, 14],
            material: 9,
            glow: 0.85,
        };
        let mut a = start.with_y(GROUND + 0.04);
        for k in 0..5 {
            let b = a + f * 5. + side * bank * (if k % 2 == 0 { 2.5 } else { -1.5 });
            let w = side * 0.32;
            mesh.face(Face([a - w, b - w, b + w, a + w]), lava);
            a = b;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caldera_is_bounded_and_contains_basalt_and_lava() {
        let t = Track::new(&rally::tuning::Tuning::load().unwrap()).unwrap();
        let m = mesh(&t);
        assert!(m.indices.len() / 3 < 10_000);
        assert!(
            m.vertices
                .iter()
                .all(|v| v.pos.iter().all(|x| x.is_finite()))
        );
        assert!(m.vertices.iter().any(|v| v.rgba[3] == 9));
        assert!(m.vertices.iter().any(|v| v.pos[1] > 150.));
    }
}
