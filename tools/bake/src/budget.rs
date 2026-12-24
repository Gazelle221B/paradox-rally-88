//! File budgets use decimal MB, as specified in the loading budget.
use super::Result;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
const MB: u64 = 1_000_000;
fn limit(name: &str) -> u64 {
    if name == "core.pak" {
        2 * MB
    } else if name.starts_with("car-") && !name.ends_with("-hi.pak") {
        10 * MB
    } else if name == "buddy-default.pak" {
        5 * MB
    } else if name.starts_with("era-") && !name.ends_with("-hi.pak") {
        24 * MB
    } else if name.starts_with("song-") {
        12 * MB
    } else {
        super::MAX_PAK
    }
}
fn size(path: &Path) -> Result<u64> {
    let m = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !m.is_file() || m.file_type().is_symlink() {
        return Err(format!("expected regular file {}", path.display()));
    }
    Ok(m.len())
}
fn bytes(path: &Path) -> Result<Vec<u8>> {
    let n = size(path)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("invalid filename")?;
    enforce(n, limit(name), name)?;
    let b = fs::read(path).map_err(|e| e.to_string())?;
    super::validate(&b)?;
    Ok(b)
}
fn enforce(n: u64, max: u64, what: &str) -> Result<()> {
    if n > max {
        return Err(format!("{what}: {n} bytes exceeds {max} byte budget"));
    }
    Ok(())
}
fn pair(base: &[u8], hi: &[u8]) -> Result<()> {
    let art = pak::art::Art::read(base)?;
    let high = pak::Pak::parse(hi)?;
    let header = high.read(high.find(pak::art::DETAIL).ok_or("detail header missing")?)?;
    if header.get(..4) != Some(art.kind.to_le_bytes().as_slice()) {
        return Err("detail kind differs from base".into());
    }
    pak::art::details(hi, &art.arrays)?;
    Ok(())
}
fn kind(data: &[u8]) -> Result<Option<bool>> {
    let p = pak::Pak::parse(data)?;
    match (
        p.find(pak::art::HEADER).is_some(),
        p.find(pak::art::DETAIL).is_some(),
    ) {
        (true, true) => Err("pack has both basic and detail headers".into()),
        (true, false) => Ok(Some(false)),
        (false, true) => Ok(Some(true)),
        _ => Ok(None),
    }
}
fn checked(path: &Path) -> Result<(u64, bool)> {
    let data = bytes(path)?;
    let n = data.len() as u64;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("invalid filename")?;
    let p = pak::Pak::parse(&data)?;
    let basic_buddy = p.find(pak::buddy::HEADER).is_some();
    let extra_buddy = p.find(pak::buddy::DETAIL).is_some();
    if basic_buddy || extra_buddy || name.starts_with("buddy-default") {
        let high = name == "buddy-default-hi.pak";
        if basic_buddy == extra_buddy
            || high != extra_buddy
            || (!high && name != "buddy-default.pak")
        {
            return Err(format!("{name}: wrong buddy file or header"));
        }
        let base = if high {
            bytes(&path.with_file_name("buddy-default.pak"))?
        } else {
            data
        };
        let avatar = pak::buddy::Buddy::read(&base)?;
        let full = path.with_file_name("buddy-default-hi.pak");
        if full.exists() {
            avatar.detail(&bytes(&full)?)?;
        }
        println!(
            "{name}: {n} bytes, {} triangles, {} joint pairs, {} layers, {} expressions",
            avatar.indices.len() / 3,
            avatar.rig.joints.len(),
            avatar.layers,
            avatar.rig.expressions.len()
        );
        return Ok((n, high));
    }
    let kind = kind(&data)?;
    let expected = if name.starts_with("car-") {
        Some(pak::art::CAR)
    } else if name.starts_with("era-") {
        Some(pak::art::ERA)
    } else {
        None
    };
    if let Some(expected) = expected {
        let p = pak::Pak::parse(&data)?;
        let key = if kind == Some(true) {
            pak::art::DETAIL
        } else {
            pak::art::HEADER
        };
        let h = p.read(
            p.find(key)
                .ok_or_else(|| format!("{name}: missing art header"))?,
        )?;
        if h.get(..4) != Some(expected.to_le_bytes().as_slice()) {
            return Err(format!("{name}: wrong art kind"));
        }
    }
    match kind {
        Some(true) => {
            let stem = name
                .strip_suffix("-hi.pak")
                .ok_or("detail filename must end in -hi.pak")?;
            let basic = path.with_file_name(format!("{stem}.pak"));
            pair(&bytes(&basic)?, &data)?;
        }
        Some(false) => {
            if name.ends_with("-hi.pak") {
                return Err("basic pack has detail filename".into());
            }
            let art = pak::art::Art::read(&data)?;
            enforce(
                n,
                if art.kind == pak::art::CAR {
                    10 * MB
                } else {
                    24 * MB
                },
                name,
            )?;
            let stem = name.strip_suffix(".pak").ok_or("expected .pak filename")?;
            let high = path.with_file_name(format!("{stem}-hi.pak"));
            if high.exists() {
                pair(&data, &bytes(&high)?)?;
            }
        }
        None => {
            if name.ends_with("-hi.pak") {
                return Err("detail pack has no art header".into());
            }
        }
    }
    let p = pak::Pak::parse(&data)?;
    for e in p.entries() {
        println!("{}\t{} bytes", e.name, e.len());
    }
    println!("{}: {n} bytes, valid", path.display());
    Ok((n, kind == Some(true)))
}
fn web_size(root: &Path) -> Result<u64> {
    let m = fs::symlink_metadata(root).map_err(|e| e.to_string())?;
    if !m.is_dir() || m.file_type().is_symlink() {
        return Err("Web root must be a directory".into());
    }
    let mut total = 0_u64;
    for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let m = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if m.file_type().is_symlink() {
            return Err("Web directory contains a symlink".into());
        }
        let n = if m.is_dir() {
            web_size(&path)?
        } else {
            size(&path)?
        };
        total = total.checked_add(n).ok_or("Web size overflow")?;
    }
    Ok(total)
}
fn totals(basic: u64, hi: u64, web: Option<u64>) -> Result<u64> {
    if let Some(w) = web {
        enforce(w, 7 * MB, "page and wasm")?;
    }
    let total = basic
        .checked_add(web.unwrap_or(0))
        .ok_or("first-race size overflow")?;
    enforce(total, 60 * MB, "first-race assets plus page and wasm")?;
    println!(
        "first race: {basic} asset bytes + {} Web bytes = {total} bytes; optional high detail: {hi} bytes",
        web.unwrap_or(0)
    );
    if web.is_none() {
        println!("Web files were not supplied; total covers assets only");
    }
    Ok(total)
}
pub fn check(path: &Path, web: Option<&Path>) -> Result<()> {
    let m = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if m.file_type().is_symlink() {
        return Err("input must not be a symlink".into());
    }
    if m.is_file() {
        if web.is_some() {
            return Err("Web directory requires an asset directory".into());
        }
        checked(path)?;
        return Ok(());
    }
    if !m.is_dir() {
        return Err("expected pack or asset directory".into());
    }
    let mut files: BTreeMap<String, PathBuf> = BTreeMap::new();
    for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|e| e == "pak") {
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("invalid pak name")?
                .to_string();
            files.insert(name, path);
        }
    }
    if files.is_empty() {
        return Err("asset directory contains no .pak files".into());
    }
    let (mut basic, mut hi) = (0_u64, 0_u64);
    for file in files.values() {
        let (n, high) = checked(file)?;
        let total = if high { &mut hi } else { &mut basic };
        *total = total.checked_add(n).ok_or("pack size overflow")?;
    }
    totals(basic, hi, web.map(web_size).transpose()?)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decimal_boundaries() {
        for (n, max) in [(48 * MB, 48 * MB), (60 * MB, 60 * MB), (10 * MB, 10 * MB)] {
            assert!(enforce(n, max, "test").is_ok());
            assert!(enforce(n + 1, max, "test").is_err());
        }
        assert!(totals(53 * MB, 100 * MB, Some(7 * MB)).is_ok());
        assert!(totals(53 * MB + 1, 0, Some(7 * MB)).is_err());
        assert!(totals(0, 0, Some(7 * MB + 1)).is_err());
        assert_eq!(limit("car-2.pak"), 10 * MB);
        assert_eq!(limit("era-1980.pak"), 24 * MB);
        assert_eq!(limit("car-2-hi.pak"), 48 * MB);
        assert_eq!(limit("companion.pak"), 48 * MB);
    }
    fn temp() -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "pr88-budget-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&p).unwrap();
        p
    }
    #[test]
    fn rejects_oversized_file_before_read_and_missing_base() {
        let root = temp();
        let p = root.join("large.pak");
        fs::File::create(&p).unwrap().set_len(48 * MB + 1).unwrap();
        assert!(check(&p, None).unwrap_err().contains("48000000"));
        fs::remove_file(&p).unwrap();
        let p = root.join("car-2-hi.pak");
        let set = [
            pak::art::Array {
                format: pak::art::BC1,
                size: 4,
                layers: 1,
                base_crc: 0,
                hi_crc: 0,
            },
            pak::art::Array {
                format: pak::art::BC5,
                size: 4,
                layers: 1,
                base_crc: 0,
                hi_crc: 0,
            },
            pak::art::Array {
                format: pak::art::BC1,
                size: 4,
                layers: 1,
                base_crc: 0,
                hi_crc: 0,
            },
        ];
        let hdr = pak::art::header(pak::art::CAR, &set);
        let data = pak::build(&[(pak::art::DETAIL, &hdr)], 11).unwrap();
        fs::write(&p, data).unwrap();
        assert!(check(&p, None).unwrap_err().contains("car-2.pak"));
        fs::remove_file(p).unwrap();
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn legacy_generic_pack_and_directory_remain_accepted() {
        let root = temp();
        let p = root.join("old.pak");
        fs::write(&p, pak::build(&[("test", b"unchanged")], 11).unwrap()).unwrap();
        check(&p, None).unwrap();
        check(&root, None).unwrap();
        assert!(check(&p, Some(&root)).is_err());
        fs::remove_file(p).unwrap();
        fs::remove_dir(root).unwrap();
    }
    fn art_pair() -> (Vec<u8>, Vec<u8>) {
        use bytemuck::{Zeroable, cast_slice};
        use pak::art::*;
        let mut arrays = [
            Array {
                format: BC1,
                size: 4,
                layers: 1,
                base_crc: 0,
                hi_crc: 0,
            },
            Array {
                format: BC5,
                size: 4,
                layers: 1,
                base_crc: 0,
                hi_crc: 0,
            },
            Array {
                format: BC1,
                size: 4,
                layers: 1,
                base_crc: 0,
                hi_crc: 0,
            },
        ];
        let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
        for (i, a) in arrays.iter_mut().enumerate() {
            let data = vec![0; a.bytes(false)];
            a.base_crc = pak::sum(&data);
            entries.push((image_name(i), data));
        }
        entries.push((HEADER.into(), header(CAR, &arrays)));
        entries.push((
            "vertices.mesh".into(),
            cast_slice(&[Vertex::zeroed(); 3]).to_vec(),
        ));
        entries.push(("indices.mesh".into(), cast_slice(&[0_u32, 1, 2]).to_vec()));
        entries.push((
            "groups.mesh".into(),
            cast_slice(&[Group {
                count: 3,
                lod_mask: 1,
                ..Group::zeroed()
            }])
            .to_vec(),
        ));
        entries.push((table_name(0), cast_slice(&[Material::zeroed()]).to_vec()));
        let refs = entries
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect::<Vec<_>>();
        let base = pak::build(&refs, 11).unwrap();
        let high = pak::build(&[(DETAIL, header(CAR, &arrays).as_slice())], 11).unwrap();
        (base, high)
    }
    #[test]
    fn optional_hi_and_matching_pair_are_checked() {
        let root = temp();
        let (base, hi) = art_pair();
        let p = root.join("car-2.pak");
        let high = root.join("car-2-hi.pak");
        let wrong = root.join("era-1980.pak");
        fs::write(&wrong, &base).unwrap();
        assert!(check(&wrong, None).unwrap_err().contains("wrong art kind"));
        fs::remove_file(wrong).unwrap();
        fs::write(&p, &base).unwrap();
        check(&p, None).unwrap();
        fs::write(&high, &hi).unwrap();
        check(&root, None).unwrap();
        let parsed = pak::Pak::parse(&hi).unwrap();
        let mut header = parsed.read(parsed.find(pak::art::DETAIL).unwrap()).unwrap();
        // Change only the basic CRC metadata, leaving the detail payload independently valid.
        header[16] ^= 1;
        let bad = pak::build(&[(pak::art::DETAIL, &header)], 11).unwrap();
        fs::write(&high, bad).unwrap();
        assert!(check(&root, None).unwrap_err().contains("does not match"));
        fs::remove_file(high).unwrap();
        fs::remove_file(p).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
