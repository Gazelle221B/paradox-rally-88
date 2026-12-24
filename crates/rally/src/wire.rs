//! PR88RUN v1。保存と受け渡しで共通の整数形式。
use crate::{
    assist::Assist,
    track::{Era, Track},
};

pub const MAX_POINTS: usize = 16_384;
pub const REFERENCE: u8 = 1;
pub const CLEAN: u8 = 2;
pub const MISSED_GATE: u8 = 4;
pub const CARS: [u8; 3] = [2, 3, 4];
pub const PAINTS: u8 = 1;
pub const SHADES: u8 = 1;
const MAX_FILE: usize = 2 * 1024 * 1024;
const MAGIC: &[u8; 8] = b"PR88RUN\0";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub dist: i32,
    pub tick: u32,
    pub side: i16,
    pub yaw: i8,
    pub flags: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wreck {
    pub dist: u32,
    pub side: i16,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub length: u32,
    pub time: u32,
    pub miss: Option<u32>,
    pub era: Era,
    pub car: u8,
    pub paint: u8,
    pub shade: u8,
    pub shade_color: u8,
    pub assist: Assist,
    pub marks: u8,
    pub wrecks: Vec<Wreck>,
    pub points: Vec<Point>,
}
pub type Error = &'static str;

/// 長さと幅はmm、曲率は10億分の1 /m。区間数とゲートを含める。
pub fn fingerprint(track: &Track) -> u32 {
    let mut hash = 2_166_136_261u32;
    let mut add = |n: i64| {
        for byte in n.to_le_bytes() {
            hash = (hash ^ u32::from(byte)).wrapping_mul(16_777_619);
        }
    };
    add(track.sections().len() as i64);
    add((track.length() * 1000.).round() as i64);
    add(0); // ゲートはコースの原点。
    for s in track.sections() {
        for (value, scale) in [
            (s.start, 1000.),
            (s.length, 1000.),
            (s.curvature, 1e9),
            (s.width, 1000.),
        ] {
            add((value * scale).round() as i64);
        }
    }
    hash
}
fn crc(bytes: &[u8]) -> u32 {
    let mut value = !0u32;
    for b in bytes {
        value ^= u32::from(*b);
        for _ in 0..8 {
            value = (value >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(value & 1));
        }
    }
    !value
}
fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
fn length(track: &Track) -> u32 {
    (track.length() * 1000.).round() as u32
}
fn assist(a: Assist) -> u8 {
    match a {
        Assist::Easy => 0,
        Assist::Normal => 1,
        Assist::Off => 2,
    }
}

pub fn encode(track: &Track, runs: &[Run]) -> Result<Vec<u8>, Error> {
    if !(1..=8).contains(&runs.len()) {
        return Err("周の数が範囲外です");
    }
    let mut size = 24;
    for r in runs {
        if r.miss == Some(u32::MAX) {
            return Err("ミスした地点に予約の番号は使えません");
        }
        if r.points.len() > MAX_POINTS || r.wrecks.len() > 8 {
            return Err("点か激突の数が上限を超えています");
        }
        size += 32 + 8 * r.wrecks.len() + 12 * r.points.len();
    }
    if size > MAX_FILE {
        return Err("ファイルが大きすぎます");
    }
    let mut out = Vec::with_capacity(size);
    out.extend(MAGIC);
    out.extend(1u16.to_le_bytes());
    out.extend((runs.len() as u16).to_le_bytes());
    out.extend(fingerprint(track).to_le_bytes());
    out.extend([0; 4]);
    for r in runs {
        out.extend(((32 + 8 * r.wrecks.len() + 12 * r.points.len()) as u32).to_le_bytes());
        out.extend(r.length.to_le_bytes());
        out.extend(r.time.to_le_bytes());
        out.extend(r.miss.unwrap_or(u32::MAX).to_le_bytes());
        out.extend((r.points.len() as u16).to_le_bytes());
        let era = Era::ALL
            .iter()
            .position(|e| *e == r.era)
            .expect("既知の時代");
        out.extend([
            era as u8,
            r.car,
            r.paint,
            r.shade,
            r.shade_color,
            assist(r.assist),
            r.marks,
            r.wrecks.len() as u8,
        ]);
        out.extend([0; 6]);
        for w in &r.wrecks {
            out.extend(w.dist.to_le_bytes());
            out.extend(w.side.to_le_bytes());
            out.extend([0; 2]);
        }
        for p in &r.points {
            out.extend(p.dist.to_le_bytes());
            out.extend(p.tick.to_le_bytes());
            out.extend(p.side.to_le_bytes());
            out.push(p.yaw as u8);
            out.push(p.flags);
        }
    }
    out.extend(crc(&out).to_le_bytes());
    decode(track, &out)?;
    Ok(out)
}

/// 長さと個数を全周ぶん確かめてから、点のためのメモリを取る。
pub fn decode(track: &Track, bytes: &[u8]) -> Result<Vec<Run>, Error> {
    if !(24..=MAX_FILE).contains(&bytes.len()) {
        return Err("ファイルの大きさが範囲外です");
    }
    if &bytes[..8] != MAGIC {
        return Err("走行データの印が違います");
    }
    match u16_at(bytes, 8) {
        1 => {}
        n if n > 1 => return Err("新しい版のファイルです"),
        _ => return Err("対応していない版です"),
    }
    let end = bytes.len() - 4;
    if crc(&bytes[..end]) != u32_at(bytes, end) {
        return Err("走行データが壊れています(CRC32)");
    }
    let count = usize::from(u16_at(bytes, 10));
    if !(1..=8).contains(&count) {
        return Err("周の数が範囲外です");
    }
    let mut spans = Vec::with_capacity(count);
    let mut at = 20;
    for _ in 0..count {
        if end - at < 32 {
            return Err("周の見出しが途中で切れています");
        }
        let b = &bytes[at..end];
        let size = u32_at(b, 0) as usize;
        let n = usize::from(u16_at(b, 16));
        let k = usize::from(b[25]);
        if n > MAX_POINTS || k > 8 || size != 32 + 8 * k + 12 * n || size > end - at {
            return Err("周の長さと点の数が一致しません");
        }
        spans.push((at, size));
        at += size;
    }
    if at != end {
        return Err("末尾に余分なデータがあります");
    }
    if u32_at(bytes, 12) != fingerprint(track)
        || spans
            .iter()
            .any(|(a, _)| u32_at(bytes, *a + 4) != length(track))
    {
        return Err("今のコースと違う走行データです");
    }
    if bytes[16..20] != [0; 4] {
        return Err("予約の領域が0ではありません");
    }
    // 先に全周を検査する。大きい個数の書かれた入力で割り当てを増やさない。
    for &(a, size) in &spans {
        let b = &bytes[a..a + size];
        if b[18] > 6
            || !CARS.contains(&b[19])
            || b[20] >= PAINTS
            || b[21] >= SHADES
            || b[22] >= 16
            || b[23] > 2
            || u32_at(b, 8) == 0
        {
            return Err("時代・車・見た目・補助かタイムが範囲外です");
        }
        if b[24] & 0xc0 != 0 || b[26..32] != [0; 6] {
            return Err("周の印か予約の領域が不正です");
        }
    }
    for &(a, size) in &spans {
        let b = &bytes[a..a + size];
        let k = usize::from(b[25]);
        let mut prev = None;
        let mut last = None;
        for w in b[32..32 + 8 * k].as_chunks::<8>().0.iter() {
            if w[6..8] != [0; 2] {
                return Err("激突の予約の領域が不正です");
            }
        }
        for p in b[32 + 8 * k..].as_chunks::<12>().0.iter() {
            let tick = u32_at(p, 4);
            let d = u32_at(p, 0) as i32;
            if prev.is_some_and(|v| tick <= v)
                || i64::from(d) > 2 * i64::from(length(track))
                || p[11] & 0xf0 != 0
            {
                return Err("点の時刻・距離か印が不正です");
            }
            prev = Some(tick);
            last = Some(d);
        }
        if !last.is_some_and(|d| i64::from(d) >= i64::from(length(track))) {
            return Err("最後の点がゲートに届いていません");
        }
    }
    if spans.iter().any(|(a, _)| {
        bytes[a + 24] & CLEAN != 0 && (u32_at(bytes, a + 12) != u32::MAX || bytes[a + 25] != 0)
    }) {
        return Err("クリーンの印とミスの記録が食い違います");
    }
    let mut runs = Vec::with_capacity(count);
    for (a, size) in spans {
        let b = &bytes[a..a + size];
        let k = usize::from(b[25]);
        let wrecks = b[32..32 + 8 * k]
            .as_chunks::<8>()
            .0
            .iter()
            .map(|w| Wreck {
                dist: u32_at(w, 0),
                side: u16_at(w, 4) as i16,
            })
            .collect();
        let points = b[32 + 8 * k..]
            .as_chunks::<12>()
            .0
            .iter()
            .map(|p| Point {
                dist: u32_at(p, 0) as i32,
                tick: u32_at(p, 4),
                side: u16_at(p, 8) as i16,
                yaw: p[10] as i8,
                flags: p[11],
            })
            .collect();
        runs.push(Run {
            length: u32_at(b, 4),
            time: u32_at(b, 8),
            miss: match u32_at(b, 12) {
                u32::MAX => None,
                v => Some(v),
            },
            era: Era::ALL[usize::from(b[18])],
            car: b[19],
            paint: b[20],
            shade: b[21],
            shade_color: b[22],
            assist: match b[23] {
                0 => Assist::Easy,
                1 => Assist::Normal,
                _ => Assist::Off,
            },
            marks: b[24],
            wrecks,
            points,
        });
    }
    Ok(runs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tuning::Table;
    fn track() -> Track {
        Track::new(&Table::load().unwrap().tuning().unwrap()).unwrap()
    }
    fn run(t: &Track) -> Run {
        Run {
            length: length(t),
            time: 57346,
            miss: None,
            era: Era::Y1980,
            car: 2,
            paint: 0,
            shade: 0,
            shade_color: 15,
            assist: Assist::Off,
            marks: CLEAN | (4 << 3),
            wrecks: vec![],
            points: vec![
                Point {
                    dist: -1200,
                    tick: 0,
                    side: i16::MIN,
                    yaw: 127,
                    flags: 0,
                },
                Point {
                    dist: 1000,
                    tick: 3,
                    side: i16::MAX,
                    yaw: -128,
                    flags: 7,
                },
                Point {
                    dist: length(t) as i32,
                    tick: 3441,
                    side: 0,
                    yaw: 0,
                    flags: 0,
                },
            ],
        }
    }
    fn checksum(b: &mut [u8]) {
        let end = b.len() - 4;
        let sum = crc(&b[..end]);
        b[end..].copy_from_slice(&sum.to_le_bytes());
    }
    #[test]
    fn crc_uses_the_standard_check_value() {
        assert_eq!(crc(b"123456789"), 0xcbf4_3926);
    }
    #[test]
    fn a_hand_written_single_point_fixture_uses_the_documented_offsets() {
        let t = track();
        let mut b = vec![0u8; 68];
        b[..8].copy_from_slice(b"PR88RUN\0");
        b[8..10].copy_from_slice(&1u16.to_le_bytes());
        b[10..12].copy_from_slice(&1u16.to_le_bytes());
        b[12..16].copy_from_slice(&fingerprint(&t).to_le_bytes());
        b[20..24].copy_from_slice(&44u32.to_le_bytes());
        b[24..28].copy_from_slice(&length(&t).to_le_bytes());
        b[28..32].copy_from_slice(&1u32.to_le_bytes());
        b[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
        b[36..38].copy_from_slice(&1u16.to_le_bytes());
        b[38] = 3;
        b[39] = 2;
        b[43] = 2;
        b[44] = CLEAN;
        b[52..56].copy_from_slice(&length(&t).to_le_bytes());
        b[56..60].copy_from_slice(&1u32.to_le_bytes());
        b[60..62].copy_from_slice(&(-200i16).to_le_bytes());
        b[62] = (-128i8) as u8;
        b[63] = 7;
        checksum(&mut b);
        let runs = decode(&t, &b).unwrap();
        assert_eq!(
            runs[0].points[0],
            Point {
                dist: length(&t) as i32,
                tick: 1,
                side: -200,
                yaw: -128,
                flags: 7
            }
        );
        assert_eq!(runs[0].era, Era::Y1980);
        assert_eq!(runs[0].assist, Assist::Off);
        assert_eq!(encode(&t, &runs).unwrap(), b);
    }
    #[test]
    fn exact_roundtrip_for_every_era_and_assist_and_signed_limits() {
        let t = track();
        let runs: Vec<_> = Era::ALL
            .into_iter()
            .enumerate()
            .map(|(i, era)| {
                let mut r = run(&t);
                r.era = era;
                r.car = CARS[i % 3];
                r.assist = [Assist::Easy, Assist::Normal, Assist::Off][i % 3];
                r.marks = REFERENCE | MISSED_GATE | ((i as u8) << 3);
                r.miss = Some(125000);
                r.wrecks = vec![Wreck {
                    dist: 125000,
                    side: i16::MIN,
                }];
                r
            })
            .collect();
        let bytes = encode(&t, &runs).unwrap();
        assert_eq!(bytes.len(), 24 + 7 * (32 + 8 + 36));
        assert_eq!(&bytes[..8], MAGIC);
        assert_eq!(&bytes[20..24], &76u32.to_le_bytes());
        assert_eq!(decode(&t, &bytes).unwrap(), runs);
        assert_eq!(encode(&t, &decode(&t, &bytes).unwrap()).unwrap(), bytes);
    }
    #[test]
    fn validation_order_and_semantic_corruption() {
        let t = track();
        let original = encode(&t, &[run(&t)]).unwrap();
        let rejects = |change: fn(&mut Vec<u8>), message: &str| {
            let mut b = original.clone();
            change(&mut b);
            checksum(&mut b);
            assert_eq!(decode(&t, &b).unwrap_err(), message);
        };
        rejects(
            |b| b[10..12].copy_from_slice(&0u16.to_le_bytes()),
            "周の数が範囲外です",
        );
        rejects(
            |b| b[20..24].copy_from_slice(&u32::MAX.to_le_bytes()),
            "周の長さと点の数が一致しません",
        );
        rejects(
            |b| b[36..38].copy_from_slice(&u16::MAX.to_le_bytes()),
            "周の長さと点の数が一致しません",
        );
        rejects(|b| b[12] ^= 1, "今のコースと違う走行データです");
        rejects(
            |b| b[38] = 255,
            "時代・車・見た目・補助かタイムが範囲外です",
        );
        rejects(|b| b[40] = 1, "時代・車・見た目・補助かタイムが範囲外です");
        rejects(|b| b[41] = 1, "時代・車・見た目・補助かタイムが範囲外です");
        rejects(|b| b[42] = 16, "時代・車・見た目・補助かタイムが範囲外です");
        rejects(|b| b[43] = 3, "時代・車・見た目・補助かタイムが範囲外です");
        rejects(
            |b| b[68..72].copy_from_slice(&0u32.to_le_bytes()),
            "点の時刻・距離か印が不正です",
        );
        rejects(
            |b| b[76..80].copy_from_slice(&0u32.to_le_bytes()),
            "最後の点がゲートに届いていません",
        );
        rejects(
            |b| b[32..36].copy_from_slice(&100u32.to_le_bytes()),
            "クリーンの印とミスの記録が食い違います",
        );
        let mut b = original.clone();
        b[8] = 2;
        b[12] ^= 1;
        assert_eq!(decode(&t, &b).unwrap_err(), "新しい版のファイルです");
        let mut b = original;
        b[10] = 255;
        assert_eq!(
            decode(&t, &b).unwrap_err(),
            "走行データが壊れています(CRC32)"
        );
    }
    #[test]
    fn maximum_points_and_eight_laps_fit_and_overflow_is_rejected() {
        let t = track();
        let mut r = run(&t);
        r.points = (0..MAX_POINTS)
            .map(|i| Point {
                dist: (i as i32) * ((length(&t) as i32) / 1000),
                tick: i as u32,
                side: 0,
                yaw: 0,
                flags: 0,
            })
            .collect();
        r.points.last_mut().unwrap().dist = length(&t) as i32;
        // たくさんの点を同じ場所へ記録したファイルも、形としては正しい。
        for p in &mut r.points {
            p.dist = length(&t) as i32;
        }
        let bytes = encode(&t, &vec![r.clone(); 8]).unwrap();
        assert!(bytes.len() < MAX_FILE);
        assert_eq!(decode(&t, &bytes).unwrap().len(), 8);
        r.points.push(*r.points.last().unwrap());
        assert!(encode(&t, &[r]).is_err());
        assert!(decode(&t, &vec![0; MAX_FILE + 1]).is_err());
    }
    #[test]
    fn ten_thousand_corrupt_inputs_have_stable_reasons() {
        let t = track();
        let source = encode(&t, &[run(&t)]).unwrap();
        let mut rng = 88u64;
        for i in 0..10_000 {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let mut b = source.clone();
            match i % 4 {
                0 => {
                    b.truncate((rng as usize) % source.len());
                }
                1 => {
                    let n = (rng as usize) % (b.len() - 4);
                    b[n] ^= 1 << ((rng >> 32) % 8);
                }
                2 => {
                    b[20..24].copy_from_slice(&((rng as u32) | 0x8000_0000).to_le_bytes());
                    checksum(&mut b);
                }
                _ => {
                    b[68..72].copy_from_slice(&0u32.to_le_bytes());
                    checksum(&mut b);
                }
            }
            let a = decode(&t, &b);
            assert!(a.is_err(), "case {i}");
            assert_eq!(a, decode(&t, &b), "case {i}");
        }
    }
}
