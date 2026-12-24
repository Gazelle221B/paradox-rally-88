//! Pack an explicitly supplied local subset of prerecorded Ogg calls.
use super::{Result, bounded};
use std::{fs, io::Write, path::Path};

const MAX_CLIP: u64 = 2 * 1024 * 1024;

pub(super) fn validate(pak: &pak::Pak<'_>) -> Result<()> {
    for entry in pak.entries() {
        if !sound::Call::ALL
            .iter()
            .any(|cue| entry.name == format!("voice/{}/01.ogg", cue.name()))
        {
            return Err(format!("unexpected companion entry {}", entry.name));
        }
        if entry.len() as u64 > MAX_CLIP {
            return Err("companion clip exceeds 2 MiB".into());
        }
    }
    if pak.entries().is_empty() {
        return Err("companion pack is empty".into());
    }
    sound::CallBank::read(|name| pak.find(name).map(|e| pak.read(e)).transpose())?;
    Ok(())
}

pub(super) fn pack(folder: &Path, output: &Path) -> Result<()> {
    let mut entries = Vec::new();
    for cue in sound::Call::ALL {
        let path = folder.join(format!("{}.ogg", cue.name()));
        match fs::symlink_metadata(&path) {
            Ok(_) => entries.push((
                format!("voice/{}/01.ogg", cue.name()),
                bounded(&path, MAX_CLIP)?,
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
    }
    let refs: Vec<_> = entries
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    let bytes = pak::build(&refs, 0x5052_3838)?;
    let pak = pak::Pak::parse(&bytes)?;
    validate(&pak)?;
    for (name, original) in &entries {
        let entry = pak.find(name).ok_or("missing packed call")?;
        if pak.read(entry)? != *original {
            return Err(format!("{name}: packed bytes differ from input"));
        }
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|e| e.to_string())?;
    file.write_all(&bytes).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    println!(
        "{}: {} bytes, {} calls",
        output.display(),
        bytes.len(),
        entries.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_unknown_and_malformed_recordings() {
        for entries in [
            vec![],
            vec![("voice/unknown/01.ogg", b"invalid".as_slice())],
            vec![("voice/link/01.ogg", b"invalid".as_slice())],
        ] {
            let bytes = pak::build(&entries, 0).unwrap();
            assert!(validate(&pak::Pak::parse(&bytes).unwrap()).is_err());
        }
    }

    #[test]
    fn skips_unrelated_media_and_leaves_existing_output_intact() {
        let scratch = super::super::Scratch::new(&std::env::temp_dir()).unwrap();
        let folder = &scratch.0;
        let output = folder.join("companion.pak");
        fs::write(folder.join("voice.wav"), b"do not decode").unwrap();
        fs::write(folder.join("voice.json"), b"private metadata").unwrap();
        fs::write(&output, b"original").unwrap();
        assert!(pack(folder, &output).is_err());
        assert_eq!(fs::read(&output).unwrap(), b"original");
        fs::write(folder.join("link.ogg"), b"invalid").unwrap();
        assert!(pack(folder, &folder.join("new.pak")).is_err());
        assert!(!folder.join("new.pak").exists());
        for name in ["voice.wav", "voice.json", "companion.pak", "link.ogg"] {
            fs::remove_file(folder.join(name)).unwrap();
        }
    }
}
