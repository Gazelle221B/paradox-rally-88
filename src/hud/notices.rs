//! 場面ごとの表示。開始待ち、カウント、暗転、ゲートの結果、最終結果、ポーズ。
use super::{
    Fall, Gate, Hud, Palette,
    icons::{self, Icon},
    letters::{self, heavy, plain},
    meters::{clock_text, era, row, slab},
};
use crate::ink::{Color, Ink, fade};
use glam::{Vec2, vec2};
use std::f32::consts::TAU;

/// 始める、やり直すボタン。キーボードとパッド。
const START: &str = "ENTER / START";
const NONE: (f32, Color) = (0., [0; 4]);

fn cover(ink: &mut Ink, color: Color) {
    let bottom = ink.size().y;
    ink.wash((0., color), (bottom, color));
}

/// 題名。2段に組み、空いた所を3本の帯で埋め、右に 88 を大きく置く。
pub fn ready(ink: &mut Ink, colors: &Palette) {
    let rim = (6., colors.ink);
    let (cap, gap) = (58., 20.);
    let (small, large) = (heavy(cap), heavy(cap * 2. + gap));
    let word = letters::width(small, "PARADOX");
    let number = letters::width(large, "88");
    let left = (ink.size().x - word - 34. - number) * 0.5;
    let top = ink.size().y * 0.13;
    let (upper, lower) = (top + cap, top + cap * 2. + gap);
    // 2段目は、1段目の傾きの続きに置く。
    let lean = small.slant * (cap + gap) * 0.5;
    let first = vec2(left + lean, upper);
    let second = vec2(left - lean, lower);
    letters::write(ink, small, first, 0., "PARADOX", colors.paper, rim);
    letters::write(ink, small, second, 0., "RALLY", colors.paper, rim);
    let from = second.x + letters::width(small, "RALLY") + 16.;
    let size = vec2(second.x + word - from, 12.);
    for (i, color) in [colors.hot, colors.accent, colors.paper]
        .into_iter()
        .enumerate()
    {
        let y = i as f32 * 23.;
        let p = vec2(from + small.slant * (cap * 0.5 - y - 6.), lower - cap + y);
        slab(ink, p - 6., size + 12., colors.ink);
        slab(ink, p, size, color);
    }
    let at = vec2(left + word + 34., lower);
    letters::write(ink, large, at, 0., "88", colors.hot, rim);

    let at = vec2(ink.size().x * 0.5, ink.size().y - 74.);
    letters::write(
        ink,
        plain(26.),
        at,
        0.5,
        START,
        colors.paper,
        (5., colors.ink),
    );
}

pub fn count(ink: &mut Ink, colors: &Palette, number: u8) {
    let at = vec2(ink.size().x * 0.5, ink.size().y * 0.43);
    let text = number.to_string();
    letters::write(
        ink,
        heavy(220.),
        at,
        0.5,
        &text,
        colors.paper,
        (12., colors.ink),
    );
}

pub fn guide(ink: &mut Ink, colors: &Palette) {
    const STEP: f32 = 200.;
    let size = ink.size();
    ink.wash(
        (size.y - 210., fade(colors.ink, 0.)),
        (size.y, fade(colors.ink, 0.72)),
    );
    let list = [
        (Icon::Steer, "STEER", "< >"),
        (Icon::Accel, "ACCEL", "^"),
        (Icon::Brake, "BRAKE", "_"),
        (Icon::Drift, "DRIFT", "SPACE"),
        (Icon::Nitro, "NITRO", "SHIFT"),
    ];
    for (i, (icon, name, key)) in list.into_iter().enumerate() {
        let x = size.x * 0.5 + (i as f32 - 2.) * STEP;
        icons::draw(ink, icon, vec2(x, size.y - 128.), colors);
        letters::write(
            ink,
            plain(15.),
            vec2(x, size.y - 70.),
            0.5,
            name,
            colors.paper,
            (3., colors.ink),
        );
        keycap(ink, colors, vec2(x, size.y - 38.), key);
    }
}

/// キーの形。`center` は中心。
fn keycap(ink: &mut Ink, colors: &Palette, center: Vec2, key: &str) {
    let face = plain(15.);
    let size = vec2((letters::width(face, key) + 24.).max(38.), 31.);
    slab(ink, center - size * 0.5 - 2., size + 4., colors.ink);
    slab(ink, center - size * 0.5, size, colors.paper);
    let at = center + vec2(0., 7.5);
    letters::write(ink, face, at, 0.5, key, colors.ink, NONE);
}

/// キーと、その意味を、中央に1行で書く。
fn prompt(ink: &mut Ink, colors: &Palette, y: f32, key: &str, meaning: &str) {
    let face = plain(20.);
    let key_wide = (letters::width(plain(15.), key) + 24.).max(38.);
    let total = key_wide + 18. + letters::width(face, meaning);
    let left = (ink.size().x - total) * 0.5;
    keycap(ink, colors, vec2(left + key_wide * 0.5, y), key);
    letters::write(
        ink,
        face,
        vec2(left + key_wide + 18., y + 10.),
        0.,
        meaning,
        colors.paper,
        (4., colors.ink),
    );
}

pub fn return_hint(ink: &mut Ink, colors: &Palette) {
    let y = ink.size().y * 0.24;
    prompt(ink, colors, y, "R", "RETURN");
}

pub fn settings(ink: &mut Ink, colors: &Palette, hud: &Hud, y: f32) {
    let assist = match hud.assist_mode {
        0 => "ASSIST EASY",
        1 => "ASSIST NORMAL",
        _ => "ASSIST OFF",
    };
    if hud.can_assist {
        setting_line(ink, colors, y, &format!("H / {assist}"), !hud.paused);
    } else {
        setting_line(ink, colors, y, assist, !hud.paused);
    }
    setting_line(
        ink,
        colors,
        y + 44.,
        if hud.gentle {
            "L / REDUCED LIGHT ON"
        } else {
            "L / REDUCED LIGHT OFF"
        },
        !hud.paused,
    );
    setting_line(
        ink,
        colors,
        y + 88.,
        &format!("J-  K+ / SYNC {:+} MS  /  0 RESET", hud.audio_sync_ms),
        !hud.paused,
    );
}

fn setting_line(ink: &mut Ink, colors: &Palette, y: f32, text: &str, outline: bool) {
    letters::write(
        ink,
        plain(18.),
        vec2(ink.size().x * 0.5, y + 10.),
        0.5,
        text,
        colors.paper,
        if outline { (2.5, colors.ink) } else { NONE },
    );
}

pub fn pause(ink: &mut Ink, colors: &Palette, hud: &Hud) {
    let middle = ink.size() * 0.5;
    cover(ink, fade(colors.ink, 0.66));
    let at = vec2(middle.x, middle.y - 20.);
    letters::write(ink, heavy(76.), at, 0.5, "PAUSE", colors.paper, NONE);
    prompt(ink, colors, middle.y + 40., "ESC / START", "RESUME");
    setting_line(ink, colors, middle.y + 88., "R OR Y / RETRY", false);
    setting_line(ink, colors, middle.y + 136., "Q / TITLE", false);
    settings(ink, colors, hud, middle.y + 204.);
}

/// 暗くなりきる前から、言葉を出し始める。
fn words(dark: f32) -> f32 {
    let t = ((dark - 0.3) / 0.5).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub fn fall(ink: &mut Ink, colors: &Palette, why: Fall, dark: f32, scatter: f32, gentle: bool) {
    cover(ink, fade(colors.ink, dark));
    if why == Fall::Crash && scatter > 0. {
        super::companion::scatter(ink, colors, scatter, gentle);
    }
    let text = match why {
        Fall::Crash => "CRASH",
        Fall::Drop => "FALL",
        Fall::Return => "RETURN",
    };
    let at = vec2(ink.size().x * 0.5, ink.size().y * 0.5 + 28.);
    let color = fade(colors.paper, words(dark));
    letters::write(ink, heavy(56.), at, 0.5, text, color, NONE);
}

pub fn gate(ink: &mut Ink, colors: &Palette, gate: &Gate, dark: f32, band: f32) {
    let middle = ink.size() * 0.5;
    cover(ink, fade(colors.ink, dark));
    ink.alpha = words(dark);
    let base = middle.y - 10.;
    if gate.success {
        rays(ink, colors, vec2(middle.x, base - 62.));
        if let Some(next) = gate.next
            && band > 0.
        {
            crossover(ink, next, band);
        }
        let at = vec2(middle.x, base);
        letters::write(ink, heavy(124.), at, 0.5, "WARP", colors.hot, NONE);
    } else {
        let (seconds, tenth) = (gate.penalty_millis / 1000, gate.penalty_millis % 1000 / 100);
        let penalty = format!("+{seconds}.{tenth}");
        row(
            ink,
            vec2(middle.x, base),
            0.5,
            NONE,
            &[
                (heavy(84.), "MISS ", colors.paper),
                (heavy(60.), &penalty, colors.accent),
                (plain(30.), "S", colors.accent),
            ],
        );
    }

    let top = middle.y + 34.;
    let quiet = fade(colors.paper, 0.66);
    let column = |i: f32| vec2(middle.x + i * 270., top + 30.);
    let below = vec2(0., 44.);
    let lap = format!("LAP {}", gate.lap);
    let (time, rest) = clock_text(gate.lap_millis);
    let mph = gate.mph.to_string();
    slab(ink, vec2(middle.x - 390., top), vec2(780., 2.), quiet);
    for (i, name) in [(-1., lap.as_str()), (0., "GATE")] {
        letters::write(ink, plain(15.), column(i), 0.5, name, quiet, NONE);
    }
    row(
        ink,
        column(-1.) + below,
        0.5,
        NONE,
        &[
            (heavy(30.), &time, colors.paper),
            (plain(20.), &rest, colors.paper),
        ],
    );
    row(
        ink,
        column(0.) + below,
        0.5,
        NONE,
        &[
            (heavy(30.), &mph, colors.paper),
            (plain(15.), " MPH", colors.paper),
        ],
    );
    match gate.next {
        Some(next) => {
            letters::write(ink, plain(15.), column(1.), 0.5, "NEXT", quiet, NONE);
            let color = next.palette().hot;
            era(ink, next, column(1.) + below, 0.5, 28., color, NONE);
        }
        None => {
            let at = column(1.) + below;
            letters::write(ink, plain(28.), at, 0.5, "FINAL", colors.paper, NONE);
        }
    }
    ink.alpha = 1.;
}

/// 2半音ずつまとめた壁の帯。いま耳に届く8分音符で、高い方から次の時代の色に替わる。
fn crossover(ink: &mut Ink, next: super::Look, progress: f32) {
    use super::Look;
    let old = match next {
        Look::Ancient => Look::Y1980,
        Look::Y1980 => Look::Ancient,
    };
    let middle = ink.size() * 0.5;
    let reach = (middle.x - 448.).min(360.);
    for row in 0..40 {
        let hz = 20_000. * 2.0_f32.powf(-(row as f32 + 0.5) / 6.);
        let blend = sound::blend::spectral::mask(hz, progress);
        let mut color = old.palette().hot;
        for (c, new) in color.iter_mut().zip(next.palette().hot) {
            *c = (f32::from(*c) + (f32::from(new) - f32::from(*c)) * blend).round() as u8;
        }
        let height = (row as f32 - 19.5) * 12.;
        let length = reach * (0.96 - 0.22 * (height / 240.).abs());
        for side in [-1., 1.] {
            let edge = vec2(middle.x * (1. + side), middle.y + height);
            let tip = edge + vec2(-side * length, -height * 0.48);
            let h = vec2(0., if row % 4 == 0 { 5. } else { 3. });
            let strong = fade(color, if row % 4 == 0 { 0.84 } else { 0.54 });
            let soft = fade(color, 0.);
            ink.triangle([(edge - h, strong), (edge + h, strong), (tip, soft)]);
        }
    }
}

/// 中心から外へ伸びる、動かない光の筋。成功だけに出す。
fn rays(ink: &mut Ink, colors: &Palette, center: Vec2) {
    const COUNT: usize = 36;
    let reach = ink.size().length() * 0.6;
    for i in 0..COUNT {
        // 間かくと長さを、少しずつずらす。毎フレーム同じ形になる。
        let shift = (i * 7 % 5) as f32 / 5.;
        let way = Vec2::from_angle((i as f32 + shift * 0.6) / COUNT as f32 * TAU);
        // 言葉の後ろを空ける、横に長い円。
        let near = center + way * vec2(430., 210.) * (1. + shift * 0.35);
        let far = center + way * reach;
        let side = way.perp() * (3. + shift * 5.);
        let color = if i % 3 == 0 { colors.paper } else { colors.hot };
        let edge = fade(color, 0.5);
        ink.triangle([
            (near, fade(color, 0.)),
            (far + side, edge),
            (far - side, edge),
        ]);
    }
}

pub fn finish(ink: &mut Ink, colors: &Palette, hud: &Hud, warped: u32) {
    let middle = ink.size() * 0.5;
    cover(ink, fade(colors.ink, 0.8));
    let at = vec2(middle.x, middle.y - 150.);
    letters::write(ink, plain(34.), at, 0.5, "FINISH", colors.hot, NONE);
    let (time, rest) = clock_text(hud.total_millis);
    row(
        ink,
        vec2(middle.x, middle.y - 10.),
        0.5,
        NONE,
        &[
            (heavy(104.), &time, colors.paper),
            (heavy(60.), &rest, colors.paper),
        ],
    );

    let laps = u32::from(hud.laps);
    let done = (0..laps.min(32)).filter(|i| warped >> i & 1 == 1).count();
    let label = format!("WARP {done}/{laps}");
    let y = middle.y + 76.;
    // 周が多い試走では、印を並べず、数だけ書く。
    if laps <= 10 {
        let (cell, gap) = (vec2(44., 16.), 10.);
        let word = letters::width(plain(20.), &label);
        let lamps = laps as f32 * (cell.x + gap) - gap;
        let left = middle.x - (word + 28. + lamps) * 0.5;
        let at = vec2(left, y);
        letters::write(ink, plain(20.), at, 0., &label, colors.paper, NONE);
        for i in 0..laps {
            let x = left + word + 28. + i as f32 * (cell.x + gap);
            if warped >> i & 1 == 1 {
                slab(ink, vec2(x, y - 18.), cell, colors.hot);
            } else {
                // 届かなかった周は、細い線だけにする。
                let quiet = fade(colors.paper, 0.5);
                slab(ink, vec2(x, y - 5.), vec2(cell.x, 3.), quiet);
            }
        }
    } else {
        let at = vec2(middle.x, y);
        letters::write(ink, plain(20.), at, 0.5, &label, colors.paper, NONE);
    }
    if hud.new_best {
        letters::write(
            ink,
            heavy(24.),
            vec2(middle.x, middle.y + 126.),
            0.5,
            "NEW BEST",
            colors.hot,
            NONE,
        );
    } else if let Some(best) = hud.best_lap {
        let (time, rest) = clock_text(best);
        let label = format!("LAP BEST {time}{rest}");
        letters::write(
            ink,
            plain(18.),
            vec2(middle.x, middle.y + 126.),
            0.5,
            &label,
            colors.paper,
            NONE,
        );
    }
    prompt(ink, colors, middle.y + 182., START, "RETRY");
}
