//! 周のタイム、ゲート、88 の判定、次の周への引き継ぎ。
//! 決まりの正は `docs/features/warp/design.md` の「規則」。

use crate::car::Car;
use crate::track::Track;
use crate::tuning::{MPH, Tuning};

/// レースの時計。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Laps {
    /// いまの周。1 から。
    number: u16,
    /// この周に過ぎた回数。
    ticks: u32,
    total_millis: u32,
    finished: bool,
}

/// ゲートを通った結果。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Passage {
    /// 終わった周。1 から。
    pub lap: u16,
    /// 周のタイム(秒)。補間したままの値で、未達の罰は入っていない。
    pub seconds: f64,
    /// ゲートの面での速さ(m/s)。
    pub speed: f64,
    /// 【判定】に届いたか。
    pub success: bool,
    /// 最後の周か。
    pub last: bool,
    /// ここまでの合計タイム(千分の1秒)。未達の罰が入っている。
    pub total_millis: u32,
}

impl Default for Laps {
    fn default() -> Self {
        Self {
            number: 1,
            ticks: 0,
            total_millis: 0,
            finished: false,
        }
    }
}

impl Laps {
    pub fn number(&self) -> u16 {
        self.number
    }

    /// この周に過ぎた回数。
    pub fn ticks(&self) -> u32 {
        self.ticks
    }

    /// 終わった周の合計(千分の1秒)。
    pub fn total_millis(&self) -> u32 {
        self.total_millis
    }

    pub fn finished(&self) -> bool {
        self.finished
    }

    /// 時計を1回進め、ゲートを通ったかを見る。時計が動いている回(暗転も)に、1度だけ呼ぶ。
    /// `before` と `after` は、この回に動く前と後の自車。
    pub fn tick(
        &mut self,
        tuning: &Tuning,
        track: &Track,
        before: &Car,
        after: &Car,
    ) -> Option<Passage> {
        if self.finished {
            return None;
        }
        let Some(part) = crossing(track.length(), before.dist, after.dist) else {
            self.ticks += 1;
            return None;
        };
        let seconds = (f64::from(self.ticks) + part) / tuning.hz;
        let speed = between(before.v, after.v, part);
        let success = speed >= tuning.warp_speed;
        let last = self.number >= tuning.laps;
        self.total_millis += millis(seconds);
        if !success {
            self.total_millis += millis(tuning.miss_penalty);
        }
        let passage = Passage {
            lap: self.number,
            seconds,
            speed,
            success,
            last,
            total_millis: self.total_millis,
        };
        if last {
            self.finished = true;
        } else {
            self.number += 1;
        }
        self.ticks = 0;
        Some(passage)
    }
}

impl Passage {
    /// 周のタイム(千分の1秒)。
    pub fn millis(&self) -> u32 {
        millis(self.seconds)
    }

    /// 通ったあとの自車。ゲートより先へ動いた分と、効いていたニトロは捨てる。
    /// 次の周があれば、その始まりに、中央で、前を向けて置く。無ければ、ゲートの上に残す。
    pub fn carry(&self, tuning: &Tuning, track: &Track, car: &Car) -> Car {
        let gauge = if self.success { car.gauge } else { 0.0 };
        if self.last {
            return Car {
                n: car.n,
                psi: car.psi,
                slip: car.slip,
                steer: car.steer,
                ..Car::at(track, track.length(), self.speed, gauge)
            };
        }
        let exit = if self.success {
            tuning.exit_speed
        } else {
            tuning.miss_exit_speed
        };
        Car::at(track, 0.0, exit, gauge)
    }
}

/// 画面に出す速度。小数は切り捨てる。
/// 境目は、割り算の丸めに任せず、判定と同じ「整数 × 1 mph」との比べで決める。
pub fn shown_mph(speed: f64) -> u32 {
    let near = (speed / MPH).round();
    let shown = if speed >= near * MPH {
        near
    } else {
        near - 1.0
    };
    shown as u32
}

/// `length` を下から上へまたいだとき、1回の移動のうち、またぐまでの割合(0 より大きく 1 以下)。
pub(crate) fn crossing(length: f64, before: f64, after: f64) -> Option<f64> {
    (before < length && after >= length).then(|| (length - before) / (after - before))
}

/// `part` が 0 と 1 のとき、また `a` と `b` が同じとき、丸めずにその値になる。
fn between(a: f64, b: f64, part: f64) -> f64 {
    if part < 0.5 {
        a + (b - a) * part
    } else {
        b - (b - a) * (1.0 - part)
    }
}

fn millis(seconds: f64) -> u32 {
    (seconds * 1000.0).round() as u32
}
