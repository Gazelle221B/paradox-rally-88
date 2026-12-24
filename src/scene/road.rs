//! コースの形。`rally::track` の断面をつないで、路面、縁、壁、道の台を作る。
//!
//! 道に沿って約 50 m ごとのかたまりに分け、毎フレーム、見えるかたまりだけを置く。
//! 立体交差は、特別に扱わない。上の道と下の道は別のかたまりで、前後は深度で決まる。
use super::{
    Face, Mesh, ModelId, Models, Paint, Stage, land,
    look::{Look, look},
    orbit, props, vec3,
};
use crate::view::{Camera, SHADE_REACH};
use glam::{Mat4, Vec3};
use rally::track::{CrossSection, Era, OutlinePoint, Strip, Surface, Track};

/// 形を作ってある時代。
pub use crate::start::ERAS;

/// かたまりの長さの目安(m)。
const CHUNK: f64 = 50.;
/// 地面の高さ(m)。コースのいちばん低い所は -1.5。
pub(super) const GROUND: f32 = -2.;
/// 地面からこの高さまでは、道の下を埋める。それより高い所は、柱で持ち上げた橋にする。
const FILLED: f32 = 3.4;
/// 橋の台の厚みと、壁の厚み(m)。
pub(super) const DECK: f32 = 0.9;
pub(super) const WALL: f32 = 0.3;
/// 路面に塗る帯の幅(m)。縁、縁と白線のすき間、白線と中央の破線。
const KERB: f64 = 0.5;
const GAP: f64 = 0.3;
const LINE: f64 = 0.16;
/// ゲートの市松の、横の数。
const CHECKS: usize = 12;

struct Chunk {
    model: ModelId,
    center: Vec3,
    radius: f32,
}
struct Built {
    era: Era,
    chunks: Vec<Chunk>,
    land: ModelId,
}
pub struct Course {
    built: Vec<Built>,
}
impl Course {
    /// [`ERAS`] の全部の形を作って、登録する。
    pub fn new(track: &Track, models: &mut Models) -> Self {
        let built = ERAS.map(|era| Built {
            era,
            chunks: chunks(track, era)
                .iter()
                .map(|mesh| {
                    let points = || mesh.vertices.iter().map(|v| Vec3::from(v.pos));
                    let low = points().fold(Vec3::MAX, Vec3::min);
                    let high = points().fold(Vec3::MIN, Vec3::max);
                    let center = (low + high) / 2.;
                    Chunk {
                        model: models.add(mesh, true),
                        center,
                        radius: points().map(|p| p.distance(center)).fold(0., f32::max),
                    }
                })
                .collect(),
            land: models.add(&land::mesh(track, era), false),
        });
        Self {
            built: built.into(),
        }
    }
    /// 見えるかたまりと、`focus` の近くに影を落とすかたまりを置く。
    pub fn place(&self, era: Era, camera: &Camera, focus: Vec3, stage: &mut Stage) {
        let Some(built) = self.built.iter().find(|b| b.era == era) else {
            return;
        };
        stage.kind = 4.;
        stage.place(built.land, Mat4::IDENTITY);
        stage.kind = 3.;
        for chunk in &built.chunks {
            // 影の絵は四角なので、角まで届く長さで見る。
            let shades = chunk.center.distance(focus) < chunk.radius + SHADE_REACH * 1.5;
            if shades || camera.sees(chunk.center, chunk.radius) {
                stage.place(chunk.model, Mat4::IDENTITY);
            }
        }
        stage.kind = 0.;
    }
}

/// `s` の物が入る、かたまりの番号。
pub(super) fn chunk_at(track: &Track, s: f64, count: usize) -> usize {
    ((track.wrap(s) / track.length() * count as f64) as usize).min(count - 1)
}

/// 1周ぶんの形。道の順。
fn chunks(track: &Track, era: Era) -> Vec<Mesh> {
    let look = look(era);
    let cuts = track.outline(era);
    let count = (track.length() / CHUNK).ceil() as usize;
    let mut meshes = vec![Mesh::default(); count];
    // 近未来と超未来には地面が無い。道は、どこも橋にする。
    let aloft = matches!(era, Era::NearFuture | Era::FarFuture);
    let filled: Vec<bool> = cuts
        .windows(2)
        .map(|w| !aloft && is_filled(&w[0], &w[1]))
        .collect();
    for (i, pair) in cuts.windows(2).enumerate() {
        let mesh = &mut meshes[chunk_at(track, pair[0].s, count)];
        surface(mesh, &pair[0], &pair[1], i, era, look);
        borders(mesh, &pair[0], &pair[1], i, filled[i], look);
        // 埋めた所と橋の境目に、下の口をふさぐ面を立てる。
        if i > 0 && filled[i] != filled[i - 1] {
            let [left, right] = ends(&pair[0]);
            let corner = |p: Vec3, filled| p.with_y(floor(p, filled));
            mesh.face(
                Face([
                    corner(left, true),
                    corner(right, true),
                    corner(right, false),
                    corner(left, false),
                ]),
                look.deck,
            );
        }
    }
    props::build(track, era, look, &mut meshes);
    if era == Era::Ancient {
        let cores = super::basalt::cores(track);
        for mesh in &mut meshes {
            super::basalt::warm(mesh, &cores);
        }
    }
    meshes
}

fn road_of(cut: &CrossSection) -> &Strip {
    cut.strips
        .iter()
        .find(|strip| strip.surface == Surface::Road)
        .expect("断面には、必ず路面がある")
}

/// 断面の、左右位置 `n` の点。`points` は左から右へ並ぶ。
fn across(points: &[OutlinePoint], n: f64) -> Vec3 {
    let i = points[1..points.len() - 1]
        .iter()
        .take_while(|p| p.n > n)
        .count();
    let (a, b) = (&points[i], &points[i + 1]);
    let t = (a.n - n) / (a.n - b.n);
    vec3(a.position).lerp(vec3(b.position), t as f32)
}

/// 上を向いた四角。`a` から `b` へ進み、`left` と `right` は左右位置に当たる点の組。
fn upward(left: [Vec3; 2], right: [Vec3; 2]) -> Face {
    Face([left[0], right[0], right[1], left[1]])
}

/// 走れる面(路面と路外)。`i` は、ゲートから数えた断面の番号。
fn surface(mesh: &mut Mesh, a: &CrossSection, b: &CrossSection, i: usize, era: Era, look: &Look) {
    if era == Era::FarFuture {
        let (from, to) = (&road_of(a).points, &road_of(b).points);
        return orbit::surface(mesh, (a, b), |n| [across(from, n[0]), across(to, n[1])]);
    }
    for (from, to) in a.strips.iter().zip(&b.strips) {
        match from.surface {
            Surface::Wall => {}
            Surface::Verge => {
                for (p, q) in from.points.windows(2).zip(to.points.windows(2)) {
                    let edge = |k: usize| [vec3(p[k].position), vec3(q[k].position)];
                    mesh.face(upward(edge(0), edge(1)), look.verge[i / 4 % 2]);
                }
            }
            Surface::Road => {
                let mut band = |left: [f64; 2], right: [f64; 2], paint: Paint| {
                    let edge = |n: [f64; 2]| [across(&from.points, n[0]), across(&to.points, n[1])];
                    let mat = if look.road.contains(&paint) { 6 } else { 7 };
                    mesh.face(
                        upward(edge(left), edge(right)),
                        Paint {
                            material: mat,
                            ..paint
                        },
                    );
                };
                let half = [a.half_width, b.half_width];
                if era == Era::Ancient {
                    band(half, half.map(|h| -h), look.road[i / 5 % 2]);
                    continue;
                }
                if i < 2 {
                    let at = |j: usize| half.map(|h| h * (1. - 2. * j as f64 / CHECKS as f64));
                    for j in 0..CHECKS {
                        band(at(j), at(j + 1), [look.arrow, look.line][(i + j) % 2]);
                    }
                    continue;
                }
                let road = look.road[i / 4 % 2];
                let kerb = look.kerb[i / 2 % 2];
                let dash = if i % 6 < 2 { look.dash } else { road };
                let lines = |h: f64| {
                    let (kerb, line) = (h - KERB, h - KERB - GAP);
                    let (lane, mid) = (line - LINE, LINE / 2.);
                    [h, kerb, line, lane, mid, -mid, -lane, -line, -kerb, -h]
                };
                let (p, q) = (lines(half[0]), lines(half[1]));
                let paints = [
                    kerb, road, look.line, road, dash, road, look.line, road, kerb,
                ];
                for (j, paint) in paints.into_iter().enumerate() {
                    band([p[j], q[j]], [p[j + 1], q[j + 1]], paint);
                }
            }
        }
    }
}

/// 断面の左端と右端。壁は、厚みを含む。
fn ends(cut: &CrossSection) -> [Vec3; 2] {
    let road = &road_of(cut).points;
    let (left, right) = (vec3(road[0].position), vec3(road[road.len() - 1].position));
    let out = (left - right).normalize();
    let end = |strip: Option<&Strip>, edge: Vec3, out: Vec3| match strip {
        Some(s) if s.surface == Surface::Wall => edge + out * WALL,
        Some(s) if s.surface == Surface::Verge => {
            // 路外の一切れの、道から遠いほうの点。
            let far = |p: &&OutlinePoint| p.n.abs();
            let far = s.points.iter().max_by(|a, b| far(a).total_cmp(&far(b)));
            far.map_or(edge, |p| vec3(p.position))
        }
        _ => edge,
    };
    [
        end(cut.strips.first(), left, out),
        end(cut.strips.last(), right, -out),
    ]
}
fn is_filled(a: &CrossSection, b: &CrossSection) -> bool {
    let low = [ends(a), ends(b)].concat();
    low.iter().any(|p| p.y - GROUND < FILLED)
}
/// 道の端 `p` の下の、台の底の高さ。
fn floor(p: Vec3, filled: bool) -> f32 {
    if filled { GROUND - 0.3 } else { p.y - DECK }
}

/// 壁と、道の台の横と裏。
fn borders(
    mesh: &mut Mesh,
    a: &CrossSection,
    b: &CrossSection,
    i: usize,
    filled: bool,
    look: &Look,
) {
    let (outer_a, outer_b) = (ends(a), ends(b));
    let floors = [outer_a, outer_b].map(|e| e.map(|p| p.with_y(floor(p, filled))));
    for side in 0..2 {
        let (from, to) = if side == 0 {
            (a.strips.first(), b.strips.first())
        } else {
            (a.strips.last(), b.strips.last())
        };
        // 縦の面。`low` と `high` は、手前と先の点の組。
        let mut upright = |low: [Vec3; 2], high: [Vec3; 2], inward: bool, paint: Paint| {
            let (p, q) = if inward == (side == 0) {
                (0, 1)
            } else {
                (1, 0)
            };
            mesh.face(Face([low[p], low[q], high[q], high[p]]), paint);
        };
        let outer = [outer_a[side], outer_b[side]];
        let below = [floors[0][side], floors[1][side]];
        let wall = from.zip(to).filter(|(s, _)| s.surface == Surface::Wall);
        let Some((from, to)) = wall else {
            upright(below, outer, false, look.deck);
            continue;
        };
        // 壁の一切れは、左では上から下へ、右では下から上へ並ぶ。
        let (top, base) = if side == 0 { (0, 1) } else { (1, 0) };
        let inner = |k: usize| [from, to].map(|s| vec3(s.points[k].position));
        let (tops, bases) = (inner(top), inner(base));
        let caps = [0, 1].map(|k| outer[k] + tops[k] - bases[k]);
        // 近未来の壁の上端は、左が青緑、右がだいだいに光る。霧の中でも道の先が読める。
        let mut brow = bases;
        if let Some(rail) = look.rail {
            brow = [0, 1].map(|k| bases[k].lerp(tops[k], 0.84));
            upright(brow, tops, true, rail[side]);
        }
        upright(
            bases,
            if look.rail.is_some() { brow } else { tops },
            true,
            Paint {
                material: 9,
                ..look.wall[i / 4 % 2]
            },
        );
        upright(below, caps, false, look.deck);
        let cap = if side == 0 {
            upward(caps, tops)
        } else {
            upward(tops, caps)
        };
        mesh.face(
            cap,
            Paint {
                material: 10,
                ..look.wall_top
            },
        );
    }
    if !filled {
        let [p, q] = floors;
        mesh.face(Face([p[1], p[0], q[0], q[1]]), look.deck);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::car::Ride;
    use rally::tuning::Tuning;

    fn track() -> Track {
        Track::new(&Tuning::load().unwrap()).unwrap()
    }
    /// 走れる面だけの形。
    fn driven(track: &Track, era: Era) -> Mesh {
        let mut mesh = Mesh::default();
        for (i, pair) in track.outline(era).windows(2).enumerate() {
            surface(&mut mesh, &pair[0], &pair[1], i, era, look(era));
        }
        mesh
    }
    fn triangles(mesh: &Mesh) -> Vec<[Vec3; 3]> {
        let at = |i: u32| Vec3::from(mesh.vertices[i as usize].pos);
        let corners = mesh.indices.chunks(3);
        corners.map(|t| [at(t[0]), at(t[1]), at(t[2])]).collect()
    }
    /// `from` から `to` への線が、三角形に当たる割合(0〜1)。
    fn hit(from: Vec3, to: Vec3, [a, b, c]: &[Vec3; 3]) -> Option<f32> {
        let (line, u, v) = (to - from, *b - *a, *c - *a);
        let p = line.cross(v);
        let area = u.dot(p);
        if area.abs() < 1e-9 {
            return None;
        }
        let off = from - *a;
        let x = off.dot(p) / area;
        let q = off.cross(u);
        let y = line.dot(q) / area;
        let t = v.dot(q) / area;
        (x >= -1e-4 && y >= -1e-4 && x + y <= 1.0001 && (0. ..=1.).contains(&t)).then_some(t)
    }
    /// 真下へ見た、面の高さ。高い順で、同じ高さは1つにする。
    fn heights(triangles: &[[Vec3; 3]], x: f32, z: f32) -> Vec<f32> {
        let (top, bottom) = (Vec3::new(x, 60., z), Vec3::new(x, -20., z));
        let hits = triangles.iter().filter_map(|t| hit(top, bottom, t));
        let mut found: Vec<f32> = hits.map(|t| 60. - 80. * t).collect();
        found.sort_by(|a, b| b.total_cmp(a));
        found.dedup_by(|a, b| (*a - *b).abs() < 0.05);
        found
    }

    #[test]
    fn ancient_road_has_no_painted_kerbs_or_lane_markings() {
        let t = track();
        let cuts = t.outline(Era::Ancient);
        for (i, pair) in cuts.windows(2).enumerate() {
            let mut m = Mesh::default();
            surface(
                &mut m,
                &pair[0],
                &pair[1],
                i,
                Era::Ancient,
                look(Era::Ancient),
            );
            assert!(m.vertices.iter().all(|v| v.rgba[3] != 7));
        }
        let normal = driven(&t, Era::Y1980);
        assert!(normal.vertices.iter().any(|v| v.rgba[3] == 7));
    }

    #[test]
    fn g4_作った路面は1周つながり_ゲートで閉じる() {
        let track = track();
        for era in ERAS {
            let cuts = track.outline(era);
            let last = cuts.len() - 2;
            // 先の断面の端と、次の断面の始まりの端が、同じ点になる。最後の次は、最初。
            let rims: Vec<_> = (0..=last)
                .map(|i| {
                    let mut mesh = Mesh::default();
                    surface(&mut mesh, &cuts[i], &cuts[i + 1], i, era, look(era));
                    let quads: Vec<[Vec3; 4]> = mesh
                        .vertices
                        .chunks(4)
                        .map(|q| [0, 1, 2, 3].map(|k| Vec3::from(q[k].pos)))
                        .collect();
                    // 隣の帯との間にも、隙間が無い。
                    for pair in quads.windows(2) {
                        assert!(pair[0][1].distance(pair[1][0]) < 1e-3, "{era:?} {i}");
                        assert!(pair[0][2].distance(pair[1][3]) < 1e-3, "{era:?} {i}");
                    }
                    let (l, r) = (quads[0], quads[quads.len() - 1]);
                    [[l[0], r[1]], [l[3], r[2]]]
                })
                .collect();
            for i in 0..=last {
                let next = rims[(i + 1) % rims.len()][0];
                for (end, start) in rims[i][1].iter().zip(next) {
                    assert!(end.distance(start) < 1e-3, "{era:?} {i}: {end} {start}");
                }
            }
        }
    }

    #[test]
    fn g4_作った路面は骨格の位置と幅に合い_上を向く() {
        let track = track();
        for era in ERAS {
            let mesh = driven(&track, era);
            assert!(mesh.vertices.iter().all(|v| v.normal[1] > 110));
            let road = triangles(&mesh);
            for i in 0..150 {
                let s = track.length() * i as f64 / 150.;
                let half = track.road(era, s).half_width;
                for n in [-0.98 * half, 0., 0.98 * half] {
                    let p = vec3(track.place(s, n).position);
                    let near = heights(&road, p.x, p.z);
                    let miss = near.iter().map(|y| (y - p.y).abs()).fold(9., f32::min);
                    assert!(miss < 0.06, "{era:?} s={s} n={n}: {near:?} {}", p.y);
                }
            }
        }
    }

    /// 検算の交点(H の s=998 と J の s=1264)の周りで、作った路面の上下の差を測る。
    #[test]
    fn g4_立体交差の上下は_検算の高さだけ離れている() {
        let track = track();
        let middle = |s: f64| vec3(track.place(s, 0.).position);
        let mut nearest = (f32::MAX, Vec3::ZERO);
        for i in 0..120 {
            let over = middle(990. + i as f64 * 0.15);
            for j in 0..120 {
                let under = middle(1255. + j as f64 * 0.15);
                let gap = (over - under).with_y(0.).length();
                if gap < nearest.0 {
                    nearest = (gap, over);
                }
            }
        }
        let (gap, at) = nearest;
        assert!(gap < 0.2, "{gap}");
        for era in ERAS {
            let found = heights(&triangles(&driven(&track, era)), at.x, at.z);
            let [over, under] = found[..] else {
                panic!("{era:?}: 路面が2枚でない {found:?}")
            };
            println!("{era:?}: 上 {over:.3} 下 {under:.3} 差 {:.3}", over - under);
            assert!((over - under - 7.85).abs() < 0.06, "{era:?} {found:?}");
        }
    }

    #[test]
    fn 道の上に_物が出ていない() {
        let track = track();
        for era in ERAS {
            let all: Vec<_> = chunks(&track, era).iter().flat_map(triangles).collect();
            for i in 0..572 {
                let s = i as f64 * 2.5;
                let here = vec3(track.place(s, 0.).position);
                let near = |t: &&[Vec3; 3]| {
                    let low = t[0].min(t[1]).min(t[2]);
                    let high = t[0].max(t[1]).max(t[2]);
                    here.distance(here.clamp(low, high)) < 16.
                };
                let near: Vec<_> = all.iter().filter(near).collect();
                for side in [-1., -0.5, 0., 0.5, 1.] {
                    for height in [0.15, 0.6, 1.5, 2.4, 3.5] {
                        let at = |s: f64| {
                            let n = side * (track.road(era, s).half_width - 0.3);
                            let place = track.place(s, n);
                            vec3(place.position) + vec3(place.up) * height
                        };
                        let (from, to) = (at(s), at(s + 2.5));
                        let blocked = near.iter().any(|t| hit(from, to, t).is_some());
                        assert!(!blocked, "{era:?} s={s} {side} {height}");
                    }
                }
            }
        }
    }

    #[test]
    fn カメラと車のあいだを_何も遮らない() {
        let track = track();
        for era in ERAS {
            let all: Vec<_> = chunks(&track, era).iter().flat_map(triangles).collect();
            for i in 0..286 {
                let s = i as f64 * 5.;
                for side in [-1., 0., 1.] {
                    let ride = Ride {
                        s,
                        n: side * (track.road(era, s).half_width - 1.),
                        psi: 0.,
                        speed: 35.,
                        nitro: 0.,
                    };
                    let eye = Camera::chase(&track, &ride, 16. / 9.).eye;
                    let car = ride.pose(&track).transform_point3(Vec3::Y);
                    let blocked = all.iter().any(|t| hit(eye, car, t).is_some());
                    assert!(!blocked, "{era:?} s={s} {side}");
                }
            }
        }
    }

    #[test]
    fn 見えるかたまりだけを置き_数が予算に収まる() {
        let track = track();
        let mut models = Models::default();
        let course = Course::new(&track, &mut models);
        let (mut items, mut batches) = (vec![], vec![]);
        let mut most = (0, 0);
        for era in ERAS {
            for i in 0..143 {
                let ride = Ride {
                    s: i as f64 * 10.,
                    ..Ride::default()
                };
                let camera = Camera::chase(&track, &ride, 16. / 9.);
                let focus = ride.pose(&track).w_axis.truncate();
                let mut stage = Stage::default();
                course.place(era, &camera, focus, &mut stage);
                stage.gather(&mut items, &mut batches);
                let count = batches
                    .iter()
                    .map(|b| models.parts[b.model.0].indices.len() / 3);
                most = (most.0.max(batches.len()), most.1.max(count.sum()));
            }
        }
        println!("いちばん多い所: {} 回、{} 三角形", most.0, most.1);
        let all = course.built[0].chunks.len() + 1;
        assert!(most.0 <= all && most.1 < 60_000, "{most:?}");
        // 地面の1回と、車のいるかたまりは、必ずある。
        assert!(batches.len() >= 2);
    }
}
