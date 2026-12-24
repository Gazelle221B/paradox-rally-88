//! 自動運転。人と同じ [`Controls`] だけを出し、`Race` は読むだけ。
//! 決まりの正は `docs/tech/simulation.md` の「補助と自動運転」。
//! スティックで中心線を追う。ドリフトとニトロは使わない。

use crate::car::{Pedals, bounded, wheel_for};
use crate::envelope::Envelope;
use crate::nitro;
use crate::rng::Rng;
use crate::track::Era;
use crate::tuning::Tuning;
use crate::{Controls, Phase, Race};
use libm::{cos, sin};
use std::collections::VecDeque;

pub mod guests;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Skill {
    /// 中心線を走り、限界でブレーキを踏む。検算の「理想走行」と同じ条件。種は効かない。
    Ideal,
    /// 腕前。0 が初めての人、1 が慣れた人のつもり。
    Human(f64),
}

/// 腕前から決まる癖。人を測った値ではなく、試走を散らすための仮の値([ASSUMPTION])。
#[derive(Clone, Copy, Debug)]
struct Habits {
    /// 狙うコーナーの速さ。限界に対する割合。
    corner: f64,
    /// ブレーキの強さをどれだけと見て、踏む所を決めるか。全力に対する割合。
    brake: f64,
    /// 踏む所に着いてから、踏むまでの秒。踏むたびに、0 から2倍まで散る。
    react: f64,
    /// 見てから、舵が動くまでの秒。
    delay: f64,
    /// 狙う線が、中心線から左右へ揺れる幅(m)。
    sway: f64,
    /// 線へ戻す速さ(1/秒)。舵が遅れても、行き過ぎが大きくならない値。
    pull: f64,
}

impl Habits {
    fn of(skill: Skill) -> Self {
        let Skill::Human(level) = skill else {
            return Self {
                corner: 1.0,
                brake: 1.0,
                react: 0.0,
                delay: 0.0,
                sway: 0.0,
                pull: 3.0,
            };
        };
        let level = bounded(level, 0.0, 1.0);
        let between = |novice: f64, expert: f64| novice + (expert - novice) * level;
        Self {
            corner: between(0.90, 0.96),
            brake: between(0.80, 0.88),
            react: between(0.50, 0.10),
            delay: between(0.20, 0.06),
            sway: between(1.6, 0.3),
            pull: 2.0,
        }
    }
}

/// ブレーキの足。
#[derive(Clone, Copy, Debug)]
enum Foot {
    Gas,
    /// 踏む所に着いたが、まだ踏んでいない。残りの回数。
    Late(u32),
    /// 踏み替えている。上限を下回ってから、気を抜くまでの残りの回数。
    Ready(u32),
}

#[derive(Clone, Debug)]
pub struct Pilot {
    habits: Habits,
    /// 時代ごとの上限と、それを作った調整値。
    limits: Vec<(Era, Envelope)>,
    tuned: Option<Tuning>,
    foot: Foot,
    /// 遅れて届く舵。先頭が、この回に出る。
    wheel: VecDeque<f64>,
    /// いま狙っている左右位置と、次に狙う位置、それを選び直すまでの回数。
    aim: f64,
    lane: f64,
    next_aim: f64,
    aim_left: u32,
    reactions: Rng,
    line: Rng,
}

impl Pilot {
    pub fn new(skill: Skill, seed: u64) -> Self {
        Self {
            habits: Habits::of(skill),
            limits: Vec::new(),
            tuned: None,
            foot: Foot::Gas,
            wheel: VecDeque::new(),
            aim: 0.0,
            lane: 0.0,
            next_aim: 0.0,
            aim_left: 0,
            reactions: Rng::stream(seed, "pilot/reactions"),
            line: Rng::stream(seed, "pilot/line"),
        }
    }

    /// 収録する線を少しずらす。人と同じ舵だけで、この位置を追う。
    pub fn with_lane(mut self, offset: f64) -> Self {
        self.lane = bounded(offset, -0.6, 0.6);
        self
    }

    /// 次の [`Race::step`] に渡す入力。1回に1度だけ呼ぶ。走っていない間は、何も押さない。
    pub fn controls(&mut self, race: &Race) -> Controls {
        if race.phase() != Phase::Running {
            self.foot = Foot::Gas;
            self.wheel.clear();
            return Controls::default();
        }
        let mut controls = Controls {
            throttle: 1.0,
            steer: self.steer(race),
            analog: true,
            reset: race.reset_hint(),
            ..Controls::default()
        };
        let pedals = self.pedals(race, &controls);
        controls.throttle = pedals.throttle();
        controls.brake = pedals.brake();
        controls
    }

    /// 狙う線に沿う曲率に、ずれを戻す分を足す。先を見る分だけ、道の曲がりには間に合う。
    fn steer(&mut self, race: &Race) -> f64 {
        let (car, tuning) = (race.car(), race.tuning());
        let Habits { delay, pull, .. } = self.habits;
        self.sway(tuning.hz);
        let road = race.track().road(race.era(), car.s + car.v * delay);
        let along = road.curvature * cos(car.psi) / (1.0 - car.n * road.curvature);
        // 止まりかけでも、戻す分が大きくなりすぎないように。
        let rate = pull / car.v.max(5.0);
        let aim = self.clear_line(race, self.aim + self.lane);
        let back = rate * rate * (car.n - aim) + 2.0 * rate * sin(car.psi);
        let wheel = wheel_for(tuning, car.v, along - back);

        let late = (delay * tuning.hz).round() as usize;
        self.wheel.push_back(wheel);
        while self.wheel.len() <= late {
            self.wheel.push_front(wheel);
        }
        self.wheel.pop_front().unwrap_or(wheel)
    }

    /// 車幅を足した障害物の手前から、近い側の空いている線を追う。
    fn clear_line(&self, race: &Race, wanted: f64) -> f64 {
        let car = race.car();
        let t = race.tuning();
        let look = (car.v * 2.0).max(30.);
        let Some(o) = race
            .objects()
            .iter()
            .filter(|o| {
                !matches!(o.kind, crate::hazards::Kind::Sign(_))
                    && (wanted - o.n).abs() < o.half_width + t.car_width / 2. + 0.45
                    && o.s + o.half_length + t.contact_length > car.dist
                    && o.s - car.dist < look
            })
            .min_by(|a, b| a.s.total_cmp(&b.s))
        else {
            return wanted;
        };
        let margin = o.half_width + t.car_width / 2. + 0.45;
        let left = o.n + margin;
        let right = o.n - margin;
        if (left - wanted).abs() < (right - wanted).abs() {
            left
        } else {
            right
        }
    }

    /// 1〜2秒ごとに狙う位置を選び直し、0.5秒ほどかけて移る。
    fn sway(&mut self, hz: f64) {
        if self.habits.sway == 0.0 {
            return;
        }
        if self.aim_left == 0 {
            self.next_aim = (2.0 * part(&mut self.line) - 1.0) * self.habits.sway;
            self.aim_left = ((1.0 + part(&mut self.line)) * hz) as u32;
        }
        self.aim_left -= 1;
        self.aim += (self.next_aim - self.aim) / (0.5 * hz);
    }

    /// 上限を超える所まで全開で走り、反応の遅れのあと、上限に合わせて踏み替える。
    fn pedals(&mut self, race: &Race, controls: &Controls) -> Pedals {
        let (tuning, track, era) = (race.tuning(), race.track(), race.era());
        if self.tuned != Some(*tuning) {
            self.limits.clear();
            self.tuned = Some(*tuning);
        }
        let known = self.limits.iter().position(|(of, _)| *of == era);
        let known = known.unwrap_or_else(|| {
            let Habits { corner, brake, .. } = self.habits;
            let limit = Envelope::eased(tuning, track, era, corner, brake);
            self.limits.push((era, limit));
            self.limits.len() - 1
        });
        let mut car = *race.car();
        let boost = nitro::burn(&mut car, tuning)
            .and(race.first_boost())
            .and(race.draft());
        let limit = &self.limits[known].1;
        let Some(pedals) = limit.hold(tuning, track, era, &car, controls, boost) else {
            self.foot = match self.foot {
                Foot::Ready(left) if left > 0 => Foot::Ready(left - 1),
                _ => Foot::Gas,
            };
            return Pedals::FULL_THROTTLE;
        };
        let late = match self.foot {
            Foot::Gas => {
                let react = self.habits.react * 2.0 * part(&mut self.reactions);
                (react * tuning.hz).round() as u32
            }
            Foot::Late(left) => left,
            Foot::Ready(_) => 0,
        };
        if late > 0 {
            self.foot = Foot::Late(late - 1);
            return Pedals::FULL_THROTTLE;
        }
        // 1つのコーナーを抜けるまでは、反応し直さない。
        self.foot = Foot::Ready((0.5 * tuning.hz) as u32);
        pedals
    }
}

/// 0 以上 1 以下を、千等分した数。
fn part(rng: &mut Rng) -> f64 {
    rng.below(1001) as f64 / 1000.0
}
