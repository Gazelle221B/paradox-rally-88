//! 自車の状態と、1回ぶんの進め方。
//!
//! 前後の式は `docs/features/driving/design.md` の「走行モデルの式」、
//! 位置の進め方は `docs/tech/simulation.md` の「進め方」が正。
//!
//! 1回は、次の順に呼ぶ。壁との当たりは、2 と 3 のあいだで [`Move`] をなぞって調べる。
//!
//! 1. [`Car::next_speed`] — ペダルから、次の速さ
//! 2. [`Car::plan`] — その速さと、車が描く線の曲率から、1回ぶんの移動
//! 3. [`Car::apply`] — 移動を車に入れる

use crate::track::{Road, Track};
use crate::tuning::Tuning;
use libm::{cos, sin, tan};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Car {
    /// 中心線に沿った位置。0 以上、1周の長さ未満。
    pub s: f64,
    /// 中心線からの左右のずれ。左が正。
    pub n: f64,
    /// 進む向きと、コースの接線の角度。左が正。
    pub psi: f64,
    /// 0 以上。
    pub v: f64,
    /// この周に進んだ距離。巻き直さない。逆走すると減り、負にもなる。
    pub dist: f64,
    /// `dist` の最大。減らない。
    pub progress: f64,
    /// `progress` を最後に伸ばした回の速さ。
    pub progress_v: f64,
    /// ニトロが効いている、残りの回数。
    pub nitro_left: u16,
    /// ゲージ(本)。
    pub gauge: f64,
}

/// アクセルとブレーキ。どちらも 0〜1。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pedals {
    throttle: f64,
    brake: f64,
}

impl Pedals {
    pub const FULL_THROTTLE: Self = Self::of(1.0, 0.0);
    pub const FULL_BRAKE: Self = Self::of(0.0, 1.0);
    pub const RELEASED: Self = Self::of(0.0, 0.0);

    /// 範囲の外は端に、数でない値は 0 にする。
    pub fn new(throttle: f64, brake: f64) -> Self {
        let bounded = |x: f64| if x.is_nan() { 0.0 } else { x.clamp(0.0, 1.0) };
        Self::of(bounded(throttle), bounded(brake))
    }

    pub fn throttle(self) -> f64 {
        self.throttle
    }

    pub fn brake(self) -> f64 {
        self.brake
    }

    const fn of(throttle: f64, brake: f64) -> Self {
        Self { throttle, brake }
    }
}

/// 最高速と加速に掛ける倍率。重なるときは、足さずに掛ける。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boost {
    pub speed: f64,
    pub acceleration: f64,
}

impl Boost {
    pub const NONE: Self = Self {
        speed: 1.0,
        acceleration: 1.0,
    };

    pub fn and(self, other: Self) -> Self {
        Self {
            speed: self.speed * other.speed,
            acceleration: self.acceleration * other.acceleration,
        }
    }
}

/// 1回ぶんの移動。`(s, n)` の平面の上の、1本のまっすぐな線。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    /// 動いたあとの速さ。
    pub v: f64,
    pub ds: f64,
    pub dn: f64,
    pub dpsi: f64,
}

/// 進む向きの加速度の内訳(m/s²)。
struct Forces {
    /// アクセル全開。最高速を超えていれば負。
    engine: f64,
    /// ペダルを離したときの減速。
    resist: f64,
    /// ブレーキ全力の減速。
    brake: f64,
    /// 勾配で失う分。
    slope: f64,
}

impl Car {
    /// 道の中央の `dist` に、前を向けて置く。`progress` もそこから数える。
    pub fn at(track: &Track, dist: f64, v: f64, gauge: f64) -> Self {
        Self {
            s: track.wrap(dist),
            n: 0.0,
            psi: 0.0,
            v,
            dist,
            progress: dist,
            progress_v: v,
            nitro_left: 0,
            gauge,
        }
    }

    /// レースの始まり。1周目も、トンネルから出てくる。
    pub fn start(track: &Track, tuning: &Tuning) -> Self {
        Self::at(track, 0.0, tuning.exit_speed, tuning.gauge_start)
    }

    /// 1回あとの速さ。`road` は、いまの `s` の道。
    pub fn next_speed(&self, tuning: &Tuning, road: &Road, pedals: Pedals, boost: Boost) -> f64 {
        let forces = self.forces(tuning, road, boost);
        let Pedals { throttle, brake } = pedals;
        // 踏みかけは、離したときと踏み切ったときのあいだを、比で分ける。
        let drive = forces.engine * throttle - forces.resist * (1.0 - throttle);
        let force = drive * (1.0 - brake) - forces.brake * brake;
        (self.v + (force - forces.slope) / tuning.hz).max(0.0)
    }

    /// 1回あとの速さを `target` にする踏み方。届かなければ、いちばん近づく踏み方。
    pub fn pedals_for(&self, tuning: &Tuning, road: &Road, boost: Boost, target: f64) -> Pedals {
        let forces = self.forces(tuning, road, boost);
        let wanted = (target - self.v) * tuning.hz + forces.slope;
        if wanted >= forces.engine {
            Pedals::FULL_THROTTLE
        } else if wanted >= -forces.resist {
            let range = forces.engine + forces.resist;
            Pedals::new((wanted + forces.resist) / range, 0.0)
        } else if forces.brake > forces.resist {
            let range = forces.brake - forces.resist;
            Pedals::new(0.0, (-forces.resist - wanted) / range)
        } else {
            Pedals::RELEASED
        }
    }

    /// 速さが `v` になる1回ぶんの移動。`curvature` は、車が描く線の曲率(1/m。左が正)。
    pub fn plan(&self, tuning: &Tuning, road: &Road, v: f64, curvature: f64) -> Move {
        let path = (self.v + v) / 2.0 / tuning.hz;
        let ds = path * cos(self.psi) / (1.0 - self.n * road.curvature);
        Move {
            v,
            ds,
            dn: path * sin(self.psi),
            dpsi: curvature * path - road.curvature * ds,
        }
    }

    pub fn apply(&mut self, track: &Track, step: &Move) {
        self.v = step.v;
        self.n += step.dn;
        self.psi += step.dpsi;
        self.dist += step.ds;
        self.s = track.wrap(self.dist);
        if self.dist > self.progress {
            self.progress = self.dist;
            self.progress_v = self.v;
        }
    }

    fn forces(&self, tuning: &Tuning, road: &Road, boost: Boost) -> Forces {
        let ratio = self.v / (tuning.top_speed * boost.speed);
        let over = (tuning.overspeed_drag * (ratio - 1.0)).max(0.0);
        let engine = if ratio < 1.0 {
            let grip = road.grip.longitudinal * tuning.gravity * tuning.traction;
            (tuning.acceleration * (1.0 - ratio * ratio)).min(grip) * boost.acceleration
        } else {
            -over
        };
        Forces {
            engine,
            // 最高速を超えているときに、離したほうが速い、とならないように。
            resist: tuning.coast.max(over),
            brake: brake_force(tuning, road),
            // 逆走では、登りが下りになる。
            slope: tuning.gravity * road.grade * cos(self.psi),
        }
    }
}

/// ブレーキ全力の減速(m/s²)。勾配の分は入っていない。
pub fn brake_force(tuning: &Tuning, road: &Road) -> f64 {
    road.grip.longitudinal * tuning.gravity + tuning.brake_bonus
}

/// 曲がる力の上限(m/s²)。`turn` は曲がる向きで、左が正。
/// バンクの分は、内側(低い側)へ曲がるときだけ足す。
pub fn corner_force(tuning: &Tuning, road: &Road, turn: f64) -> f64 {
    let bank = if road.bank * turn > 0.0 {
        tan(road.bank.abs())
    } else {
        0.0
    };
    tuning.gravity * (road.grip.lateral * tuning.cornering + bank)
}
