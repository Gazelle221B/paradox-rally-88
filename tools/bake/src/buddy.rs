//! Offline conversion of the authorized default passenger.
use crate::{Result, bounded, tex};
use image::{
    Rgba, RgbaImage,
    imageops::{self, FilterType},
};
use pak::buddy::{self, Buddy};
use pr88_import::{AlphaMode, Avatar};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
};

pub(super) fn run(path: &Path, list: bool) -> Result<()> {
    let cfg: Value = serde_json::from_slice(&bounded(path, 2 << 20)?).map_err(|e| e.to_string())?;
    let root = path.parent().unwrap_or(Path::new("."));
    let model = std::env::var_os("PR88_TEST_AVATAR")
        .map(std::path::PathBuf::from)
        .or_else(|| cfg["model"].as_str().map(|p| root.join(p)))
        .ok_or("model is required")?;
    let avatar = pr88_import::read_default_vrm(&bounded(&model, 50 << 20)?)?;
    if list {
        println!(
            "nodes={} joints={} materials={} images={} springs={} colliders={}",
            avatar.nodes.len(),
            avatar.joints.len(),
            avatar.model.materials.len(),
            avatar.model.images.len(),
            avatar.springs.len(),
            avatar.colliders.len()
        );
        for (i, p) in avatar.parts.iter().enumerate() {
            println!(
                "part {i} node={} triangles={} morphs={} material={:?}",
                avatar.nodes[p.node].name,
                p.indices.len() / 3,
                p.morphs.len(),
                p.material
            )
        }
        for (name, binds) in &avatar.expressions {
            println!("expression {name}: {} bindings", binds.len())
        }
        return Ok(());
    }
    let folder = std::env::var_os("PR88_ART_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| cfg["out"].as_str().map(|p| root.join(p)))
        .ok_or("out is required")?;
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let paths = [
        folder.join("buddy-default.pak"),
        folder.join("buddy-default-hi.pak"),
    ];
    if paths.iter().any(|p| p.exists()) {
        return Err("buddy output already exists".into());
    }
    let mut keep = BTreeMap::new();
    for (name, share) in cfg["keep"].as_object().into_iter().flatten() {
        let share = share
            .as_f64()
            .filter(|x| (0. ..=1.).contains(x))
            .ok_or("keep must be between 0 and 1")?;
        if !avatar.nodes.iter().any(|n| n.name == *name) {
            return Err(format!("keep names an unknown node: {name}"));
        }
        keep.insert(name.clone(), share);
    }
    let (b, hi) = convert(&avatar, &keep)?;
    let (base, high) = b.write(&hi)?;
    for (path, bytes) in paths.iter().zip([&base, &high]) {
        fs::File::create_new(path)
            .and_then(|mut f| f.write_all(bytes))
            .map_err(|e| e.to_string())?;
    }
    println!(
        "buddy triangles={} vertices={} joints={} layers={} basic={} detail={}",
        b.indices.len() / 3,
        b.positions.len(),
        b.rig.joints.len(),
        b.layers,
        base.len(),
        high.len()
    );
    Ok(())
}

fn trace() -> bool {
    std::env::var_os("PR88_BAKE_TRACE").is_some()
}
/// `keep` は、節の名前ごとに残す三角形の割合。書かれていない部品は、残りを同じ割合で分ける。
fn selected(a: &Avatar, keep: &BTreeMap<String, f64>) -> Result<Vec<Vec<u32>>> {
    let mut locks = vec![false; a.vertices.len()];
    for p in &a.parts {
        for morph in &p.morphs {
            for d in morph {
                if d.position.iter().any(|x| x.abs() > 0.000001) {
                    locks[d.vertex as usize] = true
                }
            }
        }
    }
    let fixed: usize = a
        .parts
        .iter()
        .filter(|p| {
            p.morphs.iter().any(|m| {
                m.iter()
                    .any(|d| d.position.iter().any(|x| x.abs() > 0.000001))
            })
        })
        .map(|p| p.indices.len() / 3)
        .sum();
    let total: usize = a.parts.iter().map(|p| p.indices.len() / 3).sum();
    if fixed > buddy::MAX_TRIANGLES {
        return Err(format!("expression meshes alone exceed budget: {fixed}"));
    }
    let named: Vec<_> = a
        .parts
        .iter()
        .map(|p| keep.get(&a.nodes[p.node].name).copied())
        .collect();
    let (mut promised, mut open) = (0., total - fixed);
    for (p, share) in a.parts.iter().zip(&named) {
        if let Some(share) = share
            && !p.indices.iter().any(|i| locks[*i as usize])
        {
            promised += (p.indices.len() / 3) as f64 * share;
            open -= p.indices.len() / 3;
        }
    }
    let left = (buddy::MAX_TRIANGLES - fixed) as f64 - promised;
    if left < 0. {
        return Err("keep asks for more triangles than the budget".into());
    }
    let ratio = (left / open.max(1) as f64).min(1.) * 0.88;
    let mut out = Vec::new();
    for (p, share) in a.parts.iter().zip(named) {
        if p.indices.len() < 6 || p.indices.iter().any(|i| locks[*i as usize]) {
            out.push(p.indices.clone());
            continue;
        }
        let target = ((p.indices.len() as f64 * share.unwrap_or(ratio)) as usize / 3 * 3).max(3);
        // 使う頂点だけを渡す。ほかの部品にある同じ位置の頂点まで渡すと、
        // 複雑な継ぎ目と見なされて、減らせなくなる。
        let used: Vec<u32> = p
            .indices
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let local: Vec<u32> = p
            .indices
            .iter()
            .map(|i| used.binary_search(i).unwrap_or(0) as u32)
            .collect();
        let source = || used.iter().map(|i| &a.vertices[*i as usize]);
        let positions: Vec<_> = source().map(|v| v.position).collect();
        let attrs: Vec<f32> = source()
            .flat_map(|v| {
                v.uv.into_iter()
                    .chain(v.weights)
                    .chain(v.joints.map(|j| j as f32))
            })
            .collect();
        let adapter = meshopt::VertexDataAdapter::new(bytemuck::cast_slice(&positions), 12, 0)
            .map_err(|e| e.to_string())?;
        let free = vec![false; used.len()];
        let mut reduced = local.clone();
        // 継ぎ目をまたいで減らすと、細い所に穴が開く。まず継ぎ目を守り、届かないときだけ緩める。
        use meshopt::SimplifyOptions as Mode;
        for (mode, error) in [
            (Mode::None, 0.01),
            (Mode::None, 0.05),
            (Mode::None, 0.2),
            (Mode::Permissive, 0.05),
            (Mode::Permissive, 1.),
        ] {
            let next = meshopt::simplify_with_attributes_and_locks(
                &local,
                &adapter,
                &attrs,
                &[0.1, 0.1, 0.5, 0.5, 0.5, 0.5, 2., 2., 2., 2.],
                40,
                &free,
                target,
                error,
                mode,
                None,
            );
            if next.len() < reduced.len() {
                reduced = next;
            }
            if trace() {
                eprintln!(
                    "{} {mode:?} {error} {} target {} -> {}",
                    a.nodes[p.node].name,
                    local.len() / 3,
                    target / 3,
                    reduced.len() / 3
                );
            }
            if reduced.len() <= target + target / 20 + 3 {
                break;
            }
        }
        out.push(reduced.into_iter().map(|i| used[i as usize]).collect());
    }
    if out.iter().map(|i| i.len() / 3).sum::<usize>() > buddy::MAX_TRIANGLES {
        let counts: Vec<_> = out.iter().map(|i| i.len() / 3).collect();
        return Err(format!(
            "cannot reduce avatar within triangle budget: {counts:?}"
        ));
    }
    Ok(out)
}

pub(super) fn convert(a: &Avatar, keep: &BTreeMap<String, f64>) -> Result<(Buddy, Vec<u8>)> {
    let selected = selected(a, keep)?;
    let mut b = Buddy::default();
    b.rig.nodes = a
        .nodes
        .iter()
        .map(|n| buddy::Node {
            parent: n.parent,
            local: n.local,
        })
        .collect();
    b.rig.humanoid = a.humanoid.clone();
    b.rig.orientation = a.orientation;
    b.rig.credit = buddy::CREDIT.into();
    let used: BTreeSet<_> = selected
        .iter()
        .flatten()
        .flat_map(|i| {
            let v = &a.vertices[*i as usize];
            v.joints
                .into_iter()
                .zip(v.weights)
                .filter_map(|(j, w)| (w > 0.).then_some(j as usize))
        })
        .collect();
    if used.len() > buddy::MAX_JOINTS {
        return Err("avatar uses more than 256 joints".into());
    }
    let joints: BTreeMap<_, _> = used
        .iter()
        .enumerate()
        .map(|(i, j)| (*j, i as u8))
        .collect();
    b.rig.joints = used
        .iter()
        .map(|i| {
            let j = &a.joints[*i];
            buddy::Joint {
                node: j.node,
                inverse_bind: j.inverse_bind,
            }
        })
        .collect();
    b.rig.colliders = a
        .colliders
        .iter()
        .map(|c| buddy::Collider {
            node: c.node,
            offset: c.offset,
            radius: c.radius,
        })
        .collect();
    b.rig.springs = a
        .springs
        .iter()
        .map(|s| buddy::Spring {
            node: s.node,
            stiffness: s.stiffness,
            drag: s.drag,
            gravity: s.gravity,
            radius: s.radius,
            colliders: s.colliders.clone(),
        })
        .collect();
    let ids: BTreeSet<_> = a
        .model
        .materials
        .iter()
        .filter_map(|m| m.base_texture.map(|t| t.image))
        .collect();
    let mut ids: Vec<_> = ids.into_iter().collect();
    ids.sort_by_key(|id| std::cmp::Reverse(a.model.images[*id].bytes.len()));
    let solo = if ids.len() < 8 { ids.len() } else { 6 };
    // Largest maps retain a full layer; small maps share padded quadrants.
    let mut images = BTreeMap::<usize, (usize, u32, u32, u32)>::new();
    for (slot, id) in ids.into_iter().chain([usize::MAX]).enumerate() {
        let tile = slot.saturating_sub(solo);
        let entry = if slot < solo {
            (slot, 0, 0, 1024)
        } else {
            (
                solo + tile / 4,
                (tile % 2) as u32 * 512,
                (tile / 2 % 2) as u32 * 512,
                512,
            )
        };
        images.insert(id, entry);
    }
    let white = images[&usize::MAX];
    b.layers = (images.values().map(|v| v.0).max().unwrap_or(0) + 1) as u32;
    if b.layers > 8 {
        return Err("more than eight color texture layers".into());
    }
    let mut atlases = vec![RgbaImage::from_pixel(1024, 1024, Rgba([255; 4])); b.layers as usize];
    for (id, &(layer, x, y, cell)) in &images {
        if *id == usize::MAX {
            continue;
        }
        let rgba = tex::decode(&a.model.images[*id].bytes)?;
        let sized = imageops::resize(&rgba, cell - 8, cell - 8, FilterType::Lanczos3);
        for yy in 0..cell {
            for xx in 0..cell {
                let px = sized.get_pixel(
                    xx.saturating_sub(4).min(cell - 9),
                    yy.saturating_sub(4).min(cell - 9),
                );
                atlases[layer].put_pixel(x + xx, y + yy, *px);
            }
        }
    }
    let mut hi = Vec::new();
    for atlas in atlases {
        let t = tex::texture(&atlas, 1024, tex::Format::Bc7, tex::Space::Srgb)?;
        for (i, l) in t.levels.iter().enumerate() {
            if i == 0 {
                hi.extend(&l.bytes)
            } else {
                b.tex.extend(&l.bytes)
            }
        }
    }
    b.materials = a
        .model
        .materials
        .iter()
        .enumerate()
        .map(|(i, m)| buddy::Material {
            color: m.base_color,
            shade: a.toon.get(i).map_or([0.65, 0.61, 0.73, 1.], |t| {
                [t.shade[0], t.shade[1], t.shade[2], 1.]
            }),
            glow: [m.emissive[0], m.emissive[1], m.emissive[2], 1.],
            layer: m
                .base_texture
                .map_or(white.0 as u32, |t| images[&t.image].0 as u32),
            alpha: match m.alpha_mode {
                AlphaMode::Opaque => 0,
                AlphaMode::Mask => 1,
                AlphaMode::Blend => 2,
            },
            cutoff: m.alpha_cutoff,
            rim: a
                .toon
                .get(i)
                .map_or(0.12, |t| t.rim.into_iter().fold(0., f32::max).clamp(0., 1.)),
        })
        .collect();
    let default_material = b.materials.len() as u32;
    b.materials.push(buddy::Material {
        color: [1.; 4],
        shade: [0.65, 0.61, 0.73, 1.],
        glow: [0.; 4],
        layer: white.0 as u32,
        alpha: 0,
        cutoff: 0.5,
        rim: 0.12,
    });
    let mut remap = BTreeMap::new();
    let mut blended = Vec::new();
    for (part, indices) in a.parts.iter().zip(&selected) {
        let mat = part.material.map_or(default_material, |m| m as u32);
        let blend = b.materials[mat as usize].alpha == 2;
        for source in indices {
            let index = if let Some(i) = remap.get(source) {
                *i
            } else {
                let v = &a.vertices[*source as usize];
                let i = b.positions.len() as u32;
                let mut uv = [
                    (white.1 + white.3 / 2) as f32 / 1024.,
                    (white.2 + white.3 / 2) as f32 / 1024.,
                ];
                if let Some(t) = part
                    .material
                    .and_then(|m| a.model.materials[m].base_texture)
                {
                    let (_, x, y, cell) = images[&t.image];
                    uv = [
                        ((x + 4) as f32 + v.uv[0] * (cell - 8) as f32) / 1024.,
                        ((y + 4) as f32 + v.uv[1] * (cell - 8) as f32) / 1024.,
                    ];
                }
                let mut weights = v.weights.map(|w| (w * 65535.).round() as u16);
                let sum: i32 = weights.iter().map(|x| i32::from(*x)).sum();
                let max = v
                    .weights
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .map_or(0, |x| x.0);
                weights[max] = (i32::from(weights[max]) + 65535 - sum).clamp(0, 65535) as u16;
                b.positions.push(v.position);
                b.vertices.push(buddy::Vertex {
                    uv,
                    joints: std::array::from_fn(|k| {
                        joints.get(&(v.joints[k] as usize)).copied().unwrap_or(0)
                    }),
                    weights,
                    normal: {
                        let n = v.normal.map(|x| (x * 127.).round() as i8);
                        [n[0], n[1], n[2], 0]
                    },
                    material: mat,
                    reserved: 0,
                });
                remap.insert(*source, i);
                i
            };
            if blend {
                blended.push(index)
            } else {
                b.indices.push(index)
            }
        }
    }
    b.blend_start = b.indices.len() as u32;
    b.indices.extend(blended);
    for (name, binds) in &a.expressions {
        let mut deltas = BTreeMap::<u32, [f32; 3]>::new();
        for bind in binds {
            for d in &a.parts[bind.part].morphs[bind.target] {
                if let Some(v) = remap.get(&d.vertex) {
                    let p = deltas.entry(*v).or_default();
                    for (p, d) in p.iter_mut().zip(d.position) {
                        *p += d * bind.weight
                    }
                }
            }
        }
        b.rig.expressions.insert(
            name.clone(),
            deltas
                .into_iter()
                .filter(|(_, p)| p.iter().any(|x| x.abs() > 0.000001))
                .map(|(vertex, position)| buddy::Delta { vertex, position })
                .collect(),
        );
    }
    Ok((b, hi))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pr88_import::{Model, avatar::*};
    fn triangle() -> Avatar {
        Avatar {
            toon: vec![],
            model: Model {
                vertices: vec![],
                indices: vec![],
                parts: vec![],
                materials: vec![],
                images: vec![],
            },
            vertices: [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]
                .into_iter()
                .map(|position| SkinVertex {
                    position,
                    normal: [0., 0., 1.],
                    uv: [0.; 2],
                    joints: [0; 4],
                    weights: [1., 0., 0., 0.],
                })
                .collect(),
            parts: vec![AvatarPart {
                node: 0,
                vertices: 0..3,
                indices: vec![0, 1, 2],
                material: None,
                morphs: vec![vec![MorphDelta {
                    vertex: 2,
                    position: [0., 0.01, 0.],
                    normal: [0.; 3],
                }]],
            }],
            nodes: vec![Node {
                name: "head".into(),
                parent: None,
                local: glam::Mat4::IDENTITY.to_cols_array_2d(),
            }],
            joints: vec![Joint {
                node: 0,
                inverse_bind: glam::Mat4::IDENTITY.to_cols_array_2d(),
            }],
            humanoid: BTreeMap::from([("head".into(), 0)]),
            expressions: BTreeMap::from([(
                "aa".into(),
                vec![MorphBind {
                    part: 0,
                    target: 0,
                    weight: 1.,
                }],
            )]),
            springs: vec![],
            colliders: vec![],
            title: "fixture".into(),
            author: "tests".into(),
            orientation: glam::Mat4::IDENTITY.to_cols_array_2d(),
        }
    }
    #[test]
    fn expression_mesh_keeps_its_authored_triangles() {
        let a = triangle();
        assert_eq!(selected(&a, &BTreeMap::new()).unwrap(), vec![vec![0, 1, 2]]);
    }
    #[test]
    fn an_expression_mesh_over_budget_is_rejected() {
        let mut a = triangle();
        a.parts[0].indices = [0, 1, 2].repeat(50001);
        assert!(
            selected(&a, &BTreeMap::new())
                .unwrap_err()
                .contains("expression meshes")
        );
    }
    #[test]
    #[ignore = "authorized local VRM is required"]
    fn default_avatar_bakes_and_roundtrips() {
        let path = std::env::var("PR88_TEST_AVATAR").unwrap();
        let a = pr88_import::read_default_vrm(&fs::read(path).unwrap()).unwrap();
        let (b, hi) = convert(&a, &BTreeMap::new()).unwrap();
        let original: BTreeSet<_> = a
            .vertices
            .iter()
            .map(|v| v.position.map(f32::to_bits))
            .collect();
        assert!(
            b.positions
                .iter()
                .all(|v| original.contains(&v.map(f32::to_bits)))
        );
        let picked = selected(&a, &BTreeMap::new()).unwrap();
        for (part, indices) in a.parts.iter().zip(picked) {
            if !part.morphs.is_empty() {
                assert_eq!(part.indices, indices)
            }
        }
        assert!(b.indices.len() / 3 <= 50000);
        assert!(b.rig.joints.len() <= 256);
        assert!(b.layers <= 8);
        assert!(
            b.vertices
                .iter()
                .all(|v| v.weights.iter().map(|w| u32::from(*w)).sum::<u32>() == 65535)
        );
        for vowel in ["aa", "ih", "ou", "ee", "oh"] {
            assert!(!b.rig.expressions[vowel].is_empty());
        }
        let (base, detail) = b.write(&hi).unwrap();
        let read = Buddy::read(&base).unwrap();
        assert_eq!(read.positions, b.positions);
        assert_eq!(read.detail(&detail).unwrap(), hi);
        println!(
            "buddy test triangles={} vertices={} joints={} layers={} base={} high={}",
            b.indices.len() / 3,
            b.positions.len(),
            b.rig.joints.len(),
            b.layers,
            base.len(),
            detail.len()
        );
    }
}
