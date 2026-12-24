//! Windows開発版の保存先。鍵の意味と版の判断は Book に任せる。
use rally::{save::Book, track::Track};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX: u64 = 16 * 1024 * 1024;
const MAGIC: &[u8; 8] = b"PR88KV\0\0";

pub(super) struct Store {
    path: PathBuf,
    _owner: Option<File>,
    writable: bool,
    values: BTreeMap<String, Vec<u8>>,
}
fn folder(variable: &str, fallback: &str) -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os(variable) {
        return Ok(PathBuf::from(path));
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(exe
        .parent()
        .ok_or("実行ファイルの場所がありません")?
        .join(fallback))
}
impl Store {
    pub(super) fn open(track: &Track) -> (Option<Self>, Book, Option<String>) {
        match folder("PR88_SAVE_DIR", "records").and_then(|p| Self::at(&p, track)) {
            Ok(result) => result,
            Err(e) => (
                None,
                Book::default(),
                Some(format!("記録を保存できません。このまま遊べます。{e}")),
            ),
        }
    }
    fn at(dir: &Path, track: &Track) -> Result<(Option<Self>, Book, Option<String>), String> {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let owner = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("owner.lock"))
            .map_err(|e| e.to_string())?;
        let writable = owner.try_lock().is_ok();
        let path = dir.join("records.bin");
        let mut message =
            (!writable).then(|| "別の窓で開いているため、この窓では記録を保存しません。".into());
        let mut valid = true;
        let values = if path.exists() {
            let loaded = (|| {
                let f = File::open(&path)?;
                if f.metadata()?.len() > MAX {
                    return Err(std::io::Error::other("保存が大きすぎます"));
                }
                let mut b = Vec::new();
                f.take(MAX + 1).read_to_end(&mut b)?;
                decode(&b).map_err(std::io::Error::other)
            })();
            match loaded {
                Ok(v) => v,
                Err(e) => {
                    valid = false;
                    message = Some(format!(
                        "保存を読み込めません。元のファイルを保護します。{e}"
                    ));
                    BTreeMap::new()
                }
            }
        } else {
            BTreeMap::new()
        };
        let mut book = Book::default();
        for (key, bytes) in &values {
            if let Err(e) = book.restore(track, key, bytes) {
                message.get_or_insert_with(|| e.into());
            }
        }
        Ok((
            Some(Self {
                path,
                _owner: Some(owner),
                writable: writable && valid,
                values,
            }),
            book,
            message,
        ))
    }
    pub(super) fn write(&mut self, entries: Vec<(String, Vec<u8>)>) -> Result<(), String> {
        if !self.writable || entries.is_empty() {
            return Ok(());
        }
        let mut candidate = self.values.clone();
        candidate.extend(entries);
        let bytes = encode(&candidate)?;
        let temp = self.path.with_extension("pending");
        let result = (|| {
            let mut f = File::create(&temp)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
            drop(f);
            fs::rename(&temp, &self.path)
        })();
        match result {
            Ok(()) => {
                self.values = candidate;
                Ok(())
            }
            Err(e) => {
                self.writable = false;
                Err(format!("記録を保存できません。このまま遊べます。{e}"))
            }
        }
    }
}
fn crc(bytes: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in bytes {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = (c >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(c & 1));
        }
    }
    !c
}
fn encode(values: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    if values.len() > 256 {
        return Err("保存の鍵が多すぎます".into());
    }
    let mut out = MAGIC.to_vec();
    out.extend(1u32.to_le_bytes());
    out.extend((values.len() as u32).to_le_bytes());
    for (k, v) in values {
        if k.len() > 256 || v.len() > 2 * 1024 * 1024 {
            return Err("保存の大きさが範囲外です".into());
        }
        out.extend((k.len() as u32).to_le_bytes());
        out.extend((v.len() as u32).to_le_bytes());
        out.extend(k.as_bytes());
        out.extend(v);
    }
    out.extend(crc(&out).to_le_bytes());
    if out.len() as u64 > MAX {
        return Err("保存が大きすぎます".into());
    }
    Ok(out)
}
fn decode(b: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let fail = || "保存ファイルの形式が違います".to_owned();
    if b.len() < 20 || b.len() as u64 > MAX || &b[..8] != MAGIC {
        return Err(fail());
    }
    let word = |i| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    if word(8) != 1 {
        return Err("この保存ファイルの版には対応していません".into());
    }
    let end = b.len() - 4;
    if crc(&b[..end]) != word(end) {
        return Err("保存ファイルが壊れています".into());
    }
    let count = word(12);
    if count > 256 {
        return Err(fail());
    }
    let mut at = 16;
    let mut out = BTreeMap::new();
    for _ in 0..count {
        if end - at < 8 {
            return Err(fail());
        }
        let k = word(at) as usize;
        let n = word(at + 4) as usize;
        at += 8;
        if k > 256 || n > 2 * 1024 * 1024 || k + n > end - at {
            return Err(fail());
        }
        let key = std::str::from_utf8(&b[at..at + k])
            .map_err(|_| fail())?
            .to_owned();
        at += k;
        if out.insert(key, b[at..at + n].to_vec()).is_some() {
            return Err(fail());
        }
        at += n;
    }
    if at != end {
        return Err(fail());
    }
    Ok(out)
}
pub(crate) fn report(json: &str) -> Result<PathBuf, String> {
    let dir = folder("PR88_REPORT_DIR", "reports")?;
    report_at(json, &dir)
}
fn report_at(json: &str, dir: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    for serial in 0..1000 {
        let path = dir.join(format!("m1-{stamp}-{}-{serial}.json", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                f.write_all(json.as_bytes()).map_err(|e| e.to_string())?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("測定の保存先を用意できません".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn temporary() -> PathBuf {
        let root = std::env::temp_dir();
        root.join(format!(
            "native-store-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }
    #[test]
    fn reports_keep_each_run_and_fail_without_overwriting() {
        let dir = temporary();
        let a = report_at("{\"v\":1}", &dir).unwrap();
        let b = report_at("{\"v\":2}", &dir).unwrap();
        assert_ne!(a, b);
        assert_eq!(fs::read_to_string(&a).unwrap(), "{\"v\":1}");
        assert_eq!(fs::read_to_string(&b).unwrap(), "{\"v\":2}");
        assert!(report_at("{}", &a).is_err());
        assert_eq!(fs::read_to_string(&a).unwrap(), "{\"v\":1}");
    }
    #[test]
    fn envelope_and_corruption() {
        let v = BTreeMap::from([
            ("settings".into(), vec![1, 2, 3]),
            ("run/ancient/ghost".into(), vec![0; 200]),
        ]);
        let b = encode(&v).unwrap();
        assert_eq!(decode(&b).unwrap(), v);
        for n in 0..b.len() {
            assert!(decode(&b[..n]).is_err());
            let mut c = b.clone();
            c[n] ^= 1;
            assert!(decode(&c).is_err());
        }
    }
    #[test]
    fn atomic_replacement_lock_and_broken_file() {
        let dir = temporary();
        let track = Track::new(&rally::tuning::Tuning::load().unwrap()).unwrap();
        let (mut first, _, msg) = Store::at(&dir, &track).unwrap();
        assert!(msg.is_none());
        first
            .as_mut()
            .unwrap()
            .write(vec![("settings".into(), br#"{"v":0}"#.to_vec())])
            .unwrap();
        let (mut second, _, msg) = Store::at(&dir, &track).unwrap();
        assert!(msg.is_some());
        second
            .as_mut()
            .unwrap()
            .write(vec![("other".into(), vec![1])])
            .unwrap();
        assert!(
            !decode(&fs::read(dir.join("records.bin")).unwrap())
                .unwrap()
                .contains_key("other")
        );
        drop(first);
        drop(second);
        let (mut next, _, _) = Store::at(&dir, &track).unwrap();
        next.as_mut()
            .unwrap()
            .write(vec![("settings".into(), vec![2])])
            .unwrap();
        assert_eq!(
            decode(&fs::read(dir.join("records.bin")).unwrap()).unwrap()["settings"],
            [2]
        );
        drop(next);
        fs::write(dir.join("records.bin"), b"broken").unwrap();
        let (mut broken, _, msg) = Store::at(&dir, &track).unwrap();
        assert!(msg.is_some());
        broken
            .as_mut()
            .unwrap()
            .write(vec![("settings".into(), vec![3])])
            .unwrap();
        assert_eq!(fs::read(dir.join("records.bin")).unwrap(), b"broken");
    }
}
