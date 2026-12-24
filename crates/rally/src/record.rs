//! 走った直後も保存を読んだ後も、同じ整数の点から過去車を作る。
use crate::assist::Assist;
use crate::car::Car;
use crate::lap::Passage;
use crate::mishap::{Cause, Mishap};
use crate::sweep::reach;
use crate::track::{Era, Track};
use crate::tuning::Tuning;
use crate::wire::{CLEAN, MAX_POINTS, MISSED_GATE, Point, REFERENCE, Run, Wreck};
use std::f64::consts::TAU;

const SCALE: f64 = 8192.;
const SCRAPE: u8 = 1;
const DRIFT: u8 = 2;
const NITRO: u8 = 4;
const BLACK: u8 = 8;

fn side(track: &Track, era: Era, car: &Car) -> i16 {
    (car.n / track.road(era, car.s).half_width * SCALE).round() as i16
}

fn point(track: &Track, era: Era, car: &Car, tick: u32, drift: bool, nitro: bool) -> Point {
    Point {
        dist: (car.dist * 1000.).round() as i32,
        tick,
        side: side(track, era, car),
        yaw: (((car.psi + car.slip) / TAU).fract() * 256.).round() as i16 as i8,
        flags: (u8::from(car.touching) * SCRAPE)
            | (u8::from(drift) * DRIFT)
            | (u8::from(nitro) * NITRO)
            | (u8::from(car.blackout > 0) * BLACK),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recorder {
    run: Run,
    still: Option<Point>,
    farthest: i32,
}

impl Recorder {
    pub fn new(track: &Track, era: Era, assist: Assist, car: &Car) -> Self {
        let start = point(track, era, car, 0, false, false);
        let mut points = Vec::with_capacity(1200);
        points.push(start);
        Self {
            run: Run {
                length: (track.length() * 1000.).round() as u32,
                time: 0,
                miss: None,
                era,
                car: 2,
                paint: 0,
                shade: 0,
                shade_color: 0,
                assist,
                marks: CLEAN,
                wrecks: Vec::new(),
                points,
            },
            still: None,
            farthest: start.dist,
        }
    }

    /// 事故の印は20 Hzの記録と別に、戻される直前の位置で付ける。
    pub fn mishap(&mut self, track: &Track, event: &Mishap) {
        let car = &event.before;
        let dist = (car.s * 1000.).round() as u32;
        self.run.marks &= !CLEAN;
        self.run.miss.get_or_insert(dist);
        if event.cause == Cause::Crash && self.run.wrecks.len() < 8 {
            self.run.wrecks.push(Wreck {
                dist,
                side: side(track, self.run.era, car),
            });
        }
    }

    /// 毎回、動いた後で呼ぶ。最後の回は代わりに finish を使う。
    pub fn sample(&mut self, track: &Track, car: &Car, tick: u32, drift: bool, nitro: bool) {
        if tick != 0 && tick.is_multiple_of(3) {
            self.push(point(track, self.run.era, car, tick, drift, nitro), false);
        }
    }

    fn push(&mut self, p: Point, gate: bool) {
        let points = &mut self.run.points;
        let last = *points.last().expect("周の最初の点");
        if p.tick <= last.tick {
            return;
        }
        // 上限を超えた後は、同じレースで過去車に使う点だけ増やす。
        if points.len() > MAX_POINTS && p.dist <= self.farthest && !gate {
            return;
        }
        self.farthest = self.farthest.max(p.dist);
        if !gate
            && (Point {
                tick: p.tick,
                ..last
            }) == p
        {
            self.still = Some(p);
            return;
        }
        if let Some(end) = self.still.take() {
            points.push(end);
        }
        points.push(p);
    }

    pub fn finish(mut self, end: Point, gate: &Passage, reference: bool) -> Run {
        self.push(end, true);
        self.run.time = gate.millis();
        // 9周以上走る測定は配列の順で周を識別し、走行ファイルには保存しない。
        self.run.marks |= ((gate.lap - 1) as u8 & 7) << 3;
        if !gate.success {
            self.run.marks |= MISSED_GATE;
        }
        if reference {
            self.run.marks |= REFERENCE;
        }
        self.run
    }

    /// ゲートを通った回だけは3の倍数でなくても捨てない。
    pub fn endpoint(&self, track: &Track, car: &Car, tick: u32, drift: bool, nitro: bool) -> Point {
        let mut p = point(track, self.run.era, car, tick, drift, nitro);
        p.dist = self.run.length as i32;
        p
    }
}

impl Run {
    pub fn lap(&self) -> u16 {
        1 + u16::from((self.marks >> 3) & 7)
    }
    pub fn clean(&self) -> bool {
        self.marks & CLEAN != 0
    }
    pub fn storable(&self) -> bool {
        self.points.len() <= MAX_POINTS
    }
    pub fn miss_at(&self) -> Option<f64> {
        self.miss.map(|v| f64::from(v) / 1000.)
    }

    /// 時計どおりに再生するゴースト専用。過去車には Line を使う。
    pub fn at_tick(&self, tick: f64) -> Option<Pose> {
        let i = self.points.partition_point(|p| f64::from(p.tick) < tick);
        let a = self.points.get(i.saturating_sub(1))?;
        let b = self.points.get(i).unwrap_or(a);
        let part = if a.tick == b.tick {
            0.
        } else {
            ((tick - f64::from(a.tick)) / f64::from(b.tick - a.tick)).clamp(0., 1.)
        };
        Some(Pose {
            dist: interpolate(a.dist, b.dist, part) / 1000.,
            side: interpolate(a.side, b.side, part) / SCALE,
            yaw: (f64::from(a.yaw) + f64::from(b.yaw.wrapping_sub(a.yaw)) * part) * (TAU / 256.),
            flags: if part == 1. { b.flags } else { a.flags },
        })
    }
}

fn interpolate<T: Into<f64>>(a: T, b: T, part: f64) -> f64 {
    let a = a.into();
    a + (b.into() - a) * part
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub dist: f64,
    pub side: f64,
    pub yaw: f64,
    pub flags: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line(Vec<(i32, i16)>);

impl Line {
    pub fn from_run(run: &Run) -> Self {
        let mut line = Vec::with_capacity(run.points.len());
        let mut previous = 0;
        for p in &run.points {
            if line.last().is_some_and(|&(d, _)| p.dist <= d) {
                continue;
            }
            if p.flags & SCRAPE == 0 {
                previous = p.side;
            }
            line.push((p.dist, previous));
        }
        Self(line)
    }

    /// 記録した時代の道幅に対する比率。範囲の外は端を使う。
    pub fn ratio(&self, s: f64) -> f64 {
        let d = s * 1000.;
        let i = self.0.partition_point(|&(x, _)| f64::from(x) < d);
        let Some(&(x, a)) = self.0.get(i.saturating_sub(1)) else {
            return 0.;
        };
        if i == 0 || i == self.0.len() {
            return f64::from(a) / SCALE;
        }
        let (y, b) = self.0[i];
        interpolate(a, b, (d - f64::from(x)) / (f64::from(y) - f64::from(x))) / SCALE
    }

    /// 今の時代の幅に直し、車が入れる所に収める。
    pub fn at(&self, t: &Tuning, track: &Track, era: Era, s: f64) -> f64 {
        let road = track.road(era, s);
        (self.ratio(s) * road.half_width).clamp(-reach(t, &road, -1.), reach(t, &road, 1.))
    }
}
