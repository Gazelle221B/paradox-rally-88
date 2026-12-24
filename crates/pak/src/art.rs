//! 車と街の pak。数は有限、整数と浮動小数点はリトルエンディアン。
//! GPU へ渡す前に、全ての段と、索引・材質・画像の参照先を調べる。
use super::{Pak, sum};
use bytemuck::{Pod, Zeroable, cast_slice};
use std::ops::Range;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [i8; 4],
    pub tangent: [i8; 4],
    pub uv: [f32; 2],
    pub color: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Group {
    pub first: u32,
    pub count: u32,
    pub lod_mask: u32,
    pub role: u32,
    pub alpha: u32,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

#[derive(Clone, Debug, Default)]
pub struct Geometry {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub groups: Vec<Group>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Material {
    /// 色、法線、質感の配列の番号、材質の印。
    pub layers: [u8; 4],
    pub base: [u8; 4],
    pub glow: [u8; 4],
    pub emission: f32,
    /// 粗さ、金属、法線の強さ、切り抜きのしきい値。
    pub params: [f32; 4],
}

pub const CAR: u32 = 1;
pub const ERA: u32 = 2;
pub const BC1: u32 = 1;
pub const BC5: u32 = 5;
pub const BC6H: u32 = 6;
pub const BC7: u32 = 7;
pub const BASIC: u32 = 512;
pub const HEADER: &str = "art.v1";
pub const DETAIL: &str = "detail.v1";

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Pod, Zeroable)]
pub struct Array {
    pub format: u32,
    pub size: u32,
    pub layers: u32,
    pub base_crc: u32,
    pub hi_crc: u32,
}
impl Array {
    /// 小さい段も最低1ブロック。格納順は、大きな段から、各段の全レイヤー。
    pub fn level_bytes(self, mip: u32) -> usize {
        let blocks = (self.size >> mip).div_ceil(4) as usize;
        blocks * blocks * self.layers as usize * if self.format == BC1 { 8 } else { 16 }
    }
    pub fn mips(self, high: bool) -> Range<u32> {
        let split = self.size.ilog2().saturating_sub(BASIC.ilog2());
        if high {
            0..split
        } else {
            split..self.size.ilog2() + 1
        }
    }
    pub fn bytes(self, high: bool) -> usize {
        self.mips(high).map(|level| self.level_bytes(level)).sum()
    }
    fn validate(&self, i: usize) -> Result<(), String> {
        let ok = match i {
            6 => self.format == BC6H && self.layers == 6 && self.size <= 512,
            1 | 4 => self.format == BC5,
            _ => matches!(self.format, BC1 | BC7),
        };
        if !ok
            || !(4..=2048).contains(&self.size)
            || !self.size.is_power_of_two()
            || !(1..=128).contains(&self.layers)
        {
            return Err(format!("invalid BC array {i}"));
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct Art {
    pub kind: u32,
    pub geometry: Geometry,
    pub tables: Vec<Vec<Material>>,
    /// 車は1組、街は2組(建物、路面)と最後に夜景の6面。
    pub arrays: Vec<Array>,
    pub images: Vec<Vec<u8>>,
}

pub fn image_name(i: usize) -> String {
    format!("image-{i}.tex")
}
pub fn table_name(i: usize) -> String {
    format!("set-{i}.bin")
}
pub fn header(kind: u32, arrays: &[Array]) -> Vec<u8> {
    [kind.to_le_bytes().as_slice(), cast_slice(arrays)].concat()
}

fn read(pak: &Pak<'_>, name: &str, limit: usize) -> Result<Vec<u8>, String> {
    let file = pak.find(name).ok_or_else(|| format!("missing {name}"))?;
    if file.len() > limit {
        return Err(format!("oversize {name}"));
    }
    pak.read(file)
}

fn unpack<T: Pod>(bytes: &[u8]) -> Result<Vec<T>, String> {
    if bytes.is_empty() || !bytes.len().is_multiple_of(size_of::<T>()) {
        return Err("invalid record length".into());
    }
    Ok(bytes
        .chunks_exact(size_of::<T>())
        .map(bytemuck::pod_read_unaligned)
        .collect())
}

fn layout(pak: &Pak<'_>, high: bool) -> Result<(u32, Vec<Array>), String> {
    let meta = read(
        pak,
        if high { DETAIL } else { HEADER },
        4 + 7 * size_of::<Array>(),
    )?;
    let (kind, rest) = meta.split_at_checked(4).ok_or("short art header")?;
    let kind = u32::from_le_bytes(kind.try_into().unwrap());
    let arrays = unpack::<Array>(rest)?;
    if !matches!((kind, arrays.len()), (CAR, 3) | (ERA, 7)) {
        return Err("unknown art layout".into());
    }
    let mut size = 0;
    for (i, a) in arrays.iter().enumerate() {
        a.validate(i)?;
        size += a.bytes(false) + a.bytes(true);
        if size > 256 << 20 {
            return Err("texture budget exceeded".into());
        }
    }
    Ok((kind, arrays))
}

fn images(pak: &Pak<'_>, arrays: &[Array], high: bool) -> Result<Vec<Vec<u8>>, String> {
    arrays
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let len = a.bytes(high);
            let bytes = if len > 0 {
                read(pak, &image_name(i), len)?
            } else {
                vec![]
            };
            if bytes.len() != len || sum(&bytes) != if high { a.hi_crc } else { a.base_crc } {
                return Err(format!("wrong pixels in array {i}"));
            }
            Ok(bytes)
        })
        .collect()
}

/// 基本の pak と同じ組の画像だけを受け取る。一致するまで GPU 側を変えない。
pub fn details(bytes: &[u8], expected: &[Array]) -> Result<Vec<Vec<u8>>, String> {
    if bytes.len() > super::HEAVIEST {
        return Err("detail exceeds 48 MiB".into());
    }
    let pak = Pak::parse(bytes)?;
    let (_, arrays) = layout(&pak, true)?;
    if arrays != expected {
        return Err("detail does not match base".into());
    }
    images(&pak, &arrays, true)
}

pub fn check_detail(pak: &Pak<'_>) -> Result<(), String> {
    let (_, arrays) = layout(pak, true)?;
    images(pak, &arrays, true).map(drop)
}

impl Art {
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        let pak = Pak::parse(bytes)?;
        let (kind, arrays) = layout(&pak, false)?;
        let limit = if kind == CAR { 10_000_000 } else { 24_000_000 };
        if bytes.len() > limit {
            return Err(format!("art exceeds {limit} bytes"));
        }
        let mut tables = Vec::new();
        for (i, set) in arrays.as_chunks::<3>().0.iter().enumerate() {
            let materials =
                unpack::<Material>(&read(&pak, &table_name(i), 256 * size_of::<Material>())?)?;
            for mat in &materials {
                if mat.params.iter().any(|v| !v.is_finite())
                    || !mat.emission.is_finite()
                    || set
                        .iter()
                        .zip(mat.layers)
                        .any(|(array, layer)| u32::from(layer) >= array.layers)
                {
                    return Err("invalid material".into());
                }
            }
            tables.push(materials);
        }
        let geometry = Geometry {
            vertices: unpack(&read(&pak, "vertices.mesh", 48 << 20)?)?,
            indices: unpack(&read(&pak, "indices.mesh", 16 << 20)?)?,
            groups: unpack(&read(&pak, "groups.mesh", 256 * size_of::<Group>())?)?,
        };
        geometry.validate(tables[0].len())?;
        if kind == CAR && geometry.groups.iter().any(|g| g.role >= 8) {
            return Err("invalid car part".into());
        }
        let images = images(&pak, &arrays, false)?;
        Ok(Self {
            kind,
            geometry,
            tables,
            arrays,
            images,
        })
    }
}
impl Geometry {
    pub fn validate(&self, materials: usize) -> Result<(), String> {
        if self.vertices.is_empty()
            || self.indices.is_empty()
            || self.groups.is_empty()
            || self.vertices.iter().any(|v| {
                usize::from(v.color[3]) >= materials
                    || v.position.iter().chain(&v.uv).any(|n| !n.is_finite())
            })
            || self
                .indices
                .iter()
                .any(|&n| n as usize >= self.vertices.len())
        {
            return Err("invalid geometry".into());
        }
        let mut next = 0usize;
        for g in &self.groups {
            if g.first as usize != next
                || g.count == 0
                || !g.count.is_multiple_of(3)
                || !(1..=15).contains(&g.lod_mask)
                || g.role > 8
                || g.alpha > 2
                || (0..3)
                    .any(|i| !g.min[i].is_finite() || !g.max[i].is_finite() || g.min[i] > g.max[i])
                || g.count as usize > self.indices.len() - next
            {
                return Err("invalid drawing range".into());
            }
            next += g.count as usize;
        }
        if next != self.indices.len() {
            return Err("incomplete drawing ranges".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vertex_and_material_match_shader() {
        assert_eq!(size_of::<Vertex>(), 32);
        assert_eq!(size_of::<Material>(), 32);
        assert_eq!(std::mem::offset_of!(Vertex, uv), 20);
        assert_eq!(std::mem::offset_of!(Material, params), 16);
    }
    #[test]
    fn rejects_invalid_indices_and_materials() {
        let mut mesh = Geometry {
            vertices: vec![Vertex::zeroed(); 3],
            indices: vec![2, 1, 0],
            groups: vec![Group {
                count: 3,
                lod_mask: 1,
                ..Group::zeroed()
            }],
        };
        mesh.validate(1).unwrap();
        mesh.indices[2] = 3;
        assert!(mesh.validate(1).is_err());
        mesh.indices[2] = 0;
        mesh.groups[0].count = u32::MAX;
        assert!(mesh.validate(1).is_err());
        mesh.groups[0].count = 3;
        mesh.vertices[0].color[3] = 1;
        assert!(mesh.validate(1).is_err());
    }
    #[test]
    fn mip_budget_uses_padded_bc_blocks() {
        let a = Array {
            format: BC1,
            size: 2048,
            layers: 2,
            ..Array::zeroed()
        };
        assert_eq!(a.mips(true), 0..2);
        assert_eq!(a.mips(false), 2..12);
        assert_eq!(a.bytes(false), 349_552);
        assert_eq!(a.bytes(true), 5_242_880);
        assert_eq!(a.level_bytes(11), 16);
        assert!(Array { size: 0, ..a }.validate(0).is_err());
        assert!(Array { layers: 129, ..a }.validate(0).is_err());
    }
    #[test]
    fn wrong_hi_cannot_replace_base() {
        let a = Array {
            format: BC1,
            size: 1024,
            layers: 1,
            ..Array::zeroed()
        };
        let mut set = [
            a,
            Array {
                format: BC5,
                size: 512,
                ..a
            },
            Array { size: 512, ..a },
        ];
        let data = vec![42; a.bytes(true)];
        set[0].hi_crc = sum(&data);
        let bytes =
            crate::build(&[(DETAIL, &header(CAR, &set)), ("image-0.tex", &data)], 11).unwrap();
        let high = details(&bytes, &set).unwrap();
        assert_eq!(high[0], data);
        assert!(high[1].is_empty());
        set[0].base_crc = 30;
        assert!(details(&bytes, &set).is_err());
    }
}
