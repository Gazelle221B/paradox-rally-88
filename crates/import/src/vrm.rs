use crate::avatar::*;
use glam::Mat4;
use serde_json::Value;
use std::collections::BTreeMap;
type Result<T> = std::result::Result<T, String>;
pub(super) fn idx(v: &Value, n: usize) -> Result<usize> {
    let i = v.as_u64().ok_or("missing index")? as usize;
    if i >= n {
        Err("index outside array".into())
    } else {
        Ok(i)
    }
}
fn finite(v: &[f32]) -> Result<()> {
    if v.iter().all(|f| f.is_finite()) {
        Ok(())
    } else {
        Err("nonfinite value".into())
    }
}
pub(super) fn arr3(v: &Value) -> Result<[f32; 3]> {
    let a = v.as_array().ok_or("expected vector")?;
    if a.len() != 3 {
        return Err("expected vector3".into());
    }
    let mut o = [0.; 3];
    for i in 0..3 {
        o[i] = a[i].as_f64().ok_or("expected number")? as f32;
    }
    finite(&o)?;
    Ok(o)
}
pub(super) fn num(v: &Value, d: f32) -> Result<f32> {
    if v.is_null() {
        return Ok(d);
    }
    let x = v.as_f64().ok_or("expected number")? as f32;
    finite(&[x])?;
    Ok(x)
}
fn name(s: &str) -> String {
    match s.to_lowercase().as_str() {
        "a" => "aa",
        "i" => "ih",
        "u" => "ou",
        "e" => "ee",
        "o" => "oh",
        "joy" => "happy",
        "sorrow" => "sad",
        "fun" => "relaxed",
        _ => s,
    }
    .into()
}
fn custom_name(s: &str) -> String {
    let raw = s
        .strip_prefix("vrc.v_")
        .or_else(|| s.strip_prefix("viseme_"))
        .unwrap_or(s);
    let suffix = match raw.to_ascii_lowercase().as_str() {
        "sil" => "sil",
        "pp" => "PP",
        "ff" => "FF",
        "th" => "TH",
        "dd" => "DD",
        "kk" => "KK",
        "ch" => "CH",
        "ss" => "SS",
        "nn" => "NN",
        "rr" => "RR",
        "aa" => "AA",
        "ee" | "e" => "E",
        "ih" | "i" => "I",
        "oh" | "o" => "O",
        "ou" | "u" => "U",
        _ => return s.into(),
    };
    format!("viseme_{suffix}")
}
pub fn read_vrm(bytes: &[u8]) -> Result<Avatar> {
    read(bytes, 128)
}
/// Offline, authored default only. Ailis has 163 source collider spheres.
/// Runtime simulation must still limit the active colliders to its own budget.
pub fn read_default_vrm(bytes: &[u8]) -> Result<Avatar> {
    read(bytes, 256)
}
fn read(bytes: &[u8], collider_limit: usize) -> Result<Avatar> {
    if bytes.len() > 50 * 1024 * 1024 || bytes.len() < 20 {
        return Err("VRM size limit".into());
    }
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    if len > 8 * 1024 * 1024 || !len.is_multiple_of(4) {
        return Err("VRM JSON limit".into());
    }
    let json: Value = serde_json::from_slice(bytes.get(20..20 + len).ok_or("truncated JSON")?)
        .map_err(|_| "invalid JSON")?;
    let old = &json["extensions"]["VRM"];
    let new = &json["extensions"]["VRMC_vrm"];
    let v0 = !old.is_null();
    if v0 == !new.is_null() {
        return Err("expected one VRM version".into());
    }
    for (key, max) in [
        ("nodes", 2048),
        ("meshes", 256),
        ("accessors", 16384),
        ("images", 128),
        ("materials", 128),
        ("skins", 64),
    ] {
        if json[key].as_array().map_or(0, Vec::len) > max {
            return Err(format!("{key} limit"));
        }
    }
    let accessors = json["accessors"].as_array().map_or(0, Vec::len);
    for mesh in json["meshes"].as_array().into_iter().flatten() {
        for primitive in mesh["primitives"].as_array().into_iter().flatten() {
            idx(&primitive["attributes"]["POSITION"], accessors)?;
        }
    }
    let g = crate::parse(bytes)?;
    let st = crate::inspect(bytes)?;
    if st.vertices > 1_000_000 || st.triangles > 2_000_000 || st.primitives > 512 {
        return Err("VRM geometry limit".into());
    }
    let blob = g.blob.as_ref().ok_or("missing binary")?;
    for view in g.views() {
        let end = view
            .offset()
            .checked_add(view.length())
            .ok_or("buffer view overflow")?;
        if end > blob.len() {
            return Err("buffer view outside binary".into());
        }
    }
    for a in g.accessors() {
        if let Some(v) = a.view() {
            let stride = v.stride().unwrap_or(a.size());
            let len = a
                .count()
                .checked_sub(1)
                .map_or(Some(0), |n| n.checked_mul(stride))
                .and_then(|n| n.checked_add(a.size()))
                .and_then(|n| n.checked_add(a.offset()))
                .ok_or("accessor overflow")?;
            if len > v.length() {
                return Err("accessor outside view".into());
            }
        }
        if let Some(s) = a.sparse() {
            let i = s.indices();
            let v = s.values();
            let n = s.count();
            if n > a.count()
                || i.offset()
                    .checked_add(
                        n.checked_mul(i.index_type().size())
                            .ok_or("sparse overflow")?,
                    )
                    .is_none_or(|e| e > i.view().length())
                || v.offset()
                    .checked_add(n.checked_mul(a.size()).ok_or("sparse overflow")?)
                    .is_none_or(|e| e > v.view().length())
            {
                return Err("sparse accessor bounds".into());
            }
        }
    }
    use gltf::accessor::{DataType as T, Dimensions as D};
    for mesh in g.meshes() {
        for p in mesh.primitives() {
            for (semantic, a) in p.attributes() {
                let valid = match semantic {
                    gltf::Semantic::Positions | gltf::Semantic::Normals => {
                        a.dimensions() == D::Vec3 && a.data_type() == T::F32
                    }
                    gltf::Semantic::Tangents => {
                        a.dimensions() == D::Vec4 && a.data_type() == T::F32
                    }
                    gltf::Semantic::TexCoords(_) => {
                        a.dimensions() == D::Vec2
                            && matches!(a.data_type(), T::F32 | T::U8 | T::U16)
                    }
                    gltf::Semantic::Colors(_) => {
                        matches!(a.dimensions(), D::Vec3 | D::Vec4)
                            && matches!(a.data_type(), T::F32 | T::U8 | T::U16)
                    }
                    gltf::Semantic::Joints(_) => {
                        a.dimensions() == D::Vec4 && matches!(a.data_type(), T::U8 | T::U16)
                    }
                    gltf::Semantic::Weights(_) => {
                        a.dimensions() == D::Vec4
                            && matches!(a.data_type(), T::F32 | T::U8 | T::U16)
                    }
                };
                if !valid {
                    return Err("invalid attribute type".into());
                }
            }
            if p.indices().is_some_and(|a| {
                a.dimensions() != D::Scalar || !matches!(a.data_type(), T::U8 | T::U16 | T::U32)
            }) {
                return Err("invalid index type".into());
            }
            for target in p.morph_targets() {
                for a in [target.positions(), target.normals(), target.tangents()]
                    .into_iter()
                    .flatten()
                {
                    if a.dimensions() != D::Vec3 || a.data_type() != T::F32 {
                        return Err("invalid morph type".into());
                    }
                }
            }
        }
    }
    for skin in g.skins() {
        if skin
            .inverse_bind_matrices()
            .is_some_and(|a| a.dimensions() != D::Mat4 || a.data_type() != T::F32)
        {
            return Err("invalid inverse bind type".into());
        }
    }
    let count = g.nodes().len();
    let mut nodes = Vec::new();
    let mut parents = vec![None; count];
    for n in g.nodes() {
        let local = n.transform().matrix();
        finite(bytemuck::cast_slice(&local))?;
        for c in n.children() {
            if parents[c.index()].replace(n.index()).is_some() {
                return Err("multiple node parents".into());
            }
        }
        nodes.push(Node {
            name: n.name().unwrap_or("").into(),
            parent: None,
            local,
        });
    }
    for i in 0..count {
        let mut p = Some(i);
        let mut seen = 0;
        while let Some(k) = p {
            seen += 1;
            if seen > count {
                return Err("node parent cycle".into());
            }
            p = parents[k];
        }
        nodes[i].parent = parents[i];
    }
    let vrm = if v0 { old } else { new };
    let mut humanoid = BTreeMap::new();
    if v0 {
        for bone in vrm["humanoid"]["humanBones"]
            .as_array()
            .ok_or("missing bones")?
        {
            let key = bone["bone"].as_str().ok_or("missing bone name")?;
            let id = idx(&bone["node"], count)?;
            if humanoid.insert(key.into(), id).is_some() {
                return Err("duplicate bone".into());
            }
        }
    } else {
        for (key, bone) in vrm["humanoid"]["humanBones"]
            .as_object()
            .ok_or("missing bones")?
        {
            humanoid.insert(key.clone(), idx(&bone["node"], count)?);
        }
    }
    for bone in [
        "hips",
        "spine",
        "head",
        "leftUpperArm",
        "leftLowerArm",
        "leftHand",
        "rightUpperArm",
        "rightLowerArm",
        "rightHand",
        "leftUpperLeg",
        "leftLowerLeg",
        "leftFoot",
        "rightUpperLeg",
        "rightLowerLeg",
        "rightFoot",
    ] {
        if !humanoid.contains_key(bone) {
            return Err(format!("missing humanoid bone {bone}"));
        }
    }
    let mut joints: Vec<Joint> = Vec::new();
    let mut skin_maps = Vec::new();
    for skin in g.skins() {
        let js: Vec<_> = skin.joints().collect();
        if js.len() > 512 {
            return Err("skin joints limit".into());
        }
        let binds: Vec<_> = skin
            .reader(|_| Some(blob.as_slice()))
            .read_inverse_bind_matrices()
            .map_or_else(
                || vec![Mat4::IDENTITY.to_cols_array_2d(); js.len()],
                Iterator::collect,
            );
        if binds.len() != js.len() {
            return Err("inverse bind count".into());
        }
        let mut map = Vec::new();
        for (node, bind) in js.iter().zip(binds) {
            finite(bytemuck::cast_slice(&bind))?;
            let pos = joints
                .iter()
                .position(|j| j.node == node.index() && j.inverse_bind == bind)
                .unwrap_or_else(|| {
                    joints.push(Joint {
                        node: node.index(),
                        inverse_bind: bind,
                    });
                    joints.len() - 1
                });
            map.push(pos as u16);
        }
        skin_maps.push(map);
    }
    if joints.len() > 256 {
        return Err("merged joints limit".into());
    }
    let mut vertices = Vec::new();
    let mut parts = Vec::new();
    let mut mesh_nodes = Vec::new();
    for node in g.nodes() {
        let Some(mesh) = node.mesh() else { continue };
        for prim in mesh.primitives() {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                return Err("only triangles supported".into());
            }
            let r = prim.reader(|_| Some(blob.as_slice()));
            let ps: Vec<_> = r.read_positions().ok_or("missing positions")?.collect();
            let n = ps.len();
            if vertices.len().checked_add(n).is_none_or(|s| s > 1_000_000) {
                return Err("instanced vertex limit".into());
            }
            let ns: Vec<_> = r
                .read_normals()
                .map_or_else(|| vec![[0., 1., 0.]; n], Iterator::collect);
            let uv: Vec<_> = r
                .read_tex_coords(0)
                .map_or_else(|| vec![[0.; 2]; n], |x| x.into_f32().collect());
            let js: Vec<_> = r
                .read_joints(0)
                .map_or_else(|| vec![[0; 4]; n], |x| x.into_u16().collect());
            let ws: Vec<_> = r
                .read_weights(0)
                .map_or_else(|| vec![[1., 0., 0., 0.]; n], |x| x.into_f32().collect());
            if [ns.len(), uv.len(), js.len(), ws.len()]
                .iter()
                .any(|&k| k != n)
            {
                return Err("attribute count mismatch".into());
            }
            let base = vertices.len();
            for i in 0..n {
                finite(&ps[i])?;
                finite(&ns[i])?;
                finite(&uv[i])?;
                finite(&ws[i])?;
                if ws[i].iter().any(|x| *x < 0.) {
                    return Err("negative weight".into());
                }
                let total: f32 = ws[i].iter().sum();
                if total <= 0. {
                    return Err("zero weights".into());
                }
                let mut ids = [0; 4];
                if let Some(skin) = node.skin() {
                    for k in 0..4 {
                        ids[k] = *skin_maps[skin.index()]
                            .get(js[i][k] as usize)
                            .ok_or("joint outside skin")?;
                    }
                }
                vertices.push(SkinVertex {
                    position: ps[i],
                    normal: ns[i],
                    uv: uv[i],
                    joints: ids,
                    weights: ws[i].map(|x| x / total),
                });
            }
            let indices: Vec<_> = r
                .read_indices()
                .map_or_else(|| (0..n as u32).collect(), |x| x.into_u32().collect());
            if !indices.len().is_multiple_of(3) || indices.iter().any(|&x| x as usize >= n) {
                return Err("invalid triangle indices".into());
            }
            let indices = indices.into_iter().map(|x| x + base as u32).collect();
            let mut morphs = Vec::new();
            for (dp, dn, _) in r.read_morph_targets() {
                let dp: Vec<_> = dp.map_or_else(|| vec![[0.; 3]; n], Iterator::collect);
                let dn: Vec<_> = dn.map_or_else(|| vec![[0.; 3]; n], Iterator::collect);
                if dp.len() != n || dn.len() != n {
                    return Err("morph count mismatch".into());
                }
                let mut deltas = Vec::new();
                for i in 0..n {
                    finite(&dp[i])?;
                    finite(&dn[i])?;
                    if dp[i] != [0.; 3] || dn[i] != [0.; 3] {
                        deltas.push(MorphDelta {
                            vertex: (base + i) as u32,
                            position: dp[i],
                            normal: dn[i],
                        });
                    }
                }
                morphs.push(deltas);
            }
            if morphs.len() > 2048 {
                return Err("morph limit".into());
            }
            parts.push(AvatarPart {
                node: node.index(),
                vertices: base..vertices.len(),
                indices,
                material: prim.material().index(),
                morphs,
            });
            mesh_nodes.push(mesh.index());
        }
    }
    let mut expressions: BTreeMap<String, Vec<MorphBind>> = BTreeMap::new();
    if v0 {
        for group in vrm["blendShapeMaster"]["blendShapeGroups"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let preset = group["presetName"]
                .as_str()
                .filter(|s| *s != "unknown")
                .or(group["name"].as_str())
                .unwrap_or("");
            let mut binds = Vec::new();
            for bind in group["binds"].as_array().into_iter().flatten() {
                let mesh = idx(&bind["mesh"], g.meshes().len())?;
                for (part, &m) in mesh_nodes.iter().enumerate() {
                    if m == mesh {
                        let target = idx(&bind["index"], parts[part].morphs.len())?;
                        binds.push(MorphBind {
                            part,
                            target,
                            weight: (num(&bind["weight"], 0.)? / 100.).clamp(0., 1.),
                        });
                    }
                }
            }
            expressions.insert(
                if group["presetName"].as_str().is_none_or(|s| s == "unknown") {
                    custom_name(preset)
                } else {
                    name(preset)
                },
                binds,
            );
        }
    } else {
        for category in ["preset", "custom"] {
            for (key, group) in vrm["expressions"][category]
                .as_object()
                .into_iter()
                .flatten()
            {
                let mut binds = Vec::new();
                for bind in group["morphTargetBinds"].as_array().into_iter().flatten() {
                    let node = idx(&bind["node"], count)?;
                    for (part, p) in parts.iter().enumerate() {
                        if p.node == node {
                            binds.push(MorphBind {
                                part,
                                target: idx(&bind["index"], p.morphs.len())?,
                                weight: num(&bind["weight"], 0.)?.clamp(0., 1.),
                            });
                        }
                    }
                }
                expressions.insert(
                    if category == "custom" {
                        custom_name(key)
                    } else {
                        name(key)
                    },
                    binds,
                );
            }
        }
    }
    let (springs, colliders) = super::vrm_spring::read(&json, count, v0, collider_limit)?;
    let meta = &vrm["meta"];
    let title = meta[if v0 { "title" } else { "name" }]
        .as_str()
        .unwrap_or("")
        .into();
    let author = if v0 {
        meta["author"].as_str().unwrap_or("").into()
    } else {
        meta["authors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let model = crate::read_glb(bytes)?;
    let mut toon = Vec::new();
    for i in 0..model.materials.len() {
        let props = if v0 {
            &vrm["materialProperties"][i]
        } else {
            &json["materials"][i]["extensions"]["VRMC_materials_mtoon"]
        };
        let vector = |key: &str, default: [f32; 3]| -> Result<[f32; 3]> {
            let v = if v0 {
                &props["vectorProperties"][key]
            } else {
                &props[key]
            };
            if v.is_null() {
                return Ok(default);
            }
            let a = v.as_array().ok_or("toon color")?;
            if a.len() < 3 {
                return Err("toon color length".into());
            }
            Ok([
                num(&a[0], default[0])?,
                num(&a[1], default[1])?,
                num(&a[2], default[2])?,
            ])
        };
        let scalar = |old: &str, new: &str, default| {
            num(
                if v0 {
                    &props["floatProperties"][old]
                } else {
                    &props[new]
                },
                default,
            )
        };
        toon.push(ToonMaterial {
            shade: vector(
                if v0 {
                    "_ShadeColor"
                } else {
                    "shadeColorFactor"
                },
                [0.7; 3],
            )?,
            rim: vector(
                if v0 {
                    "_RimColor"
                } else {
                    "parametricRimColorFactor"
                },
                [0.; 3],
            )?,
            shading_shift: scalar("_ShadeShift", "shadingShiftFactor", 0.)?,
            shading_toony: scalar("_ShadeToony", "shadingToonyFactor", 0.9)?,
            rim_power: scalar("_RimFresnelPower", "parametricRimFresnelPowerFactor", 1.)?,
            outline_width: scalar("_OutlineWidth", "outlineWidthFactor", 0.)?,
        });
    }
    Ok(Avatar {
        model,
        toon,
        vertices,
        parts,
        nodes,
        joints,
        humanoid,
        expressions,
        springs,
        colliders,
        title,
        author,
        orientation: if v0 {
            Mat4::from_rotation_y(std::f32::consts::PI)
        } else {
            Mat4::IDENTITY
        }
        .to_cols_array_2d(),
    })
}

#[cfg(test)]
#[path = "vrm_tests.rs"]
mod checks;
#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "requires authorized local VRM"]
    fn local_avatar() {
        let path = std::env::var("PR88_TEST_AVATAR").unwrap();
        let raw = std::fs::read(path).unwrap();
        assert!(
            super::read_vrm(&raw)
                .unwrap_err()
                .contains("collider limit")
        );
        let a = super::read_default_vrm(&raw).unwrap();
        println!(
            "avatar vertices {} parts {} joints {} expressions {} springs {} colliders {}",
            a.vertices.len(),
            a.parts.len(),
            a.joints.len(),
            a.expressions.len(),
            a.springs.len(),
            a.colliders.len()
        );
        for vowel in [
            "aa",
            "ih",
            "ou",
            "ee",
            "oh",
            "viseme_PP",
            "viseme_KK",
            "viseme_AA",
            "viseme_I",
            "viseme_U",
            "viseme_E",
            "viseme_O",
        ] {
            assert!(!a.expressions[vowel].is_empty());
        }
        assert_eq!(
            a.parts.iter().map(|p| p.indices.len() / 3).sum::<usize>(),
            215176
        );
    }
}
