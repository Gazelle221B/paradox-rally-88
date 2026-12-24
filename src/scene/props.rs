//! 道の周りの、仮の目印。柱、曲がり角の矢印、灯り、橋のアーチ、ゲート。
//! 全部、道のかたまりの形に入れてしまうので、描く回数は増えない。
use super::{
    Face, Mesh, Paint, land,
    look::Look,
    pose,
    road::{DECK, GROUND, WALL, chunk_at},
    vec3,
};
use glam::{Mat4, Vec2, Vec3};
use rally::track::{Edge, Era, Track};

/// 同じ物を並べる間隔(m)。
const PILLARS: f64 = 24.;
const LAMPS: f64 = 36.;
const STUDS: f64 = 12.;
/// アーチの、長さの半分と高さ(m)。
const ARCH: (f64, f32) = (32., 9.);

/// 道の1点。ほかの物が、道に重ならないかを見るために使う。
pub(super) struct Spot {
    pub s: f64,
    pub at: Vec3,
    /// 中心線から、道の端まで。
    pub reach: f32,
}
pub(super) fn spots(track: &Track, era: Era) -> Vec<Spot> {
    let count = (track.length() / 3.) as usize;
    let spot = |i: usize| {
        let s = track.length() * i as f64 / count as f64;
        Spot {
            s,
            at: vec3(track.place(s, 0.).position),
            reach: edge(track, era, s) as f32,
        }
    };
    (0..count).map(spot).collect()
}
/// 中心線から、壁の外側、または路外の端までの長さ。
fn edge(track: &Track, era: Era, s: f64) -> f64 {
    let road = track.road(era, s);
    let outside = match road.left {
        Edge::Verge => land::verge(track, era, s),
        Edge::Wall => WALL as f64,
        Edge::Void => 0.,
    };
    road.half_width + outside
}

struct Site<'a> {
    track: &'a Track,
    era: Era,
    look: &'a Look,
    spots: Vec<Spot>,
    meshes: &'a mut [Mesh],
}

pub(super) fn build(track: &Track, era: Era, look: &Look, meshes: &mut [Mesh]) {
    let spots = spots(track, era);
    let mut site = Site {
        track,
        era,
        look,
        spots,
        meshes,
    };
    if era == Era::FarFuture {
        // 宇宙に浮かぶ道。支える物は無く、縁の光と輪だけを添える。
        site.signs();
        let Site { spots, meshes, .. } = &mut site;
        let count = meshes.len();
        super::orbit::trim(
            track,
            |s, draw| draw(&mut meshes[chunk_at(track, s, count)]),
            |s, at, low, high| clear(track, spots, s, at, low, high),
        );
        site.gate();
        return;
    }
    let crossing = crossing(&site.spots);
    site.pillars();
    site.signs();
    if era == Era::Ancient {
        site.stones();
    } else {
        site.lamps();
        if let Some(s) = crossing {
            site.arch(s);
        }
    }
    site.gate();
}

/// 道に沿って測った、2つの点の近いほうの距離。
fn apart(track: &Track, a: f64, b: f64) -> f64 {
    let d = track.wrap(a - b);
    d.min(track.length() - d)
}
/// `s` の道に立てる、高さ `low`〜`high` の物が、ほかの所の道に触れないか。
pub(super) fn clear(track: &Track, spots: &[Spot], s: f64, at: Vec3, low: f32, high: f32) -> bool {
    spots.iter().all(|spot| {
        let gap = (spot.at - at).with_y(0.).length();
        apart(track, spot.s, s) < 40.
            || gap > spot.reach + 2.5
            || spot.at.y + 4.5 < low
            || spot.at.y - DECK - 0.5 > high
    })
}
/// 立体交差の、上の道の `s`。
fn crossing(spots: &[Spot]) -> Option<f64> {
    let mut nearest = (3., None);
    for over in spots {
        for under in spots {
            let gap = (over.at - under.at).with_y(0.).length();
            if gap < nearest.0 && over.at.y > under.at.y + 4. {
                nearest = (gap, Some(over.s));
            }
        }
    }
    nearest.1
}
/// 高架の灯りを立てる場所。道のり、左なら 1・右なら -1、足元。
pub(super) fn posts(track: &Track, era: Era, spots: &[Spot]) -> Vec<(f64, f64, Mat4)> {
    let crossing = crossing(spots);
    let post = |i: usize| {
        let s = (i as f64 + 0.5) * LAMPS;
        // 左右交互。傾いた道では、立てた柱が道の上へ倒れこまない、高い側。
        let bank = track.section(s).bank;
        let left = if bank == 0. { i % 2 == 0 } else { bank < 0. };
        let side = if left { 1. } else { -1. };
        let stand = pose(&track.place(s, side * (edge(track, era, s) - WALL as f64 / 2.)));
        let foot = stand.w_axis.truncate();
        let under_arch = crossing.is_some_and(|c| apart(track, s, c) < ARCH.0 + 4.);
        (!under_arch && clear(track, spots, s, foot, foot.y, foot.y + 7.))
            .then_some((s, side, stand))
    };
    (0..(track.length() / LAMPS) as usize)
        .filter_map(post)
        .collect()
}

impl Site<'_> {
    fn mesh(&mut self, s: f64) -> &mut Mesh {
        let i = chunk_at(self.track, s, self.meshes.len());
        &mut self.meshes[i]
    }
    fn frame(&self, s: f64, n: f64) -> Mat4 {
        pose(&self.track.place(s, n))
    }
    fn edge(&self, s: f64) -> f64 {
        edge(self.track, self.era, s)
    }
    fn clear(&self, s: f64, at: Vec3, low: f32, high: f32) -> bool {
        clear(self.track, &self.spots, s, at, low, high)
    }

    fn pillars(&mut self) {
        let paint = self.look.pillar;
        let ground = if self.era == Era::NearFuture {
            super::skyway::DEEP
        } else {
            GROUND
        };
        for i in 0..(self.track.length() / PILLARS) as usize {
            let s = i as f64 * PILLARS;
            let place = self.track.place(s, 0.);
            let at = vec3(place.position);
            let head = at.y - DECK;
            if head - ground < 3.5 || !self.clear(s, at, ground, head) {
                continue;
            }
            let ahead = vec3(place.forward).with_y(0.).normalize();
            let foot = Mat4::look_to_rh(at.with_y(ground - 0.2), ahead, Vec3::Y).inverse();
            // 台を受ける所は、道の傾きに合わせる。
            let cap = self.frame(s, 0.) * Mat4::from_translation(Vec3::NEG_Y * (DECK + 1.2));
            let wide = self.edge(s) as f32 * 0.7;
            let ancient = self.era == Era::Ancient;
            let mesh = self.mesh(s);
            let tall = head - 1.1 - ground;
            if ancient {
                // Massive weathered abutments replace engineered highway pillars.
                mesh.taper(
                    &foot,
                    Vec2::new(wide * 0.85, 3.5),
                    Vec2::new(wide * 0.6, 2.2),
                    tall + 1.2,
                    0.,
                    paint,
                );
                mesh.taper(
                    &cap,
                    Vec2::new(wide * 0.6, 2.2),
                    Vec2::new(wide, 1.5),
                    1.25,
                    0.,
                    paint,
                );
                continue;
            }
            let (low, high) = (Vec2::new(1.3, 0.95), Vec2::new(0.85, 0.65));
            mesh.taper(&foot, low, high, tall, 0., paint);
            mesh.taper(&cap, high * 1.05, Vec2::new(wide, 0.85), 1.25, 0., paint);
        }
    }

    /// 曲がり角の外側に、曲がる向きの矢印を並べる。
    fn signs(&mut self) {
        let track = self.track;
        for section in track.sections().iter().filter(|s| s.curvature != 0.) {
            let left = section.curvature > 0.;
            let spacing = if section.curvature.abs() > 1. / 60. {
                11.
            } else {
                17.
            };
            let count = (section.length / spacing).ceil();
            for i in 0..count as usize {
                let s = section.start + section.length * (i as f64 + 0.5) / count;
                // 壁の上。路外のある時代は、路外の端。
                // 壁の無い超未来では、縁の外に浮かべる。
                let afloat = self.era == Era::FarFuture;
                let out = self.edge(s) + if afloat { 0.9 } else { -WALL as f64 / 2. };
                let foot = self.frame(s, if left { -out } else { out });
                let at = foot.w_axis.truncate();
                if !self.clear(s, at, at.y, at.y + 3.4) {
                    continue;
                }
                // 25 m 手前の車から、正面に見える向き。
                let seen = vec3(track.place(s - 25., 0.).position) - at;
                let stand = Mat4::look_to_rh(at, -seen.with_y(0.).normalize(), Vec3::Y).inverse();
                let (post, board, arrow) = (self.look.gate, self.look.board, self.look.arrow);
                let ancient = self.era == Era::Ancient;
                let mesh = self.mesh(s);
                // 板は、支柱から道の外へ張り出す。道の上へは出さない。
                let outside = if left { 1.2 } else { -1.2 };
                let up = |x: f32, y: f32| stand * Mat4::from_translation(Vec3::new(x, y, 0.));
                if ancient {
                    mesh.taper(
                        &up(0., 0.),
                        Vec2::new(1.1, 0.6),
                        Vec2::new(0.8, 0.5),
                        2.3,
                        0.,
                        post,
                    );
                } else if !afloat {
                    mesh.cuboid(&up(0., 1.5), Vec3::new(0.07, 1.5, 0.07), post);
                }
                let half = Vec3::new(1.25, 0.8, 0.05);
                let face = mesh.cuboid(&up(outside, 2.35), half, board).back;
                chevrons(mesh, &face, left, arrow);
            }
        }
    }

    /// 高架の灯りと、壁の上の反射板。
    fn lamps(&mut self) {
        let (post, lamp) = (self.look.gate, self.look.lamp);
        // 近未来の壁は、端から端まで光るので、反射板は要らない。
        let studs = if self.look.rail.is_some() {
            0
        } else {
            (self.track.length() / STUDS) as usize
        };
        for i in 0..studs {
            let s = (i as f64 + 0.5) * STUDS;
            for side in [-1., 1.] {
                let at = self.frame(s, side * (self.edge(s) - WALL as f64 / 2.));
                let pose = at * Mat4::from_translation(Vec3::Y * 1.1);
                let paint = Paint::light([255, 120, 40], 0.9);
                self.mesh(s)
                    .cuboid(&pose, Vec3::new(0.06, 0.12, 0.16), paint);
            }
        }
        for (s, side, stand) in posts(self.track, self.era, &self.spots) {
            let foot = stand.w_axis.truncate();
            // 左に立つ灯り(`side` が正)は、右へ腕を出す。
            let top = foot + Vec3::Y * 6.6;
            let inward = stand.x_axis.truncate().with_y(0.).normalize() * side as f32;
            let tip = top + inward * 1.9 + Vec3::Y * 0.35;
            let mesh = self.mesh(s);
            mesh.beam(foot, top, Vec2::splat(0.08), post);
            mesh.beam(top, tip, Vec2::splat(0.06), post);
            let head = Mat4::from_translation(tip);
            mesh.cuboid(&head, Vec3::new(0.3, 0.07, 0.3), lamp);
        }
    }

    /// 路外の端(見えない壁)を示す、立て石。
    fn stones(&mut self) {
        for i in 0..(self.track.length() / STUDS) as usize {
            let s = (i as f64 + 0.5) * STUDS;
            for (k, side) in [-1., 1.].into_iter().enumerate() {
                let stand = self.frame(s, side * (self.edge(s) - 0.2));
                let paint = self.look.block[(i + k) % 3];
                let tall = 0.8 + 0.5 * land::noise(i * 2 + k);
                let pose = stand * Mat4::from_rotation_y(i as f32 * 1.3);
                let (low, high) = (Vec2::new(0.4, 0.3), Vec2::new(0.2, 0.14));
                self.mesh(s).taper(&pose, low, high, tall, 0.06, paint);
            }
        }
    }

    /// 上をまたぐ橋の、左右のアーチ。遠くからも、立体交差の場所が分かる。
    fn arch(&mut self, crossing: f64) {
        let paint = self.look.arch;
        const STEPS: usize = 12;
        let rib = |site: &Self, k: usize, side: f64| {
            let t = k as f64 / STEPS as f64 * 2. - 1.;
            let s = crossing + ARCH.0 * t;
            let foot = site.frame(s, side * (site.edge(s) + 0.3)).w_axis.truncate();
            let rise = ARCH.1 * (1. - t * t) as f32 - 0.5;
            (s, foot, foot + Vec3::Y * rise)
        };
        for k in 0..STEPS {
            for side in [-1., 1.] {
                let (s, foot, top) = rib(self, k, side);
                let next = rib(self, k + 1, side).2;
                let mesh = self.mesh(s);
                mesh.beam(top, next, Vec2::new(0.3, 0.4), paint);
                if k > 0 {
                    mesh.beam(foot - Vec3::Y * 0.5, top, Vec2::splat(0.09), paint);
                }
            }
            if (4..=8).contains(&k) {
                let (s, _, a) = rib(self, k, -1.);
                let b = rib(self, k, 1.).2;
                self.mesh(s).beam(a, b, Vec2::splat(0.18), paint);
            }
        }
    }

    /// 88 のゲート。手前(最終直線)と向こうの、どちらからも読める。
    fn gate(&mut self) {
        let frame = self.frame(0., 0.);
        let wide = self.edge(0.) as f32 + 1.;
        let look = self.look;
        let aloft = matches!(self.era, Era::NearFuture | Era::FarFuture);
        let mesh = self.mesh(0.);
        let at = |x: f32, y: f32| frame * Mat4::from_translation(Vec3::new(x, y, 0.));
        for side in [-1., 1.] {
            let foot = at(side * wide, GROUND - 0.2);
            let (low, high) = (Vec2::new(0.75, 0.9), Vec2::new(0.45, 0.6));
            mesh.taper(&foot, low, high, 10.4, 0., look.gate);
            for k in 0..4 {
                let band = at(side * wide, 1.6 + k as f32 * 1.5);
                let paint = look.kerb[k % 2];
                mesh.cuboid(&band, Vec3::new(0.72, 0.28, 0.86), paint);
            }
        }
        if aloft {
            // 地面が無いので、道の下で左右の柱をつなぐ。
            mesh.cuboid(&at(0., -1.5), Vec3::new(wide + 0.6, 0.35, 0.7), look.gate);
        }
        mesh.cuboid(&at(0., 7.), Vec3::new(wide + 0.5, 0.35, 0.5), look.gate);
        let bulbs = 14;
        for k in 0..bulbs {
            let x = wide * (2. * (k as f32 + 0.5) / bulbs as f32 - 1.);
            mesh.cuboid(&at(x, 6.55), Vec3::new(0.16, 0.1, 0.3), look.lamp);
        }
        let panel = mesh.cuboid(&at(0., 9.15), Vec3::new(3.7, 1.95, 0.35), look.gate_panel);
        for face in [panel.back, panel.front] {
            for v in [[0., 0.035], [0.965, 1.]] {
                mesh.face(face.patch([0., 1.], v, 0.03), look.number);
            }
            eighty_eight(
                mesh,
                &face.patch([0.14, 0.86], [0.11, 0.89], 0.04),
                look.number,
            );
        }
    }
}

/// 進む向きを示す、「く」の字を2つ。`left` は、見る人から見て左向き。
fn chevrons(mesh: &mut Mesh, board: &Face, left: bool, paint: Paint) {
    let (thick, slant) = (0.17, 0.2);
    for tip in [0.1, 0.52] {
        for (v0, v1, u0, u1) in [(0.5, 0.88, tip, tip + slant), (0.12, 0.5, tip + slant, tip)] {
            let corners = [(u0, v0), (u0 + thick, v0), (u1 + thick, v1), (u1, v1)];
            let lift = board.normal() * 0.04;
            let mut face = corners.map(|(u, v)| {
                let u = if left { u } else { 1. - u };
                board.at(u, v) + lift
            });
            if !left {
                face.reverse();
            }
            mesh.face(Face(face), paint);
        }
    }
}

/// 面いっぱいに「88」を描く。角を落とした輪を、縦に2つ重ねた形。
pub(super) fn eighty_eight(mesh: &mut Mesh, face: &Face, paint: Paint) {
    // 角を落とした四角の、8つの角。`cut` は、落とす長さ(横、縦)。
    let ring = |[x0, x1]: [f32; 2], [y0, y1]: [f32; 2], cut: (f32, f32)| {
        [
            (x0 + cut.0, y0),
            (x1 - cut.0, y0),
            (x1, y0 + cut.1),
            (x1, y1 - cut.1),
            (x1 - cut.0, y1),
            (x0 + cut.0, y1),
            (x0, y1 - cut.1),
            (x0, y0 + cut.1),
        ]
    };
    for left in [0., 0.54] {
        for (x, y) in [([0., 0.46], [0., 0.56]), ([0.025, 0.435], [0.44, 1.])] {
            let x = x.map(|x| x + left);
            let outer = ring(x, y, (0.1, 0.13));
            let hole = ([x[0] + 0.13, x[1] - 0.13], [y[0] + 0.15, y[1] - 0.15]);
            let inner = ring(hole.0, hole.1, (0.035, 0.05));
            for k in 0..8 {
                let next = (k + 1) % 8;
                let corners = [outer[k], outer[next], inner[next], inner[k]];
                mesh.face(Face(corners.map(|(u, v)| face.at(u, v))), paint);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 矢印は曲がる向きを指し_表を向く() {
        let board = Face([Vec3::ZERO, Vec3::X, Vec3::new(1., 1., 0.), Vec3::Y]);
        for left in [true, false] {
            let mut mesh = Mesh::default();
            chevrons(&mut mesh, &board, left, Paint::matte([0; 3]));
            assert!(mesh.vertices.iter().all(|v| v.normal[2] == 127));
            let mean = |middle: bool| {
                let near = |y: f32| ((y - 0.5).abs() < 0.01) == middle;
                let xs = mesh.vertices.iter().filter(|v| near(v.pos[1]));
                let xs: Vec<f32> = xs.map(|v| v.pos[0]).collect();
                xs.iter().sum::<f32>() / xs.len() as f32
            };
            // 高さの中央が、とがった先。
            assert_eq!(mean(true) < mean(false), left);
        }
    }

    #[test]
    fn 数字の面は表を向き_枠に収まる() {
        let face = Face([Vec3::ZERO, Vec3::X, Vec3::new(1., 1., 0.), Vec3::Y]);
        let mut mesh = Mesh::default();
        eighty_eight(&mut mesh, &face, Paint::matte([0; 3]));
        for v in &mesh.vertices {
            assert_eq!(v.normal[2], 127);
            assert!(v.pos[..2].iter().all(|x| (-1e-6..=1.000001).contains(x)));
        }
    }
}
