//! 手元の素材をゲーム用に変換する。音源の変換には ffmpeg と ffprobe を使う。
#![forbid(unsafe_code)]
mod art;
mod buddy;
mod budget;
mod course;
mod geometry;
mod surfaces;
mod tex;
mod voice;

use serde_json::Value;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

type Result<T> = std::result::Result<T, String>;
const MAX_PAK: u64 = 48_000_000;
const MAX_SONG: usize = 12_000_000;
const MAX_FRAMES: u64 = 270 * 48_000;
const MAX_META: u64 = 2 * 1024 * 1024;

fn main() {
    if let Err(error) = run(std::env::args_os().skip(1).collect()) {
        eprintln!("bake: {error}");
        std::process::exit(1);
    }
}

fn run(args: Vec<std::ffi::OsString>) -> Result<()> {
    match args.as_slice() {
        [cmd, folder] if cmd == "song" => song(Path::new(folder), Path::new(folder)),
        [cmd, folder, output] if cmd == "song" => song(Path::new(folder), Path::new(output)),
        [cmd, input] if cmd == "buddy" => buddy::run(Path::new(input), false),
        [cmd, input, flag] if cmd == "buddy" && flag == "--list" => buddy::run(Path::new(input), true),
        [cmd, input] if cmd == "inspect" => art::inspect(Path::new(input)),
        [cmd, input] if cmd == "car" => art::bake(Path::new(input),pak::art::CAR),
        [cmd, input] if cmd == "era" => art::bake(Path::new(input),pak::art::ERA),
        [cmd, input] if cmd == "check" => check(Path::new(input)),
        [cmd, input, web] if cmd == "check" => budget::check(Path::new(input),Some(Path::new(web))),
        [cmd, output] if cmd == "course" => course::write(Path::new(output)),
        [cmd, folder, output] if cmd == "voice" => voice::pack(Path::new(folder), Path::new(output)),
        _ => Err("usage: bake car|era <recipe.json> | bake buddy <recipe.json> [--list] | bake inspect <model.glb> | bake song <folder> [output-directory] | bake voice <folder> <companion.pak> | bake course <course.glb> | bake check <pak-or-assets> [web-dist]".into()),
    }
}

fn bounded(path: &Path, max: u64) -> Result<Vec<u8>> {
    let file = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !file.is_file() || file.file_type().is_symlink() || file.len() > max {
        return Err(format!(
            "{}: expected regular file within {max} bytes",
            path.display()
        ));
    }
    fs::read(path).map_err(|e| e.to_string())
}

fn filename(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        && s != "."
        && s != ".."
        && !s.ends_with('.')
}

fn source(folder: &Path, name: &str) -> Result<PathBuf> {
    if !filename(name) || !name.ends_with(".flac") {
        return Err("stem must be a plain .flac filename".into());
    }
    let path = folder.join(name);
    let info = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
    if !info.is_file() || info.file_type().is_symlink() {
        return Err("stem must be a regular file".into());
    }
    Ok(path)
}

fn tool(command: &mut Command) -> Result<Vec<u8>> {
    let output = command
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "tool failed: {}",
            error.chars().take(1500).collect::<String>()
        ));
    }
    Ok(output.stdout)
}

fn probe(path: &Path) -> Result<u64> {
    let bytes = tool(
        Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "a",
                "-show_entries",
                "stream=codec_name,sample_rate,channels,duration_ts,time_base",
                "-of",
                "json",
            ])
            .arg(path),
    )?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let streams = value["streams"]
        .as_array()
        .ok_or("ffprobe streams missing")?;
    if streams.len() != 1 {
        return Err("stem must contain exactly one audio stream".into());
    }
    let stream = &streams[0];
    if stream["codec_name"] != "flac"
        || stream["sample_rate"] != "48000"
        || !matches!(stream["channels"].as_u64(), Some(1 | 2))
    {
        return Err("input must be 48 kHz mono/stereo FLAC".into());
    }
    let ticks = stream["duration_ts"]
        .as_u64()
        .ok_or("duration_ts missing")?;
    let base = stream["time_base"].as_str().ok_or("time_base missing")?;
    let (num, den) = base.split_once('/').ok_or("invalid time_base")?;
    let num: u64 = num.parse().map_err(|_| "invalid time_base")?;
    let den: u64 = den.parse().map_err(|_| "invalid time_base")?;
    let scaled = ticks
        .checked_mul(num)
        .and_then(|x| x.checked_mul(48_000))
        .ok_or("duration overflow")?;
    if den == 0 || scaled % den != 0 {
        return Err("duration is not an integer sample count".into());
    }
    let frames = scaled / den;
    if frames == 0 || frames > MAX_FRAMES {
        return Err("stem duration must be within 270 seconds".into());
    }
    Ok(frames)
}

/// Linear RMS, clamped to the byte range, for each 20 ms mono window.
fn levels(bytes: &[u8]) -> Result<Vec<u8>> {
    if !bytes.len().is_multiple_of(4) || bytes.len() as u64 > MAX_FRAMES * 4 {
        return Err("invalid vocal PCM length".into());
    }
    bytes
        .chunks(960 * 4)
        .map(|chunk| {
            let mut sum = 0.0_f64;
            for sample in chunk.as_chunks::<4>().0 {
                let value = f32::from_le_bytes(*sample);
                if !value.is_finite() {
                    return Err("nonfinite vocal PCM".into());
                }
                sum += f64::from(value).powi(2);
            }
            Ok(((sum / (chunk.len() / 4) as f64).sqrt() * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8)
        })
        .collect()
}

fn song(folder: &Path, output: &Path) -> Result<()> {
    let metadata = bounded(&folder.join("song.json"), MAX_META)?;
    let meta = sound::deck::SongMeta::parse(&metadata)?;
    if !filename(&meta.id) || meta.id.contains('.') {
        return Err("invalid song id".into());
    }
    // Validate all sources before invoking any encoder or writing output.
    let mut sources = Vec::new();
    let mut frames = None;
    for (role, name) in &meta.stems {
        let path = source(folder, name)?;
        let count = probe(&path)?;
        if frames.is_some_and(|n| n != count) {
            return Err("stem frame counts differ".into());
        }
        frames = Some(count);
        sources.push((role.clone(), path));
    }
    fs::create_dir_all(output).map_err(|e| e.to_string())?;
    let dest = output.join(format!("song-{}.pak", meta.id));
    if dest.exists() {
        return Err(format!("refusing to overwrite {}", dest.display()));
    }
    let scratch = Scratch::new(output)?;
    let mut entries: Vec<(String, Vec<u8>)> = vec![("song.json".into(), metadata)];
    for (role, path) in &sources {
        let name = format!("{role}.ogg");
        let encoded = scratch.0.join(&name);
        tool(
            Command::new("ffmpeg")
                .args(["-nostdin", "-v", "error", "-n", "-i"])
                .arg(path)
                .args([
                    "-map",
                    "0:a:0",
                    "-vn",
                    "-map_metadata",
                    "-1",
                    "-ar",
                    "48000",
                    "-ac",
                    if role == "bass" { "1" } else { "2" },
                    "-c:a",
                    "libvorbis",
                    "-b:a",
                    match (sources.len(), role.as_str()) {
                        (2, "vocals") => "192k",
                        (2, "backing") => "256k",
                        (_, "bass") => "64k",
                        _ => "128k",
                    },
                ])
                .arg(&encoded),
        )?;
        entries.push((name, bounded(&encoded, MAX_PAK)?));
        if role == "vocals" {
            let pcm = scratch.0.join("vocals.f32");
            tool(
                Command::new("ffmpeg")
                    .args(["-nostdin", "-v", "error", "-n", "-i"])
                    .arg(path)
                    .args([
                        "-map", "0:a:0", "-vn", "-ar", "48000", "-ac", "1", "-f", "f32le",
                    ])
                    .arg(&pcm),
            )?;
            let pcm = bounded(&pcm, MAX_FRAMES * 4)?;
            if pcm.len() as u64 != frames.unwrap_or(0) * 4 {
                return Err("decoded vocal sample count mismatch".into());
            }
            entries.push((
                "vocal-level".into(),
                serde_json::to_vec(&levels(&pcm)?).map_err(|e| e.to_string())?,
            ));
        }
    }
    let refs: Vec<(&str, &[u8])> = entries
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    let bytes = pak::build(&refs, 0x5052_3838)?;
    validate(&bytes)?;
    // create_new protects existing user output even if it appeared during encoding.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&dest)
        .map_err(|e| e.to_string())?;
    file.write_all(&bytes).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    println!(
        "{}: {} bytes, {} aligned frames",
        dest.display(),
        bytes.len(),
        frames.unwrap_or(0)
    );
    Ok(())
}

fn validate(bytes: &[u8]) -> Result<()> {
    if bytes.len() as u64 > MAX_PAK {
        return Err("pak exceeds 48 MB budget".into());
    }
    let pak = pak::Pak::parse(bytes)?;
    if pak.find(pak::buddy::HEADER).is_some() {
        pak::buddy::Buddy::read(bytes)?;
    } else if pak.find(pak::art::HEADER).is_some() {
        pak::art::Art::read(bytes)?;
    } else if pak.find(pak::art::DETAIL).is_some() {
        pak::art::check_detail(&pak)?;
    }
    for entry in pak.entries() {
        pak.read(entry)?;
    }
    if pak
        .entries()
        .iter()
        .any(|entry| entry.name.starts_with("voice/"))
    {
        voice::validate(&pak)?;
    }
    if pak.find("song.json").is_some() {
        if bytes.len() > MAX_SONG {
            return Err("song exceeds the 12 MB loading budget".into());
        }
        sound::deck::Track::read(|name| {
            pak.read(pak.find(name).ok_or_else(|| format!("missing {name}"))?)
        })?;
    }
    Ok(())
}

fn check(path: &Path) -> Result<()> {
    budget::check(path, None)
}

struct Scratch(PathBuf);
impl Scratch {
    fn new(parent: &Path) -> Result<Self> {
        for suffix in 0..1000 {
            let path = parent.join(format!(".bake-{}-{suffix}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("unable to create bake scratch directory".into())
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        // Only files this invocation created in its new, private directory.
        for name in [
            "vocals.ogg",
            "backing.ogg",
            "bass.ogg",
            "drums.ogg",
            "other.ogg",
            "vocals.f32",
        ] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rms_windows_and_partial_tail() {
        let mut pcm = vec![0u8; 960 * 4];
        pcm.extend(0.5_f32.to_le_bytes());
        assert_eq!(levels(&pcm).unwrap(), vec![0, 128]);
        assert!(levels(&[0]).is_err());
        assert!(levels(&f32::NAN.to_le_bytes()).is_err());
    }
    #[test]
    fn path_boundaries() {
        for name in [
            "",
            ".",
            "..",
            "../vocals.flac",
            "C:\\vocals.flac",
            "/vocals.flac",
            "vocals.flac.",
        ] {
            assert!(!filename(name));
        }
        assert!(filename("vocals.flac"));
    }
    #[test]
    fn rejects_invalid_commands_and_paks() {
        assert!(run(vec![]).is_err());
        assert!(run(vec![std::ffi::OsStr::new("car").into()]).is_err());
        assert!(validate(b"invalid").is_err());
    }
}

#[cfg(test)]
mod local_song_tests {
    #[test]
    #[ignore = "requires PR88_TEST_SONG_PAK pointing to an approved local song pack"]
    fn local_song_pack_decodes_and_rejects_truncated_stems() {
        let path = std::env::var_os("PR88_TEST_SONG_PAK").expect("set PR88_TEST_SONG_PAK");
        let bytes = std::fs::read(path).unwrap();
        let pak = pak::Pak::parse(&bytes).unwrap();
        let read = |name: &str| pak.read(pak.find(name).ok_or_else(|| format!("missing {name}"))?);
        let track = sound::deck::Track::read(read).unwrap();
        assert!(track.frames() > sound::deck::RATE as u64);
        for role in track.meta().stems.keys() {
            let truncated = format!("{role}.ogg");
            assert!(
                sound::deck::Track::read(|name| {
                    let mut item = read(name)?;
                    if name == truncated {
                        item.pop();
                    }
                    Ok(item)
                })
                .is_err()
            );
        }
    }
}
