//! 画面表示の字。この作品のために引いた線の形で、書体のファイルは使わない。
//! 数字、英大文字、少しの記号だけ。どれも、太い線を角ばった丸みで曲げ、右へ傾ける。
use crate::ink::{Color, Ink};
use glam::{Vec2, vec2};

/// 線の通り道。横も縦も、字の枠を 0〜1 とした位置(線の太さの分だけ内側)。
/// 最初と最後が同じなら閉じた線、点が1つなら四角い点。
type Line = &'static [(f32, f32)];

/// 字の幅(高さを 1 とする)と、線。
fn shape(c: char) -> (f32, &'static [Line]) {
    const LOOP: Line = &[(0., 0.), (1., 0.), (1., 1.), (0., 1.), (0., 0.)];
    const LEFT: Line = &[(0., 0.), (0., 1.)];
    const RIGHT: Line = &[(1., 0.), (1., 1.)];
    const TOP: Line = &[(0., 0.), (1., 0.)];
    const BOTTOM: Line = &[(0., 1.), (1., 1.)];
    match c {
        '0' => (0.64, &[LOOP]),
        '1' => (0.64, &[&[(0.12, 0.), (0.62, 0.), (0.62, 1.)]]),
        '2' => (
            0.64,
            &[
                &[(0., 0.24), (0., 0.), (1., 0.), (1., 0.44), (0.16, 0.92)],
                BOTTOM,
            ],
        ),
        '3' => (
            0.64,
            &[
                &[(0., 0.2), (0., 0.), (1., 0.), (1., 0.48), (0.34, 0.48)],
                &[(0.34, 0.48), (1., 0.48), (1., 1.), (0., 1.), (0., 0.8)],
            ],
        ),
        '4' => (
            0.64,
            &[
                &[(0.2, 0.), (0., 0.7), (1., 0.7)],
                &[(0.72, 0.34), (0.72, 1.)],
            ],
        ),
        '5' => (
            0.64,
            // 左上を角のまま残して、S と見分ける。
            &[
                TOP,
                &[(0., 0.), (0., 0.43)],
                &[(0., 0.43), (1., 0.43), (1., 1.), (0., 1.), (0., 0.8)],
            ],
        ),
        '6' => (
            0.64,
            &[
                &[(0., 0.42), (1., 0.42), (1., 1.), (0., 1.), (0., 0.42)],
                &[(0., 0.66), (0., 0.), (1., 0.), (1., 0.17)],
            ],
        ),
        '7' => (0.64, &[&[(0., 0.), (1., 0.), (1., 0.24), (0.36, 1.)]]),
        '8' => (
            0.64,
            &[
                &[(0., 0.), (1., 0.), (1., 0.47), (0., 0.47), (0., 0.)],
                &[(0., 0.47), (1., 0.47), (1., 1.), (0., 1.), (0., 0.47)],
            ],
        ),
        '9' => (
            0.64,
            &[
                &[(0., 0.), (1., 0.), (1., 0.58), (0., 0.58), (0., 0.)],
                &[(1., 0.34), (1., 1.), (0., 1.), (0., 0.83)],
            ],
        ),
        'A' => (
            0.68,
            &[
                &[(0., 1.), (0., 0.), (1., 0.), (1., 1.)],
                &[(0., 0.6), (1., 0.6)],
            ],
        ),
        'B' => (
            0.66,
            &[
                LEFT,
                &[(0., 0.), (0.94, 0.), (0.94, 0.47), (0., 0.47)],
                &[(0., 0.47), (1., 0.47), (1., 1.), (0., 1.)],
            ],
        ),
        'C' => (
            0.64,
            &[&[
                (1., 0.23),
                (1., 0.),
                (0., 0.),
                (0., 1.),
                (1., 1.),
                (1., 0.77),
            ]],
        ),
        'D' => (0.68, &[LEFT, &[(0., 0.), (1., 0.), (1., 1.), (0., 1.)]]),
        'E' => (0.58, &[LEFT, TOP, BOTTOM, &[(0., 0.49), (0.84, 0.49)]]),
        'F' => (0.56, &[LEFT, TOP, &[(0., 0.52), (0.84, 0.52)]]),
        'G' => (
            0.68,
            &[&[
                (1., 0.22),
                (1., 0.),
                (0., 0.),
                (0., 1.),
                (1., 1.),
                (1., 0.53),
                (0.5, 0.53),
            ]],
        ),
        'H' => (0.68, &[LEFT, RIGHT, &[(0., 0.49), (1., 0.49)]]),
        'I' => (0.2, &[&[(0.5, 0.), (0.5, 1.)]]),
        'J' => (0.58, &[&[(1., 0.), (1., 1.), (0., 1.), (0., 0.72)]]),
        'K' => (
            0.68,
            &[
                LEFT,
                &[(0.97, 0.), (0.08, 0.6)],
                &[(0.36, 0.44), (0.97, 1.)],
            ],
        ),
        'L' => (0.56, &[LEFT, BOTTOM]),
        'M' => (0.86, &[LEFT, RIGHT, &[(0.16, 0.), (0.5, 0.6), (0.84, 0.)]]),
        'N' => (0.7, &[LEFT, RIGHT, &[(0.14, 0.), (0.86, 1.)]]),
        'O' => (0.68, &[LOOP]),
        'P' => (0.64, &[LEFT, &[(0., 0.), (1., 0.), (1., 0.57), (0., 0.57)]]),
        'Q' => (0.68, &[LOOP, &[(0.56, 0.62), (0.94, 1.)]]),
        'R' => (
            0.66,
            &[
                LEFT,
                &[(0., 0.), (1., 0.), (1., 0.55), (0., 0.55)],
                &[(0.46, 0.55), (0.94, 1.)],
            ],
        ),
        'S' => (
            0.64,
            &[&[
                (1., 0.2),
                (1., 0.),
                (0., 0.),
                (0., 0.48),
                (1., 0.48),
                (1., 1.),
                (0., 1.),
                (0., 0.8),
            ]],
        ),
        'T' => (0.62, &[TOP, &[(0.5, 0.), (0.5, 1.)]]),
        'U' => (0.68, &[&[(0., 0.), (0., 1.), (1., 1.), (1., 0.)]]),
        'V' => (0.7, &[&[(0., 0.), (0.45, 1.)], &[(1., 0.), (0.55, 1.)]]),
        'W' => (0.9, &[LEFT, RIGHT, &[(0.16, 1.), (0.5, 0.4), (0.84, 1.)]]),
        'X' => (0.7, &[&[(0.04, 0.), (0.96, 1.)], &[(0.96, 0.), (0.04, 1.)]]),
        'Y' => (
            0.68,
            &[
                &[(0., 0.), (0., 0.54), (1., 0.54), (1., 0.)],
                &[(0.5, 0.54), (0.5, 1.)],
            ],
        ),
        'Z' => (0.64, &[TOP, BOTTOM, &[(0.94, 0.), (0.06, 1.)]]),
        '/' => (0.46, &[&[(0.94, 0.), (0.06, 1.)]]),
        ':' => (0.26, &[&[(0.5, 0.22)], &[(0.5, 0.82)]]),
        '.' => (0.2, &[&[(0.5, 1.)]]),
        '-' => (0.44, &[&[(0., 0.5), (1., 0.5)]]),
        '=' => (
            0.54,
            &[&[(0., 0.32), (1., 0.32)], &[(0., 0.68), (1., 0.68)]],
        ),
        '!' => (0.22, &[&[(0.5, 0.), (0.5, 0.66)], &[(0.5, 1.)]]),
        '+' => (0.54, &[&[(0., 0.5), (1., 0.5)], &[(0.5, 0.2), (0.5, 0.8)]]),
        '<' => (
            0.86,
            &[
                &[(0.04, 0.5), (1., 0.5)],
                &[(0.46, 0.08), (0., 0.5), (0.46, 0.92)],
            ],
        ),
        '>' => (
            0.86,
            &[
                &[(0.96, 0.5), (0., 0.5)],
                &[(0.54, 0.08), (1., 0.5), (0.54, 0.92)],
            ],
        ),
        '^' => (
            0.8,
            &[
                &[(0.5, 0.04), (0.5, 1.)],
                &[(0., 0.44), (0.5, 0.), (1., 0.44)],
            ],
        ),
        '_' => (
            0.8,
            &[
                &[(0.5, 0.96), (0.5, 0.)],
                &[(0., 0.56), (0.5, 1.), (1., 0.56)],
            ],
        ),
        _ => (0.4, &[]),
    }
}

/// 字の大きさと太さ。
#[derive(Clone, Copy, Debug)]
pub struct Face {
    /// 大文字の高さ。
    pub cap: f32,
    /// 線の太さ、字の間、右への傾き(どれも、高さを 1 とする)。
    pub weight: f32,
    pub gap: f32,
    pub slant: f32,
}
/// 大きな数字と題。
pub const fn heavy(cap: f32) -> Face {
    Face {
        cap,
        weight: 0.185,
        gap: 0.13,
        slant: 0.2,
    }
}
/// 小さな言葉。
pub const fn plain(cap: f32) -> Face {
    Face {
        cap,
        weight: 0.165,
        gap: 0.17,
        slant: 0.2,
    }
}

pub fn width(face: Face, text: &str) -> f32 {
    let total: f32 = text.chars().map(|c| shape(c).0 + face.gap).sum();
    (total - face.gap).max(0.) * face.cap
}

/// 1行を書く。`at` は字の下の端で、`align` は 0 で左、0.5 で中央、1 で右ぞろえ。
/// `rim` は、どんな背景でも読めるように、字の外側に付ける縁の幅と色。
pub fn write(
    ink: &mut Ink,
    face: Face,
    at: Vec2,
    align: f32,
    text: &str,
    color: Color,
    rim: (f32, Color),
) {
    let start = at - vec2(width(face, text) * align, face.cap);
    // 縁を全部先に描く。となりの字の縁が、字にかぶらない。
    for (grow, color) in [rim, (0., color)] {
        if color[3] == 0 {
            continue;
        }
        let mut pen = start;
        for c in text.chars() {
            let (wide, lines) = shape(c);
            for line in lines {
                draw(ink, face, pen, wide * face.cap, line, grow, color);
            }
            pen.x += (wide + face.gap) * face.cap;
        }
    }
}

fn draw(ink: &mut Ink, face: Face, pen: Vec2, wide: f32, line: Line, grow: f32, color: Color) {
    let half = face.weight * face.cap * 0.5;
    let room = vec2(wide, face.cap) - 2. * half;
    let spot = |(x, y): (f32, f32)| Vec2::splat(half) + vec2(x, y) * room;
    let place = |p: Vec2| pen + vec2(p.x + face.slant * (face.cap * 0.5 - p.y), p.y);
    if let [dot] = line {
        let (p, r) = (spot(*dot), half + grow);
        let corners = [vec2(-r, -r), vec2(r, -r), vec2(r, r), vec2(-r, r)];
        ink.polygon(&corners.map(|c| place(p + c)), color);
        return;
    }
    let n = line.len();
    let closed = line[0] == line[n - 1];
    let mut path = Vec::with_capacity(n * 6);
    let mut cuts = [None; 2];
    // 端は、枠に届いていれば枠の端で平らに切り、途中なら線に直角に切る。
    let mut end = |i: usize, next: usize| {
        let (x, y) = line[i];
        let out = (spot(line[i]) - spot(line[next])).normalize_or_zero();
        let meets = |v: f32, d: f32| (v == 0. && d < -0.35) || (v == 1. && d > 0.35);
        let (cut, reach) = if meets(y, out.y) {
            (Some(Vec2::X), (half + grow) / out.y.abs())
        } else if meets(x, out.x) {
            (Some(Vec2::Y), (half + grow) / out.x.abs())
        } else {
            (None, grow)
        };
        cuts[usize::from(i > 0)] = cut;
        spot(line[i]) + out * reach
    };
    let ends = (!closed).then(|| (end(0, 1), end(n - 1, n - 2)));
    if let Some((first, _)) = ends {
        path.push(first);
    }
    let corners = if closed { 0..n - 1 } else { 1..n - 1 };
    let steps = ((half / ink.pixel()).sqrt() * 2.).ceil().clamp(3., 9.) as usize;
    for i in corners {
        let corner = spot(line[i]);
        let before = spot(line[if i == 0 { n - 2 } else { i - 1 }]) - corner;
        let after = spot(line[i + 1]) - corner;
        let trim = |leg: Vec2| {
            let long = leg.length().max(1e-6);
            leg / long * (half * 1.6).min(long * 0.5)
        };
        let (a, b) = (trim(before), trim(after));
        for k in 0..=steps {
            let t = k as f32 / steps as f32;
            path.push(corner + a * (1. - t) * (1. - t) + b * t * t);
        }
    }
    match ends {
        Some((_, last)) => path.push(last),
        None => path.push(path[0]),
    }
    ink.stroke(&path, cuts, half + grow, color, place);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 使う字は全部あり_数字の幅はそろう() {
        for c in "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ/:.+-<>^_".chars() {
            assert!(!shape(c).1.is_empty(), "{c}");
        }
        for c in '0'..='9' {
            assert_eq!(shape(c).0, shape('0').0, "{c}");
        }
    }

    #[test]
    fn 字は_枠から大きくはみ出さない() {
        let mut ink = Ink::default();
        let face = heavy(100.);
        for c in "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ/:.+-<>^_".chars() {
            ink.begin((1600, 900));
            let text = c.to_string();
            let upright = Face { slant: 0., ..face };
            let at = vec2(400., 500.);
            let none = (0., [0; 4]);
            write(&mut ink, upright, at, 0., &text, [255; 4], none);
            assert!(!ink.points().is_empty(), "{c}");
            for p in ink.points() {
                let x = (p.pos[0] + 1.) * 800. - at.x;
                let y = (1. - p.pos[1]) * 450. - at.y;
                let wide = width(upright, &text);
                assert!((-12. ..wide + 12.).contains(&x), "{c} x={x}");
                assert!((-101. ..1.).contains(&y), "{c} y={y}");
            }
        }
    }
}
