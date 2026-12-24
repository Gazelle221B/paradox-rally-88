//! 窓とブラウザから同じ条件で試走するための設定。
#[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
use rally::pilot::{Pilot, Skill};
use rally::{assist::Assist, track::Era, tuning::Table};

#[derive(Clone)]
pub struct Start {
    pub table: Table,
    /// 手元で調整した起動。既定へ戻した後やリトライでも記録には数えない。
    pub adjusted: bool,
    pub era: Era,
    pub mute: bool,
    pub assist: Assist,
    pub first88: bool,
    pub measure_click: bool,
    pub gentle: bool,
    pub audio_sync_ms: i16,
    explicit_assist: bool,
    explicit_first: bool,
    #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
    pub measure_m1: bool,
    #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
    pub cost: bool,
    #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
    pub pilot: Option<Skill>,
    /// 曲の順番は公開版でも決める。外部からの指定は開発時だけ受ける。
    pub seed: u64,
    #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
    pub gate_entry: Option<GateEntry>,
}

#[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
#[derive(Clone, Copy)]
pub struct GateEntry {
    mph: f64,
    nitro: bool,
}

impl Start {
    pub fn load() -> Result<Self, String> {
        Ok(Self {
            table: Table::load()?,
            adjusted: false,
            era: Era::Y1980,
            mute: false,
            assist: Assist::Easy,
            first88: true,
            measure_click: false,
            gentle: false,
            audio_sync_ms: 0,
            explicit_assist: false,
            explicit_first: false,
            #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
            measure_m1: false,
            #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
            cost: false,
            #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
            pilot: None,
            seed: 88,
            #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
            gate_entry: None,
        })
    }

    #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
    pub fn scene_name(&self) -> &'static str {
        match self.gate_entry {
            Some(g) if g.nitro => "nitro-110",
            Some(g) if g.mph == 40. => "gate-40",
            Some(_) => "gate-30",
            None if self.cost => "cost",
            None => "arcade",
        }
    }

    pub fn recorded(&self) -> bool {
        #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
        if self.cost || self.pilot.is_some() || self.gate_entry.is_some() {
            return false;
        }
        !self.adjusted && !self.measure_click && self.table.changes() == "{}"
    }

    pub(crate) fn restore(&mut self, book: &rally::save::Book) {
        if !self.recorded() {
            return;
        }
        if let Some(saved) = book.settings() {
            if !self.explicit_assist {
                self.assist = saved.assist;
            }
            if !self.explicit_first {
                self.first88 = saved.first88;
            }
            self.gentle = saved.gentle;
            self.audio_sync_ms = saved.audio_sync_ms;
        }
        if book.completed() && !self.explicit_first {
            self.first88 = false;
        }
    }

    pub fn race(&self) -> Result<rally::Race, String> {
        let tuning = self.table.tuning()?;
        #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
        if let Some(entry) = self.gate_entry {
            let track = rally::track::Track::new(&tuning)?;
            let first = track
                .sections()
                .iter()
                .find(|section| section.zone.final_straight)
                .ok_or("最終直線がありません")?;
            return rally::Race::at(
                tuning,
                self.era,
                first.start,
                entry.mph * rally::tuning::MPH,
            );
        }
        let mut race = rally::Race::new(tuning, self.era)?;
        race.set_assist(self.assist, self.first88);
        let mut guests =
            rally::wire::decode(race.track(), include_bytes!("../data/guests/y1980.pr88run"))?;
        guests.extend(rally::wire::decode(
            race.track(),
            include_bytes!("../data/guests/ancient.pr88run"),
        )?);
        race.enable_arcade(guests, self.trial())?;
        Ok(race)
    }

    pub fn trial(&self) -> rally::Trial {
        #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
        if self.cost {
            return rally::Trial::cost();
        }
        rally::Trial::default()
    }

    #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
    pub fn driver(&self) -> Option<Pilot> {
        self.pilot.map(|skill| Pilot::new(skill, self.seed))
    }

    /// S-3 と同じ、最終直線に入ってからのアクセルとニトロだけを操作する。
    #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
    pub fn scene_input(&self, race: &rally::Race) -> Option<rally::Controls> {
        let entry = self.gate_entry?;
        if race.laps().number() != 1 || race.phase() != rally::Phase::Running {
            return None;
        }
        let c = race.car();
        let from = race
            .track()
            .sections()
            .iter()
            .find(|s| s.zone.final_straight)?
            .start;
        Some(rally::Controls {
            throttle: 1.,
            nitro: entry.nitro && c.dist >= from + 110. && c.gauge >= race.tuning().gauge_start,
            ..Default::default()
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
            "measure" if value == "click" => self.measure_click = true,
            "measure" if value == "m1" => self.measure_m1 = true,
            // The browser collects M2 worklet timestamps. The pilot still races normally.
            "measure" if value == "m2" => {}
            "scene" if value == "cost" => {
                self.gate_entry = None;
                self.cost = true;
                self.measure_m1 = true;
            }
            "assist" => {
                self.explicit_assist = true;
                self.assist = match value {
                    "easy" => Assist::Easy,
                    "normal" => Assist::Normal,
                    "off" => Assist::Off,
                    _ => return Err(format!("補助は easy、normal、off のいずれかです ({value})")),
                }
            }
            "first88" => {
                self.explicit_first = true;
                self.first88 = match value {
                    "on" => true,
                    "off" => false,
                    _ => return Err(format!("初回の補助は on または off です ({value})")),
                }
            }
            "pilot" => {
                self.pilot = Some(match value {
                    "ideal" => Skill::Ideal,
                    // 腕前の幅の中央。実際の人の記録には数えない。
                    "human" => Skill::Human(0.5),
                    _ => return Err(format!("自動運転は ideal または human です ({value})")),
                })
            }
            "seed" => {
                self.seed = value
                    .parse()
                    .map_err(|_| format!("種は0以上の整数です ({value})"))?
            }
            "scene" => {
                self.gate_entry = Some(match value {
                    "gate-40" => GateEntry {
                        mph: 40.,
                        nitro: false,
                    },
                    "gate-30" | "nitro-110" => GateEntry {
                        mph: 30.,
                        nitro: value == "nitro-110",
                    },
                    _ => return Err(format!("試走する場面がありません ({value})")),
                })
            }
            "car" => return Err("この版で選べる車は 2 だけです".into()),
            _ => return Err(format!("知らない設定です ({name})")),
        }
        if self.cost {
            self.era = Era::Y1980;
            self.assist = Assist::Off;
            self.first88 = false;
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
        for key in [
            "era", "car", "laps", "scene", "assist", "first88", "pilot", "seed", "measure",
        ] {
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
            Start::web(r#"{"era":"ancient","laps":"1","mute":"","instrument":"on","assist":"off","pilot":"ideal","first88":"off","seed":"42"}"#).unwrap();
        assert!(test.mute);
        let tuning = test.table.tuning().unwrap();
        if cfg!(feature = "dev") {
            assert_eq!(test.era, Era::Ancient);
            assert_eq!(test.pilot, Some(Skill::Ideal));
            assert_eq!(test.assist, Assist::Off);
            assert!(!test.first88);
            assert_eq!(test.seed, 42);
            assert_eq!(tuning.laps, 1);
        } else {
            assert_eq!(test.era, Era::Y1980);
            assert!(test.pilot.is_none());
            assert_eq!(test.assist, Assist::Easy);
            assert!(test.first88);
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
