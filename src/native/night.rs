//! Optional local visual packs beside the executable. High mips are read after presentation.
use pr88::{play::Play, screen::Screen};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};
type Pair = [Vec<u8>; 2];
pub struct Pending {
    folder: Option<PathBuf>,
    reader: Option<Receiver<Result<Option<Pair>, String>>>,
}
pub(crate) fn pair(folder: &Path, suffix: &str) -> Result<Option<Pair>, String> {
    let paths = ["car-2", "era-1980"].map(|id| folder.join(format!("{id}{suffix}.pak")));
    if paths.iter().all(|p| !p.exists()) {
        return Ok(None);
    }
    let read = |path: &Path| -> Result<Vec<u8>, String> {
        let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
        if !meta.is_file()
            || meta.file_type().is_symlink()
            || meta.len() == 0
            || meta.len() > 48 * 1024 * 1024
        {
            return Err("景色のファイルを確認してください".into());
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .map_err(|e| e.to_string())?
            .take(48 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > 48 * 1024 * 1024 {
            return Err("景色の大きさが予算を超えました".into());
        }
        Ok(bytes)
    };
    Ok(Some([read(&paths[0])?, read(&paths[1])?]))
}
impl Pending {
    pub fn load(screen: &mut Screen, play: &mut Play) -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let folder = exe.parent().ok_or("起動場所がありません")?.join("assets");
        let mut pending = Self {
            folder: None,
            reader: None,
        };
        if let Some([car, era]) = pair(&folder, "")? {
            if !screen.supports_bc() {
                return Err("この端末には対応していません".into());
            }
            let start = std::time::Instant::now();
            screen.load_night(play, &car, &era)?;
            println!(
                "visual base bytes={} install_ms={:.2}",
                car.len() + era.len(),
                start.elapsed().as_secs_f64() * 1000.
            );
            if screen.wants_hi() {
                pending.folder = Some(folder);
            }
        }
        Ok(pending)
    }
    pub fn presented(&mut self, screen: &mut Screen) -> Result<(), String> {
        if let Some(folder) = self.folder.take() {
            let (sender, receiver) = mpsc::channel();
            self.reader = Some(receiver);
            std::thread::spawn(move || {
                let _ = sender.send(pair(&folder, "-hi"));
            });
        }
        if let Some(reader) = &self.reader {
            match reader.try_recv() {
                Ok(result) => {
                    self.reader = None;
                    if let Some([car, era]) = result? {
                        screen.upgrade_night(&car, &era)?;
                        println!("visual hi bytes={}", car.len() + era.len());
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.reader = None;
                    return Err("景色の読み込みが中断しました".into());
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_pair_requires_both_and_bounds_regular_files() {
        let dir = std::env::temp_dir().join(format!(
            "pr88-night-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        assert!(pair(&dir, "").unwrap().is_none());
        std::fs::write(dir.join("car-2.pak"), [1, 2, 3]).unwrap();
        assert!(pair(&dir, "").is_err());
        std::fs::write(dir.join("era-1980.pak"), [4, 5]).unwrap();
        assert_eq!(pair(&dir, "").unwrap(), Some([vec![1, 2, 3], vec![4, 5]]));
        assert!(pair(&dir, "-hi").unwrap().is_none());
        std::fs::write(dir.join("era-1980.pak"), []).unwrap();
        assert!(pair(&dir, "").is_err());
        for name in ["car-2.pak", "era-1980.pak"] {
            std::fs::remove_file(dir.join(name)).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }
}
