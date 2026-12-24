//! 材質をモデル単位の画像配列へまとめる。元の画像は再利用し、材質番号は変えない。
use crate::tex::{self, Format, Space};
use image::{Rgba, RgbaImage};
use pak::art::Material;
use pr88_import::{AlphaMode, Model};
use serde_json::Value;
use std::collections::HashMap;

pub struct Set {
    pub base: Vec<tex::Texture>,
    pub normal: Vec<tex::Texture>,
    pub arm: Vec<tex::Texture>,
    pub table: Vec<Material>,
}
fn byte(x: f32) -> u8 {
    (x.clamp(0., 1.) * 255.).round() as u8
}
fn checked_size(size: u32) -> Result<(), String> {
    if !(2..=2048).contains(&size) || !size.is_power_of_two() {
        return Err("材質の大きさは2〜2048の2の累乗です".into());
    }
    Ok(())
}
fn source(index: Option<pr88_import::Texture>, m: &Model) -> Result<Option<usize>, String> {
    index
        .map(|t| {
            if t.tex_coord != 0 || t.image >= m.images.len() {
                return Err("材質の画像またはUV番号が不正です".into());
            }
            Ok(t.image)
        })
        .transpose()
}
fn layer<T: PartialEq>(keys: &mut Vec<T>, key: T) -> Result<(u8, bool), String> {
    if let Some(index) = keys.iter().position(|k| *k == key) {
        return Ok((index as u8, false));
    }
    if keys.len() >= 256 {
        return Err("画像配列が256枚を超えました".into());
    }
    let index = keys.len() as u8;
    keys.push(key);
    Ok((index, true))
}
fn image(images: &HashMap<usize, RgbaImage>, i: Option<usize>) -> Option<&RgbaImage> {
    i.and_then(|i| images.get(&i))
}
fn flag(role: &str) -> u8 {
    match role {
        "paint" => 1,
        "glass" => 2,
        "tail" => 4,
        "lamp" => 8,
        "road" => 16,
        "unlit" => 32,
        "chrome" => 64,
        "tire" => 128,
        _ => 0,
    }
}
fn emissive_mask(
    base: Option<&RgbaImage>,
    emissive: Option<&RgbaImage>,
    size: u32,
    lamp: bool,
) -> Result<RgbaImage, String> {
    let mut packed = tex::material(None, None, emissive, size)?;
    // 明示した灯火だけ。白いレンズと明るい色の部分を光らせ、暗い枠を残す。
    if emissive.is_none() && lamp {
        if let Some(base) = base {
            let scaled =
                image::imageops::resize(base, size, size, image::imageops::FilterType::Triangle);
            for (out, p) in packed.pixels_mut().zip(scaled.pixels()) {
                let high = f32::from(p[0].max(p[1]).max(p[2])) / 255.;
                out[3] = byte(((high - 0.25) / 0.6).clamp(0., 1.));
            }
        } else {
            for p in packed.pixels_mut() {
                p[3] = 255;
            }
        }
    }
    Ok(packed)
}
pub fn model(model: &Model, features: &Value, size: u32) -> Result<Set, String> {
    checked_size(size)?;
    if model.materials.len() > 255 {
        return Err("元の材質が255個を超えています".into());
    }
    let mut decoded = HashMap::new();
    for m in &model.materials {
        for t in [
            m.base_texture,
            m.normal_texture,
            m.metallic_roughness_texture,
            m.occlusion_texture,
            m.emissive_texture,
        ] {
            if let Some(i) = source(t, model)?
                && let std::collections::hash_map::Entry::Vacant(e) = decoded.entry(i)
            {
                e.insert(tex::decode(&model.images[i].bytes)?);
            }
        }
    }
    let alpha = model.materials.iter().any(|m| {
        m.alpha_mode != AlphaMode::Opaque
            || features.get(&m.name).and_then(Value::as_str) == Some("glass")
    }) || decoded.values().any(|i| i.pixels().any(|p| p[3] != 255));
    let base_format = if alpha { Format::Bc7 } else { Format::Bc1 };
    let emission = model.materials.iter().any(|m| {
        m.emissive.iter().any(|x| *x > 0.)
            || matches!(
                features.get(&m.name).and_then(Value::as_str),
                Some("tail" | "lamp")
            )
    });
    let arm_format = if emission { Format::Bc7 } else { Format::Bc1 };
    let mut set = Set {
        base: Vec::new(),
        normal: Vec::new(),
        arm: Vec::new(),
        table: Vec::new(),
    };
    let (mut bases, mut normals, mut arms) = (Vec::new(), Vec::new(), Vec::new());
    let white = RgbaImage::from_pixel(1, 1, Rgba([255; 4]));
    let flat = RgbaImage::from_pixel(1, 1, Rgba([128, 128, 255, 255]));
    let count =
        model.materials.len() + usize::from(model.parts.iter().any(|p| p.material.is_none()));
    for i in 0..count {
        let mat = model.materials.get(i);
        let base_i = source(mat.and_then(|m| m.base_texture), model)?;
        let normal_i = source(mat.and_then(|m| m.normal_texture), model)?;
        let mr_i = source(mat.and_then(|m| m.metallic_roughness_texture), model)?;
        let ao_i = source(mat.and_then(|m| m.occlusion_texture), model)?;
        let emit_i = source(mat.and_then(|m| m.emissive_texture), model)?;
        let role = mat
            .and_then(|m| features.get(&m.name))
            .and_then(Value::as_str)
            .unwrap_or("normal");
        let mut flags = flag(role);
        if mat.is_some_and(|m| m.unlit) {
            flags |= 32;
        }
        let base_img = image(&decoded, base_i);
        let (base, add) = layer(&mut bases, base_i)?;
        if add {
            set.base.push(tex::texture(
                base_img.unwrap_or(&white),
                size,
                base_format,
                Space::Srgb,
            )?);
        }
        let (normal, add) = layer(&mut normals, normal_i)?;
        if add {
            set.normal.push(tex::texture(
                image(&decoded, normal_i).unwrap_or(&flat),
                size / 2,
                Format::Bc5,
                Space::Normal,
            )?);
        }
        let strength = mat.map_or(1., |m| m.occlusion_strength);
        let lamps = matches!(role, "tail" | "lamp");
        let (arm, add) = layer(
            &mut arms,
            (
                ao_i,
                mr_i,
                emit_i,
                if lamps { base_i } else { None },
                lamps,
                strength.to_bits(),
            ),
        )?;
        if add {
            let mut packed = tex::material(
                image(&decoded, ao_i),
                image(&decoded, mr_i),
                image(&decoded, emit_i),
                size / 2,
            )?;
            if lamps && emit_i.is_none() {
                let mask = emissive_mask(base_img, None, size / 2, true)?;
                for (p, mask) in packed.pixels_mut().zip(mask.pixels()) {
                    p[3] = mask[3];
                }
            }
            for p in packed.pixels_mut() {
                p[0] = byte(1. - strength * (1. - f32::from(p[0]) / 255.));
            }
            set.arm
                .push(tex::texture(&packed, size / 2, arm_format, Space::Linear)?);
        }
        let mut factor = mat.map_or([1.; 4], |m| m.base_color);
        let mut rough = mat.map_or(1., |m| m.roughness);
        let mut metal = mat.map_or(0., |m| m.metallic);
        let mut glow = mat.map_or([0.; 3], |m| m.emissive);
        let mut power = glow.iter().copied().fold(0., f32::max);
        match role {
            "paint" => {
                rough = 0.23;
                metal = 0.4;
            }
            "glass" => {
                factor[3] = 0.16;
                rough = 0.09;
                metal = 0.1;
            }
            "chrome" => {
                rough = 0.15;
                metal = 0.95;
            }
            "tire" => {
                rough = 0.86;
                metal = 0.;
            }
            "tail" => {
                glow = [1., 0.025, 0.008];
                power = 1.1;
            }
            "lamp" => {
                glow = [1., 0.83, 0.58];
                power = 1.3;
            }
            _ => {}
        }
        let top = glow.iter().copied().fold(0., f32::max);
        if top > 0. {
            for x in &mut glow {
                *x /= top;
            }
        }
        let cutoff = mat.map_or(0.5, |m| m.alpha_cutoff);
        // 負の cutoff は BLEND、ゼロは不透明、正値は切り抜きとして描画側へ渡す。
        let cutoff = if role == "glass" || mat.is_some_and(|m| m.alpha_mode == AlphaMode::Blend) {
            -1.
        } else if mat.is_some_and(|m| m.alpha_mode == AlphaMode::Mask) {
            cutoff
        } else {
            0.
        };
        set.table.push(Material {
            layers: [base, normal, arm, flags],
            base: factor.map(byte),
            glow: [byte(glow[0]), byte(glow[1]), byte(glow[2]), 255],
            emission: power,
            params: [rough, metal, mat.map_or(1., |m| m.normal_scale), cutoff],
        });
    }
    if set.table.is_empty() {
        return Err("モデルに材質と描画部品がありません".into());
    }
    Ok(set)
}
/// CC0 の色、OpenGL 法線、RGB=AO/粗さ/金属を路面用にまとめる。
pub fn road(diff: &[u8], normal: &[u8], arm: &[u8], size: u32) -> Result<Set, String> {
    checked_size(size)?;
    let base = tex::decode(diff)?;
    let normal = tex::decode(normal)?;
    let arm = tex::decode(arm)?;
    let mut packed = image::imageops::resize(
        &arm,
        size / 2,
        size / 2,
        image::imageops::FilterType::Triangle,
    );
    // 粗さの低い部分を水たまりにする。低解像度の場でも水が面全体を鏡にしない。
    let low = image::imageops::resize(&packed, 16, 16, image::imageops::FilterType::Triangle);
    let low = image::imageops::resize(
        &low,
        size / 2,
        size / 2,
        image::imageops::FilterType::Triangle,
    );
    for (p, l) in packed.pixels_mut().zip(low.pixels()) {
        p[3] = byte((1. - f32::from(l[1]) / 255.).powi(2));
    }
    Ok(Set {
        base: vec![tex::texture(&base, size, Format::Bc1, Space::Srgb)?],
        normal: vec![tex::texture(&normal, size / 2, Format::Bc5, Space::Normal)?],
        arm: vec![tex::texture(&packed, size / 2, Format::Bc7, Space::Linear)?],
        table: vec![Material {
            layers: [0, 0, 0, 16],
            base: [255; 4],
            glow: [0, 0, 0, 255],
            emission: 0.,
            params: [1., 0., 1., 0.],
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mat(name: &str) -> pr88_import::Material {
        pr88_import::Material {
            name: name.into(),
            base_color: [1.; 4],
            base_texture: None,
            metallic: 0.,
            roughness: 1.,
            metallic_roughness_texture: None,
            normal_texture: None,
            normal_scale: 1.,
            occlusion_texture: None,
            occlusion_strength: 1.,
            emissive: [0.; 3],
            emissive_texture: None,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            unlit: false,
        }
    }
    fn model_data() -> Model {
        Model {
            vertices: Vec::new(),
            indices: Vec::new(),
            parts: Vec::new(),
            materials: vec![mat("body"), mat("glass"), mat("tail")],
            images: Vec::new(),
        }
    }
    #[test]
    fn common_formats_dedup_and_flags_are_consistent() {
        let data = model_data();
        let f = serde_json::json!({"body":"paint","glass":"glass","tail":"tail"});
        let set = model(&data, &f, 8).unwrap();
        assert_eq!(set.table.len(), 3);
        assert_eq!(set.base.len(), 1);
        assert_eq!(set.normal.len(), 1);
        assert_eq!(set.arm.len(), 2);
        assert!(set.base.iter().all(|t| t.format == Format::Bc7));
        assert!(set.arm.iter().all(|t| t.format == Format::Bc7));
        assert_eq!(set.table[0].layers[3], 1);
        assert_eq!(set.table[1].layers[3], 2);
        assert_eq!(set.table[1].base[3], 41);
        assert_eq!(set.table[1].params[3], -1.);
        assert_eq!(set.table[2].layers[3], 4);
        assert!(set.table[2].emission > 0.);
    }
    #[test]
    fn only_referenced_default_material_is_appended() {
        let mut data = model_data();
        data.materials.truncate(1);
        assert_eq!(model(&data, &Value::Null, 4).unwrap().table.len(), 1);
        data.parts.push(pr88_import::Part {
            node: "part".into(),
            mesh: "".into(),
            parents: Vec::new(),
            material: None,
            vertices: 0..0,
            indices: 0..0,
        });
        let set = model(&data, &Value::Null, 4).unwrap();
        assert_eq!(set.table.len(), 2);
        assert_eq!(set.base.len(), 1);
        assert_eq!(set.base[0].format, Format::Bc1);
    }
    #[test]
    fn bad_source_uv_or_index_returns_error() {
        let mut data = model_data();
        data.materials[0].base_texture = Some(pr88_import::Texture {
            image: 0,
            tex_coord: 0,
        });
        assert!(model(&data, &Value::Null, 4).is_err());
        assert!(model(&model_data(), &Value::Null, 3).is_err());
    }
    fn png(p: [u8; 4]) -> Vec<u8> {
        let img = RgbaImage::from_pixel(4, 4, Rgba(p));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }
    #[test]
    fn road_sets_road_flag_and_packs_wet_mask() {
        let set = road(
            &png([80, 80, 80, 255]),
            &png([128, 128, 255, 255]),
            &png([255, 200, 0, 255]),
            8,
        )
        .unwrap();
        assert_eq!(set.table[0].layers[3], 16);
        assert_eq!(set.base[0].format, Format::Bc1);
        assert_eq!(set.normal[0].format, Format::Bc5);
        assert_eq!(set.arm[0].format, Format::Bc7);
        assert_eq!(set.normal[0].levels[0].width, 4);
    }
    #[test]
    #[ignore = "PR88_SURFACE_GLB と PR88_SURFACE_FEATURES に手元の許可済み素材を指定"]
    fn authorized_local_car() {
        let bytes = std::fs::read(std::env::var_os("PR88_SURFACE_GLB").expect("GLB")).unwrap();
        let m = pr88_import::read_glb(&bytes).unwrap();
        let f: Value = serde_json::from_slice(
            &std::fs::read(std::env::var_os("PR88_SURFACE_FEATURES").expect("features")).unwrap(),
        )
        .unwrap();
        let now = std::time::Instant::now();
        let set = model(&m, &f["materials"], 512).unwrap();
        assert_eq!(
            set.table.len(),
            m.materials.len() + usize::from(m.parts.iter().any(|p| p.material.is_none()))
        );
        let bytes = |list: &Vec<tex::Texture>| {
            list.iter()
                .flat_map(|t| &t.levels)
                .map(|l| l.bytes.len())
                .sum::<usize>()
        };
        println!(
            "materials {}, layers {}/{}/{}, total {} bytes, {:.2}s",
            set.table.len(),
            set.base.len(),
            set.normal.len(),
            set.arm.len(),
            bytes(&set.base) + bytes(&set.normal) + bytes(&set.arm),
            now.elapsed().as_secs_f32()
        );
    }
}
