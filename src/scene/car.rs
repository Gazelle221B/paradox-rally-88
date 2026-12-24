//! 仮の車。箱だけで作る。幅 1.8、高さ 1.3、長さ 4.2 m(仮の値)。
use super::{Face, Mesh, Paint, props::eighty_eight, vec3};
use glam::{Mat4, Vec2, Vec3};
use rally::track::Track;

/// 原点から車軸までと、前後の傾きをならす範囲(m)。絵だけに使い、走りの計算には使わない。
const AXLE: f64 = 1.3;
const SOFTEN: f64 = 4.;

/// 車とカメラの絵に要る、車の今の値。
/// 計算の側の値を写して渡す。計算の回のあいだを補った値でもよい。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ride {
    /// 中心線に沿った位置(m)。1周の外でもよい。
    pub s: f64,
    /// 中心線からの左右のずれ(m)。左が正。
    pub n: f64,
    /// 車の向きと、道の向きの角度(ラジアン)。左が正。
    pub psi: f64,
    /// m/s。
    pub speed: f64,
    /// ニトロの効き具合。0〜1。急に変えると、視野も急に変わる。
    pub nitro: f32,
}
impl Ride {
    /// 世界での、車の位置と向き。前が -Z、上が +Y、原点は路面の上。
    /// 前後の車輪が路面に乗る高さに置き、前後の傾きは勾配の折れ目をまたいでなめらかに移す。
    /// 折れ目で車体が1〜3フレームだけ跳ねると、窓の中の相棒が見え隠れしてちらつく。
    pub fn pose(&self, track: &Track) -> Mat4 {
        let mut place = track.place(self.s, self.n);
        let [front, rear] = [AXLE, -AXLE].map(|d| track.place(self.s + d, self.n).position[1]);
        place.position[1] = (front + rear) / 2.;
        let (mut climb, mut total) = (0., 0.);
        for i in -4..=4 {
            let weight = 5. - f64::from(i).abs();
            climb += track
                .place(self.s + f64::from(i) * SOFTEN / 4., self.n)
                .forward[1]
                * weight;
            total += weight;
        }
        let climb = climb / total;
        let [x, y, z] = place.forward;
        let level = ((1. - climb * climb) / (1. - y * y)).sqrt();
        let forward = vec3([x * level, climb, z * level]).normalize();
        let left = vec3(place.left);
        let left = (left - forward * left.dot(forward)).normalize();
        let up = forward.cross(left);
        Mat4::from_cols(
            (-left).extend(0.),
            up.extend(0.),
            (-forward).extend(0.),
            vec3(place.position).extend(1.),
        ) * Mat4::from_rotation_y(self.psi as f32)
    }
}

const BODY: Paint = Paint::gloss([224, 52, 18]);
const STRIPE: Paint = Paint::gloss([250, 238, 214]);
const GLASS: Paint = Paint::gloss([12, 14, 20]);
const TRIM: Paint = Paint::matte([20, 20, 24]);
const TYRE: Paint = Paint::matte([13, 13, 15]);
const HUB: Paint = Paint::gloss([176, 172, 164]);
const TAIL: Paint = Paint::light([255, 26, 16], 2.2);
const AMBER: Paint = Paint::light([255, 112, 8], 0.7);
const HEAD: Paint = Paint::light([255, 240, 200], 1.2);
const PLATE: Paint = Paint::matte([240, 236, 220]);
/// 貼った面を浮かせる長さ(m)。
const LIFT: f32 = 0.012;

pub fn mesh() -> Mesh {
    build(None)
}

/// 自車の窓だけを材質で開ける。形と索引は過去車と同じ。
pub fn passenger(open: bool) -> Mesh {
    build(Some(open))
}

fn build(passenger: Option<bool>) -> Mesh {
    let mut mesh = Mesh::default();
    let at = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
    let size = Vec2::new;

    mesh.cuboid(&at(0., 0.27, 0.), Vec3::new(0.8, 0.09, 2.0), TRIM);
    let body = mesh.taper(
        &at(0., 0.34, 0.),
        size(0.84, 2.06),
        size(0.80, 2.0),
        0.44,
        0.,
        BODY,
    );
    // 角ばった、張り出しと車輪。
    for x in [-1., 1.] {
        for z in [-1.32, 1.3] {
            mesh.taper(
                &at(x * 0.76, 0.42, z),
                size(0.14, 0.5),
                size(0.1, 0.34),
                0.32,
                0.,
                BODY,
            );
            let wheel = mesh.cuboid(&at(x * 0.77, 0.33, z), Vec3::new(0.125, 0.33, 0.27), TYRE);
            mesh.cuboid(&at(x * 0.77, 0.33, z), Vec3::new(0.12, 0.24, 0.33), TYRE);
            let side = if x < 0. { wheel.left } else { wheel.right };
            mesh.face(side.patch([0.25, 0.75], [0.28, 0.72], LIFT), HUB);
        }
    }

    // 屋根へすぼまる客室。窓は、面に貼る。
    let cabin_start = mesh.vertices.len();
    let cabin = mesh.taper(
        &at(0., 0.77, 0.3),
        size(0.75, 1.12),
        size(0.61, 0.66),
        0.46,
        0.1,
        BODY,
    );
    if passenger.is_some() {
        // taper の順は前、後、左、右、上、底。後窓と助手席の側窓を抜く。
        for (face, material) in [(1, 2), (3, 3)] {
            window_material(&mut mesh, cabin_start + face * 4, material);
        }
    }
    for (i, (face, u, v)) in [
        (&cabin.back, [0.09, 0.91], [0.14, 0.86]),
        (&cabin.front, [0.06, 0.94], [0.08, 0.9]),
        (&cabin.left, [0.1, 0.53], [0.12, 0.86]),
        (&cabin.left, [0.57, 0.88], [0.12, 0.86]),
        (&cabin.right, [0.12, 0.43], [0.12, 0.86]),
        (&cabin.right, [0.47, 0.9], [0.12, 0.86]),
    ]
    .into_iter()
    .enumerate()
    {
        let first = mesh.vertices.len();
        mesh.face(face.patch(u, v, LIFT), GLASS);
        if let Some(open) = passenger {
            // right の2枚目が前側の助手席窓。後窓は常に透ける。
            if i == 0 || i == 5 {
                window_material(&mut mesh, first, if i == 5 && open { 5 } else { 4 });
            }
        }
    }

    // 縞は、前の蓋と後ろの蓋に2本ずつ。屋根には、後ろから読めるゼッケン。
    for u in [[0.33, 0.45], [0.55, 0.67]] {
        for v in [[0., 0.17], [0.7, 1.]] {
            mesh.face(body.top.patch(u, v, LIFT), STRIPE);
        }
    }
    number(&mut mesh, &cabin.top, [0.16, 0.84], [0.1, 0.9]);
    number(&mut mesh, &body.left, [0.4, 0.62], [0.12, 0.94]);
    number(&mut mesh, &body.right, [0.38, 0.6], [0.12, 0.94]);
    for face in [&body.left, &body.right] {
        mesh.face(face.patch([0.02, 0.98], [0., 0.08], LIFT), STRIPE);
    }

    // 後ろ。黒い帯に、左右2つずつの灯り。
    let back = &body.back;
    mesh.face(back.patch([0.04, 0.96], [0.38, 0.88], LIFT), TRIM);
    for (u, paint) in [
        ([0.07, 0.17], AMBER),
        ([0.18, 0.35], TAIL),
        ([0.65, 0.82], TAIL),
        ([0.83, 0.93], AMBER),
    ] {
        mesh.face(back.patch(u, [0.47, 0.8], 2. * LIFT), paint);
    }
    mesh.face(back.patch([0.4, 0.6], [0.44, 0.82], 2. * LIFT), PLATE);
    mesh.cuboid(&at(0., 0.4, 2.06), Vec3::new(0.86, 0.09, 0.07), TRIM);
    for x in [-0.5, 0.5] {
        mesh.cuboid(&at(x, 0.25, 2.08), Vec3::new(0.07, 0.05, 0.08), HUB);
    }
    // 後ろの羽根。窓を隠さない高さ。
    for x in [-0.62, 0.62] {
        mesh.cuboid(&at(x, 0.86, 1.82), Vec3::new(0.03, 0.09, 0.1), TRIM);
    }
    let wing = mesh.cuboid(&at(0., 0.965, 1.85), Vec3::new(0.84, 0.025, 0.17), BODY);
    mesh.face(wing.back.patch([0., 1.], [0., 1.], LIFT), STRIPE);

    // 前。
    let front = &body.front;
    mesh.face(front.patch([0.04, 0.96], [0.36, 0.86], LIFT), TRIM);
    for u in [[0.07, 0.27], [0.73, 0.93]] {
        mesh.face(front.patch(u, [0.42, 0.8], 2. * LIFT), HEAD);
    }
    mesh.cuboid(&at(0., 0.37, -2.07), Vec3::new(0.87, 0.08, 0.07), TRIM);
    mesh
}

fn window_material(mesh: &mut Mesh, first: usize, material: u8) {
    for (vertex, uv) in
        mesh.vertices[first..first + 4]
            .iter_mut()
            .zip([[0., 0.], [1., 0.], [1., 1.], [0., 1.]])
    {
        vertex.rgba[3] = material;
        vertex.attr[0] = uv[0];
        vertex.attr[1] = uv[1];
    }
}

fn number(mesh: &mut Mesh, face: &Face, u: [f32; 2], v: [f32; 2]) {
    let plate = face.patch(u, v, 2. * LIFT);
    mesh.face(plate, PLATE);
    eighty_eight(mesh, &plate.patch([0.12, 0.88], [0.14, 0.86], LIFT), TRIM);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::vec3;
    use rally::tuning::Tuning;

    #[test]
    fn passenger_windows_keep_all_original_geometry() {
        let original = mesh();
        for open in [false, true] {
            let player = passenger(open);
            assert_eq!(original.indices, player.indices);
            assert_eq!(original.vertices.len(), player.vertices.len());
            for (a, b) in original.vertices.iter().zip(&player.vertices) {
                assert_eq!(a.pos, b.pos);
                assert_eq!(a.normal, b.normal);
                assert_eq!(a.rgba[..3], b.rgba[..3]);
                assert_eq!(a.attr[2], b.attr[2]);
            }
            for tag in [2, 3, 4] {
                assert!(player.vertices.iter().any(|v| v.rgba[3] == tag));
            }
            assert_eq!(
                player.vertices.iter().filter(|v| v.rgba[3] == 5).count(),
                if open { 4 } else { 0 }
            );
        }
    }

    #[test]
    fn 車は路面に載り_左へ向けると左を向く() {
        let track = Track::new(&Tuning::load().unwrap()).unwrap();
        for s in [0., 340., 700., 1100.] {
            let ride = Ride {
                s,
                n: 1.5,
                psi: 0.3,
                ..Ride::default()
            };
            let (car, road) = (ride.pose(&track), track.place(s, 1.5));
            assert!(car.w_axis.truncate().distance(vec3(road.position)) < 0.01);
            let ahead = car.transform_vector3(Vec3::NEG_Z);
            assert!((ahead.dot(vec3(road.left)) - 0.3_f32.sin()).abs() < 1e-4);
            assert!(car.y_axis.truncate().distance(vec3(road.up)) < 0.01);
        }
    }

    /// 勾配の折れ目でも車体が跳ねず、前後の車輪が路面から大きく離れない。毎秒 35 m、60 fps。
    #[test]
    fn 勾配の折れ目で_車体が跳ねない() {
        let track = Track::new(&Tuning::load().unwrap()).unwrap();
        let at = |s: f64| {
            let ride = Ride {
                s,
                ..Ride::default()
            };
            ride.pose(&track)
        };
        let pitch = |car: Mat4| -car.z_axis.y.asin().to_degrees();
        let step = 35. / 60.;
        let mut last = pitch(at(0.));
        for i in 1..=(track.length() / step) as usize {
            let s = i as f64 * step;
            let car = at(s);
            let turn = (pitch(car) - last).abs();
            assert!(turn < 1., "{s}: {turn}");
            last = pitch(car);
            for axle in [AXLE, -AXLE] {
                let wheel = car.transform_point3(Vec3::Z * -axle as f32);
                let gap = wheel.y - track.place(s + axle, 0.).position[1] as f32;
                assert!(gap.abs() < 0.05, "{s} {axle}: {gap}");
            }
        }
    }

    #[test]
    fn 車の大きさは仮の値に収まり_地面に刺さらない() {
        let mesh = mesh();
        let points = || mesh.vertices.iter().map(|v| Vec3::from(v.pos));
        let (low, high) = (
            points().fold(Vec3::MAX, Vec3::min),
            points().fold(Vec3::MIN, Vec3::max),
        );
        assert!(low.y > -0.01 && high.y < 1.3, "{low} {high}");
        assert!(low.x >= -0.93 && high.x <= 0.93, "{low} {high}");
        assert!(low.z > -2.2 && high.z < 2.2, "{low} {high}");
        assert!(mesh.indices.len() / 3 < 1500);
    }
}
