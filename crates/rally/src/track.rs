//! コースの表。元は、検算が書き出す `tools/balance/track_out.json`。
//!
//! 世界の座標は Y が上の右手系(m)。ゲート(`s` = 0)が原点で、そこでの進む向きが −Z、左が −X。
//! `s` は中心線を上から見た長さで、勾配のぶんは伸ばさない(検算と同じ)。`n` は左が正。
//!
//! 走りの計算は [`Track::road`] を、絵・カメラ・音は [`Track::place`] と [`Track::outline`] を使う。
//! 違うのはバンクだけで、`road` は区間ごとに一定、`place` は境目でなめらかにつながる。

use crate::tuning::Tuning;
use libm::{atan2, cos, sin};
use serde::Deserialize;

const SOURCE: &str = include_str!("../../../tools/balance/track_out.json");

/// 取り込んだ数と、ここで計算し直した数の差の上限(m、%)。
const TOLERANCE: f64 = 1e-6;
/// 1周が閉じたと見る差。S-1 の合格の見方。
const CLOSE_METRES: f64 = 0.001;
const CLOSE_DEGREES: f64 = 0.001;

/// 絵の断面の細かさと、壁の高さ(m)。走りには効かない([ASSUMPTION])。
const OUTLINE_STEP: f64 = 1.5;
const ROAD_DIVISIONS: usize = 8;
const WALL_HEIGHT: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Era {
    Ancient,
    Medieval,
    EarlyModern,
    Y1980,
    Modern,
    NearFuture,
    FarFuture,
}

impl Era {
    pub const ALL: [Era; 7] = [
        Era::Ancient,
        Era::Medieval,
        Era::EarlyModern,
        Era::Y1980,
        Era::Modern,
        Era::NearFuture,
        Era::FarFuture,
    ];

    /// 検算の `eras[].id` と同じ名前。
    pub fn id(self) -> &'static str {
        match self {
            Era::Ancient => "ancient",
            Era::Medieval => "medieval",
            Era::EarlyModern => "earlymod",
            Era::Y1980 => "y1980",
            Era::Modern => "modern",
            Era::NearFuture => "nearfut",
            Era::FarFuture => "farfut",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grip {
    /// 横(コーナー)。
    pub lateral: f64,
    /// 縦(加速とブレーキ)。
    pub longitudinal: f64,
}

/// 道の縁の種類。筒(超未来の切り通し)は 1.0 で足す。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// こすり、またはクラッシュ。
    Wall,
    /// 【路外の幅】だけ外へ出られる。その先は見えない壁。
    Verge,
    /// 縁を越えたら落下。
    Void,
}

/// 半径から決まる、ドリフトの区分。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drift {
    Tight,
    Normal,
    Gentle,
}

/// 区間の性格の印。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    /// 滑走路(すり鉢・最終直線・出口直線)。
    pub runway: bool,
    pub final_straight: bool,
    pub bowl: bool,
    /// 直線は `None`。
    pub drift: Option<Drift>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub id: String,
    pub start: f64,
    pub length: f64,
    /// 1/m。左コーナーが正、直線は 0。
    pub curvature: f64,
    /// 高さの変わり方 ÷ `s` の変わり方。登りが正。
    pub grade: f64,
    /// 全時代に共通の、元の幅。
    pub width: f64,
    /// ラジアン。左が低いとき正。いつも曲がる向きと同じ符号(内側が低い)。
    pub bank: f64,
    pub zone: Zone,
}

/// ある地点の道。走りの計算が読む値の全部。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Road {
    pub curvature: f64,
    pub grade: f64,
    /// 区間ごとに一定。符号は [`Section::bank`] と同じ。
    pub bank: f64,
    pub zone: Zone,
    /// 滑走路の下限を当てたあとの値。
    pub grip: Grip,
    /// 道の幅の半分。車の幅は引いていない。
    pub half_width: f64,
    /// `s` が 1 m 進むごとに `half_width` が変わる量。狭まるとき負。
    pub half_width_slope: f64,
    pub left: Edge,
    pub right: Edge,
}

impl Road {
    /// `side` が正なら左、負なら右の縁。
    pub fn edge(&self, side: f64) -> Edge {
        if side > 0.0 { self.left } else { self.right }
    }

    /// 左右位置 `n` にある壁の、中心線に対する傾き(ラジアン)。`n` は左の壁が正、右の壁が負。
    /// 壁へ向かう速さは、左の壁で `v sin(psi − 傾き)`、右の壁で `−v sin(psi + 傾き)`。
    pub fn wall_tilt(&self, n: f64) -> f64 {
        atan2(self.half_width_slope, 1.0 - self.curvature * n)
    }
}

/// 世界の位置と向き。3つの向きは、長さ 1 で互いに直角。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub position: [f64; 3],
    pub forward: [f64; 3],
    pub left: [f64; 3],
    pub up: [f64; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Road,
    Verge,
    Wall,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutlinePoint {
    pub n: f64,
    pub position: [f64; 3],
}

/// 同じ質感が続く、断面の一切れ。点は左から右へ並ぶ。
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    pub surface: Surface,
    pub points: Vec<OutlinePoint>,
}

/// 道を横に切った形。切れの数と点の数は、時代が同じならどこでも同じ。
#[derive(Clone, Debug, PartialEq)]
pub struct CrossSection {
    pub s: f64,
    pub half_width: f64,
    pub strips: Vec<Strip>,
}

/// 時代ごとに変わる物。
#[derive(Clone, Copy, Debug)]
struct EraTrack {
    grip: Grip,
    runway_grip: Grip,
    width: f64,
    /// 縁は、今はどの時代も、全区間で左右同じ。
    edge: Edge,
}

/// 中心線の上の点。`left` にはバンクが入っている。
#[derive(Clone, Copy, Debug)]
struct Sample {
    centre: [f64; 3],
    forward: [f64; 3],
    left: [f64; 3],
}

#[derive(Clone, Debug)]
pub struct Track {
    length: f64,
    sections: Vec<Section>,
    eras: [EraTrack; 7],
    /// 1周を等しく分けた、約 1 m ごとの点。
    samples: Vec<Sample>,
    width_join: f64,
    verge_width: f64,
}

// ---------------------------------------------------------------- 取り込み

#[derive(Deserialize)]
struct Source {
    #[serde(rename = "X")]
    x: f64,
    #[serde(rename = "Y")]
    y: f64,
    total: f64,
    rows: Vec<Row>,
    eras: Vec<EraRow>,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
enum Kind {
    #[serde(rename = "S")]
    Straight,
    #[serde(rename = "L")]
    Left,
    #[serde(rename = "R")]
    Right,
}

#[derive(Deserialize)]
struct Row {
    id: String,
    kind: Kind,
    #[serde(rename = "L")]
    length: f64,
    #[serde(rename = "R")]
    radius: f64,
    /// 度。
    ang: f64,
    dz: f64,
    /// 百分率。
    grade: f64,
    w: f64,
    /// 度。向きは持たない(内側が低い)。
    bank: f64,
    s0: f64,
}

#[derive(Deserialize)]
struct EraRow {
    id: String,
    mu_lat: f64,
    mu_long: f64,
}

/// 区間の始まりの、中心線の位置と水平の向き。
#[derive(Clone, Copy, Debug)]
struct Pose {
    position: [f64; 3],
    /// 度。左へ曲がると増える。0 で −Z を向く。
    heading: f64,
}

impl Pose {
    fn forward(&self) -> [f64; 3] {
        let h = self.heading.to_radians();
        [-sin(h), 0.0, -cos(h)]
    }

    fn left(&self) -> [f64; 3] {
        let h = self.heading.to_radians();
        [-cos(h), 0.0, sin(h)]
    }

    /// 曲率と勾配が一定の道を、`distance` だけ進んだ先。
    fn advance(&self, curvature: f64, grade: f64, distance: f64) -> Pose {
        let mut next = *self;
        if curvature == 0.0 {
            next.position = add(self.position, self.forward(), distance);
        } else {
            let radius = 1.0 / curvature;
            next.heading += (distance * curvature).to_degrees();
            let centre = add(self.position, self.left(), radius);
            next.position = add(centre, next.left(), -radius);
        }
        next.position[1] = self.position[1] + grade * distance;
        next
    }
}

impl Track {
    /// 取り込んだ骨格から作る。骨格が閉じていない、値がおかしいときは `Err` で、起動を止める。
    /// 調整値を変えたら、作り直す。
    pub fn new(tuning: &Tuning) -> Result<Self, String> {
        Self::parse(SOURCE, tuning)
    }

    fn parse(json: &str, tuning: &Tuning) -> Result<Self, String> {
        let source: Source =
            serde_json::from_str(json).map_err(|e| format!("コースの骨格: {e}"))?;
        let sections = read_sections(&source, tuning)?;
        let (starts, end) = integrate(&sections);
        check_closed(&end)?;

        let mut track = Self {
            length: sections.iter().map(|s| s.length).sum(),
            sections,
            eras: read_eras(&source.eras, tuning)?,
            samples: Vec::new(),
            width_join: tuning.width_join,
            verge_width: tuning.verge_width,
        };
        let count = track.length.round() as usize;
        track.samples = (0..count)
            .map(|i| track.sample(&starts, i as f64 * track.length / count as f64, tuning))
            .collect();
        Ok(track)
    }

    /// 1周の長さ。
    pub fn length(&self) -> f64 {
        self.length
    }

    /// 21 の区間。`s` の順。
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// `s` を、0 以上、1周の長さ未満に巻き直す。
    pub fn wrap(&self, s: f64) -> f64 {
        let wrapped = s.rem_euclid(self.length);
        // ごく小さい負の数は、丸めで1周の長さちょうどになる。
        if wrapped < self.length { wrapped } else { 0.0 }
    }

    /// `s` のある区間。境目ちょうどは、先の区間。
    pub fn section(&self, s: f64) -> &Section {
        &self.sections[self.index(self.wrap(s))]
    }

    /// 走りの計算が使う、その地点の道。
    pub fn road(&self, era: Era, s: f64) -> Road {
        let section = self.section(s);
        let era = &self.eras[era as usize];
        let (from, to, t) = self.join(s, self.width_join, |section| section.width);
        let half = era.width / 2.0;
        Road {
            curvature: section.curvature,
            grade: section.grade,
            bank: section.bank,
            zone: section.zone,
            grip: if section.zone.runway {
                era.runway_grip
            } else {
                era.grip
            },
            half_width: (from + (to - from) * t) * half,
            half_width_slope: (to - from) / (2.0 * self.width_join) * half,
            left: era.edge,
            right: era.edge,
        }
    }

    /// `s` から `ds` 動く間に、幅の変わり方が折れる所までの割合を、小さい順に並べた物。
    /// 動く間に無い折れ目は、0 か 1 になる。`ds` は、区間の長さより十分に短いこと。
    pub(crate) fn width_bends(&self, s: f64, ds: f64) -> [f64; 4] {
        if ds == 0.0 {
            return [1.0; 4];
        }
        let section = self.section(s);
        let since = s - section.start;
        let until = section.length - since;
        let reach = self.width_join;
        let mut bends = [-since - reach, reach - since, until - reach, until + reach]
            .map(|offset| (offset / ds).clamp(0.0, 1.0));
        bends.sort_by(f64::total_cmp);
        bends
    }

    /// 道の上の点の、世界での位置と向き。向きも高さも、ゲートを含めて途切れない。
    /// 走りの計算には使わない。
    pub fn place(&self, s: f64, n: f64) -> Place {
        let count = self.samples.len();
        let at = self.wrap(s) / self.length * count as f64;
        let i = (at as usize).min(count - 1);
        let t = at - i as f64;
        let (a, b) = (&self.samples[i], &self.samples[(i + 1) % count]);
        let forward = unit(mix(a.forward, b.forward, t));
        let left = mix(a.left, b.left, t);
        let left = unit(add(left, forward, -dot(left, forward)));
        Place {
            position: add(mix(a.centre, b.centre, t), left, n),
            forward,
            left,
            up: cross(forward, left),
        }
    }

    /// `s` で道を切った形。
    pub fn cross_section(&self, era: Era, s: f64) -> CrossSection {
        let road = self.road(era, s);
        let half = road.half_width;
        let up = self.place(s, 0.0).up;
        let point = |n: f64, height: f64| OutlinePoint {
            n,
            position: add(self.place(s, n).position, up, height),
        };
        // 縁の一切れを、外から内へ並べる。`side` は左が 1、右が −1。
        let border = |edge: Edge, side: f64| match edge {
            Edge::Wall => Some((
                Surface::Wall,
                vec![point(side * half, WALL_HEIGHT), point(side * half, 0.0)],
            )),
            Edge::Verge => Some((
                Surface::Verge,
                vec![
                    point(side * (half + self.verge_width), 0.0),
                    point(side * half, 0.0),
                ],
            )),
            Edge::Void => None,
        };

        let mut strips = Vec::new();
        if let Some((surface, points)) = border(road.left, 1.0) {
            strips.push(Strip { surface, points });
        }
        strips.push(Strip {
            surface: Surface::Road,
            points: (0..=ROAD_DIVISIONS)
                .map(|i| point(half * (1.0 - 2.0 * i as f64 / ROAD_DIVISIONS as f64), 0.0))
                .collect(),
        });
        if let Some((surface, mut points)) = border(road.right, -1.0) {
            points.reverse();
            strips.push(Strip { surface, points });
        }
        CrossSection {
            s,
            half_width: half,
            strips,
        }
    }

    /// 1周ぶんの断面を、約 1.5 m ごとに並べた物。最後の1つは `s` が1周の長さで、最初と同じ場所。
    /// 隣り合う断面の、同じ番号の点をつなぐと、路面と縁になる。
    pub fn outline(&self, era: Era) -> Vec<CrossSection> {
        let count = (self.length / OUTLINE_STEP).ceil() as usize;
        (0..=count)
            .map(|i| self.cross_section(era, self.length * (i as f64 / count as f64)))
            .collect()
    }

    /// 巻き直したあとの `s` がある区間の番号。
    fn index(&self, s: f64) -> usize {
        self.sections.partition_point(|section| section.start <= s) - 1
    }

    /// 境目の前後 `reach` m でつなぐ2つの値と、その間の割合。境目から離れていれば、同じ値を2つ返す。
    fn join(&self, s: f64, reach: f64, value: impl Fn(&Section) -> f64) -> (f64, f64, f64) {
        let s = self.wrap(s);
        let count = self.sections.len();
        let i = self.index(s);
        let here = &self.sections[i];
        let since = s - here.start;
        let until = here.length - since;
        if since < reach {
            let before = &self.sections[(i + count - 1) % count];
            (value(before), value(here), 0.5 + since / (2.0 * reach))
        } else if until < reach {
            let after = &self.sections[(i + 1) % count];
            (value(here), value(after), 0.5 - until / (2.0 * reach))
        } else {
            (value(here), value(here), 0.0)
        }
    }

    fn sample(&self, starts: &[Pose], s: f64, tuning: &Tuning) -> Sample {
        let i = self.index(s);
        let section = &self.sections[i];
        let pose = starts[i].advance(section.curvature, section.grade, s - section.start);
        let flat = pose.forward();
        let forward = unit([flat[0], section.grade, flat[2]]);
        let left = pose.left();
        let up = cross(forward, left);
        let (from, to, t) = self.join(s, tuning.bank_join, |section| section.bank);
        let bank = from + (to - from) * t * t * (3.0 - 2.0 * t);
        Sample {
            centre: pose.position,
            forward,
            left: add(add([0.0; 3], left, cos(bank)), up, -sin(bank)),
        }
    }
}

fn read_sections(source: &Source, tuning: &Tuning) -> Result<Vec<Section>, String> {
    let mut sections: Vec<Section> = Vec::with_capacity(source.rows.len());
    let mut start = 0.0;
    for row in &source.rows {
        let fail = |what: &str| Err(format!("コースの骨格の区間 {}: {what}", row.id));
        if sections.iter().any(|s| s.id == row.id) {
            return fail("id が2つある");
        }
        if !(row.length > 0.0 && row.w > 0.0) {
            return fail("長さか幅が正でない");
        }
        // 境目のつなぎが、隣の境目のつなぎと重ならないこと。
        if row.length < 2.0 * tuning.width_join.max(tuning.bank_join) {
            return fail("境目をつなぐ距離より短い");
        }
        if (row.grade - 100.0 * row.dz / row.length).abs() > TOLERANCE {
            return fail("勾配が、高低差と長さに合わない");
        }
        if (row.s0 - start).abs() > TOLERANCE {
            return fail("始まりが、前の区間の終わりに合わない");
        }
        let solved = match row.id.as_str() {
            "G4" => source.x,
            "H" => source.y,
            _ => row.length,
        };
        if (row.length - solved).abs() > TOLERANCE {
            return fail("長さが、閉じる条件から解いた X、Y に合わない");
        }
        let turn = match row.kind {
            Kind::Straight => 0.0,
            Kind::Left => 1.0,
            Kind::Right => -1.0,
        };
        if row.kind == Kind::Straight {
            if row.radius != 0.0 || row.ang != 0.0 || row.bank != 0.0 {
                return fail("直線に、半径・角度・バンクがある");
            }
        } else {
            if !(row.radius > 0.0 && row.ang > 0.0 && (0.0..45.0).contains(&row.bank)) {
                return fail("円弧の半径・角度・バンクが、範囲の外");
            }
            if (row.length - row.radius * row.ang.to_radians()).abs() > TOLERANCE {
                return fail("長さが、半径と角度に合わない");
            }
        }
        let bowl = matches!(row.id.as_str(), "I1" | "I2" | "I3");
        let final_straight = row.id == "J";
        sections.push(Section {
            id: row.id.clone(),
            start,
            length: row.length,
            curvature: if turn == 0.0 { 0.0 } else { turn / row.radius },
            grade: row.grade / 100.0,
            width: row.w,
            bank: turn * row.bank.to_radians(),
            zone: Zone {
                runway: bowl || final_straight || row.id == "A",
                final_straight,
                bowl,
                drift: (turn != 0.0).then_some({
                    if row.radius <= tuning.drift_tight_radius {
                        Drift::Tight
                    } else if row.radius >= tuning.drift_gentle_radius {
                        Drift::Gentle
                    } else {
                        Drift::Normal
                    }
                }),
            },
        });
        start += row.length;
    }
    for id in ["A", "G4", "H", "I1", "I2", "I3", "J"] {
        if !sections.iter().any(|s| s.id == id) {
            return Err(format!("コースの骨格に、区間 {id} が無い"));
        }
    }
    if (source.total - start).abs() > TOLERANCE {
        return Err(format!(
            "コースの骨格: 1周の長さ {} m が、区間の合計 {start} m に合わない",
            source.total
        ));
    }
    Ok(sections)
}

fn read_eras(rows: &[EraRow], tuning: &Tuning) -> Result<[EraTrack; 7], String> {
    let mut eras = Vec::with_capacity(Era::ALL.len());
    for era in Era::ALL {
        let row = rows
            .iter()
            .find(|row| row.id == era.id())
            .ok_or_else(|| format!("コースの骨格に、時代 {} が無い", era.id()))?;
        if !(row.mu_lat > 0.0 && row.mu_long > 0.0) {
            return Err(format!("時代 {}: グリップが正でない", row.id));
        }
        eras.push(EraTrack {
            grip: Grip {
                lateral: row.mu_lat,
                longitudinal: row.mu_long,
            },
            runway_grip: Grip {
                lateral: row.mu_lat.max(tuning.runway_grip),
                longitudinal: row.mu_long.max(tuning.runway_grip),
            },
            width: if era == Era::Ancient {
                tuning.ancient_width
            } else {
                1.0
            },
            edge: match era {
                Era::Ancient => Edge::Verge,
                Era::FarFuture => Edge::Void,
                _ => Edge::Wall,
            },
        });
    }
    Ok(eras.try_into().expect("Era::ALL と同じ数だけ積んだ"))
}

/// 区間を順に積み上げる。戻り値は、各区間の始まりと、最後の区間の終わり。
fn integrate(sections: &[Section]) -> (Vec<Pose>, Pose) {
    let mut pose = Pose {
        position: [0.0; 3],
        heading: 0.0,
    };
    let starts = sections
        .iter()
        .map(|section| {
            let start = pose;
            pose = start.advance(section.curvature, section.grade, section.length);
            start
        })
        .collect();
    (starts, pose)
}

fn check_closed(end: &Pose) -> Result<(), String> {
    let gap = dot(end.position, end.position).sqrt();
    let turn = (end.heading + 180.0).rem_euclid(360.0) - 180.0;
    if gap < CLOSE_METRES && turn.abs() < CLOSE_DEGREES {
        return Ok(());
    }
    Err(format!(
        "コースが閉じていない: 位置の差 {gap} m、向きの差 {turn} 度"
    ))
}

// ---------------------------------------------------------------- 3つ組の計算

/// a + b × k
fn add(a: [f64; 3], b: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    add([0.0; 3], a, 1.0 / dot(a, a).sqrt())
}

/// 試験だけで使うコース。
#[cfg(test)]
impl Track {
    /// 左右を鏡写しにしたコース。
    pub(crate) fn mirrored(tuning: &Tuning) -> Self {
        let mut source: serde_json::Value = serde_json::from_str(SOURCE).unwrap();
        for row in source["rows"].as_array_mut().unwrap() {
            let kind = match row["kind"].as_str().unwrap() {
                "L" => "R",
                "R" => "L",
                other => other,
            };
            row["kind"] = kind.into();
        }
        Self::parse(&source.to_string(), tuning).unwrap()
    }

    /// 長さと滑走路の印はそのままで、曲がらず、勾配がどこも `grade` のコース。
    pub(crate) fn straight(tuning: &Tuning, grade: f64) -> Self {
        let mut track = Self::new(tuning).unwrap();
        for section in &mut track.sections {
            (section.curvature, section.bank, section.grade) = (0.0, 0.0, grade);
        }
        track
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tuning::Table;
    use serde_json::{Value, json};

    fn track() -> Track {
        Track::new(&Tuning::load().unwrap()).unwrap()
    }

    fn source() -> Value {
        serde_json::from_str(SOURCE).unwrap()
    }

    fn section<'a>(track: &'a Track, id: &str) -> &'a Section {
        track.sections().iter().find(|s| s.id == id).unwrap()
    }

    fn middle(section: &Section) -> f64 {
        section.start + section.length / 2.0
    }

    fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
        let d = add(a, b, -1.0);
        dot(d, d).sqrt()
    }

    #[test]
    fn s1_the_lap_closes() {
        let track = track();
        let (_, end) = integrate(track.sections());
        assert!(distance(end.position, [0.0; 3]) < 0.001, "{end:?}");
        assert!(end.position[1].abs() < 0.001, "{end:?}");
        assert!(end.heading.abs() < 0.001, "{end:?}");
    }

    #[test]
    fn s1_lengths_and_starts_match_the_source() {
        let (track, source) = (track(), source());
        let rows = source["rows"].as_array().unwrap();
        assert_eq!(track.sections().len(), rows.len());
        assert!((track.length() - source["total"].as_f64().unwrap()).abs() < 1e-6);
        for (section, row) in track.sections().iter().zip(rows) {
            assert_eq!(section.id, row["id"].as_str().unwrap());
            assert!((section.start - row["s0"].as_f64().unwrap()).abs() < 1e-6);
        }
    }

    /// 作った表を、曲率と勾配だけから細かく足し上げた別の計算と比べる。
    #[test]
    fn s1_places_agree_with_a_separate_integration() {
        let track = track();
        let count = track.sections().len();
        let (mut x, mut y, mut z, mut heading) = (0.0, 0.0, 0.0, 0.0_f64);
        for (i, section) in track.sections().iter().enumerate() {
            let before = &track.sections()[(i + count - 1) % count];
            let after = &track.sections()[(i + 1) % count];
            let steps = 20_000;
            let ds = section.length / steps as f64;
            for step in 0..steps {
                if step % 100 == 0 {
                    let along = step as f64 * ds;
                    let place = track.place(section.start + along, 0.0);
                    // 約 1 m ごとの点のあいだは直線なので、円弧では、点の間隔² × 曲率 ÷ 8 だけ内側を通る。
                    let mut allowed = 1.01 * section.curvature.abs() / 8.0 + 1e-6;
                    // 境目をまたぐ1つぶんでは、曲がり始めと、勾配の折れ目(差 ÷ 4)を丸める。
                    for (gap, next) in [(along, before), (section.length - along, after)] {
                        if gap < 1.01 {
                            allowed += next.curvature.abs() / 8.0;
                            allowed += 1.01 * (section.grade - next.grade).abs() / 4.0;
                        }
                    }
                    let miss = distance(place.position, [x, y, z]);
                    assert!(miss < allowed, "{} {along}: {miss} {allowed}", section.id);
                }
                let middle = heading + section.curvature * ds / 2.0;
                x -= middle.sin() * ds;
                z -= middle.cos() * ds;
                y += section.grade * ds;
                heading += section.curvature * ds;
            }
        }
        assert!(distance([x, y, z], [0.0; 3]) < 0.001, "{x} {y} {z}");
    }
    #[test]
    fn a_broken_skeleton_stops_the_start() {
        let tuning = Tuning::load().unwrap();
        let broken = |edit: &dyn Fn(&mut Value)| {
            let mut value = source();
            edit(&mut value);
            Track::parse(&value.to_string(), &tuning).unwrap_err()
        };
        // 長さと、それに合わせた値を全部直しても、閉じなければ止まる。
        let error = broken(&|v| {
            v["rows"][20]["L"] = json!(181.0);
            v["rows"][20]["grade"] = json!(-100.0 / 181.0);
            v["total"] = json!(v["total"].as_f64().unwrap() + 1.0);
        });
        assert!(error.contains("閉じていない"), "{error}");
        let error = broken(&|v| {
            v["rows"][20]["dz"] = json!(-0.9);
            v["rows"][20]["grade"] = json!(-0.5);
        });
        assert!(error.contains("閉じていない"), "{error}");

        broken(&|v| v["total"] = json!(1400.0));
        broken(&|v| v["X"] = json!(70.0));
        broken(&|v| v["rows"][1]["s0"] = json!(201.0));
        broken(&|v| v["rows"][1]["R"] = json!(50));
        broken(&|v| v["rows"][1]["kind"] = json!("Q"));
        broken(&|v| v["rows"][2]["bank"] = json!(3));
        broken(&|v| v["rows"][2]["w"] = json!(0));
        broken(&|v| v["rows"][2]["id"] = json!("A"));
        broken(&|v| v["rows"] = json!([]));
        broken(&|v| {
            v["rows"][17].as_object_mut().unwrap().remove("bank");
        });
        broken(&|v| {
            v["eras"].as_array_mut().unwrap().remove(0);
        });
        broken(&|v| v["eras"][3]["mu_long"] = json!(0));
        assert!(Track::parse("{", &tuning).is_err());
    }

    #[test]
    fn the_gate_is_the_origin_and_faces_minus_z() {
        let track = track();
        let gate = track.place(0.0, 0.0);
        assert_eq!(gate.position, [0.0; 3]);
        assert_eq!(gate.forward[0], 0.0);
        assert!(gate.forward[2] < -0.999);
        assert_eq!(gate.left, [-1.0, 0.0, 0.0]);
        assert!(gate.up[1] > 0.999);
        assert_eq!(track.place(0.0, 2.0).position, [-2.0, 0.0, 0.0]);
        // 出口直線の先の第1コーナーは左なので、−X の側へ出る。
        assert!(track.place(section(&track, "C").start, 0.0).position[0] < -50.0);
    }

    #[test]
    fn directions_are_a_right_handed_unit_frame() {
        let track = track();
        for i in 0..5_000 {
            let place = track.place(i as f64 * track.length() / 5_000.0, 1.0);
            for v in [place.forward, place.left, place.up] {
                assert!((dot(v, v) - 1.0).abs() < 1e-12);
            }
            assert!(dot(place.forward, place.left).abs() < 1e-12);
            assert!(dot(place.forward, place.up).abs() < 1e-12);
            // 前 × 上 = 右(左の逆)。
            assert!(distance(cross(place.forward, place.up), place.left) > 1.999);
            assert!(place.up[1] > 0.9);
        }
    }

    #[test]
    fn drawing_has_no_jump_anywhere() {
        let track = track();
        let step = 0.01;
        let count = (track.length() / step).ceil() as usize;
        for era in [Era::Y1980, Era::Ancient] {
            for side in [-1.0, 0.0, 1.0] {
                let at = |i: usize| {
                    let s = track.length() * i as f64 / count as f64;
                    track.place(s, side * track.road(era, s).half_width)
                };
                let mut last = at(0);
                for i in 1..=count {
                    let next = at(i);
                    assert!(distance(last.position, next.position) < 2.0 * step);
                    assert!(distance(last.forward, next.forward) < 0.002);
                    assert!(distance(last.up, next.up) < 0.002);
                    last = next;
                }
            }
        }
    }

    #[test]
    fn positions_wrap_and_boundaries_belong_to_the_next_section() {
        let track = track();
        let length = track.length();
        assert_eq!(track.wrap(length), 0.0);
        assert_eq!(track.wrap(-1.0), length - 1.0);
        assert_eq!(track.wrap(-1e-20), 0.0);
        assert!((track.wrap(3.0 * length + 5.0) - 5.0).abs() < 1e-9);
        for (i, section) in track.sections().iter().enumerate() {
            let count = track.sections().len();
            let before = &track.sections()[(i + count - 1) % count];
            assert_eq!(track.section(section.start).id, section.id);
            assert_eq!(track.section(section.start - 1e-6).id, before.id);
        }
        assert_eq!(
            track.place(length + 7.0, 1.0),
            track.place(track.wrap(length + 7.0), 1.0)
        );
    }

    /// 高さの差と場所は、コースの文書の「立体交差」の値。
    #[test]
    fn the_bridge_crosses_over_the_final_straight() {
        let track = track();
        let (bridge, straight) = (section(&track, "H"), section(&track, "J"));
        let mut nearest = (f64::MAX, 0.0, 0.0);
        for i in 0..=(bridge.length * 5.0) as usize {
            let over = track.place(bridge.start + i as f64 * 0.2, 0.0).position;
            for j in 0..=(straight.length * 5.0) as usize {
                let along = j as f64 * 0.2;
                let under = track.place(straight.start + along, 0.0).position;
                let gap = (over[0] - under[0]).hypot(over[2] - under[2]);
                if gap < nearest.0 {
                    nearest = (gap, over[1] - under[1], along);
                }
            }
        }
        let (gap, height, along) = nearest;
        assert!(gap < 0.2, "{gap}");
        assert!((height - 7.9).abs() < 0.05, "{height}");
        assert!((along - 12.0).abs() < 1.0, "{along}");
    }

    #[test]
    fn the_bowl_leans_inward() {
        let track = track();
        for section in track.sections() {
            assert_eq!(section.bank != 0.0, section.zone.bowl, "{}", section.id);
            if !section.zone.bowl {
                continue;
            }
            // 右コーナーなので、右(内側)が低く、上の向きも右へ倒れる。
            assert!(section.curvature < 0.0 && section.bank < 0.0);
            assert!((section.bank.to_degrees() + 12.0).abs() < 1e-12);
            let s = middle(section);
            let left = track.place(s, 5.0);
            let right = track.place(s, -5.0);
            let rise = (left.position[1] - right.position[1]) / 10.0;
            assert!((rise - 12.0_f64.to_radians().sin()).abs() < 0.001, "{rise}");
            let outward = [left.left[0], 0.0, left.left[2]];
            assert!(dot(left.up, outward) < -0.2);
        }
    }

    #[test]
    fn physics_keeps_the_bank_constant_while_drawing_blends_it() {
        let track = track();
        let bowl = section(&track, "I1");
        let road = |offset: f64| track.road(Era::Y1980, bowl.start + offset);
        assert_eq!(road(-0.001).bank, 0.0);
        assert_eq!(road(0.0).bank, bowl.bank);
        let drawn = |offset: f64| -libm::asin(track.place(bowl.start + offset, 0.0).left[1]);
        assert!(drawn(-9.0).abs() < 0.001);
        assert!((drawn(0.0) - bowl.bank / 2.0).abs() < 0.005);
        assert!((drawn(9.0) - bowl.bank).abs() < 0.005);
    }

    #[test]
    fn widths_join_straight_across_each_boundary() {
        let track = track();
        let count = track.sections().len();
        for era in Era::ALL {
            let scale = if era == Era::Ancient { 1.5 } else { 1.0 };
            for (i, section) in track.sections().iter().enumerate() {
                let before = track.sections()[(i + count - 1) % count].width / 2.0 * scale;
                let here = section.width / 2.0 * scale;
                let half = |offset: f64| track.road(era, section.start + offset).half_width;
                assert!((half(-10.0) - before).abs() < 1e-9);
                assert!((half(-5.0) - (before * 0.75 + here * 0.25)).abs() < 1e-9);
                assert!((half(0.0) - (before + here) / 2.0).abs() < 1e-9);
                assert!((half(10.0) - here).abs() < 1e-9);
                assert!((half(section.length / 2.0) - here).abs() < 1e-9);
                for offset in [-9.0, -1.0, 0.0, 1.0, 9.0] {
                    let slope = track.road(era, section.start + offset).half_width_slope;
                    assert!((slope - (here - before) / 20.0).abs() < 1e-12);
                }
            }
        }
    }

    /// 壁の傾きを、世界に置いた壁の線の向きから測った角度と比べる。
    #[test]
    fn wall_tilt_matches_the_wall_in_the_world() {
        let track = track();
        // 直線から左コーナーへ入りながら狭まる、切り通しの始まりの先。
        let s = section(&track, "D").start + 5.0;
        let road = track.road(Era::Y1980, s);
        assert!(road.curvature > 0.0 && road.half_width_slope < 0.0);
        for side in [1.0, -1.0] {
            // 折れ線の1つぶんの粗さを消すため、前後 1 m で測る。
            let at = |s: f64| {
                let half = track.road(Era::Y1980, s).half_width;
                track.place(s, side * half).position
            };
            let (a, b) = (at(s - 1.0), at(s + 1.0));
            let along = [b[0] - a[0], 0.0, b[2] - a[2]];
            let here = track.place(s, 0.0);
            let measured = dot(along, here.left).atan2(dot(along, here.forward));
            let tilt = side * road.wall_tilt(side * road.half_width);
            assert!((measured - tilt).abs() < 0.003, "{side}: {measured} {tilt}");
        }
        // 内側の壁は中心線より短いので、傾きが急になる。
        let inner = road.wall_tilt(road.half_width);
        assert!(inner.abs() > road.wall_tilt(-road.half_width).abs());
    }

    #[test]
    fn grips_come_from_the_source_with_a_floor_on_the_runway() {
        let (track, source) = (track(), source());
        for (era, row) in Era::ALL.iter().zip(source["eras"].as_array().unwrap()) {
            assert_eq!(era.id(), row["id"].as_str().unwrap());
            let lateral = row["mu_lat"].as_f64().unwrap();
            let longitudinal = row["mu_long"].as_f64().unwrap();
            for section in track.sections() {
                let floor = match section.id.as_str() {
                    "A" | "I1" | "I2" | "I3" | "J" => 0.7,
                    _ => 0.0,
                };
                let grip = track.road(*era, middle(section)).grip;
                assert_eq!(grip.lateral, lateral.max(floor));
                assert_eq!(grip.longitudinal, longitudinal.max(floor));
            }
        }
    }

    #[test]
    fn zones_follow_the_design() {
        let track = track();
        let ids = |keep: &dyn Fn(&Zone) -> bool| -> Vec<&str> {
            let kept = track.sections().iter().filter(|s| keep(&s.zone));
            kept.map(|s| s.id.as_str()).collect()
        };
        assert_eq!(ids(&|z| z.runway), ["A", "I1", "I2", "I3", "J"]);
        assert_eq!(ids(&|z| z.final_straight), ["J"]);
        assert_eq!(
            ids(&|z| z.drift == Some(Drift::Tight)),
            ["D", "G1", "G3", "G5", "I1"]
        );
        assert_eq!(ids(&|z| z.drift == Some(Drift::Gentle)), ["E2", "E4", "E6"]);
        assert_eq!(ids(&|z| z.drift == Some(Drift::Normal)), ["B", "I2", "I3"]);
    }

    #[test]
    fn edges_follow_the_era() {
        let track = track();
        for era in Era::ALL {
            let expected = match era {
                Era::Ancient => Edge::Verge,
                Era::FarFuture => Edge::Void,
                _ => Edge::Wall,
            };
            for section in track.sections() {
                let road = track.road(era, middle(section));
                assert_eq!((road.left, road.right), (expected, expected));
            }
        }
    }

    #[test]
    fn the_outline_closes_and_uses_the_same_width() {
        let track = track();
        for (era, surfaces) in [
            (
                Era::Y1980,
                vec![Surface::Wall, Surface::Road, Surface::Wall],
            ),
            (
                Era::Ancient,
                vec![Surface::Verge, Surface::Road, Surface::Verge],
            ),
            (Era::FarFuture, vec![Surface::Road]),
        ] {
            let outline = track.outline(era);
            let (first, last) = (&outline[0], outline.last().unwrap());
            assert_eq!((first.s, last.s), (0.0, track.length()));
            assert_eq!(first.strips, last.strips);
            for cut in &outline {
                let kinds: Vec<Surface> = cut.strips.iter().map(|s| s.surface).collect();
                assert_eq!(kinds, surfaces);
                assert_eq!(cut.half_width, track.road(era, cut.s).half_width);
                let road = cut.strips.iter().find(|s| s.surface == Surface::Road);
                let points = &road.unwrap().points;
                assert_eq!(points.len(), 9);
                assert_eq!(points[0].n, cut.half_width);
                assert_eq!(points[8].n, -cut.half_width);
                for point in points {
                    assert_eq!(point.position, track.place(cut.s, point.n).position);
                }
                // 左から右へ並び、隣の切れと隙間が無い。
                for pair in cut.strips.windows(2) {
                    let (end, start) = (pair[0].points.last().unwrap(), &pair[1].points[0]);
                    assert_eq!(end, start);
                }
            }
            for pair in outline.windows(2) {
                assert!(pair[1].s - pair[0].s <= 1.5 + 1e-9);
            }
        }
    }

    /// 調整値を範囲の端まで動かしても作れて、道が内側で折り返さない。
    #[test]
    fn every_allowed_tuning_gives_a_usable_road() {
        for pick_max in [false, true] {
            let mut table = Table::load().unwrap();
            for name in [
                "幅をつなぐ距離",
                "バンクの見た目をつなぐ距離",
                "古代の幅",
                "路外の幅",
                "滑走路のグリップの下限",
                "ドリフト・きついコーナーの半径",
                "ドリフト・ゆるいコーナーの半径",
            ] {
                let entry = table.entries().iter().find(|e| e.name == name).unwrap();
                let value = if pick_max { entry.max } else { entry.min };
                table.set(name, value).unwrap();
            }
            let tuning = table.tuning().unwrap();
            let track = Track::new(&tuning).unwrap();
            for i in 0..track.length() as usize {
                let road = track.road(Era::Ancient, i as f64);
                let reach = road.half_width + tuning.verge_width;
                assert!(1.0 - road.curvature.abs() * reach > 0.1, "s = {i}");
            }
        }
    }
}
