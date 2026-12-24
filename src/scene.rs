//! 描く物を集める。形([`Mesh`])を [`Models`] に登録し、毎フレーム [`Stage`] に置く。
use crate::view::Camera;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use std::ops::Range;

/// 材質の番号。`shaders/plain.wgsl` と同じ。
pub const MATTE: u8 = 0;
pub const GLOSS: u8 = 1;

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
    pub fn new(p: Vec3, n: Vec3, rgb: [u8; 3], mat: u8) -> Self {
        let n = (n.normalize() * 127.).round();
        Self {
            pos: p.to_array(),
            normal: [n.x as i8, n.y as i8, n.z as i8, 0],
            rgba: [rgb[0], rgb[1], rgb[2], mat],
            attr: [0.; 3],
        }
    }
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
    /// 四角1枚。`u` × `v` の向きが表。
    pub fn quad(&mut self, center: Vec3, u: Vec3, v: Vec3, rgb: [u8; 3], mat: u8) {
        let first = self.vertices.len() as u32;
        for (a, b) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
            let p = center + u * a + v * b;
            self.vertices.push(Vertex::new(p, u.cross(v), rgb, mat));
        }
        self.indices
            .extend([0, 1, 2, 0, 2, 3].map(|i| first + i as u32));
    }
    /// 直方体。`half` は、大きさの半分。
    pub fn cuboid(&mut self, center: Vec3, half: Vec3, rgb: [u8; 3], mat: u8) {
        let (x, y, z) = (Vec3::X * half.x, Vec3::Y * half.y, Vec3::Z * half.z);
        for (n, u, v) in [(x, y, z), (y, z, x), (z, x, y)] {
            self.quad(center + n, u, v, rgb, mat);
            self.quad(center - n, v, u, rgb, mat);
        }
    }
}

/// 登録した形の番号。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelId(pub(crate) usize);

pub(crate) struct Part {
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
        self.parts.push(Part {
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
}
/// このフレームに置いた物。
#[derive(Default)]
pub struct Stage {
    bins: Vec<Vec<Instance>>,
}
impl Stage {
    pub fn clear(&mut self) {
        self.bins.iter_mut().for_each(Vec::clear);
    }
    pub fn place(&mut self, model: ModelId, pose: Mat4) {
        if self.bins.len() <= model.0 {
            self.bins.resize_with(model.0 + 1, Vec::new);
        }
        self.bins[model.0].push(Instance {
            pose,
            props: Vec4::X,
        });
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
            });
        }
    }
}

/// 1フレームの絵に要る物の全部。
pub struct Picture<'a> {
    pub camera: Camera,
    /// 影を集める中心。
    pub focus: Vec3,
    /// 秒。
    pub time: f32,
    pub stage: &'a Stage,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 直方体の面は外を向く() {
        let center = Vec3::new(3., -2., 5.);
        let mut mesh = Mesh::default();
        mesh.cuboid(center, Vec3::new(1., 2., 3.), [255; 3], MATTE);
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
        mesh.quad(Vec3::ZERO, Vec3::Z, Vec3::X, [255; 3], MATTE);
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
