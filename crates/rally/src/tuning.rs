//! 調整値。元は `data/tuning.json` の1つだけで、GDD が正。
//!
//! 計算は、単位を直し終えた [`Tuning`] を読む。調整値のパネルと `--tune` は、
//! 名前・単位・範囲の付いた [`Table`] を通して値を変え、`Table::tuning` で作り直す。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const SOURCE: &str = include_str!("../../../data/tuning.json");

/// 1 mph は何 m/s か。定義の値なので、調整値ではない。
pub const MPH: f64 = 0.44704;

/// 秒を、その秒数に達する最初の回へ直す。検算の `ticks()` と同じ式。
pub fn ticks(seconds: f64, hz: f64) -> u16 {
    (seconds * hz - 1e-9).ceil() as u16
}

/// ファイルに書いた値を、計算で使う型と単位へ直す。
/// f64 は SI と割合、u16 は回数になる。
trait Convert: Sized {
    fn convert(value: f64, unit: &str, hz: f64) -> Result<Self, String>;
}

impl Convert for f64 {
    fn convert(value: f64, unit: &str, _hz: f64) -> Result<Self, String> {
        Ok(match unit {
            "mph" => value * MPH,
            "度" | "度/秒" => value.to_radians(),
            "%" => value / 100.0,
            _ => value,
        })
    }
}

impl Convert for u16 {
    fn convert(value: f64, unit: &str, hz: f64) -> Result<Self, String> {
        match unit {
            "秒" => Ok(ticks(value, hz)),
            _ if value.fract() == 0.0 => Ok(value as u16),
            _ => Err(format!("整数でない値 {value}")),
        }
    }
}

macro_rules! tuning {
    ($($(#[$note:meta])* $field:ident: $type:ty = $name:literal, $unit:literal;)*) => {
        /// 計算が読む調整値。速さは m/s、角度はラジアン、% は割合(15% は 0.15)。
        /// 数えて待つ時間は回数(u16)、動く速さや足し算に使う時間は秒(f64)。
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Tuning {
            $($(#[$note])* pub $field: $type,)*
        }

        /// 計算が要る値の、名前と単位。ファイルと過不足なく一致させる。
        const NEEDED: &[(&str, &str)] = &[$(($name, $unit)),*];

        impl Table {
            fn read(&self) -> Result<Tuning, String> {
                let hz = self.value("計算の刻み")?;
                let tuning = Tuning {
                    $($field: Convert::convert(self.value($name)?, $unit, hz)
                        .map_err(|e| format!("調整値「{}」: {e}", $name))?,)*
                };
                tuning.validate()?;
                Ok(tuning)
            }
        }
    };
}

tuning! {
    /// 1秒に計算する回数。
    hz: f64 = "計算の刻み", "回/秒";
    gravity: f64 = "重力加速度", "m/s²";
    /// 1フレームに追いかける計算の回数。
    max_steps: u16 = "追いかける計算の上限", "回";

    top_speed: f64 = "素の最高速", "mph";
    acceleration: f64 = "加速", "m/s²";
    /// 縦グリップ × g に掛けて、加速の上限にする。
    traction: f64 = "加速・路面の上限", "倍";
    overspeed_drag: f64 = "最高速を超えたときの減速", "m/s²";
    coast: f64 = "惰性の減速", "m/s²";
    /// 縦グリップ × g に足す。
    brake_bonus: f64 = "ブレーキ・上乗せ", "m/s²";
    /// 横グリップ × g に掛ける。
    cornering: f64 = "コーナーの限界", "倍";
    runway_grip: f64 = "滑走路のグリップの下限", "倍";

    /// 舵が中央から最大へ動く秒。
    steer_time: f64 = "キーボードの舵・最大までの時間", "秒";
    /// 88 mph のときに切れる範囲。最大の舵角に対する割合。
    steer_at_88: f64 = "キーボードの舵・88 mph での範囲", "%";
    steer_angle: f64 = "最大の舵角", "度";
    wheelbase: f64 = "前後の車輪の間", "m";
    pad_deadzone: f64 = "パッドの遊び", "倍";

    /// この半径以下が、きついコーナー。
    drift_tight_radius: f64 = "ドリフト・きついコーナーの半径", "m";
    /// この半径以上が、ゆるいコーナー。
    drift_gentle_radius: f64 = "ドリフト・ゆるいコーナーの半径", "m";
    /// 限界速度の上げ下げ。力の上限には (1 + この値)² を掛ける。
    drift_tight: f64 = "ドリフト・きついコーナーの限界速度", "%";
    drift_gentle: f64 = "ドリフト・ゆるいコーナーの限界速度", "%";
    drift_angle: f64 = "ドリフトの角度", "度";
    drift_in: f64 = "ドリフトの立ち上がり", "秒";
    drift_out: f64 = "ドリフトの戻り", "秒";

    auto_brake_corner: f64 = "自動ブレーキ(やさしい)・コーナーの速さ", "%";
    auto_brake_force: f64 = "自動ブレーキ(やさしい)・ブレーキの強さ", "%";
    /// 向きのずれが半分になる秒。
    straighten_time: f64 = "ハンドル戻しの速さ", "秒";
    /// 最高速と加速への上乗せ。
    first_assist: f64 = "初回の88アシスト", "%";

    gauge_max: f64 = "ゲージ", "本";
    gauge_start: f64 = "ゲージ・開始時", "本";
    nitro_ticks: u16 = "ニトロ1本・時間", "秒";
    nitro_speed: f64 = "ニトロ1本・最高速", "倍";
    nitro_acceleration: f64 = "ニトロ1本・加速", "倍";

    warp_speed: f64 = "判定", "mph";
    exit_speed: f64 = "成功の出口の速度", "mph";
    miss_exit_speed: f64 = "未達の罰・出口の速度", "mph";
    /// 合計タイムに足す秒。
    miss_penalty: f64 = "未達の罰・時間", "秒";
    /// 「次の区切りまで」を除いた、最小の長さ。
    tunnel_ticks: u16 = "トンネルの長さ", "秒";
    miss_tunnel_ticks: u16 = "未達のトンネル", "秒";
    /// 筒の壁に沿って回る速さ。
    tunnel_turn: f64 = "トンネルの回る速さ", "度/秒";
    laps: u16 = "周回", "回";

    /// 【プッシュの当たり判定】の左右と同じ値。
    car_width: f64 = "車の当たりの幅", "m";
    /// 面に垂直な速さが、これ以上ならクラッシュ。
    crash_speed: f64 = "クラッシュになる速さ", "m/s";
    /// `scrape_time` 秒こすり続けたときに失う速さの割合。
    scrape_loss: f64 = "こすりの減速", "%";
    scrape_time: f64 = "こすりの減速・測る時間", "秒";
    crash_blackout: u16 = "クラッシュの暗転", "秒";
    fall_blackout: u16 = "落下の暗転", "秒";
    reset_blackout: u16 = "復帰の暗転", "秒";
    /// 戻ったときの速さの上限。
    restart_speed: f64 = "戻ったときの速度", "mph";
    restart_before_gate: f64 = "戻る位置・ゲートの手前", "m";
    reset_hint_ticks: u16 = "復帰の案内までの時間", "秒";

    /// 区間の境目の、手前と先のそれぞれの長さ。
    width_join: f64 = "幅をつなぐ距離", "m";
    /// 同じく、絵のバンクをつなぐ長さ。
    bank_join: f64 = "バンクの見た目をつなぐ距離", "m";
    ancient_width: f64 = "古代の幅", "倍";
    /// 道の縁から、見えない壁まで。
    verge_width: f64 = "路外の幅", "m";
    verge_speed: f64 = "路外の最高速", "mph";

    // M1 の過去車、列、スマッシュ、予告。
    ghost_rate: f64 = "未連結の過去車の進み方", "%";
    spacing: f64 = "過去車の車間", "m";
    arrival_1: f64 = "過去車の届く地点・1台目", "m";
    arrival_2: f64 = "過去車の届く地点・2台目", "m";
    arrival_3: f64 = "過去車の届く地点・3台目", "m";
    arrival_4: f64 = "過去車の届く地点・4台目", "m";
    return_gap: f64 = "現れ直す前方の距離", "m";
    return_cutoff: f64 = "現れ直さないゲート前の距離", "m";
    link_width: f64 = "連結に入る左右のずれ", "m";
    band_width: f64 = "列を保つ左右のずれ", "m";
    magnet_width: f64 = "吸い付き・入る幅", "m";
    magnet_speed: f64 = "吸い付き・寄せる速さ", "m/s";
    energy_time: f64 = "連結1台から1本を受け取る時間", "秒";
    slip_1: f64 = "スリップの上乗せ・1台", "%";
    slip_2: f64 = "スリップの上乗せ・2台", "%";
    slip_3: f64 = "スリップの上乗せ・3台", "%";
    slip_4: f64 = "スリップの上乗せ・4台", "%";
    smash_range: f64 = "スマッシュの射程", "m";
    smash_speed: f64 = "狙いが近づく速さ", "m/s";
    contact_length: f64 = "過去車の当たり判定・前後", "m";
    smash_width: f64 = "スマッシュの当たり判定・左右", "m";
    push_width: f64 = "プッシュの当たり判定・左右", "m";
    push_loss: f64 = "プッシュで失う速度", "m/s";
    smash_gain: f64 = "スマッシュで戻る量", "倍";
    wreck_loss: f64 = "残骸に当たったときの減速", "%";
    wreck_clearance: f64 = "残骸の横に残す通路", "m";
    note_time: f64 = "ふだんの予告", "秒";
    overdrive_note: f64 = "OVERDRIVE中の予告", "秒";
    narrow_width: f64 = "衝突予測・狭い入口の幅", "m";
    band_length: f64 = "帯を表示する距離", "m";
    return_ticks: u16 = "過去車が現れ直す時間", "秒";
    link_ticks: u16 = "連結の待ち時間", "秒";
    break_ticks: u16 = "帯から外れていてよい時間", "秒";
    relink_ticks: u16 = "連結し直せない時間", "秒";
    lead_ticks: u16 = "主が替わるときの移り", "秒";
    overdrive_ticks: u16 = "OVERDRIVEの猶予", "秒";
    reserve_ticks: u16 = "ニトロの予約を受け付ける時間", "秒";
    peril_ticks: u16 = "衝突の予測", "秒";
    return_count: u16 = "過去車が現れ直す回数", "回";
}

impl Tuning {
    fn validate(&self) -> Result<(), String> {
        if ![
            self.arrival_1,
            self.arrival_2,
            self.arrival_3,
            self.arrival_4,
        ]
        .windows(2)
        .all(|pair| pair[0] < pair[1])
        {
            return Err("過去車の届く地点は、1台目から4台目まで順に増やしてください".into());
        }
        if ![self.slip_1, self.slip_2, self.slip_3, self.slip_4]
            .windows(2)
            .all(|pair| pair[0] <= pair[1])
        {
            return Err(
                "スリップの上乗せは、台数が増えても小さくならないようにしてください".into(),
            );
        }
        if self.link_width > self.band_width || self.link_width > self.magnet_width {
            return Err(
                "連結に入る左右のずれは、列を保つ幅と吸い付きの幅以下にしてください".into(),
            );
        }
        if self.overdrive_note > self.note_time {
            return Err("OVERDRIVE中の予告は、ふだんの予告以下にしてください".into());
        }
        Ok(())
    }

    /// ビルドのときに取り込んだ既定の値。`Err` なら、起動を止める。
    pub fn load() -> Result<Self, String> {
        Table::load()?.tuning()
    }
}

/// 調整値の1行。値と範囲は、`unit` の単位のまま。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub name: String,
    pub value: f64,
    pub unit: String,
    pub min: f64,
    pub max: f64,
    /// 値の正がある文書。リポジトリの根からの道筋と、見出し。
    pub doc: String,
    /// ファイルに書いてある既定の値。
    #[serde(skip_deserializing)]
    pub default: f64,
}

/// 調整値の全部の行。パネルに並べ、値を変える所。
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    entries: Vec<Entry>,
}

impl Table {
    pub fn load() -> Result<Self, String> {
        Self::parse(SOURCE)
    }

    fn parse(json: &str) -> Result<Self, String> {
        let mut entries: Vec<Entry> =
            serde_json::from_str(json).map_err(|e| format!("調整値のファイル: {e}"))?;
        for (i, entry) in entries.iter_mut().enumerate() {
            let name = &entry.name;
            let Some((_, unit)) = NEEDED.iter().find(|(needed, _)| needed == name) else {
                return Err(format!("調整値「{name}」: 知らない名前(行 {})", i + 1));
            };
            if entry.unit != *unit {
                return Err(format!(
                    "調整値「{name}」: 単位は {unit}。{} ではない",
                    entry.unit
                ));
            }
            if !entry.doc.starts_with("docs/") || !entry.doc.contains(".md#") {
                return Err(format!("調整値「{name}」: 文書の見出しへのリンクが無い"));
            }
            entry.default = entry.value;
        }
        for (name, _) in NEEDED {
            match entries.iter().filter(|e| e.name == *name).count() {
                1 => {}
                0 => return Err(format!("調整値「{name}」が無い")),
                _ => return Err(format!("調整値「{name}」が2つ以上ある")),
            }
        }
        let table = Self { entries };
        for entry in &table.entries {
            entry.check(entry.value)?;
        }
        table.read()?;
        Ok(table)
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// 単位を直した値。変えたあとは、これと `Track` を作り直す。
    pub fn tuning(&self) -> Result<Tuning, String> {
        self.read()
    }

    /// 1つ変える。値は `Entry::unit` の単位。受け付けない値なら、何も変わらない。
    pub fn set(&mut self, name: &str, value: f64) -> Result<(), String> {
        self.change([(name, value)])
    }

    /// 変更分の JSON(`{"名前": 値}`)を重ねる。1つでも受け付けない値があれば、何も変わらない。
    /// 既定へ戻してから読むときは、`Table::load` した物に重ねる。
    pub fn apply(&mut self, json: &str) -> Result<(), String> {
        let changes: BTreeMap<String, f64> =
            serde_json::from_str(json).map_err(|e| format!("調整値の変更分: {e}"))?;
        self.change(changes.iter().map(|(name, value)| (name.as_str(), *value)))
    }

    /// 既定から変えた値だけの JSON。`apply` で同じ状態に戻る。
    pub fn changes(&self) -> String {
        let changed: BTreeMap<&str, f64> = self
            .entries
            .iter()
            .filter(|e| e.value != e.default)
            .map(|e| (e.name.as_str(), e.value))
            .collect();
        serde_json::to_string_pretty(&changed).expect("名前と有限の数だけの表は、必ず書き出せる")
    }

    fn change<'a>(
        &mut self,
        changes: impl IntoIterator<Item = (&'a str, f64)>,
    ) -> Result<(), String> {
        let mut next = self.clone();
        for (name, value) in changes {
            let entry = next
                .entries
                .iter_mut()
                .find(|e| e.name == name)
                .ok_or_else(|| format!("調整値「{name}」: 知らない名前"))?;
            entry.check(value)?;
            entry.value = value;
        }
        next.read()?;
        *self = next;
        Ok(())
    }

    fn value(&self, name: &str) -> Result<f64, String> {
        self.entries
            .iter()
            .find(|e| e.name == name)
            .map(|e| e.value)
            .ok_or_else(|| format!("調整値「{name}」が無い"))
    }
}

impl Entry {
    fn check(&self, value: f64) -> Result<(), String> {
        if self.unit == "本" && value.fract() != 0. {
            return Err(format!("調整値「{}」は整数の本数です", self.name));
        }
        if (self.min..=self.max).contains(&value) {
            return Ok(());
        }
        Err(format!(
            "調整値「{}」: {value} は範囲の外({}〜{} {})",
            self.name, self.min, self.max, self.unit
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// 既定のファイルの1行を書き換えて読む。
    fn parse_with(name: &str, edit: impl Fn(&mut Value)) -> Result<Table, String> {
        let mut rows: Vec<Value> = serde_json::from_str(SOURCE).unwrap();
        let row = rows.iter_mut().find(|r| r["name"] == name).unwrap();
        edit(row);
        Table::parse(&serde_json::to_string(&rows).unwrap())
    }

    /// GitHub が見出しから作る名前。
    fn anchor(heading: &str) -> String {
        heading
            .trim()
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
            .map(|c| if c == ' ' { '-' } else { c })
            .collect()
    }

    #[test]
    fn s16_every_value_has_a_name_a_unit_and_a_live_link() {
        let table = Table::load().unwrap();
        assert_eq!(table.entries().len(), NEEDED.len());
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for entry in table.entries() {
            assert!(!entry.name.is_empty() && !entry.unit.is_empty());
            let (path, link) = entry.doc.split_once('#').unwrap();
            let text = std::fs::read_to_string(root.join(path))
                .unwrap_or_else(|e| panic!("{}: {path}: {e}", entry.name));
            let found = text
                .lines()
                .filter(|line| line.starts_with('#'))
                .any(|line| anchor(line.trim_start_matches('#')) == link);
            assert!(found, "{}: 見出しが無い {}", entry.name, entry.doc);
        }
    }

    #[test]
    fn s16_a_missing_value_stops_the_start() {
        let rows: Vec<Value> = serde_json::from_str(SOURCE).unwrap();
        for skipped in 0..rows.len() {
            let mut rest = rows.clone();
            let name = rest.remove(skipped)["name"].as_str().unwrap().to_owned();
            let error = Table::parse(&serde_json::to_string(&rest).unwrap()).unwrap_err();
            assert!(error.contains(&name), "{error}");
        }
        for key in ["name", "value", "unit", "min", "max", "doc"] {
            let removed = parse_with("判定", |row| {
                row.as_object_mut().unwrap().remove(key);
            });
            assert!(removed.is_err(), "{key} が無くても通った");
        }
    }

    #[test]
    fn s16_a_value_outside_its_range_stops_the_start() {
        for entry in Table::load().unwrap().entries() {
            for value in [entry.min - 0.001, entry.max + 0.001] {
                let result = parse_with(&entry.name, |row| row["value"] = json!(value));
                assert!(result.is_err(), "{} = {value}", entry.name);
            }
        }
    }

    #[test]
    fn s16_malformed_files_are_refused() {
        assert!(parse_with("加速", |row| row["value"] = json!("7.5")).is_err());
        assert!(parse_with("加速", |row| row["value"] = json!(null)).is_err());
        assert!(parse_with("素の最高速", |row| row["unit"] = json!("m/s")).is_err());
        assert!(parse_with("加速", |row| row["name"] = json!("加速度")).is_err());
        assert!(parse_with("加速", |row| row["doc"] = json!("")).is_err());
        assert!(parse_with("加速", |row| row["note"] = json!("")).is_err());
        assert!(parse_with("周回", |row| row["value"] = json!(4.5)).is_err());
        let mut rows: Vec<Value> = serde_json::from_str(SOURCE).unwrap();
        rows.push(rows[3].clone());
        assert!(Table::parse(&serde_json::to_string(&rows).unwrap()).is_err());
        assert!(Table::parse("[").is_err());
    }

    #[test]
    fn units_become_si_and_ratios() {
        let tuning = Tuning::load().unwrap();
        assert_eq!(tuning.top_speed, 44.704);
        assert_eq!(tuning.warp_speed, 88.0 * 0.44704);
        assert_eq!(tuning.scrape_loss, 0.15);
        assert_eq!(tuning.ghost_rate, 0.9);
        assert_eq!(tuning.wreck_loss, 0.4);
        assert_eq!(
            [tuning.slip_1, tuning.slip_2, tuning.slip_3, tuning.slip_4],
            [0.02, 0.04, 0.08, 0.1]
        );
        assert!((tuning.steer_angle - 32.0 * std::f64::consts::PI / 180.0).abs() < 1e-15);
    }

    #[test]
    fn seconds_become_the_first_tick_that_reaches_them() {
        // 検算の ticks() の説明にある例と、ニトロ、暗転。
        for (seconds, expected) in [(0.44, 27), (1.0, 60), (1.78, 107), (1.5, 90), (0.0, 0)] {
            assert_eq!(ticks(seconds, 60.0), expected, "{seconds}");
        }
        let tuning = Tuning::load().unwrap();
        assert_eq!(tuning.nitro_ticks, 107);
        assert_eq!(tuning.crash_blackout, 90);
        assert_eq!(tuning.reset_blackout, 120);
        assert_eq!(
            [
                tuning.return_ticks,
                tuning.link_ticks,
                tuning.break_ticks,
                tuning.relink_ticks,
                tuning.lead_ticks,
                tuning.overdrive_ticks,
                tuning.reserve_ticks,
                tuning.peril_ticks
            ],
            [360, 27, 60, 120, 60, 54, 12, 18]
        );
        assert_eq!(tuning.return_count, 2);
    }

    #[test]
    fn incompatible_m1_changes_are_atomic() {
        let mut table = Table::load().unwrap();
        let before = table.clone();
        for json in [
            r#"{"過去車の届く地点・2台目": 300}"#,
            r#"{"スリップの上乗せ・2台": 1}"#,
            r#"{"連結に入る左右のずれ": 3}"#,
            r#"{"OVERDRIVE中の予告": 3}"#,
            r#"{"過去車が現れ直す回数": 2.5}"#,
        ] {
            assert!(table.apply(json).is_err(), "{json}");
            assert_eq!(table, before);
        }
        table
            .apply(r#"{"過去車の届く地点・1台目": 500, "過去車の届く地点・2台目": 510}"#)
            .unwrap();
        assert_eq!(table.tuning().unwrap().arrival_1, 500.);
    }

    #[test]
    fn changes_go_out_and_come_back() {
        let mut table = Table::load().unwrap();
        assert_eq!(table.changes(), "{}");
        table.set("素の最高速", 101.5).unwrap();
        table.set("ニトロ1本・時間", 2.0).unwrap();
        let tuning = table.tuning().unwrap();
        assert_eq!(tuning.top_speed, 101.5 * MPH);
        assert_eq!(tuning.nitro_ticks, 120);

        let saved: Value = serde_json::from_str(&table.changes()).unwrap();
        assert_eq!(
            saved,
            json!({ "素の最高速": 101.5, "ニトロ1本・時間": 2.0 })
        );
        let mut other = Table::load().unwrap();
        other.apply(&table.changes()).unwrap();
        assert_eq!(other, table);

        table.set("素の最高速", 100.0).unwrap();
        table.set("ニトロ1本・時間", 1.78).unwrap();
        assert_eq!(table, Table::load().unwrap());
    }

    #[test]
    fn a_refused_change_leaves_everything_as_it_was() {
        let mut table = Table::load().unwrap();
        let before = table.clone();
        for json in [
            r#"{"加速": 8, "判定": 200}"#,
            r#"{"加速": 8, "無い名前": 1}"#,
            r#"{"加速": 8, "周回": 2.5}"#,
            r#"{"加速": "8"}"#,
            r#"{"加速": 1e999}"#,
            r#"["加速", 8]"#,
            "",
        ] {
            assert!(table.apply(json).is_err(), "{json}");
            assert_eq!(table, before, "{json}");
        }
        for value in [f64::NAN, f64::INFINITY, -1.0] {
            assert!(table.set("加速", value).is_err());
        }
        assert_eq!(table, before);
    }
}
