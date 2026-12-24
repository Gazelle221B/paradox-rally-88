//! 自車の状態と、1回ぶんの進め方。
//!
//! 前後の式は `docs/features/driving/design.md` の「走行モデルの式」、
//! 位置の進め方は `docs/tech/simulation.md` の「進め方」が正。
//!
//! ゲームは [`Car::advance`] を1回に1度呼ぶ。中では、舵とドリフトを動かしてから、次の順に進める。
//! 壁と縁との当たりは、2 と 3 のあいだで、`sweep` が [`Move`] をなぞって調べる。
//!
//! 1. [`Car::next_speed`] — ペダルから、次の速さ
//! 2. [`Car::plan`] — その速さと、車が描く線の曲率から、1回ぶんの移動
//! 3. [`Car::apply`] — 移動を車に入れる

use crate::Controls;
use crate::mishap::Cause;
use crate::sweep;
use crate::track::{Drift, Edge, Era, Road, Track};
use crate::tuning::{MPH, Tuning};
use libm::{atan, cos, sin, tan};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Car {
    /// 中心線に沿った位置。0 以上、1周の長さ未満。
    pub s: f64,
    /// 中心線からの左右のずれ。左が正。
    pub n: f64,
    /// 進む向きと、コースの接線の角度。左が正。1回転しても巻き直さない。
    pub psi: f64,
    /// 0 以上。
    pub v: f64,
    /// 車体の向きと、進む向きの差。左が正。車体の向きは `psi + slip`。
    pub slip: f64,
    /// 舵。−1〜1 で、左が正。
    pub steer: f64,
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
    /// この回、壁に触れていたか。
    pub touching: bool,
    /// 暗転の残り回数。0 なら走っている。
    pub blackout: u16,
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
        Self::of(bounded(throttle, 0.0, 1.0), bounded(brake, 0.0, 1.0))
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
    /// アクセル全開で、車体の向きに推す力。最高速を超えていれば 0。
    thrust: f64,
    /// アクセル全開で、進む向きに効く分。最高速を超えていれば負。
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
            slip: 0.0,
            steer: 0.0,
            dist,
            progress: dist,
            progress_v: v,
            nitro_left: 0,
            gauge,
            touching: false,
            blackout: 0,
        }
    }

    /// レースの始まり。1周目も、トンネルから出てくる。
    pub fn start(track: &Track, tuning: &Tuning) -> Self {
        Self::at(track, 0.0, tuning.exit_speed, tuning.gauge_start)
    }

    /// 入力のとおりに1回進める。`controls` は、範囲に収めた物。
    /// クラッシュか落下なら、車を当たった所に残して、原因を返す。
    pub fn advance(
        &mut self,
        tuning: &Tuning,
        track: &Track,
        era: Era,
        controls: &Controls,
        boost: Boost,
    ) -> Option<Cause> {
        let step = self.steer_for(tuning, track, era, controls, boost);
        sweep::travel(self, tuning, track, era, &step)
    }

    /// 舵とドリフトを動かし、縁が無ければ、この回に動く分を返す。
    pub(crate) fn steer_for(
        &mut self,
        tuning: &Tuning,
        track: &Track,
        era: Era,
        controls: &Controls,
        boost: Boost,
    ) -> Move {
        self.turn_wheel(tuning, controls);
        self.slide(tuning, controls.drift);
        let road = track.road(era, self.s);
        let pedals = Pedals::new(controls.throttle, controls.brake);
        let v = self.next_speed(tuning, &road, pedals, boost);
        let curvature = self.curvature(tuning, &road, pedals, boost, v);
        self.plan(tuning, &road, v, curvature)
    }

    /// 道の縁を越えて、路外(古代)にいるか。車の中心で見る。
    pub fn off_road(&self, road: &Road) -> bool {
        road.edge(self.n) == Edge::Verge && self.n.abs() > road.half_width
    }

    /// 1回あとの速さ。`road` は、いまの `s` の道。
    pub fn next_speed(&self, tuning: &Tuning, road: &Road, pedals: Pedals, boost: Boost) -> f64 {
        let forces = self.forces(tuning, road, boost);
        let Pedals { throttle, brake } = pedals;
        // 踏みかけは、離したときと踏み切ったときのあいだを、比で分ける。
        let drive = forces.engine * throttle - forces.resist * (1.0 - throttle);
        let force = drive * (1.0 - brake) - forces.brake * brake;
        let v = (self.v + (force - forces.slope) / tuning.hz).max(0.0);
        if self.off_road(road) && self.v <= tuning.verge_speed {
            // 下り坂でも、【路外の最高速】を超えない。
            v.min(tuning.verge_speed)
        } else {
            v
        }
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

    /// 1回の移動のあいだの、平均の速さ。
    pub(crate) fn pace(&self, step: &Move) -> f64 {
        (self.v + step.v) / 2.0
    }

    /// 動いたあとで、速さだけを落とす。この回に進んだ距離の最大を伸ばしていれば、その速さも直す。
    pub(crate) fn slow_to(&mut self, v: f64) {
        self.v = v;
        if self.dist == self.progress {
            self.progress_v = v;
        }
    }

    /// 舵を動かす。キーは時間をかけて、スティックは倒した所へすぐに動く。
    fn turn_wheel(&mut self, tuning: &Tuning, controls: &Controls) {
        self.steer = if controls.analog {
            controls.steer
        } else {
            let step = 1.0 / (tuning.steer_time * tuning.hz);
            approach(self.steer, controls.steer, step)
        };
    }

    /// ドリフトの角度を動かす。舵を切った側へ車体が向き、後ろが外へ流れる。
    fn slide(&mut self, tuning: &Tuning, drift: bool) {
        let (target, time) = if drift && self.steer != 0.0 {
            (tuning.drift_angle.copysign(self.steer), tuning.drift_in)
        } else {
            (0.0, tuning.drift_out)
        };
        let step = tuning.drift_angle / (time * tuning.hz);
        self.slip = approach(self.slip, target, step);
    }

    /// 速さが `v` になる回に、車が描く線の曲率(1/m。左が正)。
    ///
    /// 曲がりたい強さは、舵の分と、斜めを向いた車体を推す力の分の和。
    /// 和を【コーナーの限界】で抑えるので、ドリフトしても、限界速度は GDD の式のままになる。
    /// 遅いときは、舵を切り切ったときの半径より小さくは回れない。
    fn curvature(&self, tuning: &Tuning, road: &Road, pedals: Pedals, boost: Boost, v: f64) -> f64 {
        let bend = |angle: f64| tan(angle) / tuning.wheelbase;
        let square = ((self.v + v) / 2.0).powi(2);
        let mut wanted = bend(self.steer * steer_range(tuning, self.v) * tuning.steer_angle);
        if self.slip != 0.0 {
            let push = pedals.throttle * (1.0 - pedals.brake);
            let side = self.forces(tuning, road, boost).thrust * push * sin(self.slip);
            if side != 0.0 {
                wanted += side / square;
            }
        }
        // 逆走では、車の左が、コースの右になる。
        let mut force = corner_force(tuning, road, wanted * cos(self.psi));
        if self.slip != 0.0 {
            force *= drift_force(tuning, road);
        }
        let limit = bend(tuning.steer_angle).min(force / square);
        wanted.clamp(-limit, limit)
    }

    fn forces(&self, tuning: &Tuning, road: &Road, boost: Boost) -> Forces {
        let off_road = self.off_road(road);
        let mut top = tuning.top_speed * boost.speed;
        if off_road {
            top = top.min(tuning.verge_speed);
        }
        let ratio = self.v / top;
        let over = (tuning.overspeed_drag * (ratio - 1.0)).max(0.0);
        let thrust = if ratio < 1.0 {
            let grip = road.grip.longitudinal * tuning.gravity * tuning.traction;
            (tuning.acceleration * (1.0 - ratio * ratio)).min(grip) * boost.acceleration
        } else {
            0.0
        };
        let slope = tuning.gravity * road.grade * cos(self.psi);
        Forces {
            thrust,
            engine: if ratio < 1.0 {
                thrust * cos(self.slip)
            } else {
                -over
            },
            // 最高速を超えているときに、離したほうが速い、とならないように。
            resist: tuning.coast.max(over),
            // 路外で、踏まないほうが早く止まる、とならないように。
            brake: brake_force(tuning, road).max(if off_road { over } else { 0.0 }),
            // 逆走では、登りが下りになる。路外で上限を超えている間は、下りでも加速しない。
            slope: if off_road && over > 0.0 {
                slope.max(0.0)
            } else {
                slope
            },
        }
    }
}

/// 範囲の外は端に、数でない値は 0 にする。
pub(crate) fn bounded(x: f64, min: f64, max: f64) -> f64 {
    if x.is_nan() { 0.0 } else { x.clamp(min, max) }
}

/// `from` から `to` へ、`step` までだけ近づける。
fn approach(from: f64, to: f64, step: f64) -> f64 {
    if (to - from).abs() <= step {
        to
    } else {
        from + step.copysign(to - from)
    }
}

/// 速さ `v` で切れる範囲。【最大の舵角】に対する割合。
/// 止まっているときの 1 から、88 mph での値まで、速さに比例して狭まる。その先は狭まらない。
pub fn steer_range(tuning: &Tuning, v: f64) -> f64 {
    1.0 - (1.0 - tuning.steer_at_88) * (v / (88.0 * MPH)).min(1.0)
}

/// 速さ `v` で、曲率 `curvature`(1/m。左が正)の線を描く舵。切り切っても足りなければ、端。
pub fn wheel_for(tuning: &Tuning, v: f64, curvature: f64) -> f64 {
    let angle = atan(curvature * tuning.wheelbase);
    bounded(
        angle / (steer_range(tuning, v) * tuning.steer_angle),
        -1.0,
        1.0,
    )
}

/// ドリフト中に、曲がる力の上限に掛ける倍率。限界速度は力の平方根に比例するので、2乗する。
pub fn drift_force(tuning: &Tuning, road: &Road) -> f64 {
    let speed = match road.zone.drift {
        Some(Drift::Tight) => 1.0 + tuning.drift_tight,
        Some(Drift::Gentle) => 1.0 + tuning.drift_gentle,
        Some(Drift::Normal) | None => 1.0,
    };
    speed * speed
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
