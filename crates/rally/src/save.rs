//! 保存候補の検査。ファイルとブラウザの口は外枠が持つ。
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    assist::Assist,
    track::{Era, Track},
    wire::{self, REFERENCE, Run},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub mute: bool,
    pub assist: Assist,
    pub first88: bool,
    pub gentle: bool,
    pub audio_sync_ms: i16,
}

pub const SYNC_MIN_MS: i16 = -100;
pub const SYNC_MAX_MS: i16 = 200;

impl Default for Settings {
    fn default() -> Self {
        Self {
            mute: false,
            assist: Assist::Easy,
            first88: true,
            gentle: false,
            audio_sync_ms: 0,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    v: u32,
    #[serde(default)]
    completed: bool,
    #[serde(default)]
    best: BTreeMap<String, u32>,
    #[serde(default)]
    totals: BTreeMap<String, u32>,
}

#[derive(Clone, Debug, Default)]
pub struct Book {
    settings: Option<Settings>,
    profile: Profile,
    runs: BTreeMap<String, Run>,
    blocked: BTreeSet<String>,
    pending: BTreeMap<String, Vec<u8>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub first_finish: bool,
    pub new_best: bool,
}

impl Book {
    pub fn pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// v0 は初期のJSON。省かれた設定と記録は既定値へ移す。
    pub fn restore(&mut self, track: &Track, key: &str, bytes: &[u8]) -> Result<(), &'static str> {
        if key == "settings" || key == "profile" {
            if bytes.len() > 1024 * 1024 {
                return Err("保存が大きすぎます");
            }
            let mut value: Value = serde_json::from_slice(bytes).map_err(|_| "保存を読めません")?;
            let v = value
                .get("v")
                .and_then(Value::as_u64)
                .ok_or("保存の版がありません")?;
            if v > 1 {
                self.block(key);
                return Err("ページを読み込み直してください");
            }
            if key == "settings" {
                let mut settings = Settings::default();
                for (name, dest) in [
                    ("mute", &mut settings.mute),
                    ("first88", &mut settings.first88),
                    ("gentle", &mut settings.gentle),
                ] {
                    if let Some(value) = value.get(name) {
                        *dest = value.as_bool().ok_or("設定の値が不正です")?;
                    } else if v == 1 {
                        return Err("設定が足りません");
                    }
                }
                // M1 の v1 にはこの項目がない。新しい項目だけを省いても読める。
                if let Some(ms) = value.get("audioSyncMs") {
                    settings.audio_sync_ms = ms
                        .as_i64()
                        .and_then(|n| i16::try_from(n).ok())
                        .filter(|n| (SYNC_MIN_MS..=SYNC_MAX_MS).contains(n))
                        .ok_or("音のずれの値が不正です")?;
                }
                settings.assist = match value.get("assist").and_then(Value::as_str) {
                    Some("easy") => Assist::Easy,
                    Some("normal") => Assist::Normal,
                    Some("off") => Assist::Off,
                    None if v == 0 => Assist::Easy,
                    _ => return Err("補助の値が不正です"),
                };
                self.settings = Some(settings);
            } else {
                value["v"] = json!(1);
                let p: Profile = serde_json::from_value(value).map_err(|_| "記録の値が不正です")?;
                if p.best.len() > 7
                    || p.totals.len() > 65536
                    || p.best
                        .iter()
                        .any(|(k, v)| !Era::ALL.iter().any(|e| e.id() == k) || *v == 0)
                    || p.totals.iter().any(|(k, v)| !valid_order(k) || *v == 0)
                {
                    return Err("記録の範囲が不正です");
                }
                self.profile = p;
            }
            Ok(())
        } else {
            let (era, guest) = run_key(key).ok_or("知らない保存の鍵です")?;
            if bytes.starts_with(b"PR88RUN\0")
                && bytes.len() >= 10
                && u16::from_le_bytes([bytes[8], bytes[9]]) > 1
            {
                self.block(key);
                return Err("ページを読み込み直してください");
            }
            let mut runs = wire::decode(track, bytes)?;
            if runs.len() != 1 {
                return Err("保存は1周ずつです");
            }
            let run = runs.remove(0);
            if run.era != era || run.marks & REFERENCE != 0 || (guest && !run.clean()) {
                return Err("保存の鍵と走りが合いません");
            }
            self.runs.insert(key.into(), run);
            Ok(())
        }
    }

    fn block(&mut self, key: &str) {
        self.blocked.insert(key.into());
        self.pending.remove(key);
    }

    pub fn settings(&self) -> Option<Settings> {
        self.settings
    }

    pub fn configure(&mut self, mut s: Settings) {
        if self.blocked.contains("settings") {
            return;
        }
        s.audio_sync_ms = s.audio_sync_ms.clamp(SYNC_MIN_MS, SYNC_MAX_MS);
        self.settings = Some(s);
        let assist = match s.assist {
            Assist::Easy => "easy",
            Assist::Normal => "normal",
            Assist::Off => "off",
        };
        self.pending.insert(
            "settings".into(),
            serde_json::to_vec(
                &json!({"v":1,"mute":s.mute,"assist":assist,"first88":s.first88,"gentle":s.gentle,
                    "audioSyncMs":s.audio_sync_ms}),
            )
            .expect("設定をJSONへ"),
        );
    }

    pub fn completed(&self) -> bool {
        self.profile.completed
    }

    pub fn best(&self, era: Era) -> Option<u32> {
        let time = *self.profile.best.get(era.id())?;
        let run = self.runs.get(&format!("run/{}/ghost", era.id()))?;
        (run.time == time).then_some(time)
    }

    pub fn total(&self, eras: &[Era]) -> Option<u32> {
        self.profile
            .totals
            .get(&order(eras.iter().copied()))
            .copied()
    }

    pub fn settle(
        &mut self,
        track: &Track,
        runs: &[Run],
        total: Option<u32>,
        reference: bool,
        practice: bool,
    ) -> Report {
        let mut report = Report::default();
        if practice || reference || runs.is_empty() || runs.iter().any(|r| r.marks & REFERENCE != 0)
        {
            return report;
        }
        let profile_open = !self.blocked.contains("profile");
        for run in runs {
            if !run.storable() {
                continue;
            }
            let Ok(bytes) = wire::encode(track, std::slice::from_ref(run)) else {
                continue;
            };
            let ghost = format!("run/{}/ghost", run.era.id());
            if profile_open
                && !self.blocked.contains(&ghost)
                && self.best(run.era).is_none_or(|time| run.time < time)
            {
                self.profile.best.insert(run.era.id().into(), run.time);
                self.runs.insert(ghost.clone(), run.clone());
                self.pending.insert(ghost, bytes.clone());
                report.new_best = true;
            }
            let guests: Vec<String> = (0..3)
                .map(|i| format!("run/{}/guest/{i}", run.era.id()))
                .collect();
            if run.clean() && !guests.iter().any(|k| self.blocked.contains(k)) {
                for i in (1..3).rev() {
                    if let Some(old) = self.runs.get(&guests[i - 1]).cloned()
                        && let Ok(bytes) = wire::encode(track, std::slice::from_ref(&old))
                    {
                        self.runs.insert(guests[i].clone(), old);
                        self.pending.insert(guests[i].clone(), bytes);
                    }
                }
                self.runs.insert(guests[0].clone(), run.clone());
                self.pending.insert(guests[0].clone(), bytes);
            }
        }
        if profile_open {
            if let Some(total) = total.filter(|n| *n > 0 && !runs.is_empty()) {
                let key = order(runs.iter().map(|r| r.era));
                let best = self.profile.totals.entry(key).or_insert(u32::MAX);
                if total < *best {
                    *best = total;
                    report.new_best = true;
                }
                report.first_finish = !self.profile.completed;
                self.profile.completed = true;
            }
            self.profile.v = 1;
            self.pending.insert(
                "profile".into(),
                serde_json::to_vec(&self.profile).expect("記録をJSONへ"),
            );
        }
        report
    }

    /// 外枠はこの1組を1つのトランザクションで保存する。
    pub fn saves(&mut self) -> Vec<(String, Vec<u8>)> {
        std::mem::take(&mut self.pending).into_iter().collect()
    }
}

fn order(eras: impl Iterator<Item = Era>) -> String {
    eras.map(Era::id).collect::<Vec<_>>().join(",")
}
fn valid_order(s: &str) -> bool {
    let a: Vec<_> = s.split(',').collect();
    (1..=8).contains(&a.len()) && a.iter().all(|s| Era::ALL.iter().any(|e| e.id() == *s))
}
fn run_key(key: &str) -> Option<(Era, bool)> {
    let p: Vec<_> = key.split('/').collect();
    let era = Era::ALL.into_iter().find(|e| p.get(1) == Some(&e.id()))?;
    if p.first() != Some(&"run") {
        return None;
    }
    match &p[2..] {
        ["ghost"] => Some((era, false)),
        ["guest", "0" | "1" | "2"] => Some((era, true)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        tuning::Tuning,
        wire::{CLEAN, MAX_POINTS, Point},
    };
    fn setup() -> (Track, Run) {
        let track = Track::new(&Tuning::load().unwrap()).unwrap();
        let length = (track.length() * 1000.).round() as u32;
        let run = Run {
            length,
            time: 57000,
            miss: None,
            era: Era::Y1980,
            car: 2,
            paint: 0,
            shade: 0,
            shade_color: 0,
            assist: Assist::Easy,
            marks: CLEAN,
            wrecks: vec![],
            points: vec![
                Point {
                    dist: 0,
                    tick: 0,
                    side: 0,
                    yaw: 0,
                    flags: 0,
                },
                Point {
                    dist: length as i32,
                    tick: 3420,
                    side: 0,
                    yaw: 0,
                    flags: 0,
                },
            ],
        };
        (track, run)
    }
    #[test]
    fn sync_accepts_older_saves_and_checks_new_values_before_replacing_settings() {
        let (track, _) = setup();
        let mut book = Book::default();
        let mut value = json!({"v":1,"mute":false,"assist":"off","first88":false,"gentle":true});
        book.restore(&track, "settings", &serde_json::to_vec(&value).unwrap())
            .unwrap();
        let old = book.settings().unwrap();
        assert_eq!(old.audio_sync_ms, 0);
        assert!(old.gentle);
        for bad in [
            json!(-101),
            json!(201),
            json!(3.5),
            json!("100"),
            json!(null),
            json!(65536),
        ] {
            value["audioSyncMs"] = bad;
            assert!(
                book.restore(&track, "settings", &serde_json::to_vec(&value).unwrap())
                    .is_err()
            );
            assert_eq!(book.settings(), Some(old));
        }
    }

    #[test]
    fn roundtrip_and_settings() {
        let (t, r) = setup();
        let mut b = Book::default();
        b.configure(Settings {
            mute: true,
            assist: Assist::Normal,
            gentle: true,
            first88: false,
            audio_sync_ms: -100,
        });
        let report = b.settle(&t, &[r], Some(57000), false, false);
        assert!(report.first_finish && report.new_best);
        let entries = b.saves();
        assert_eq!(entries.len(), 4);
        let mut restored = Book::default();
        for (key, bytes) in entries.iter().rev() {
            restored.restore(&t, key, bytes).unwrap();
        }
        assert_eq!(restored.settings(), b.settings());
        assert_eq!(restored.best(Era::Y1980), Some(57000));
        assert_eq!(restored.total(&[Era::Y1980]), Some(57000));
        assert!(restored.completed());
        assert!(restored.saves().is_empty());
        assert!(
            !restored
                .settle(&t, &[], Some(57000), false, false)
                .first_finish
        );
    }
    #[test]
    fn retry_dirty_and_newest_three() {
        let (t, mut r) = setup();
        let mut b = Book::default();
        for time in [60000, 59000, 58000, 57000] {
            r.time = time;
            b.settle(&t, std::slice::from_ref(&r), None, false, false);
            b.saves();
        }
        for (i, time) in [57000, 58000, 59000].into_iter().enumerate() {
            assert_eq!(b.runs[&format!("run/y1980/guest/{i}")].time, time);
        }
        assert!(!b.completed());
        assert_eq!(b.total(&[Era::Y1980]), None);
        r.marks = 0;
        r.miss = Some(123);
        r.time = 56000;
        assert!(b.settle(&t, &[r], None, false, false).new_best);
        assert_eq!(b.best(Era::Y1980), Some(56000));
        assert_eq!(b.runs["run/y1980/guest/0"].time, 57000);
    }
    #[test]
    fn excludes_reference_practice_and_oversized_laps() {
        let (t, r) = setup();
        for (reference, practice) in [(true, false), (false, true)] {
            let mut b = Book::default();
            b.settle(
                &t,
                std::slice::from_ref(&r),
                Some(57000),
                reference,
                practice,
            );
            assert!(b.saves().is_empty());
            assert!(!b.completed());
        }
        let mut b = Book::default();
        let mut long = r.clone();
        long.points.resize(MAX_POINTS + 1, long.points[0]);
        b.settle(&t, &[long, r], Some(120000), false, false);
        assert_eq!(b.best(Era::Y1980), Some(57000));
        assert_eq!(b.total(&[Era::Y1980, Era::Y1980]), Some(120000));
    }
    #[test]
    fn corrupt_key_does_not_affect_other_records() {
        let (t, r) = setup();
        let mut b = Book::default();
        assert!(b.restore(&t, "settings", b"broken").is_err());
        assert!(
            b.restore(&t, "profile", br#"{"v":1,"best":{"nonsense":1}}"#)
                .is_err()
        );
        assert_eq!(b.settings(), None);
        let bytes = wire::encode(&t, &[r]).unwrap();
        assert!(b.restore(&t, "run/ancient/ghost", &bytes).is_err());
        b.restore(&t, "run/y1980/ghost", &bytes).unwrap();
        assert_eq!(b.best(Era::Y1980), None);
        for key in ["run", "run/y1980", "../profile", "run/y1980/guest/3"] {
            assert!(b.restore(&t, key, &bytes).is_err());
        }
        b.configure(Settings::default());
        assert_eq!(b.saves().len(), 1);
    }
    #[test]
    fn old_and_future_settings() {
        let (t, _) = setup();
        let mut b = Book::default();
        b.restore(&t, "settings", br#"{"v":0,"mute":true}"#)
            .unwrap();
        assert_eq!(
            b.settings(),
            Some(Settings {
                mute: true,
                ..Settings::default()
            })
        );
        b.configure(b.settings().unwrap());
        let bytes = b.saves().remove(0).1;
        assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap()["v"], 1);
        assert!(b.restore(&t, "settings", br#"{"v":2}"#).is_err());
        b.configure(Settings::default());
        assert!(b.saves().is_empty());
    }
    #[test]
    fn future_profile_or_ghost_preserves_pair() {
        let (t, r) = setup();
        for future_key in ["profile", "run/y1980/ghost"] {
            let mut b = Book::default();
            let bytes = if future_key == "profile" {
                br#"{"v":2}"#.to_vec()
            } else {
                let mut v = b"PR88RUN\0".to_vec();
                v.extend(2u16.to_le_bytes());
                v
            };
            assert!(b.restore(&t, future_key, &bytes).is_err());
            b.settle(&t, std::slice::from_ref(&r), Some(57000), false, false);
            let saves = b.saves();
            assert!(!saves.iter().any(|(k, _)| k == future_key));
            assert!(!saves.iter().any(|(k, _)| k == "run/y1980/ghost"));
            assert_eq!(b.best(Era::Y1980), None);
        }
    }
    #[test]
    fn future_guest_prevents_rotation() {
        let (t, r) = setup();
        let mut b = Book::default();
        let mut bytes = b"PR88RUN\0".to_vec();
        bytes.extend(2u16.to_le_bytes());
        assert!(b.restore(&t, "run/y1980/guest/1", &bytes).is_err());
        b.settle(&t, &[r], None, false, false);
        assert!(b.saves().iter().all(|(key, _)| !key.contains("guest")));
    }

    #[test]
    fn profile_migration_and_finish_only_once() {
        let (t, r) = setup();
        let mut b = Book::default();
        b.restore(&t, "profile", br#"{"v":0}"#).unwrap();
        assert!(!b.completed());
        assert!(
            b.settle(&t, std::slice::from_ref(&r), Some(57000), false, false)
                .first_finish
        );
        assert!(
            !b.settle(&t, std::slice::from_ref(&r), Some(58000), false, false)
                .first_finish
        );
        assert_eq!(b.total(&[Era::Y1980]), Some(57000));
        assert_eq!(b.total(&[Era::Ancient]), None);
        let entries = b.saves();
        assert_eq!(entries.iter().filter(|(k, _)| k == "profile").count(), 1);
        let mut restored = Book::default();
        for (k, v) in entries {
            restored.restore(&t, &k, &v).unwrap();
        }
        assert!(restored.completed());
        assert!(
            !restored
                .settle(&t, &[r], Some(57000), false, false)
                .first_finish
        );
    }
}
