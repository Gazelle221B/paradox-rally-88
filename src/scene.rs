//! 描く物を集める。形([`Mesh`])を [`Models`] に登録し、毎フレーム [`Stage`] に置く。
use crate::view::Camera;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec3, Vec4};
use rally::track::Place;
use std::ops::Range;

pub(crate) mod basalt;
pub mod car;
pub(crate) mod flash;
mod land;
mod look;
pub(crate) mod neon;
pub(crate) mod night;
mod orbit;
mod props;
pub mod road;
pub(crate) mod skyway;
mod touge;
pub mod traffic;

/// 材質の番号。`shaders/plain.wgsl` と同じ。
pub const MATTE: u8 = 0;
pub const GLOSS: u8 = 1;
/// 近未来と超未来の材質。`shaders/pbr.wgsl` の `future` と同じ。
/// これより上の番号は、頂点の画像座標を使う。
pub const FACADE: u8 = 14;
pub const HOLO: u8 = 15;
pub const FLOW: u8 = 16;
pub const BEACON: u8 = 17;
pub const FIBER: u8 = 18;
pub const PRISM: u8 = 19;
pub const HULL: u8 = 20;
/// 現代の湖面と山林。`shaders/pbr.wgsl` の `future` と同じ。
pub const WATER: u8 = 21;
pub const FOLIAGE: u8 = 22;

/// フレームで共通の値。並びは `shaders/common.wgsl` の `Scene` と同じ。
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Globals {
    pub vp: Mat4,
    pub inv: Mat4,
    pub shade: Mat4,
    pub eye: Vec4,
    pub sun: Vec4,
    pub size: Vec4,
    pub film: Vec4,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    /// 4つ目は、まだ使わない。
    pub normal: [i8; 4],
    /// sRGB の色と、材質の番号。
    pub rgba: [u8; 4],
    /// 画像の座標と、光る強さ。
    pub attr: [f32; 3],
}
impl Vertex {
    pub fn new(p: Vec3, n: Vec3, paint: Paint) -> Self {
        let n = (n.normalize() * 127.).round();
        let [r, g, b] = paint.rgb;
        Self {
            pos: p.to_array(),
            normal: [n.x as i8, n.y as i8, n.z as i8, 0],
            rgba: [r, g, b, paint.material],
            attr: [0., 0., paint.glow],
        }
    }
}

/// 面の塗り。色は sRGB。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub rgb: [u8; 3],
    pub material: u8,
    /// 光る強さ。0 で光らない。
    pub glow: f32,
}
impl Paint {
    pub const fn matte(rgb: [u8; 3]) -> Self {
        Self::light(rgb, 0.)
    }
    pub const fn gloss(rgb: [u8; 3]) -> Self {
        Self {
            rgb,
            material: GLOSS,
            glow: 0.,
        }
    }
    pub const fn light(rgb: [u8; 3], glow: f32) -> Self {
        Self {
            rgb,
            material: MATTE,
            glow,
        }
    }
}

/// 四角1枚の角。表から見て、左下、右下、右上、左上の順。
#[derive(Clone, Copy, Debug)]
pub struct Face(pub [Vec3; 4]);
impl Face {
    /// 面の上の点。`u` は左から右、`v` は下から上へ、0〜1。
    pub fn at(&self, u: f32, v: f32) -> Vec3 {
        let [a, b, c, d] = self.0;
        a.lerp(b, u).lerp(d.lerp(c, u), v)
    }
    pub fn normal(&self) -> Vec3 {
        let [a, b, c, d] = self.0;
        (c - a).cross(d - b).normalize()
    }
    /// 面の一部を、`lift` m だけ表へ浮かせた四角。
    pub fn patch(&self, u: [f32; 2], v: [f32; 2], lift: f32) -> Face {
        let up = self.normal() * lift;
        Face([(0, 0), (1, 0), (1, 1), (0, 1)].map(|(i, j)| self.at(u[i], v[j]) + up))
    }
}

/// 立体の面。前は -Z、左は -X。
#[derive(Clone, Copy, Debug)]
pub struct Faces {
    pub front: Face,
    pub back: Face,
    pub left: Face,
    pub right: Face,
    pub top: Face,
}

pub fn vec3(p: [f64; 3]) -> Vec3 {
    Vec3::from(p.map(|x| x as f32))
}
/// 道の上の場所を、物の位置と向きにする(前が -Z、上が +Y)。
pub fn pose(place: &Place) -> Mat4 {
    let [left, up, forward, at] = [place.left, place.up, place.forward, place.position].map(vec3);
    Mat4::from_cols(
        (-left).extend(0.),
        up.extend(0.),
        (-forward).extend(0.),
        at.extend(1.),
    )
}

/// 1つの物の、位置と向き。拡大するときは、縦・横・奥を同じ倍率にする(法線を作り直さないため)。
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Instance {
    pub pose: Mat4,
    /// x は、光る強さの倍率。残りは空き。
    pub props: Vec4,
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}
impl Mesh {
    pub fn face(&mut self, face: Face, paint: Paint) {
        let first = self.vertices.len() as u32;
        let normal = face.normal();
        self.vertices
            .extend(face.0.map(|p| Vertex::new(p, normal, paint)));
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    }
    /// 画像座標を付けた四角。`uv` は、左下と右上。
    pub fn panel(&mut self, face: Face, paint: Paint, [low, high]: [[f32; 2]; 2]) {
        let first = self.vertices.len();
        self.face(face, paint);
        let corners = [low, [high[0], low[1]], high, [low[0], high[1]]];
        for (v, uv) in self.vertices[first..].iter_mut().zip(corners) {
            v.attr = [uv[0], uv[1], paint.glow];
        }
    }
    /// 底と上で大きさの違う箱。`pose` の原点が、底の中央。`lower` と `upper` は、横と奥の半分。
    /// `lean` は、上の面を後ろ(+Z)へずらす長さ。
    pub fn taper(
        &mut self,
        pose: &Mat4,
        lower: Vec2,
        upper: Vec2,
        height: f32,
        lean: f32,
        paint: Paint,
    ) -> Faces {
        let low = |x: f32, z: f32| pose.transform_point3(Vec3::new(x * lower.x, 0., z * lower.y));
        let high = |x: f32, z: f32| {
            pose.transform_point3(Vec3::new(x * upper.x, height, z * upper.y + lean))
        };
        let side = |x0, z0, x1, z1| Face([low(x0, z0), low(x1, z1), high(x1, z1), high(x0, z0)]);
        let faces = Faces {
            front: side(1., -1., -1., -1.),
            back: side(-1., 1., 1., 1.),
            left: side(-1., -1., -1., 1.),
            right: side(1., 1., 1., -1.),
            top: Face([high(-1., 1.), high(1., 1.), high(1., -1.), high(-1., -1.)]),
        };
        let bottom = Face([low(-1., -1.), low(1., -1.), low(1., 1.), low(-1., 1.)]);
        for face in [
            faces.front,
            faces.back,
            faces.left,
            faces.right,
            faces.top,
            bottom,
        ] {
            self.face(face, paint);
        }
        faces
    }
    /// 直方体。`pose` の原点が中心。`half` は、大きさの半分。
    pub fn cuboid(&mut self, pose: &Mat4, half: Vec3, paint: Paint) -> Faces {
        let base = *pose * Mat4::from_translation(Vec3::NEG_Y * half.y);
        let flat = Vec2::new(half.x, half.z);
        self.taper(&base, flat, flat, half.y * 2., 0., paint)
    }
    /// 2つの点を結ぶ角材。`half` は、太さの半分(横、縦)。
    pub fn beam(&mut self, from: Vec3, to: Vec3, half: Vec2, paint: Paint) {
        let along = (to - from).normalize();
        let hint = if along.y.abs() > 0.99 {
            Vec3::X
        } else {
            Vec3::Y
        };
        let side = hint.cross(along).normalize();
        let pose = Mat4::from_cols(
            side.extend(0.),
            along.cross(side).extend(0.),
            along.extend(0.),
            ((from + to) / 2.).extend(1.),
        );
        self.cuboid(&pose, half.extend(from.distance(to) / 2.), paint);
    }
}

/// 登録した形の番号。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelId(pub(crate) usize);

pub(crate) struct Part {
    pub center: Vec3,
    pub radius: f32,
    pub indices: Range<u32>,
    pub shadow: bool,
}
/// 全部の形を、1つの頂点の並びと、1つの索引の並びにまとめた物。
#[derive(Default)]
pub struct Models {
    pub(crate) vertices: Vec<Vertex>,
    pub(crate) indices: Vec<u32>,
    pub(crate) parts: Vec<Part>,
}
impl Models {
    /// `shadow` は、影を落とすか。
    pub fn add(&mut self, mesh: &Mesh, shadow: bool) -> ModelId {
        let base = self.vertices.len() as u32;
        let first = self.indices.len() as u32;
        self.vertices.extend_from_slice(&mesh.vertices);
        self.indices.extend(mesh.indices.iter().map(|i| i + base));
        let points = || mesh.vertices.iter().map(|v| Vec3::from(v.pos));
        let center = if mesh.vertices.is_empty() {
            Vec3::ZERO
        } else {
            (points().fold(Vec3::MAX, Vec3::min) + points().fold(Vec3::MIN, Vec3::max)) * 0.5
        };
        let radius = points().map(|p| p.distance(center)).fold(0., f32::max);
        self.parts.push(Part {
            center,
            radius,
            indices: first..self.indices.len() as u32,
            shadow,
        });
        ModelId(self.parts.len() - 1)
    }
}

/// 同じ形を、1回で描くまとまり。
pub(crate) struct Batch {
    pub model: ModelId,
    pub instances: Range<u32>,
    pub transparent: bool,
    pub depth: bool,
}
/// このフレームに置いた物。
#[derive(Default)]
pub struct Stage {
    /// 不透明な物の種類。1 は相棒、2 は街灯や店、3 は道、4 は地面。
    pub(crate) kind: f32,
    bins: Vec<Vec<Instance>>,
    glass: Vec<(ModelId, Instance, bool)>,
}
impl Stage {
    pub fn clear(&mut self) {
        self.bins.iter_mut().for_each(Vec::clear);
        self.glass.clear();
        self.kind = 0.;
    }
    pub fn place(&mut self, model: ModelId, pose: Mat4) {
        if self.bins.len() <= model.0 {
            self.bins.resize_with(model.0 + 1, Vec::new);
        }
        self.bins[model.0].push(Instance {
            pose,
            props: Vec4::new(1., self.kind, 0., 0.),
        });
    }
    pub fn glass(&mut self, model: ModelId, pose: Mat4, props: Vec4, depth: bool) {
        self.glass.push((model, Instance { pose, props }, depth));
    }
    /// 種類ごとに並べる。
    pub(crate) fn gather(&self, items: &mut Vec<Instance>, batches: &mut Vec<Batch>) {
        items.clear();
        batches.clear();
        for (i, bin) in self.bins.iter().enumerate().filter(|(_, b)| !b.is_empty()) {
            let first = items.len() as u32;
            items.extend_from_slice(bin);
            batches.push(Batch {
                model: ModelId(i),
                instances: first..items.len() as u32,
                transparent: false,
                depth: false,
            });
        }
        for &(model, instance, depth) in &self.glass {
            let first = items.len() as u32;
            items.push(instance);
            if !depth
                && let Some(last) = batches.last_mut()
                && last.transparent
                && !last.depth
                && last.model == model
            {
                last.instances.end = first + 1;
            } else {
                batches.push(Batch {
                    model,
                    instances: first..first + 1,
                    transparent: true,
                    depth,
                });
            }
        }
    }
}

/// LIVE の絵と外枠で、物理画素と仮想座標の両方から使う。
pub(crate) fn live_rect(w: f32, h: f32) -> [f32; 3] {
    let right = (w - h * 0.035).max(w * 0.5);
    let bottom = h * 0.955;
    let edge = (h * 0.22).min(right).min(bottom);
    [right - edge, bottom - edge, edge]
}

/// 車内のカメラには、相棒と車体だけを映す。
pub struct Live<'a> {
    pub stage: &'a Stage,
    pub camera: Camera,
    pub frame: u64,
}

/// 1フレームの絵に要る物の全部。
pub struct Picture<'a> {
    pub(crate) night: Option<night::Frame<'a>>,
    pub(crate) warp: Option<crate::gpu::tunnel::Warp>,
    pub(crate) rider: Option<&'a crate::buddy::rig::Animator>,
    pub(crate) photo: bool,
    pub(crate) hud: crate::hud::Hud,
    pub live: Option<Live<'a>>,
    pub camera: Camera,
    /// 影を集める中心。
    pub focus: Vec3,
    /// 秒。
    pub time: f32,
    pub flash: f32,
    pub stage: &'a Stage,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 直方体の面は外を向く() {
        let center = Vec3::new(3., -2., 5.);
        let mut mesh = Mesh::default();
        let pose = Mat4::from_translation(center) * Mat4::from_rotation_y(0.7);
        mesh.cuboid(&pose, Vec3::new(1., 2., 3.), Paint::matte([255; 3]));
        assert_eq!((mesh.vertices.len(), mesh.indices.len()), (24, 36));
        for t in mesh.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(mesh.vertices[t[i] as usize].pos));
            let n = mesh.vertices[t[0] as usize].normal;
            let normal = Vec3::new(n[0] as f32, n[1] as f32, n[2] as f32);
            assert!((b - a).cross(c - a).dot(normal) > 0.);
            assert!((a - center).dot(normal) > 0.);
        }
    }

    #[test]
    fn 足した形の索引は_自分の頂点を指す() {
        let mut mesh = Mesh::default();
        let corners = [Vec3::ZERO, Vec3::X, Vec3::new(1., 1., 0.), Vec3::Y];
        mesh.face(Face(corners), Paint::matte([255; 3]));
        let mut models = Models::default();
        let (a, b) = (models.add(&mesh, false), models.add(&mesh, true));
        assert_ne!(a, b);
        let part = &models.parts[b.0];
        assert!(part.shadow && !models.parts[a.0].shadow);
        assert_eq!(part.indices, 6..12);
        assert!(models.indices[6..12].iter().all(|i| (4..8).contains(i)));
    }

    #[test]
    fn 置いた物は種類ごとに1回で描ける() {
        let mut stage = Stage::default();
        let at = |x| Mat4::from_translation(Vec3::X * x);
        stage.place(ModelId(2), at(1.));
        stage.place(ModelId(0), at(2.));
        stage.place(ModelId(2), at(3.));
        let (mut items, mut batches) = (vec![], vec![]);
        stage.gather(&mut items, &mut batches);
        let found: Vec<_> = batches
            .iter()
            .map(|b| (b.model.0, b.instances.clone()))
            .collect();
        assert_eq!(found, [(0, 0..1), (2, 1..3)]);
        assert_eq!(items[2].pose, at(3.));
        stage.clear();
        stage.gather(&mut items, &mut batches);
        assert!(items.is_empty() && batches.is_empty());
    }
}

#[cfg(test)]
mod glass_tests {
    use super::*;
    #[test]
    fn glass_keeps_depth_order_and_only_the_band_is_batched() {
        let mut stage = Stage::default();
        let model = ModelId(0);
        stage.glass(model, Mat4::IDENTITY, Vec4::ONE, false);
        stage.glass(model, Mat4::IDENTITY, Vec4::ONE, false);
        stage.glass(
            model,
            Mat4::from_translation(Vec3::Z * 30.),
            Vec4::ONE,
            true,
        );
        stage.glass(
            model,
            Mat4::from_translation(Vec3::Z * 10.),
            Vec4::ONE,
            true,
        );
        stage.place(model, Mat4::IDENTITY);
        let (mut items, mut batches) = (Vec::new(), Vec::new());
        stage.gather(&mut items, &mut batches);
        assert_eq!(items.len(), 5);
        assert_eq!(batches.len(), 4);
        assert!(!batches[0].transparent);
        assert_eq!(batches[1].instances, 1..3);
        assert!(!batches[1].depth);
        assert!(batches[2].depth && batches[3].depth);
        assert_eq!(items[3].pose.w_axis.z, 30.);
        assert_eq!(items[4].pose.w_axis.z, 10.);
        stage.clear();
        stage.gather(&mut items, &mut batches);
        assert!(items.is_empty() && batches.is_empty());
    }
}
