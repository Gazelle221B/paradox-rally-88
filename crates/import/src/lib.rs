#![forbid(unsafe_code)]
//! Bounded, embedded GLB conversion. Authored topology is retained.
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Vec2, Vec3};
use std::ops::Range;

const MAX_BYTES: usize = 256 * 1024 * 1024;
const MAX_VERTICES: usize = 4_000_000;
const MAX_INDICES: usize = 12_000_000;
const MAX_NODES: usize = 32_768;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [i8; 4],
    pub tangent: [i8; 4],
    pub uv: [f32; 2],
    /// RGB is sRGB. Alpha stores the source material index (255 means default).
    pub color: [u8; 4],
}
#[derive(Debug)]
pub struct Part {
    pub node: String,
    pub mesh: String,
    pub parents: Vec<String>,
    pub material: Option<usize>,
    pub vertices: Range<usize>,
    pub indices: Range<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Texture {
    pub image: usize,
    pub tex_coord: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlphaMode {
    Opaque,
    Mask,
    Blend,
}
#[derive(Debug)]
pub struct Material {
    pub name: String,
    pub base_color: [f32; 4],
    pub base_texture: Option<Texture>,
    pub metallic: f32,
    pub roughness: f32,
    pub metallic_roughness_texture: Option<Texture>,
    pub normal_texture: Option<Texture>,
    pub normal_scale: f32,
    pub occlusion_texture: Option<Texture>,
    pub occlusion_strength: f32,
    pub emissive: [f32; 3],
    pub emissive_texture: Option<Texture>,
    pub alpha_mode: AlphaMode,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub unlit: bool,
}
#[derive(Debug)]
pub struct EncodedImage {
    pub name: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
}
#[derive(Debug)]
pub struct Model {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub parts: Vec<Part>,
    pub materials: Vec<Material>,
    pub images: Vec<EncodedImage>,
}
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub nodes: usize,
    pub meshes: usize,
    pub primitives: usize,
    pub vertices: usize,
    pub triangles: usize,
    pub materials: usize,
    pub images: usize,
    pub skins: usize,
}
fn parse(bytes: &[u8]) -> Result<gltf::Gltf, String> {
    if bytes.len() > MAX_BYTES || bytes.len() < 20 || &bytes[..4] != b"glTF" {
        return Err("expected embedded GLB within 256 MiB".into());
    }
    let g = gltf::Gltf::from_slice(bytes).map_err(|e| format!("invalid GLB: {e}"))?;
    if g.nodes().len() > MAX_NODES || g.materials().len() > 255 || g.images().len() > 4096 {
        return Err("GLB node or material limit exceeded".into());
    }
    let blob = g.blob.as_ref().ok_or("GLB has no binary chunk")?;
    for b in g.buffers() {
        if !matches!(b.source(), gltf::buffer::Source::Bin) || b.length() > blob.len() {
            return Err("only embedded binary buffers are supported".into());
        }
    }
    for image in g.images() {
        if !matches!(image.source(), gltf::image::Source::View { .. }) {
            return Err("external images are unsupported".into());
        }
    }
    Ok(g)
}
pub fn inspect(bytes: &[u8]) -> Result<Stats, String> {
    let g = parse(bytes)?;
    let mut s = Stats {
        nodes: g.nodes().len(),
        meshes: g.meshes().len(),
        materials: g.materials().len(),
        images: g.images().len(),
        skins: g.skins().len(),
        ..Stats::default()
    };
    for mesh in g.meshes() {
        for p in mesh.primitives() {
            s.primitives += 1;
            let n = p
                .get(&gltf::Semantic::Positions)
                .ok_or("primitive has no positions")?
                .count();
            s.vertices = s.vertices.checked_add(n).ok_or("vertex count overflow")?;
            let i = p.indices().map_or(n, |a| a.count());
            if p.mode() == gltf::mesh::Mode::Triangles {
                s.triangles += i / 3;
            }
            if s.vertices > MAX_VERTICES || i > MAX_INDICES {
                return Err("GLB geometry limit exceeded".into());
            }
        }
    }
    Ok(s)
}
fn texture(t: gltf::texture::Info<'_>) -> Texture {
    Texture {
        image: t.texture().source().index(),
        tex_coord: t.tex_coord(),
    }
}
fn pack(v: Vec3, w: i8) -> [i8; 4] {
    let v = (v.normalize_or_zero() * 127.).round();
    [v.x as i8, v.y as i8, v.z as i8, w]
}
fn srgb(x: f32) -> u8 {
    let x = x.clamp(0., 1.);
    let s = if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    };
    (s * 255.).round() as u8
}
pub fn read_glb(bytes: &[u8]) -> Result<Model, String> {
    inspect(bytes)?;
    let g = parse(bytes)?;
    let mut out = Model {
        vertices: Vec::new(),
        indices: Vec::new(),
        parts: Vec::new(),
        materials: Vec::new(),
        images: Vec::new(),
    };
    for m in g.materials() {
        let p = m.pbr_metallic_roughness();
        let norm = m.normal_texture();
        let occ = m.occlusion_texture();
        let strength = m.emissive_strength().unwrap_or(1.);
        out.materials.push(Material {
            name: m.name().unwrap_or("").into(),
            base_color: p.base_color_factor(),
            base_texture: p.base_color_texture().map(texture),
            metallic: p.metallic_factor(),
            roughness: p.roughness_factor(),
            metallic_roughness_texture: p.metallic_roughness_texture().map(texture),
            normal_scale: norm.as_ref().map_or(1., |t| t.scale()),
            normal_texture: norm.map(|t| Texture {
                image: t.texture().source().index(),
                tex_coord: t.tex_coord(),
            }),
            occlusion_strength: occ.as_ref().map_or(1., |t| t.strength()),
            occlusion_texture: occ.map(|t| Texture {
                image: t.texture().source().index(),
                tex_coord: t.tex_coord(),
            }),
            emissive: m.emissive_factor().map(|v| v * strength),
            emissive_texture: m.emissive_texture().map(texture),
            alpha_mode: match m.alpha_mode() {
                gltf::material::AlphaMode::Opaque => AlphaMode::Opaque,
                gltf::material::AlphaMode::Mask => AlphaMode::Mask,
                gltf::material::AlphaMode::Blend => AlphaMode::Blend,
            },
            alpha_cutoff: m.alpha_cutoff().unwrap_or(0.5),
            double_sided: m.double_sided(),
            unlit: m.unlit(),
        });
    }
    let blob = g.blob.as_ref().unwrap();
    let mut image_bytes = 0_usize;
    for im in g.images() {
        let gltf::image::Source::View { view, mime_type } = im.source() else {
            return Err("external image".into());
        };
        let end = view
            .offset()
            .checked_add(view.length())
            .ok_or("image bounds overflow")?;
        image_bytes = image_bytes
            .checked_add(view.length())
            .ok_or("image size overflow")?;
        if image_bytes > MAX_BYTES {
            return Err("combined image size exceeds 256 MiB".into());
        }
        let data = blob
            .get(view.offset()..end)
            .ok_or("image outside binary buffer")?;
        out.images.push(EncodedImage {
            name: im.name().unwrap_or("").into(),
            mime_type: mime_type.into(),
            bytes: data.to_vec(),
        });
    }
    let scene = g
        .default_scene()
        .or_else(|| g.scenes().next())
        .ok_or("GLB has no scene")?;
    let mut seen = vec![false; g.nodes().len()];
    for n in scene.nodes() {
        visit(
            n,
            Mat4::IDENTITY,
            &mut Vec::new(),
            blob,
            &mut seen,
            &mut out,
        )?;
    }
    if out.vertices.is_empty() {
        return Err("scene contains no triangle geometry".into());
    }
    Ok(out)
}
fn visit(
    node: gltf::Node<'_>,
    parent: Mat4,
    parents: &mut Vec<String>,
    blob: &[u8],
    seen: &mut [bool],
    out: &mut Model,
) -> Result<(), String> {
    if parents.len() > 128 || seen[node.index()] {
        return Err("cyclic, repeated or overly deep scene node".into());
    }
    seen[node.index()] = true;
    let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
    if !world.is_finite() || world.determinant().abs() < 1e-12 {
        return Err("singular or nonfinite node transform".into());
    }
    if let Some(mesh) = node.mesh() {
        // Static authored mesh pose only. Skin weights and animation are intentionally not evaluated.
        for p in mesh.primitives() {
            if p.mode() != gltf::mesh::Mode::Triangles {
                return Err("only authored triangle primitives are supported".into());
            }
            let reader = p.reader(|_| Some(blob));
            let positions: Vec<_> = reader.read_positions().ok_or("missing POSITION")?.collect();
            let count = positions.len();
            if count == 0
                || out
                    .vertices
                    .len()
                    .checked_add(count)
                    .is_none_or(|n| n > MAX_VERTICES)
            {
                return Err("vertex limit exceeded".into());
            }
            let ids: Vec<u32> = reader
                .read_indices()
                .map(|i| i.into_u32().collect())
                .unwrap_or_else(|| (0..count as u32).collect());
            if !ids.len().is_multiple_of(3)
                || out
                    .indices
                    .len()
                    .checked_add(ids.len())
                    .is_none_or(|n| n > MAX_INDICES)
                || ids.iter().any(|&i| i as usize >= count)
            {
                return Err("invalid triangle indices or index limit exceeded".into());
            }
            if positions.iter().flatten().any(|x| !x.is_finite()) {
                return Err("nonfinite vertex position".into());
            }
            let uv: Vec<_> = reader
                .read_tex_coords(0)
                .map(|v| v.into_f32().collect())
                .unwrap_or_else(|| vec![[0.; 2]; count]);
            let colors: Vec<_> = reader
                .read_colors(0)
                .map(|v| v.into_rgba_f32().collect())
                .unwrap_or_else(|| vec![[1.; 4]; count]);
            let mut normals: Vec<Vec3> = reader
                .read_normals()
                .map(|a| a.map(Vec3::from_array).collect())
                .unwrap_or_default();
            if normals.is_empty() {
                normals = vec![Vec3::ZERO; count];
                for t in ids.as_chunks::<3>().0 {
                    let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
                    let n = (Vec3::from_array(positions[b]) - Vec3::from_array(positions[a]))
                        .cross(Vec3::from_array(positions[c]) - Vec3::from_array(positions[a]));
                    for i in [a, b, c] {
                        normals[i] += n;
                    }
                }
            }
            let tangents: Option<Vec<_>> = reader.read_tangents().map(Iterator::collect);
            if normals.len() != count
                || uv.len() != count
                || colors.len() != count
                || tangents.as_ref().is_some_and(|a| a.len() != count)
            {
                return Err("attribute lengths differ".into());
            }
            if uv
                .iter()
                .flatten()
                .chain(colors.iter().flatten())
                .any(|v| !v.is_finite())
                || normals.iter().any(|v| !v.is_finite())
                || tangents
                    .as_ref()
                    .is_some_and(|a| a.iter().flatten().any(|v| !v.is_finite()))
            {
                return Err("nonfinite vertex attribute".into());
            }
            let normal_matrix = Mat3::from_mat4(world).inverse().transpose();
            let base = out.vertices.len();
            let start = out.indices.len();
            let mut ts = vec![Vec3::ZERO; count];
            let mut bs = ts.clone();
            if tangents.is_none() {
                for t in ids.as_chunks::<3>().0 {
                    let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
                    let e1 = Vec3::from_array(positions[b]) - Vec3::from_array(positions[a]);
                    let e2 = Vec3::from_array(positions[c]) - Vec3::from_array(positions[a]);
                    let u = Vec2::from_array(uv[b]) - Vec2::from_array(uv[a]);
                    let v = Vec2::from_array(uv[c]) - Vec2::from_array(uv[a]);
                    let det = u.x * v.y - u.y * v.x;
                    if det.abs() > 1e-12 {
                        for i in [a, b, c] {
                            ts[i] += (e1 * v.y - e2 * u.y) / det;
                            bs[i] += (e2 * u.x - e1 * v.x) / det;
                        }
                    }
                }
            }
            for i in 0..count {
                let mut n = (normal_matrix * normals[i]).normalize_or_zero();
                if n.length_squared() < 0.5 {
                    n = Vec3::Y;
                }
                let (t, sign) = if let Some(t) = &tangents {
                    (
                        world.transform_vector3(Vec3::new(t[i][0], t[i][1], t[i][2])),
                        t[i][3] * world.determinant().signum(),
                    )
                } else {
                    let t = world.transform_vector3(ts[i]);
                    let b = world.transform_vector3(bs[i]);
                    (t, if n.cross(t).dot(b) < 0. { -1. } else { 1. })
                };
                let mut t = (t - n * n.dot(t)).normalize_or_zero();
                if t.length_squared() < 0.5 {
                    t = n.any_orthonormal_vector();
                }
                let position = world.transform_point3(Vec3::from_array(positions[i]));
                if !position.is_finite() {
                    return Err("transformed position is nonfinite".into());
                }
                out.vertices.push(Vertex {
                    position: position.to_array(),
                    normal: pack(n, 0),
                    tangent: pack(t, if sign < 0. { -127 } else { 127 }),
                    uv: uv[i],
                    color: [
                        srgb(colors[i][0]),
                        srgb(colors[i][1]),
                        srgb(colors[i][2]),
                        p.material().index().map_or(255, |v| v as u8),
                    ],
                });
            }
            out.indices.extend(ids.iter().map(|&i| i + base as u32));
            out.parts.push(Part {
                node: node.name().unwrap_or("").into(),
                mesh: mesh.name().unwrap_or("").into(),
                parents: parents.clone(),
                material: p.material().index(),
                vertices: base..out.vertices.len(),
                indices: start..out.indices.len(),
            });
        }
    }
    parents.push(node.name().unwrap_or("").into());
    for child in node.children() {
        visit(child, world, parents, blob, seen, out)?;
    }
    parents.pop();
    Ok(())
}

#[cfg(test)]
mod tests;

pub mod avatar;
mod vrm;
pub use avatar::Avatar;
pub use vrm::{read_default_vrm, read_vrm};

mod vrm_spring;
