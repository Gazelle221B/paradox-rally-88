//! 線と面を、縁をなめらかにした色つきの三角形へ直す。全部を1つの並びにためて、1回で描く。
//! 置き場所は、16:9 で 1600×900 になる仮の画面で決める。左上が原点で、下が +Y。
use bytemuck::{Pod, Zeroable};
use glam::{Vec2, vec2};
use std::f32::consts::TAU;

pub type Color = [u8; 4];

/// 透け具合を掛ける。
pub fn fade(mut color: Color, alpha: f32) -> Color {
    color[3] = (color[3] as f32 * alpha.clamp(0., 1.)).round() as u8;
    color
}

/// 頂点。並びは `shaders/hud.wgsl` の入力と同じ。
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Point {
    /// GPU の画面の座標(-1〜1、上が +)。
    pub pos: [f32; 2],
    pub rgba: Color,
}

/// 仮の画面の高さと、横に必ず入れる幅。縦長に近い画面では、幅のほうに合わせて縮める。
const HEIGHT: f32 = 900.;
const LEAST_WIDTH: f32 = 1312.;
/// とがった角で、縁が伸びすぎないようにする下限。
const LEAST_MITER: f32 = 0.3;

/// 帯の1段。`side` は、中心から縁への向きで、線に直角な向きの長さが 1。
struct Row {
    at: Vec2,
    side: Vec2,
    alpha: f32,
}

#[derive(Default)]
pub struct Ink {
    points: Vec<Point>,
    rows: Vec<Row>,
    size: Vec2,
    /// 画面の1ピクセルの長さ。
    pixel: f32,
    /// このあと描く物の全部に掛ける、透け具合。
    pub alpha: f32,
}
impl Ink {
    pub fn begin(&mut self, (w, h): (u32, u32)) {
        let size = vec2(w.max(1) as f32, h.max(1) as f32);
        let scale = (size.y / HEIGHT).min(size.x / LEAST_WIDTH);
        self.points.clear();
        self.size = size / scale;
        self.pixel = 1. / scale;
        self.alpha = 1.;
    }
    pub fn size(&self) -> Vec2 {
        self.size
    }
    pub fn pixel(&self) -> f32 {
        self.pixel
    }
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    fn point(&self, p: Vec2, color: Color, alpha: f32) -> Point {
        Point {
            pos: (p / self.size * vec2(2., -2.) + vec2(-1., 1.)).to_array(),
            rgba: fade(color, alpha * self.alpha),
        }
    }
    fn quad(&mut self, [a, b, c, d]: [Point; 4]) {
        self.points.extend_from_slice(&[a, b, c, c, d, a]);
    }
    /// 角ごとに色を持つ三角形。縁は、なめらかにしない。
    pub fn triangle(&mut self, corners: [(Vec2, Color); 3]) {
        let corners = corners.map(|(p, color)| self.point(p, color, 1.));
        self.points.extend_from_slice(&corners);
    }
    /// 画面の幅いっぱいの面。上の端から下の端へ、色が変わる。
    pub fn wash(&mut self, (top, from): (f32, Color), (bottom, to): (f32, Color)) {
        let right = self.size.x;
        self.quad([
            self.point(vec2(0., top), from, 1.),
            self.point(vec2(right, top), from, 1.),
            self.point(vec2(right, bottom), to, 1.),
            self.point(vec2(0., bottom), to, 1.),
        ]);
    }
    /// へこみの無い多角形。
    pub fn polygon(&mut self, corners: &[Vec2], color: Color) {
        let n = corners.len();
        if n < 3 || color[3] == 0 {
            return;
        }
        let area: f32 = (0..n)
            .map(|i| corners[i].perp_dot(corners[(i + 1) % n]))
            .sum();
        let feather = 0.5 * self.pixel * -area.signum();
        let edges = |i: usize| {
            let (before, at, after) = (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
            let out = miter(at - before, after - at) * feather;
            (at - out, at + out)
        };
        let first = edges(0).0;
        for i in 0..n {
            let ((a, outer_a), (b, outer_b)) = (edges(i), edges((i + 1) % n));
            if i > 0 && i + 1 < n {
                let face = [first, a, b].map(|p| self.point(p, color, 1.));
                self.points.extend_from_slice(&face);
            }
            self.quad([
                self.point(a, color, 1.),
                self.point(b, color, 1.),
                self.point(outer_b, color, 0.),
                self.point(outer_a, color, 0.),
            ]);
        }
    }
    pub fn disc(&mut self, center: Vec2, radius: f32, color: Color) {
        let n = self.steps(radius, TAU);
        let corners: Vec<_> = (0..n)
            .map(|i| center + Vec2::from_angle(i as f32 / n as f32 * TAU) * radius)
            .collect();
        self.polygon(&corners, color);
    }
    /// 円の線。角度は、右が 0 で、時計回り。
    pub fn arc(
        &mut self,
        center: Vec2,
        radius: f32,
        (from, to): (f32, f32),
        width: f32,
        color: Color,
    ) {
        let n = self.steps(radius, to - from);
        let line: Vec<_> = (0..=n)
            .map(|i| {
                let angle = from + (to - from) * i as f32 / n as f32;
                center + Vec2::from_angle(angle) * radius
            })
            .collect();
        self.line(&line, width, color);
    }
    fn steps(&self, radius: f32, angle: f32) -> usize {
        ((radius / self.pixel).max(1.).sqrt() * angle.abs() * 0.9)
            .ceil()
            .clamp(4., 96.) as usize
    }
    /// 折れ線。最初と最後が同じ点なら、閉じた線になる。
    pub fn line(&mut self, line: &[Vec2], width: f32, color: Color) {
        self.stroke(line, [None; 2], width * 0.5, color, |p| p);
    }
    /// 折れ線の一般の形。`cuts` は両端の切り口の向きで、`None` なら線に直角。
    /// `place` は、できた帯を画面へ置く(字を傾けるのに使う)。
    pub fn stroke(
        &mut self,
        line: &[Vec2],
        cuts: [Option<Vec2>; 2],
        half: f32,
        color: Color,
        place: impl Fn(Vec2) -> Vec2,
    ) {
        let n = line.len();
        if n < 2 || color[3] == 0 {
            return;
        }
        let closed = n > 3 && line[0] == line[n - 1];
        let feather = 0.5 * self.pixel;
        let mut rows = std::mem::take(&mut self.rows);
        rows.clear();
        for (i, &at) in line.iter().enumerate() {
            let before = match i {
                0 if closed => at - line[n - 2],
                0 => line[1] - at,
                _ => at - line[i - 1],
            };
            let after = match i {
                _ if i + 1 < n => line[i + 1] - at,
                _ if closed => line[1] - at,
                _ => before,
            };
            if closed || (i > 0 && i + 1 < n) {
                let side = miter(before, after);
                rows.push(Row {
                    at,
                    side,
                    alpha: 1.,
                });
                continue;
            }
            let along = before.normalize_or_zero();
            let cut = cuts[usize::from(i > 0)].unwrap_or(along.perp());
            let across = cut.dot(along.perp());
            let side = cut / least(across);
            let step = along * feather / across.abs().max(LEAST_MITER);
            let mut push = |at, alpha| rows.push(Row { at, side, alpha });
            if i == 0 {
                push(at - step, 0.);
                push(at + step, 1.);
            } else {
                push(at - step, 1.);
                push(at + step, 0.);
            }
        }
        // 1ピクセルより細い線は、細くする代わりに薄くする。
        let core = (half - feather).max(0.);
        let strength = (2. * half / (half + feather)).min(1.);
        let columns = [
            (-half - feather, 0.),
            (-core, strength),
            (core, strength),
            (half + feather, 0.),
        ];
        for pair in rows.windows(2) {
            let at = |row: &Row, (offset, alpha): (f32, f32)| {
                self.point(place(row.at + row.side * offset), color, row.alpha * alpha)
            };
            let [a, b] = [&pair[0], &pair[1]].map(|row| columns.map(|column| at(row, column)));
            for i in 0..3 {
                self.quad([a[i], a[i + 1], b[i + 1], b[i]]);
            }
        }
        self.rows = rows;
    }
}

fn least(x: f32) -> f32 {
    x.abs().max(LEAST_MITER).copysign(x)
}
/// 2つの線がつながる角で、縁までの向き。線に直角な向きの長さが 1。
fn miter(before: Vec2, after: Vec2) -> Vec2 {
    let (a, b) = (
        before.normalize_or_zero().perp(),
        after.normalize_or_zero().perp(),
    );
    (a + b) / (1. + a.dot(b)).max(LEAST_MITER)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = [255, 0, 0, 255];

    #[test]
    fn 仮の画面は_どの縦横比でも縦900と横1312を下回らない() {
        let mut ink = Ink::default();
        ink.begin((1600, 900));
        assert_eq!(ink.size(), vec2(1600., 900.));
        for size in [(800, 600), (2560, 1080), (3440, 1440), (600, 1000), (0, 0)] {
            ink.begin(size);
            assert!(ink.size().x > LEAST_WIDTH - 0.1, "{size:?}");
            assert!(ink.size().y > HEIGHT - 0.1, "{size:?}");
        }
    }

    #[test]
    fn 縁のぼけは_形の外へ半ピクセルだけ出る() {
        let mut ink = Ink::default();
        ink.begin((1600, 900));
        // 回る向きを変えても、同じ。
        for flip in [false, true] {
            let mut corners = [
                vec2(100., 100.),
                vec2(300., 100.),
                vec2(300., 200.),
                vec2(100., 200.),
            ];
            if flip {
                corners.reverse();
            }
            ink.begin((1600, 900));
            ink.polygon(&corners, RED);
            for p in ink.points() {
                let x = (p.pos[0] + 1.) * 800.;
                let edge = (x - 100.).abs().min((x - 300.).abs());
                assert!((edge - 0.5).abs() < 1e-2);
                let outside = !(100. ..=300.).contains(&x);
                assert_eq!(p.rgba[3], if outside { 0 } else { 255 });
            }
        }
    }

    #[test]
    fn つぶれた形でも_数でない値を出さない() {
        let mut ink = Ink::default();
        ink.begin((800, 600));
        ink.line(&[Vec2::ZERO; 3], 4., RED);
        ink.line(&[Vec2::ZERO, Vec2::X, Vec2::ZERO], 4., RED);
        ink.polygon(&[Vec2::ONE; 4], RED);
        ink.disc(Vec2::ONE, 0., RED);
        ink.arc(Vec2::ONE, 0., (0., 0.), 0., RED);
        assert!(!ink.points().is_empty());
        for p in ink.points() {
            assert!(p.pos.iter().all(|v| v.is_finite()));
        }
    }
}
