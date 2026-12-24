//! 走っている間ずっと出す計器。下中央の速度、左下のニトロ、右上の周とタイム。
use super::{
    Hud, Look, Palette, letters,
    letters::{Face, heavy, plain},
    share,
};
use crate::ink::{Color, Ink, fade};
use glam::{Vec2, vec2};

/// 画面の端からの余白。
const MARGIN: f32 = 46.;
/// 横に長い画面で、左右の計器が中央から離れてよい幅。目を動かす量を抑える。
const REACH: f32 = 940.;
/// 数字の色が変わる速さ(mph)と、目盛りの右の端(mph)。
const HOT: u32 = 80;
const DIAL: f32 = 100.;

/// 計器を置く、左と右の端。
fn sides(ink: &Ink) -> (f32, f32) {
    let middle = ink.size().x * 0.5;
    let reach = middle.min(REACH) - MARGIN;
    (middle - reach, middle + reach)
}

/// 右へ傾いた四角。`from` は左上。字と同じ傾き。
pub fn slab(ink: &mut Ink, from: Vec2, size: Vec2, color: Color) {
    let lean = size.y * 0.1;
    ink.polygon(
        &[
            from + vec2(lean, 0.),
            from + vec2(size.x + lean, 0.),
            from + vec2(size.x - lean, size.y),
            from + vec2(-lean, size.y),
        ],
        color,
    );
}

/// 分:秒.千分の1秒。小さく書く、小数点からの部分を分けて返す。
pub fn clock_text(millis: u32) -> (String, String) {
    let seconds = millis / 1000;
    (
        format!("{}:{:02}", seconds / 60, seconds % 60),
        format!(".{:03}", millis % 1000),
    )
}

/// 大きさと色の違う言葉を1行に並べる。`at` は下の端で、`align` は `letters::write` と同じ。
pub fn row(ink: &mut Ink, at: Vec2, align: f32, rim: (f32, Color), words: &[(Face, &str, Color)]) {
    let tallest = words.iter().map(|w| w.0.cap).fold(0., f32::max);
    let gap = tallest * 0.14;
    let total: f32 = words.iter().map(|w| letters::width(w.0, w.1) + gap).sum();
    // 縁を全部先に描く。となりの言葉の縁が、字にかぶらない。
    for edge in [true, false] {
        let mut x = at.x - (total - gap) * align;
        for &(face, text, color) in words {
            // 字は高さの真ん中を軸に傾くので、小さい字は、下の端がそろう分だけ左へ寄せる。
            let shift = face.slant * (tallest - face.cap) * 0.5;
            let (color, rim) = if edge {
                ([0; 4], rim)
            } else {
                (color, (0., [0; 4]))
            };
            letters::write(ink, face, vec2(x - shift, at.y), 0., text, color, rim);
            x += letters::width(face, text) + gap;
        }
    }
}

pub fn dash(ink: &mut Ink, colors: &Palette, hud: &Hud) {
    speed(ink, colors, hud);
    nitro(ink, colors, hud);
}

fn speed(ink: &mut Ink, colors: &Palette, hud: &Hud) {
    let (middle, bottom) = (ink.size().x * 0.5, ink.size().y);
    let color = if hud.mph >= HOT {
        colors.hot
    } else {
        colors.paper
    };
    // 2桁を中央に置く。桁が増えても、1の位は動かない。
    let face = heavy(118.);
    let right = middle + letters::width(face, "88") * 0.5;
    let base = bottom - 68.;
    let text = hud.mph.min(999).to_string();
    letters::write(
        ink,
        face,
        vec2(right, base),
        1.,
        &text,
        color,
        (8., colors.ink),
    );
    letters::write(
        ink,
        plain(20.),
        vec2(right + 14., base),
        0.,
        "MPH",
        colors.paper,
        (4., colors.ink),
    );

    let (half, top) = (210., bottom - 45.);
    let from = vec2(middle - half, top);
    slab(
        ink,
        from - 4.,
        vec2(half * 2. + 8., 16.),
        fade(colors.ink, 0.86),
    );
    let filled = (hud.mph as f32 / DIAL).min(1.) * half * 2.;
    if filled > 0. {
        slab(ink, from, vec2(filled, 8.), color);
    }
    let target = hud.target_mph as f32 / DIAL;
    if target > 0. && target <= 1. {
        let reached = hud.mph >= hud.target_mph;
        let x = middle - half + target * half * 2.;
        let mark = if reached { colors.hot } else { colors.paper };
        slab(ink, vec2(x - 5.5, top - 11.), vec2(11., 30.), colors.ink);
        slab(ink, vec2(x - 2.5, top - 8.), vec2(5., 24.), mark);
        letters::write(
            ink,
            plain(15.),
            vec2(x - 2., bottom - 12.),
            0.5,
            &hud.target_mph.to_string(),
            mark,
            (3.5, colors.ink),
        );
    }
}

fn nitro(ink: &mut Ink, colors: &Palette, hud: &Hud) {
    let (left, _) = sides(ink);
    let top = ink.size().y - 70.;
    let burn = share(hud.burn);
    let active = burn > 0.;
    let (cell, gap) = (vec2(66., 24.), 6.);
    let level = if hud.nitro.is_nan() { 0. } else { hud.nitro };
    letters::write(
        ink,
        plain(18.),
        vec2(left, top - 16.),
        0.,
        "NITRO",
        if active { colors.hot } else { colors.paper },
        (4., colors.ink),
    );
    let tanks = hud.tanks.clamp(1, 5);
    let whole = tanks as f32 * (cell.x + gap) - gap;
    let back = vec2(whole, cell.y) + 8.;
    slab(ink, vec2(left, top) - 4., back, fade(colors.ink, 0.86));
    for i in 0..tanks {
        let from = vec2(left + i as f32 * (cell.x + gap), top);
        let amount = share(level - i as f32);
        slab(ink, from, cell, fade(colors.paper, 0.16));
        // 使える1本と、溜めている途中の1本を、色と高さの両方で分ける。
        if amount >= 1. {
            slab(ink, from, cell, colors.accent);
        } else if amount > 0. {
            let size = vec2(cell.x * amount, 6.);
            slab(ink, from + vec2(-1.8, 18.), size, colors.paper);
        }
    }
    if active {
        let whole = vec2(whole, 6.);
        let from = vec2(left, top + 38.);
        slab(ink, from - 3., whole + 6., fade(colors.ink, 0.86));
        slab(ink, from, vec2(whole.x * burn, whole.y), colors.hot);
    }
}

pub fn clock(ink: &mut Ink, colors: &Palette, hud: &Hud) {
    let (_, right) = sides(ink);
    let rim = (4., colors.ink);
    let (paper, accent) = (colors.paper, colors.hot);
    let lap = hud.lap.to_string();
    let laps = format!("/{}", hud.laps);
    row(
        ink,
        vec2(right, 74.),
        1.,
        rim,
        &[
            (plain(17.), "LAP ", paper),
            (heavy(30.), &lap, paper),
            (plain(17.), &laps, paper),
        ],
    );
    let (time, rest) = clock_text(hud.total_millis);
    row(
        ink,
        vec2(right, 124.),
        1.,
        rim,
        &[(heavy(36.), &time, paper), (plain(22.), &rest, paper)],
    );
    era(ink, hud.look, vec2(right, 156.), 1., 17., accent, rim);
}

/// 時代の名前。年代は「S」を小さく添える。
pub fn era(
    ink: &mut Ink,
    look: Look,
    at: Vec2,
    align: f32,
    cap: f32,
    color: Color,
    rim: (f32, Color),
) {
    match look {
        Look::Y1980 => row(
            ink,
            at,
            align,
            rim,
            &[(plain(cap), "1980", color), (plain(cap * 0.72), "S", color)],
        ),
        Look::Ancient => letters::write(ink, plain(cap), at, align, "ANCIENT", color, rim),
        Look::Modern => letters::write(ink, plain(cap), at, align, "MODERN", color, rim),
        Look::Near => letters::write(ink, plain(cap), at, align, "2088", color, rim),
        Look::Far => letters::write(ink, plain(cap), at, align, "ORBIT", color, rim),
    }
}
