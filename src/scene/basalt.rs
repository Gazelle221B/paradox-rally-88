//! Ancient roadside models. Placements never enter the simulated road.
mod terrain;
use super::{land, vec3};
use crate::view::Camera;
use glam::{Mat4, Vec3};
use rally::track::{Era, Track};
pub(crate) use terrain::cores;
pub(super) use terrain::{mesh, warm};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Prop {
    pub role: u32,
    pub lod: u32,
    pub pose: Mat4,
}
struct Site {
    role: u32,
    pose: Mat4,
    radius: f32,
    phase: f32,
}
pub(crate) struct Field {
    sites: Vec<Site>,
}
impl Field {
    pub fn new(track: &Track) -> Self {
        let spots = super::props::spots(track, Era::Ancient);
        let mut sites = Vec::with_capacity(256);
        let count = (track.length() / 18.) as usize;
        for i in 0..count {
            let s = (i as f64 + 0.35) * track.length() / count as f64;
            let half = track.road(Era::Ancient, s).half_width;
            for (side_id, side) in [-1., 1.].into_iter().enumerate() {
                let seed = i * 13 + side_id * 997;
                let role = if i % 7 == 0 { 3 } else { (i % 3) as u32 };
                let scale = 0.7 + land::noise(seed) * 0.9;
                let radius: f32 = if role == 3 { 3.8 } else { 3. };
                let margin =
                    half + land::verge(track, Era::Ancient, s) + 4.5 + f64::from(radius * scale);
                let frame = track.place(s, side * margin);
                let at = vec3(frame.position).with_y(super::road::GROUND);
                // Also clear any other branch of the course at a crossing.
                if spots.iter().any(|p| {
                    (p.at - at).with_y(0.).length() < p.reach + radius * scale + 2.
                        && (p.at.y - at.y).abs() < 8.
                }) {
                    continue;
                }
                let base = Mat4::from_translation(at);
                let turn = land::noise(seed + 1) * std::f32::consts::TAU;
                sites.push(Site {
                    role,
                    pose: base * Mat4::from_rotation_y(turn) * Mat4::from_scale(Vec3::splat(scale)),
                    radius: radius * scale,
                    phase: 0.,
                });
                // シダは、溶岩の川の側には生えない。
                if i % 3 == 0 && terrain::river(track.length(), s, side) <= 0. {
                    for j in 0..3 {
                        let pos = at + Vec3::new((j as f32 - 1.) * 1.1, 0., 2.1);
                        sites.push(Site {
                            role: 4,
                            pose: Mat4::from_translation(pos)
                                * Mat4::from_rotation_y(turn + j as f32)
                                * Mat4::from_scale(Vec3::splat(
                                    0.7 + 0.4 * land::noise(seed + j + 2),
                                )),
                            radius: 1.3,
                            phase: 0.,
                        });
                    }
                }
            }
        }
        // A herd remains outside the playable corridor. Only its gait changes.
        for k in 0..6 {
            let s = track.length() * 0.41 + k as f64 * 5.3;
            let n = track.road(Era::Ancient, s).half_width
                + land::verge(track, Era::Ancient, s)
                + 9.
                + (k % 2) as f64 * 3.;
            let place = track.place(s, n);
            let at = vec3(place.position).with_y(super::road::GROUND);
            if spots.iter().any(|p| {
                (p.at - at).with_y(0.).length() < p.reach + 4. && (p.at.y - at.y).abs() < 6.
            }) {
                continue;
            }
            let facing = vec3(place.forward).with_y(0.).normalize();
            let mut transform = Mat4::look_to_rh(at, facing, Vec3::Y).inverse();
            // Source heads face +Z, while the track frame faces -Z.
            transform *= Mat4::from_rotation_y(std::f32::consts::PI + 0.12 * k as f32);
            sites.push(Site {
                role: 5,
                pose: transform,
                radius: 2.6,
                phase: k as f32 * 0.23,
            });
        }
        Self { sites }
    }

    pub fn visible(&self, camera: &Camera, time: f32, light: bool, out: &mut Vec<Prop>) {
        out.clear();
        // Reserve at construction/first use. A caller retaining this Vec will allocate no more.
        if out.capacity() < self.sites.len() {
            out.reserve(self.sites.len());
        }
        let mut budget = if light { 40_000 } else { 140_000 };
        // The herd gets first choice of the budget, followed by geological landmarks.
        for animals in [true, false] {
            for site in &self.sites {
                if (site.role == 5) != animals {
                    continue;
                }
                let at = site.pose.w_axis.truncate();
                let distance = camera.eye.distance(at);
                if distance > if light { 130. } else { 240. }
                    || !camera.sees(at + Vec3::Y * site.radius * 0.5, site.radius)
                {
                    continue;
                }
                let lod = if light || distance > 100. {
                    2
                } else if distance > 48. {
                    1
                } else {
                    0
                };
                let cost = [4136, 2794, 1198, 5114, 1132, 19016][site.role as usize] >> lod;
                if cost > budget {
                    continue;
                }
                budget -= cost;
                let role = if site.role == 5 {
                    5 + ((time * 2. + site.phase).rem_euclid(2.) * 2.).floor() as u32
                } else {
                    site.role
                };
                out.push(Prop {
                    role,
                    lod,
                    pose: site.pose,
                });
            }
        }
        out.sort_unstable_by_key(|p| (p.role, p.lod));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn placement_is_finite_and_culling_reuses_storage_with_bounded_cost() {
        let track = Track::new(&rally::tuning::Tuning::load().unwrap()).unwrap();
        let field = Field::new(&track);
        assert!(field.sites.len() > 80);
        assert!(field.sites.iter().all(|s| s.pose.is_finite()));
        let roads = super::super::props::spots(&track, Era::Ancient);
        for site in &field.sites {
            let at = site.pose.w_axis.truncate();
            let safe = if site.role == 4 {
                1.3
            } else if site.role == 5 {
                2.6
            } else {
                site.radius
            };
            assert!(
                roads.iter().all(|r| {
                    (r.at - at).with_y(0.).length() >= r.reach + safe || (r.at.y - at.y).abs() >= 8.
                }),
                "role {} at {:?}",
                site.role,
                at
            );
        }
        let mut out = Vec::new();
        for i in 0..80 {
            let at = vec3(track.place(track.length() * i as f64 / 80., 0.).position);
            let camera = Camera::new(at + Vec3::new(0., 2., 5.), at, Vec3::Y, 82., 16. / 9.);
            for light in [false, true] {
                field.visible(&camera, i as f32 / 7., light, &mut out);
                let count: u32 = out
                    .iter()
                    .map(|p| {
                        let role = p.role.min(5) as usize;
                        [4136, 2794, 1198, 5114, 1132, 19016][role] >> p.lod
                    })
                    .sum();
                assert!(count <= if light { 40_000 } else { 140_000 });
                assert!(out.iter().all(|p| p.pose.is_finite()));
                assert!(
                    out.windows(2)
                        .all(|p| (p[0].role, p[0].lod) <= (p[1].role, p[1].lod))
                );
            }
        }
        let cap = out.capacity();
        let camera = Camera::new(Vec3::new(0., 100., 0.), Vec3::NEG_Z, Vec3::Y, 82., 1.);
        field.visible(&camera, 100., false, &mut out);
        assert_eq!(out.capacity(), cap);
    }
}
