//! 操作の記号5つ。曲がる、アクセル、ブレーキ、ドリフト、ニトロ。
use super::Palette;
use crate::ink::{Color, Ink};
use glam::{Vec2, vec2};
use std::f32::consts::{FRAC_PI_4, PI, TAU};

#[derive(Clone, Copy)]
pub enum Icon {
    Steer,
    Accel,
    Brake,
    Drift,
    Nitro,
}

/// 線の太さと、記号の半径。
const LINE: f32 = 5.;
const RADIUS: f32 = 25.;

pub fn draw(ink: &mut Ink, icon: Icon, center: Vec2, colors: &Palette) {
    // 縁を先に、太く描く。
    let passes = [(4., colors.ink, colors.ink), (0., colors.paper, colors.hot)];
    for (grow, main, second) in passes {
        let width = LINE + grow * 2.;
        match icon {
            Icon::Steer => steer(ink, center, width, main),
            Icon::Accel => accel(ink, center, width, main, second),
            Icon::Brake => brake(ink, center, width, grow, main, second),
            Icon::Drift => drift(ink, center, width, grow, main, second),
            Icon::Nitro => nitro(ink, center, width, main, second),
        }
    }
}

/// ハンドル。
fn steer(ink: &mut Ink, c: Vec2, width: f32, color: Color) {
    ink.arc(c, RADIUS, (0., TAU), width, color);
    for angle in [0., PI * 0.5, PI] {
        let way = Vec2::from_angle(angle);
        ink.line(&[c + way * 4., c + way * RADIUS], width, color);
    }
    ink.disc(c, 5. + width * 0.5, color);
}

/// 上へ重なる山形。
fn accel(ink: &mut Ink, c: Vec2, width: f32, main: Color, second: Color) {
    for (y, color) in [(20., main), (4., main), (-12., second)] {
        let p = c + vec2(0., y);
        let line = [p + vec2(-20., 4.), p + vec2(0., -12.), p + vec2(20., 4.)];
        ink.line(&line, width + 1., color);
    }
}

/// ブレーキの警告灯と同じ、円と左右の弧。
fn brake(ink: &mut Ink, c: Vec2, width: f32, grow: f32, main: Color, second: Color) {
    if grow > 0. {
        ink.disc(c, 17., main);
    }
    ink.arc(c, 17., (0., TAU), width, main);
    for middle in [0., PI] {
        let sweep = (middle - FRAC_PI_4, middle + FRAC_PI_4);
        ink.arc(c, 27., sweep, width, main);
    }
    ink.line(&[c + vec2(0., -9.), c + vec2(0., 3.)], width, second);
    ink.line(&[c + vec2(0., 6.), c + vec2(0., 10.)], width, second);
}

/// 斜めを向いた車と、曲がったタイヤの跡。
fn drift(ink: &mut Ink, c: Vec2, width: f32, grow: f32, main: Color, second: Color) {
    for side in [-8., 8.] {
        let line: Vec<_> = (0..=10)
            .map(|i| {
                let t = i as f32 / 10.;
                c + vec2(-26. + 30. * t + side * 0.5, 26. - 24. * t * t + side * t)
            })
            .collect();
        ink.line(&line, width - 0.5, main);
    }
    let way = Vec2::from_angle(-0.95);
    let (nose, wide) = (way * (17. + grow), way.perp() * (9.5 + grow));
    let p = c + vec2(11., -11.);
    ink.polygon(
        &[
            p + nose + wide,
            p + nose - wide,
            p - nose - wide,
            p - nose + wide,
        ],
        second,
    );
}

/// 炎。
fn nitro(ink: &mut Ink, c: Vec2, width: f32, main: Color, second: Color) {
    let drop = |center: Vec2, size: f32| -> Vec<Vec2> {
        (0..=24)
            .map(|i| {
                let angle = i as f32 / 24. * TAU;
                // 上がとがった、しずくの形。
                let thin = (angle * 0.5).sin();
                center + vec2(angle.sin() * thin * size * 0.86, -angle.cos() * size)
            })
            .collect()
    };
    ink.line(&drop(c - vec2(0., 2.), 27.), width, main);
    ink.line(&drop(c + vec2(0., 10.), 10.), width, second);
}
