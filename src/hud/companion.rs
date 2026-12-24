//! LIVE の見出しと、暗転で車が隠れたあとに残る紙。
use super::{
    Palette,
    letters::{self, heavy},
    meters::slab,
};
use crate::ink::{Ink, fade};
use glam::{Vec2, vec2};

pub(super) fn frame(ink: &mut Ink, p: &Palette) {
    let s = ink.size();
    let [x, y, side] = crate::scene::live_rect(s.x, s.y);
    let at = vec2(x, y);
    let ring = [
        at,
        at + Vec2::X * side,
        at + Vec2::splat(side),
        at + Vec2::Y * side,
        at,
    ];
    ink.line(&ring, 9., p.ink);
    ink.line(&ring, 3., p.paper);
    let tab = at + vec2(-2., -24.);
    slab(ink, tab, vec2(91., 32.), p.ink);
    let red = [255, 63, 49, 255];
    ink.disc(tab + vec2(15., 16.), 6., red);
    letters::write(
        ink,
        heavy(17.),
        tab + vec2(29., 24.),
        0.,
        "LIVE",
        p.paper,
        (0., p.ink),
    );
    for i in 0..3 {
        let pos = at + vec2(side - 7. - i as f32 * 12., -10.);
        ink.line(
            &[pos, pos - vec2(4., -7.)],
            6.,
            if i == 2 { p.hot } else { p.paper },
        );
    }
}

pub(super) fn scatter(ink: &mut Ink, p: &Palette, left: f32, gentle: bool) {
    let s = ink.size();
    let radius = if gentle { 0.64 } else { 1. };
    let count = if gentle { 4 } else { 10 };
    let t = 1. - left;
    for i in 0..count {
        let k = i as f32;
        let twist = k * 2.39996;
        let sign = if i % 2 == 0 { -1. } else { 1. };
        let age = (t - k * 0.012).max(0.);
        let x = sign * (145. + (175. + k * 22.) * age);
        let y = 118. + age * (age * 650. - 540. - k * 39.);
        let center = s * 0.5 + vec2(x, y) * radius;
        let turn = twist + sign * age * 5.4 * radius;
        let right = Vec2::from_angle(turn);
        let up = right.perp();
        let wide = (age * 8.8 + twist).cos().abs() * 0.8 + 0.2;
        let alpha = (left * 4.).min(1.) * (age * 12.).min(1.);
        let at = |x: f32, y: f32| center + (right * x * wide + up * y) * radius;
        ink.polygon(
            &[at(-17., -22.), at(17., -22.), at(17., 22.), at(-17., 22.)],
            fade(p.paper, alpha),
        );
        for j in 0..4 {
            let y = -13. + j as f32 * 8.;
            ink.line(
                &[at(-11., y), at(9., y)],
                2.3,
                fade(if j == 0 { p.accent } else { p.ink }, alpha),
            );
        }
    }
}
