//! Optional race songs. The first pair is ready before playback, and the others rotate within
//! a bounded resident memory budget so WASM never exceeds its shared-memory cap.
use rally::track::Era;
use sound::{
    deck::Track,
    library::{LAPS, Library},
};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicU32, Ordering},
};

/// 先頭の5つは、時代ごとの1曲目。連結した過去車の印の楽器にも使う(`docs/features/music/design.md`)。
/// インデックス 0..10 の並びは既存と互換を保つ。10..27 は追加17曲。
const SONGS: [(&str, Era); 27] = [
    ("eighties", Era::Y1980),
    ("ancient", Era::Ancient),
    ("nearfuture", Era::NearFuture),
    ("future", Era::FarFuture),
    ("modern", Era::Modern),
    ("hinrg", Era::Y1980),
    ("ancient2", Era::Ancient),
    ("nearfuture-ja", Era::NearFuture),
    ("electroclash", Era::FarFuture),
    ("ukgarage", Era::Modern),
    ("eighties-ja", Era::Y1980),
    ("citypop", Era::Y1980),
    ("citypop-ja", Era::Y1980),
    ("aor", Era::Y1980),
    ("aor-ja", Era::Y1980),
    ("hinrg-ja", Era::Y1980),
    ("synthwave", Era::NearFuture),
    ("synthwave-ja", Era::NearFuture),
    ("vaporwave", Era::NearFuture),
    ("vaporwave-ja", Era::NearFuture),
    ("eurobeat", Era::Modern),
    ("futurefunk", Era::Modern),
    ("jerseyclub", Era::Modern),
    ("happyhardcore", Era::FarFuture),
    ("ambientjungle", Era::FarFuture),
    ("medieval", Era::Medieval),
    ("earlymodern", Era::EarlyModern),
];
/// 起動の前に読み終える曲の数。
#[cfg(not(target_arch = "wasm32"))]
const FIRST: usize = 2;
/// メモリに同時に保持する復号済み曲数の上限(10曲で WASM 約 1.2 GB)。
const MAX_RESIDENT: usize = 10;
/// 常に保護する時代ごとの1曲目(スロット 0..5)。
const CORE_PINNED: u32 = 0b1_1111;
const MAX_BYTES: usize = 12_000_000;
static LIBRARY: OnceLock<Arc<Library>> = OnceLock::new();
static PROTECTED: AtomicU32 = AtomicU32::new(CORE_PINNED);
static TROUBLE: Mutex<Option<String>> = Mutex::new(None);

/// 過去車の時代の、印の楽器の番号。
pub(crate) fn motif(era: Era) -> usize {
    match era {
        Era::Ancient | Era::Medieval | Era::EarlyModern => 1,
        Era::NearFuture => 2,
        Era::FarFuture => 3,
        Era::Modern => 4,
        Era::Y1980 => 0,
    }
}

/// 読めた曲の印。曲が無ければ 0。
pub(crate) fn loaded() -> u32 {
    LIBRARY.get().map_or(0, |songs| songs.loaded())
}

/// 復号が終わって常駐している曲数。
pub(crate) fn loaded_count() -> u32 {
    loaded().count_ones()
}

/// 現在のレースで使う5曲と時代代表5曲を LRU 退避から守る。
pub(crate) fn protect(order: [u8; LAPS]) {
    let mask = order.iter().fold(CORE_PINNED, |acc, &i| {
        if usize::from(i) < 32 {
            acc | (1u32 << i)
        } else {
            acc
        }
    });
    PROTECTED.store(mask, Ordering::Release);
}

/// レース終了後は時代代表5曲だけを保護し、次レースの曲を退避できるようにする。
pub(crate) fn unpin_race() {
    PROTECTED.store(CORE_PINNED, Ordering::Release);
}

/// 5周ぶんの曲を選ぶ。`turn` は、何レース目か。同じ時代に戻った周は、別の曲にする。
pub(crate) fn plan(loaded: u32, turn: u32, eras: [Era; LAPS]) -> [u8; LAPS] {
    let ready = |i: &usize| loaded & (1 << i) != 0;
    std::array::from_fn(|lap| {
        let of = |era| (0..SONGS.len()).filter(move |&i| SONGS[i].1 == era);
        let mut songs: Vec<usize> = of(eras[lap]).filter(ready).collect();
        if songs.is_empty() {
            songs = (0..SONGS.len()).filter(ready).collect();
        }
        let visits = eras[..lap].iter().filter(|&&e| e == eras[lap]).count();
        let pick = (turn as usize + visits) % songs.len().max(1);
        songs.get(pick).map_or(0, |&i| i as u8)
    })
}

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

fn library() -> Arc<Library> {
    LIBRARY
        .get_or_init(|| Arc::new(Library::new(SONGS.len())))
        .clone()
}

fn failed(id: &str, reason: String) {
    let mut trouble = TROUBLE.lock().unwrap_or_else(|e| e.into_inner());
    trouble.get_or_insert(format!("{id}: {reason}"));
}

/// 実行ファイルの隣の `assets` から読む。残りの曲は、別のスレッドで上限数まで読む。
#[cfg(not(target_arch = "wasm32"))]
fn load() {
    use std::io::Read;
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("assets")))
    else {
        return;
    };
    let path = move |id: &str| dir.join(format!("song-{id}.pak"));
    if SONGS[..FIRST].iter().all(|(id, _)| !path(id).exists()) {
        return;
    }
    let songs = library();
    let read = move |i: usize| {
        let id = SONGS[i].0;
        let mut bytes = Vec::new();
        let track = std::fs::File::open(path(id))
            .and_then(|file| file.take((MAX_BYTES + 1) as u64).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())
            .and_then(|_| decode(&bytes, id));
        match track {
            Ok(track) => songs.put(i, track),
            // 後から足した曲は、無くても走れる。
            Err(_) if i >= FIRST && !path(id).exists() => false,
            Err(reason) => {
                failed(id, reason);
                false
            }
        }
    };
    if (0..FIRST).all(&read) {
        std::thread::spawn(move || (FIRST..MAX_RESIDENT).for_each(|i| _ = read(i)));
    }
}

pub(super) fn tracks() -> Option<Arc<Library>> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(load);
    }
    LIBRARY
        .get()
        .filter(|songs| songs.first().is_some())
        .cloned()
}

pub(super) fn trouble() -> Option<String> {
    TROUBLE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// 最初の2曲。両方が正しいときだけ使う。
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = speakersSongs)]
pub fn install(eighties: &[u8], ancient: &[u8]) -> Result<(), wasm_bindgen::JsError> {
    if loaded() != 0 {
        return Err(wasm_bindgen::JsError::new("songs already installed"));
    }
    let read = |bytes: &[u8], i: usize| {
        decode(bytes, SONGS[i].0).map_err(|e| wasm_bindgen::JsError::new(&e))
    };
    let pair = [read(eighties, 0)?, read(ancient, 1)?];
    let songs = library();
    for (i, track) in pair.into_iter().enumerate() {
        songs.put(i, track);
    }
    Ok(())
}

/// 走っている間に届いた曲。計算のスレッドで展開し、上限を超えたら古い曲から退避する。
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = speakersSong)]
pub fn add(id: &str, bytes: Vec<u8>) -> Result<(), wasm_bindgen::JsError> {
    static DECODING: Mutex<()> = Mutex::new(());
    let i = SONGS
        .iter()
        .position(|(name, _)| *name == id)
        .ok_or_else(|| wasm_bindgen::JsError::new("unknown song"))?;
    rayon::spawn(move || {
        let _guard = DECODING.lock().unwrap_or_else(|e| e.into_inner());
        match decode(&bytes, SONGS[i].0) {
            Ok(track) => {
                _ = library().put_lru(i, track, MAX_RESIDENT, || PROTECTED.load(Ordering::Acquire));
            }
            Err(reason) => failed(SONGS[i].0, reason),
        }
    });
    Ok(())
}

/// ジュークボックス用。PCM に復号せず、メタ情報・口パク曲線・生の Ogg ステムだけを返す。
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = speakersUnpackJukebox)]
pub fn unpack_jukebox(bytes: &[u8]) -> Result<js_sys::Object, wasm_bindgen::JsError> {
    use js_sys::{Object, Reflect, Uint8Array};
    use wasm_bindgen::JsValue;
    let err = |e: String| wasm_bindgen::JsError::new(&e);
    if bytes.len() > MAX_BYTES {
        return Err(err("song pack exceeds its budget".into()));
    }
    let pak = pak::Pak::parse(bytes).map_err(err)?;
    let meta_bytes = pak
        .read(
            pak.find("song.json")
                .ok_or_else(|| err("missing song.json".into()))?,
        )
        .map_err(err)?;
    let meta = sound::deck::SongMeta::parse(&meta_bytes).map_err(err)?;
    let meta_str = std::str::from_utf8(&meta_bytes).map_err(|e| err(e.to_string()))?;
    let level_bytes = pak
        .read(
            pak.find("vocal-level")
                .ok_or_else(|| err("missing vocal-level".into()))?,
        )
        .map_err(err)?;
    let levels: Vec<u8> = serde_json::from_slice(&level_bytes).map_err(|e| err(e.to_string()))?;
    let stems = Object::new();
    for role in meta.stems.keys() {
        let name = format!("{role}.ogg");
        let raw = pak
            .read(
                pak.find(&name)
                    .ok_or_else(|| err(format!("missing {name}")))?,
            )
            .map_err(err)?;
        let arr = Uint8Array::from(raw.as_slice());
        Reflect::set(&stems, &JsValue::from_str(role), &arr)
            .map_err(|_| err("failed to attach stem".into()))?;
    }
    let out = Object::new();
    Reflect::set(
        &out,
        &JsValue::from_str("meta"),
        &JsValue::from_str(meta_str),
    )
    .map_err(|_| err("failed to attach meta".into()))?;
    Reflect::set(
        &out,
        &JsValue::from_str("vocalLevel"),
        &Uint8Array::from(levels.as_slice()),
    )
    .map_err(|_| err("failed to attach vocalLevel".into()))?;
    Reflect::set(&out, &JsValue::from_str("stems"), &stems)
        .map_err(|_| err("failed to attach stems".into()))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Era::*;
    const TOUR: [Era; 5] = [Y1980, Ancient, NearFuture, Modern, FarFuture];

    #[test]
    fn malformed_and_oversized_packs_fail() {
        assert!(decode(b"broken", "eighties").is_err());
        assert!(decode(&vec![0; MAX_BYTES + 1], "eighties").is_err());
    }

    #[test]
    fn each_lap_plays_its_own_era_and_the_next_race_changes_every_song() {
        let first = plan(0x3ff, 0, TOUR);
        assert_eq!(first, [0, 1, 2, 4, 3]);
        let second = plan(0x3ff, 1, TOUR);
        assert_eq!(second, [5, 6, 7, 9, 8]);
        for ((a, b), era) in first.into_iter().zip(second).zip(TOUR) {
            assert_ne!(a, b);
            assert!([a, b].iter().all(|&i| SONGS[usize::from(i)].1 == era));
        }
        assert_eq!(plan(0x3ff, 2, TOUR), first);
    }

    #[test]
    fn all_25_active_songs_are_selected_across_turns() {
        let all_active = (1u32 << 25) - 1;
        let mut seen = 0u32;
        for turn in 0..8 {
            for i in plan(all_active, turn, TOUR) {
                seen |= 1u32 << i;
            }
        }
        assert_eq!(seen, all_active);
    }

    #[test]
    fn missing_songs_are_covered_by_loaded_ones() {
        // 2曲だけ読めた時点の並び。未来と現代の周にも、読めている曲を当てる。
        for turn in 0..4 {
            let songs = plan(0b11, turn, TOUR);
            assert_eq!([songs[0], songs[1]], [0, 1]);
            assert!(songs.iter().all(|&i| i < 2));
        }
        assert_eq!(plan(0, 3, TOUR), [0; 5]);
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
