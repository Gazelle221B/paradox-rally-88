//! 許可のあるローカルの glb と画像から、基本と追加の2つの pak を作る。
use crate::{
    Result, bounded, geometry, surfaces,
    tex::{self, Format, Texture},
    validate,
};
use pak::art::{self, Array, Art};
use serde_json::Value;
use std::{fs, io::Write, path::Path};

type Entries = Vec<(String, Vec<u8>)>;
fn pack(files: &Entries) -> Result<Vec<u8>> {
    let refs: Vec<_> = files
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    let bytes = pak::build(&refs, 0x3538_3850)?;
    validate(&bytes)?;
    Ok(bytes)
}

#[derive(Default)]
struct Pair {
    base: Entries,
    hi: Entries,
    arrays: Vec<Array>,
    tables: usize,
}
impl Pair {
    fn array(&mut self, textures: &[Texture]) -> Result<()> {
        let first = textures.first().ok_or("empty texture array")?;
        let size = first.levels.first().ok_or("empty texture")?.width;
        let format = match first.format {
            Format::Bc1 => art::BC1,
            Format::Bc5 => art::BC5,
            Format::Bc7 => art::BC7,
            Format::Bc6h => art::BC6H,
        };
        let mut a = Array {
            format,
            size,
            layers: textures.len() as u32,
            base_crc: 0,
            hi_crc: 0,
        };
        let name = art::image_name(self.arrays.len());
        for high in [false, true] {
            let mut bytes = Vec::with_capacity(a.bytes(high));
            for level in a.mips(high) {
                for t in textures {
                    let l = t.levels.get(level as usize).ok_or("missing mip")?;
                    if t.format != first.format
                        || l.width != size >> level
                        || l.height != l.width
                        || l.bytes.len() * textures.len() != a.level_bytes(level)
                    {
                        return Err("mismatched BC layers".into());
                    }
                    bytes.extend_from_slice(&l.bytes);
                }
            }
            if high {
                a.hi_crc = pak::sum(&bytes);
                if !bytes.is_empty() {
                    self.hi.push((name.clone(), bytes));
                }
            } else {
                a.base_crc = pak::sum(&bytes);
                self.base.push((name.clone(), bytes));
            }
        }
        self.arrays.push(a);
        Ok(())
    }
    fn set(&mut self, set: surfaces::Set) -> Result<()> {
        self.base.push((
            art::table_name(self.tables),
            bytemuck::cast_slice(&set.table).to_vec(),
        ));
        self.tables += 1;
        self.array(&set.base)?;
        self.array(&set.normal)?;
        self.array(&set.arm)
    }
    fn encode(mut self, kind: u32, mesh: &art::Geometry) -> Result<(Vec<u8>, Vec<u8>)> {
        let header = art::header(kind, &self.arrays);
        self.base.extend([
            (art::HEADER.into(), header.clone()),
            (
                "vertices.mesh".into(),
                bytemuck::cast_slice(&mesh.vertices).to_vec(),
            ),
            (
                "indices.mesh".into(),
                bytemuck::cast_slice(&mesh.indices).to_vec(),
            ),
            (
                "groups.mesh".into(),
                bytemuck::cast_slice(&mesh.groups).to_vec(),
            ),
        ]);
        self.hi.push((art::DETAIL.into(), header));
        let base = pack(&self.base)?;
        let hi = pack(&self.hi)?;
        let check = Art::read(&base)?;
        art::details(&hi, &check.arrays)?;
        if check.geometry.vertices != mesh.vertices || check.geometry.indices != mesh.indices {
            return Err("geometry changed while packing".into());
        }
        Ok((base, hi))
    }
}

pub fn inspect(path: &Path) -> Result<()> {
    let src = bounded(path, 256 << 20)?;
    let s = pr88_import::inspect(&src)?;
    println!(
        "{} bytes, {} images, {} materials, {} meshes, {} primitives, {} triangles",
        src.len(),
        s.images,
        s.materials,
        s.meshes,
        s.primitives,
        s.triangles
    );
    Ok(())
}

pub fn bake(recipe: &Path, kind: u32) -> Result<()> {
    let settings: Value =
        serde_json::from_slice(&bounded(recipe, crate::MAX_META)?).map_err(|e| e.to_string())?;
    let folder = recipe.parent().ok_or("missing recipe parent")?;
    let path = |key: &str| {
        settings[key]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|s| folder.join(s))
            .ok_or_else(|| format!("missing {key} in recipe"))
    };
    let load = |key: &str| bounded(&path(key)?, 256 << 20);
    let output = path("out")?;
    let car = kind == art::CAR;
    let palette = !settings["roles"].is_null();
    let id = if car {
        "car-2"
    } else if palette {
        if settings["id"].as_str() != Some("era-ancient") {
            return Err("palette recipe requires id era-ancient".into());
        }
        "era-ancient"
    } else {
        "era-1980"
    };
    if car && palette {
        return Err("palette roles are only for scenery".into());
    }
    let files = [
        output.join(format!("{id}.pak")),
        output.join(format!("{id}-hi.pak")),
    ];
    if files.iter().any(|p| p.exists()) {
        return Err("output already exists".into());
    }
    let model = pr88_import::read_glb(&load("model")?)?;
    let map = if car {
        Some(
            serde_json::from_str::<Value>(include_str!("../../../data/cars/car-2.json"))
                .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    let mesh = if palette {
        geometry::palette(&model, &settings["roles"])?
    } else {
        geometry::convert(&model, map.as_ref())?
    };
    let features = map.as_ref().map_or(&Value::Null, |m| &m["materials"]);
    let mut pair = Pair::default();
    pair.set(surfaces::model(
        &model,
        features,
        if car { 1024 } else { 512 },
    )?)?;
    drop(model);
    if !car {
        pair.set(surfaces::road(
            &load("color")?,
            &load("normal")?,
            &load("arm")?,
            2048,
        )?)?;
        pair.array(&tex::cubemap(&load("sky")?, 256)?)?;
    }
    let texture_bytes: usize = pair
        .arrays
        .iter()
        .map(|a| a.bytes(false) + a.bytes(true))
        .sum();
    println!(
        "{} vertices, {} triangles (all levels), {} ranges, {} bytes BC",
        mesh.vertices.len(),
        mesh.indices.len() / 3,
        mesh.groups.len(),
        texture_bytes
    );
    let (base, hi) = pair.encode(kind, &mesh)?;
    fs::create_dir_all(&output).map_err(|e| e.to_string())?;
    for (path, bytes) in files.iter().zip([base, hi]) {
        let mut file =
            fs::File::create_new(path).map_err(|e| format!("{}: {e}", path.display()))?;
        file.write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(|e| e.to_string())?;
        println!("{}: {} bytes", path.display(), bytes.len());
    }
    Ok(())
}
