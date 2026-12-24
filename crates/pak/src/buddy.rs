//! The local companion. Both files hold game data only. No runtime VRM parser.
use bytemuck::{Pod, Zeroable};
use std::collections::BTreeMap;

pub const HEADER: &str = "buddy.v1";
pub const DETAIL: &str = "buddy-hi.v1";
pub const CREDIT: &str = "Fan creation of Ailis by IZUMO.com";
pub const MAX_TRIANGLES: usize = 50_000;
pub const MAX_JOINTS: usize = 256;
pub const MAX_LAYERS: usize = 8;

pub type Matrix = [[f32; 4]; 4];
#[derive(Clone, Debug)]
pub struct Node {
    pub parent: Option<usize>,
    pub local: Matrix,
}
#[derive(Clone, Debug)]
pub struct Joint {
    pub node: usize,
    pub inverse_bind: Matrix,
}
#[derive(Clone, Debug)]
pub struct Spring {
    pub node: usize,
    pub stiffness: f32,
    pub drag: f32,
    pub gravity: [f32; 3],
    pub radius: f32,
    pub colliders: Vec<usize>,
}
#[derive(Clone, Debug)]
pub struct Collider {
    pub node: usize,
    pub offset: [f32; 3],
    pub radius: f32,
}
#[derive(Clone, Copy, Debug)]
pub struct Delta {
    pub vertex: u32,
    pub position: [f32; 3],
}
#[derive(Clone, Debug, Default)]
pub struct Rig {
    pub nodes: Vec<Node>,
    pub joints: Vec<Joint>,
    pub humanoid: BTreeMap<String, usize>,
    pub expressions: BTreeMap<String, Vec<Delta>>,
    pub springs: Vec<Spring>,
    pub colliders: Vec<Collider>,
    pub orientation: Matrix,
    pub credit: String,
}
/// Static attributes. Positions live in a separate, deformable stream.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    pub uv: [f32; 2],
    pub joints: [u8; 4],
    pub weights: [u16; 4],
    pub normal: [i8; 4],
    pub material: u32,
    pub reserved: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Material {
    pub color: [f32; 4],
    pub shade: [f32; 4],
    pub glow: [f32; 4],
    pub layer: u32,
    /// 0 opaque, 1 cutout, 2 blend.
    pub alpha: u32,
    pub cutoff: f32,
    pub rim: f32,
}
#[derive(Clone, Debug, Default)]
pub struct Buddy {
    pub positions: Vec<[f32; 3]>,
    pub vertices: Vec<Vertex>,
    /// Sorted by alpha mode. Opaque, then cutout, then translucent.
    pub indices: Vec<u32>,
    pub blend_start: u32,
    pub materials: Vec<Material>,
    pub rig: Rig,
    /// BC7 sRGB in layer-major order. Each layer contains mips 512..1.
    pub layers: u32,
    pub tex: Vec<u8>,
}

type Result<T> = std::result::Result<T, String>;
const MAX_VERTICES: usize = MAX_TRIANGLES * 3;
const MAX_NODES: usize = 2048;
const MAX_DIFFS: usize = 1_000_000;
const MIP_BYTES: usize = (512 * 512 * 4 - 16) / 3 + 32;
const TOP_BYTES: usize = 1024 * 1024;

mod rig;
#[cfg(test)]
mod tests;
use super::Pak;
use rig::{Reader, Writer};

fn take(pak: &Pak<'_>, key: &str, limit: usize) -> Result<Vec<u8>> {
    let item = pak.find(key).ok_or_else(|| format!("missing {key}"))?;
    if item.len() > limit {
        return Err(format!("oversized {key}"));
    }
    pak.read(item)
}

fn finite(m: &Matrix) -> bool {
    m.iter().flatten().all(|v| v.is_finite())
        && m[0][3].abs() < 1e-4
        && m[1][3].abs() < 1e-4
        && m[2][3].abs() < 1e-4
        && (m[3][3] - 1.).abs() < 1e-4
}

impl Buddy {
    fn validate(&self) -> Result<()> {
        let n = self.positions.len();
        let r = &self.rig;
        if !(1..=MAX_LAYERS).contains(&(self.layers as usize))
            || self.tex.len() != self.layers as usize * MIP_BYTES
            || !(1..=128).contains(&self.materials.len())
            || !(1..=MAX_VERTICES).contains(&n)
            || n != self.vertices.len()
            || !(3..=MAX_VERTICES).contains(&self.indices.len())
            || !self.indices.len().is_multiple_of(3)
            || self.blend_start as usize > self.indices.len()
            || !self.blend_start.is_multiple_of(3)
            || self.indices.iter().any(|&i| i as usize >= n)
            || self.positions.iter().flatten().any(|v| !v.is_finite())
            || !(1..=MAX_JOINTS).contains(&r.joints.len())
        {
            return Err("invalid buddy mesh or image dimensions".into());
        }
        for mat in &self.materials {
            if mat.layer >= self.layers
                || mat.alpha > 2
                || !mat.cutoff.is_finite()
                || !mat.rim.is_finite()
                || mat
                    .color
                    .iter()
                    .chain(&mat.shade)
                    .chain(&mat.glow)
                    .any(|v| !v.is_finite())
            {
                return Err("invalid buddy material".into());
            }
        }
        for v in &self.vertices {
            if v.material as usize >= self.materials.len()
                || v.uv.iter().any(|x| !x.is_finite())
                || v.joints.iter().any(|&i| i as usize >= r.joints.len())
                || v.weights
                    .iter()
                    .map(|&w| u32::from(w))
                    .sum::<u32>()
                    .abs_diff(65535)
                    > 2
            {
                return Err("invalid buddy vertex".into());
            }
        }
        r.validate(n)
    }

    pub fn read(bytes: &[u8]) -> Result<Self> {
        let pak = Pak::parse(bytes)?;
        if pak.entries().len() != 4 {
            return Err("wrong buddy payload count".into());
        }
        let head = take(&pak, HEADER, 8)?;
        let mut h = Reader(&head);
        let layers = h.u32()?;
        let blend_start = h.u32()?;
        if !(1..=MAX_LAYERS as u32).contains(&layers) {
            return Err("invalid texture count".into());
        }
        let data = take(&pak, "mesh", 8_000_000)?;
        let mut m = Reader(&data);
        let positions = m.list(MAX_VERTICES)?;
        let vertices = m.list(MAX_VERTICES)?;
        let indices = m.list(MAX_VERTICES)?;
        let materials = m.list(128)?;
        m.end()?;
        let rig = Rig::decode(&take(&pak, "rig", 12_000_000)?)?;
        let tex = take(&pak, "tex", layers as usize * MIP_BYTES)?;
        let buddy = Self {
            positions,
            vertices,
            indices,
            blend_start,
            materials,
            rig,
            layers,
            tex,
        };
        buddy.validate()?;
        Ok(buddy)
    }

    /// Pair a top level only with the exact offline-baked base texture set.
    pub fn detail(&self, bytes: &[u8]) -> Result<Vec<u8>> {
        let pak = Pak::parse(bytes)?;
        let head = take(&pak, DETAIL, 8)?;
        let mut r = Reader(&head);
        if pak.entries().len() != 2 || r.u32()? != self.layers || r.u32()? != super::sum(&self.tex)
        {
            return Err("buddy detail does not match basic textures".into());
        }
        let n = self.layers as usize * TOP_BYTES;
        let tex = take(&pak, "tex", n)?;
        if tex.len() != n {
            return Err("incomplete buddy detail".into());
        }
        Ok(tex)
    }

    pub fn write(&self, hi: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
        self.validate()?;
        if hi.len() != self.layers as usize * TOP_BYTES {
            return Err("expected one BC7 top mip per layer".into());
        }
        let mut mesh = Writer::default();
        mesh.list(&self.positions);
        mesh.list(&self.vertices);
        mesh.list(&self.indices);
        mesh.list(&self.materials);
        let rig = self.rig.encode()?;
        let base = [self.layers, self.blend_start];
        let more = [self.layers, super::sum(&self.tex)];
        let basic = super::build(
            &[
                (HEADER, bytemuck::cast_slice(&base)),
                ("mesh", &mesh.0),
                ("rig", &rig),
                ("tex", &self.tex),
            ],
            0x4234_0001,
        )?;
        let high = super::build(
            &[(DETAIL, bytemuck::cast_slice(&more)), ("tex", hi)],
            0x4234_0002,
        )?;
        Ok((basic, high))
    }
}
