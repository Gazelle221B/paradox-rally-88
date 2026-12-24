//! Optional, predecoded race songs. Installing a pair is atomic and happens before playback.
use sound::deck::Track;
use std::sync::{Arc, OnceLock};

const IDS: [&str; 2] = ["eighties", "ancient"];
const MAX_BYTES: usize = 12_000_000;
type Songs = [Arc<Track>; 2];
static SONGS: OnceLock<Result<Option<Songs>, String>> = OnceLock::new();

fn decode(bytes: &[u8], id: &str) -> Result<Arc<Track>, String> {
    if bytes.len() > MAX_BYTES {
        return Err("song pack exceeds its budget".into());
    }
    let pak = pak::Pak::parse(bytes)?;
    let song =
        Track::read(|name| pak.read(pak.find(name).ok_or_else(|| format!("missing {name}"))?))?;
    if song.meta().id != id {
        return Err(format!("expected {id}, received {}", song.meta().id));
    }
    Ok(Arc::new(song))
}

#[cfg(not(target_arch = "wasm32"))]
fn load() -> Result<Option<Songs>, String> {
    use std::io::Read;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe
        .parent()
        .ok_or("executable has no parent")?
        .join("assets");
    if !dir.try_exists().map_err(|e| e.to_string())? {
        return Ok(None);
    }
    if IDS
        .iter()
        .all(|id| !dir.join(format!("song-{id}.pak")).exists())
    {
        return Ok(None);
    }
    let read = |id: &str| -> Result<Arc<Track>, String> {
        let path = dir.join(format!("song-{id}.pak"));
        let file = std::fs::File::open(path).map_err(|e| format!("{id}: {e}"))?;
        let mut bytes = Vec::new();
        file.take((MAX_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        decode(&bytes, id)
    };
    Ok(Some([read(IDS[0])?, read(IDS[1])?]))
}

fn installed() -> Option<&'static Result<Option<Songs>, String>> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Some(SONGS.get_or_init(load))
    }
    #[cfg(target_arch = "wasm32")]
    {
        SONGS.get()
    }
}

pub(super) fn tracks() -> Option<Songs> {
    installed()?.as_ref().ok()?.clone()
}

pub(super) fn trouble() -> Option<String> {
    installed()?.as_ref().err().cloned()
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = speakersSongs)]
pub fn install(eighties: &[u8], ancient: &[u8]) -> Result<(), wasm_bindgen::JsError> {
    if SONGS.get().is_some() {
        return Err(wasm_bindgen::JsError::new("songs already installed"));
    }
    let pair = [decode(eighties, IDS[0]), decode(ancient, IDS[1])];
    let [a, b] = pair;
    let songs = [
        a.map_err(|e| wasm_bindgen::JsError::new(&e))?,
        b.map_err(|e| wasm_bindgen::JsError::new(&e))?,
    ];
    SONGS
        .set(Ok(Some(songs)))
        .map_err(|_| wasm_bindgen::JsError::new("songs already installed"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_and_oversized_packs_fail() {
        assert!(decode(b"broken", "eighties").is_err());
        assert!(decode(&vec![0; MAX_BYTES + 1], "eighties").is_err());
    }

    #[test]
    #[ignore = "requires the user's existing local song pack"]
    fn local_pack_has_expected_identity() {
        let bytes = std::fs::read(std::env::var("PR88_TEST_SONG_PAK").unwrap()).unwrap();
        let track = decode(&bytes, "eighties").unwrap();
        assert_eq!(track.meta().id, "eighties");
        assert!(decode(&bytes, "ancient").is_err());
    }
}
