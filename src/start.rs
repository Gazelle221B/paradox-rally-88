//! 窓とブラウザから同じ条件で試走するための設定。
#[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
use rally::pilot::{Pilot, Skill};
use rally::{assist::Assist, track::Era, tuning::Table};

/// 手元の描画測定と比較撮影の設定。公開版の URL からは変更しない。
#[derive(Default, Clone, Copy, Debug)]
pub struct Visual {
    pub light: bool,
    pub no_mirror: bool,
    pub no_msaa: bool,
    pub no_blur: bool,
    pub photo: Option<f32>,
    pub view: Viewpoint,
}
impl Visual {
    pub fn mirror(self) -> bool {
        !self.light && !self.no_mirror
    }
    pub fn msaa(self) -> bool {
        !self.light && !self.no_msaa
    }
    pub fn blur(self) -> bool {
        !self.light && !self.no_blur
    }
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Viewpoint {
    #[default]
    Drive,
    Front,
    Side,
}
/// 景色と曲と先客がそろっている時代。
pub const ERAS: [Era; 5] = [
    Era::Y1980,
    Era::Ancient,
    Era::Modern,
    Era::NearFuture,
    Era::FarFuture,
];

#[derive(Clone)]
pub struct Start {
    pub visual: Visual,
    pub table: Table,
    /// 手元で調整した起動。既定へ戻した後やリトライでも記録には数えない。
    pub adjusted: bool,
    pub era: Era,
    /// 決まった並びで4時代を回る。時代を指定した試走では、指定した時代ともう1つを交互に走る。
    tour: bool,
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
            visual: Visual::default(),
            table: Table::load()?,
            adjusted: false,
            era: Era::Y1980,
            tour: true,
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
        if self.cost
            || self.pilot.is_some()
            || self.gate_entry.is_some()
            || self.visual.photo.is_some()
            || self.visual.view != Viewpoint::Drive
        {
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
        if let Some(offset) = self.visual.photo {
            let track = rally::track::Track::new(&tuning)?;
            let first = track
                .sections()
                .iter()
                .find(|s| s.zone.final_straight)
                .ok_or("最終直線がありません")?;
            return rally::Race::at(tuning, self.era, first.start + f64::from(offset), 0.);
        }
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
        let mut race = if self.tour && self.era == Era::Y1980 {
            rally::Race::tour(tuning, rally::setlist::setlist(self.seed, &ERAS)?)?
        } else {
            rally::Race::new(tuning, self.era)?
        };
        race.set_assist(self.assist, self.first88);
        let mut guests = Vec::new();
        for bytes in [
            include_bytes!("../data/guests/y1980.pr88run").as_slice(),
            include_bytes!("../data/guests/ancient.pr88run"),
            include_bytes!("../data/guests/modern.pr88run"),
            include_bytes!("../data/guests/nearfut.pr88run"),
            include_bytes!("../data/guests/farfut.pr88run"),
        ] {
            guests.extend(rally::wire::decode(race.track(), bytes)?);
        }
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
            "quality" => {
                self.visual.light = match value {
                    "standard" => false,
                    "light" => true,
                    _ => return Err("画質は standard または light です".into()),
                }
            }
            "mirror" | "msaa" | "blur" => {
                let off = match value {
                    "0" => true,
                    "1" => false,
                    _ => return Err("描画の切り替えは 0 または 1 です".into()),
                };
                match name {
                    "mirror" => self.visual.no_mirror = off,
                    "msaa" => self.visual.no_msaa = off,
                    _ => self.visual.no_blur = off,
                }
            }
            "photo" => {
                let offset: f32 = value.parse().map_err(|_| "撮影位置は0〜179 mです")?;
                if !offset.is_finite() || !(0. ..=179.).contains(&offset) {
                    return Err("撮影位置は0〜179 mです".into());
                }
                self.visual.photo = Some(offset);
                self.mute = true;
            }
            "view" => {
                self.visual.view = match value {
                    "drive" => Viewpoint::Drive,
                    "front" => Viewpoint::Front,
                    "side" => Viewpoint::Side,
                    _ => return Err("視点は drive、front、side です".into()),
                }
            }
            "era" => {
                self.era = match value {
                    "1980" | "y1980" => Era::Y1980,
                    "ancient" => Era::Ancient,
                    "modern" | "touge" => Era::Modern,
                    "near" | "nearfut" => Era::NearFuture,
                    "far" | "farfut" => Era::FarFuture,
                    _ => {
                        return Err(format!(
                            "時代は 1980、ancient、modern、near、far から指定してください ({value})"
                        ));
                    }
                };
                self.tour = false;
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
            self.tour = false;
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
            "quality", "mirror", "msaa", "blur", "photo", "view",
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
    fn visual_options_validate_and_photo_uses_final_straight() {
        let mut start = Start::load().unwrap();
        for (name, value) in [
            ("quality", "light"),
            ("mirror", "0"),
            ("msaa", "0"),
            ("blur", "0"),
            ("photo", "60"),
            ("view", "front"),
        ] {
            start.set(name, value).unwrap();
        }
        assert!(
            start.visual.light
                && start.visual.no_mirror
                && start.visual.no_msaa
                && start.visual.no_blur
        );
        assert_eq!(start.visual.view, Viewpoint::Front);
        assert!(!start.recorded());
        let race = start.race().unwrap();
        let first = race
            .track()
            .sections()
            .iter()
            .find(|s| s.zone.final_straight)
            .unwrap();
        assert!((race.car().dist - first.start - 60.).abs() < 1e-5);
        assert_eq!(race.car().v, 0.);
        for (name, value) in [
            ("quality", "low"),
            ("mirror", "false"),
            ("msaa", "2"),
            ("blur", ""),
            ("photo", "NaN"),
            ("photo", "inf"),
            ("photo", "-1"),
            ("photo", "180"),
            ("view", "rear"),
        ] {
            assert!(start.set(name, value).is_err(), "{name}={value}");
        }
        let web = Start::web(r#"{"quality":"light","photo":"60","view":"side"}"#).unwrap();
        assert_eq!(web.visual.light, cfg!(feature = "dev"));
        assert_eq!(web.visual.photo, cfg!(feature = "dev").then_some(60.));
    }
    #[test]
    fn 何も指定しなければ5時代を回り_最後は超未来になる() {
        let race = Start::load().unwrap().race().unwrap();
        assert_eq!(
            [1, 2, 3, 4, 5].map(|lap| race.era_at(lap)),
            [
                Era::Y1980,
                Era::Ancient,
                Era::NearFuture,
                Era::Modern,
                Era::FarFuture,
            ]
        );
        for (name, era) in [
            ("1980", ERAS[0]),
            ("modern", ERAS[2]),
            ("near", ERAS[3]),
            ("far", ERAS[4]),
        ] {
            let mut start = Start::load().unwrap();
            start.set("era", name).unwrap();
            let race = start.race().unwrap();
            assert_eq!((race.era_at(1), race.era_at(3)), (era, era));
            assert_ne!(race.era_at(2), era);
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
