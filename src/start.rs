//! 窓とブラウザから同じ条件で試走するための設定。
use rally::{track::Era, tuning::Table};

#[derive(Clone)]
pub struct Start {
    pub table: Table,
    pub era: Era,
    pub mute: bool,
}

impl Start {
    pub fn load() -> Result<Self, String> {
        Ok(Self {
            table: Table::load()?,
            era: Era::Y1980,
            mute: false,
        })
    }

    /// 数値を替える入口は手元のビルドだけに入れる。
    #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        match name {
            "era" => {
                self.era = match value {
                    "1980" | "y1980" => Era::Y1980,
                    "ancient" => Era::Ancient,
                    _ => {
                        return Err(format!(
                            "時代は 1980 または ancient を指定してください ({value})"
                        ));
                    }
                }
            }
            "laps" => {
                let n = value
                    .parse::<u16>()
                    .map_err(|_| format!("周回に整数を指定してください ({value})"))?;
                self.table.set("周回", f64::from(n))?;
            }
            "car" if value == "2" => {}
            "car" => return Err("この版で選べる車は 2 だけです".into()),
            _ => return Err(format!("知らない設定です ({name})")),
        }
        Ok(())
    }

    #[cfg(any(target_arch = "wasm32", test))]
    pub fn web(options: &str) -> Result<Self, String> {
        let values: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(options).map_err(|e| format!("起動の設定を読めません ({e})"))?;
        let mut start = Self::load()?;
        start.mute = values.contains_key("mute");
        #[cfg(feature = "dev")]
        for key in ["era", "car", "laps"] {
            if let Some(value) = values.get(key).and_then(|v| v.as_str()) {
                start.set(key, value)?;
            }
        }
        Ok(start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 配布版ではレースの設定を上書きできない() {
        let test =
            Start::web(r#"{"era":"ancient","laps":"1","mute":"","instrument":"on"}"#).unwrap();
        assert!(test.mute);
        let tuning = test.table.tuning().unwrap();
        if cfg!(feature = "dev") {
            assert_eq!(test.era, Era::Ancient);
            assert_eq!(tuning.laps, 1);
        } else {
            assert_eq!(test.era, Era::Y1980);
            assert_eq!(
                tuning.laps,
                Start::load().unwrap().table.tuning().unwrap().laps
            );
        }
    }

    #[test]
    fn 動かせない条件なら理由を返す() {
        let mut start = Start::load().unwrap();
        for (key, v) in [
            ("laps", "0"),
            ("laps", "1.5"),
            ("era", "unknown"),
            ("car", "1"),
        ] {
            assert!(start.set(key, v).is_err());
        }
    }
}
