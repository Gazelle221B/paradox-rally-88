//! 過去車4台の状態と動き。左右の位置は持たず、合っているか・重なっているかを [`Frame`] で受け取る。
//!
//! 決まりの正は `docs/features/past-cars/design.md` の「状態と動き」、
//! 1回の中の順番は `docs/features/driving/design.md` の「1回の計算の順序」。
//!
//! 入力の段でニトロを1本使えた回だけ [`Fleet::target`] を呼び、ゲートを通らなかった回に [`Fleet::step`] を1度呼ぶ。
//! ゲートを通ったら、次の周のために [`Fleet::new`] で作り直す。

use crate::train::{Break, Train};
use crate::tuning::Tuning;

pub const CARS: usize = 4;

/// 位置の比べで、丸めのずれを吸う幅(m)。検算と同じ。
const ROUNDING: f64 = 1e-9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// 近づく。
    Approach,
    /// 並ぶ。届いて、連結を待っている。
    Wait,
    /// 通過中。届いたが、横を通り過ぎようとしている。
    Pass,
    /// 連結。
    Link,
    /// 狙い。
    Target,
    /// 通り過ぎた。見えない。
    Behind,
    /// 消えた。この周は、もう現れない。
    Gone,
}

impl State {
    /// 射程に入れば狙いになり、列が無いときに触れればプッシュになる状態。
    fn loose(self) -> bool {
        matches!(self, Self::Approach | Self::Wait | Self::Pass)
    }
}

/// 過去車1台。配列の添字が、台の番号とラインの番号を兼ねる。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ghost {
    /// コース上の位置。ゲートからの m で、巻き直さない。
    pub pos: f64,
    pub state: State,
    /// 並んでから数えた回数。
    pub wait: u16,
    /// 残りのエネルギー(本)。
    pub energy: f64,
    /// 現れ直しの残り回数。
    pub respawns: u8,
    /// 記録でミスした地点。クリーンなら `None`。
    pub miss_at: Option<f64>,
    /// この周に、届いたことがあるか。
    pub arrived: bool,
    /// 現れ直すまでの残りの回数。「通り過ぎた」のときだけ 0 より大きい。
    pub back_in: u16,
}

/// 自車から受け取る、1回ぶんの値。段4 が終わった時点の物。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    /// この回に動いたあとの、進んだ距離(その周の最大)。
    pub progress: f64,
    /// `progress` が、この回に伸びた分。0 以上。
    pub d: f64,
    /// 車体の位置(`Car::dist`)。接触の判定だけに使う。
    pub car_dist: f64,
    /// 過去車ごとの、ラインに合っているか。
    pub fit: [bool; CARS],
    /// 列の帯の中か。列が無い回は使わない。
    pub in_band: bool,
    /// 過去車ごとの、接触する相手との左右のずれの大きさ(m)。相手は、列の先頭。列が無ければ自車。
    pub lateral: [f64; CARS],
    /// この回に、ニトロが効いていたか。効いていた最後の回を含む。
    pub nitro: bool,
    /// この回に、クラッシュ・落下・復帰が起きたか。
    pub accident: bool,
    /// この回に、残骸に当たったか。
    pub wreck: bool,
    /// 1周の長さ。
    pub length: f64,
}

/// この回に起きたこと。`u8` の物は、過去車ごとの印で、`1 << 添字` のビットが立つ。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outcome {
    /// プッシュした過去車。2台以上なら、いちばん手前。自車の減速は、呼んだ側で行う。
    pub pushed: Option<usize>,
    /// スマッシュした過去車。2台以上なら、いちばん手前。
    pub smashed: Option<usize>,
    /// 列に加わった過去車。
    pub linked: Option<usize>,
    /// プッシュした全部。
    pub pushes: u8,
    /// スマッシュした全部。
    pub smashes: u8,
    /// 届いた。列が切れたあとや、現れ直したあとに届いた回も含む。
    pub arrived: u8,
    /// 通り過ぎた。避けられた狙いも含む。
    pub passed: u8,
    /// 現れ直した。
    pub returned: u8,
    /// ミスした地点に着いて消えた。
    pub vanished: u8,
    /// 通り過ぎたまま、現れ直せずに消えた。もともと見えていない。
    pub expired: u8,
    /// 列が切れた理由。列が無かった回は `None`。
    pub broke: Option<Break>,
    /// 連結数が変わった回の、新しい数。
    pub links: Option<usize>,
    /// OVERDRIVE の状態に入った回は `Some(true)`、出た回は `Some(false)`。
    pub overdrive: Option<bool>,
}

/// 1周ぶんの過去車4台と、列。
#[derive(Clone, Debug, PartialEq)]
pub struct Fleet {
    pub cars: [Ghost; CARS],
    pub train: Train,
}

impl Fleet {
    /// 周の始め。`miss` は、4台それぞれの、記録でミスした地点。
    pub fn new(t: &Tuning, miss: [Option<f64>; CARS]) -> Self {
        let arrivals = [t.arrival_1, t.arrival_2, t.arrival_3, t.arrival_4];
        Self {
            cars: std::array::from_fn(|i| Ghost {
                pos: (i + 1) as f64 * t.spacing + (1.0 - t.ghost_rate) * arrivals[i],
                state: State::Approach,
                wait: 0,
                energy: 1.0,
                respawns: t.return_count as u8,
                miss_at: miss[i],
                arrived: false,
                back_in: 0,
            }),
            train: Train::new(CARS),
        }
    }

    /// いま焚けば狙いになる過去車。`progress` は、前の回が終わったときの、進んだ距離。
    /// ゲージと、ニトロが効いているかは見ない。
    pub fn candidate(&self, t: &Tuning, progress: f64) -> Option<usize> {
        let head = self.train.head(t, progress);
        let mut near = None;
        let mut reach = t.smash_range + ROUNDING;
        for (i, car) in self.cars.iter().enumerate() {
            let ahead = car.pos - head;
            if car.state.loose() && ahead > 0.0 && ahead < reach {
                near = Some(i);
                reach = ahead;
            }
        }
        near
    }

    /// 段1。ニトロを1本使えた回に呼ぶ。射程に過去車がいれば狙いにして、その番号を返す。
    pub fn target(&mut self, t: &Tuning, progress: f64) -> Option<usize> {
        let aim = self.candidate(t, progress)?;
        self.train.waiting.retain(|&i| i != aim);
        self.cars[aim].state = State::Target;
        self.cars[aim].wait = 0;
        Some(aim)
    }

    /// 段4〜10。
    pub fn step(&mut self, t: &Tuning, input: Frame, gauge: &mut f64) -> Outcome {
        self.step_on_road(t, input, gauge, |_| input.lateral)
    }

    /// 連結した過去車が段6で消えると、当たる相手も変わる。
    /// 検算では横ずれが入力済み。レースでは並びを詰めた後の実車同士で調べる。
    pub(crate) fn step_on_road(
        &mut self,
        t: &Tuning,
        mut input: Frame,
        gauge: &mut f64,
        lateral: impl FnOnce(&Self) -> [f64; CARS],
    ) -> Outcome {
        let mut out = Outcome::default();
        let linked_before = self.train.links.len();

        // 過ぎた1回ぶんを、先に引く。この回に数え始める物は、このあとで全部の回数を入れる。
        let locked = self.train.cooldown > 0;
        let mut settling = self.train.changing > 0;
        self.train.cooldown = self.train.cooldown.saturating_sub(1);
        self.train.changing = self.train.changing.saturating_sub(1);
        for car in &mut self.cars {
            car.back_in = car.back_in.saturating_sub(1);
        }

        // 4. 事故
        if input.accident {
            self.release(t, Break::Accident, &mut out);
        }
        // 5. 動かす
        self.advance(t, &input);
        // 6. 消える地点
        settling |= self.expire(t, &input, &mut out);
        // 7. 接触
        input.lateral = lateral(self);
        let mut fresh = self.touch(t, &input, gauge, &mut out);
        // 8. 列が切れる
        let drifted = self.train.drifted(t, input.in_band, settling);
        if input.wreck {
            self.release(t, Break::Wreck, &mut out);
        } else if drifted {
            self.release(t, Break::Outside, &mut out);
        }
        // 9. 状態を進める
        self.arrive(t, &input, &mut fresh, &mut out);
        self.pass(t, &input, &mut fresh, &mut out);
        self.link(t, &input, fresh, locked, &mut out);
        self.reappear(t, &input, &mut out);
        // 10. エネルギー
        self.flow(t, out.linked, gauge);

        let links = self.train.links.len();
        out.links = (links != linked_before).then_some(links);
        out.overdrive = self.train.drive(t);
        out
    }

    /// 「連結」と「並ぶ」を、位置はそのままで「近づく」に戻す。事故なら、狙いも解く。
    fn release(&mut self, t: &Tuning, why: Break, out: &mut Outcome) {
        if !self.train.links.is_empty() {
            out.broke = Some(why);
        }
        self.train.clear(t);
        for car in &mut self.cars {
            let held = matches!(car.state, State::Link | State::Wait);
            if held || (car.state == State::Target && why == Break::Accident) {
                car.state = State::Approach;
                car.wait = 0;
            }
        }
    }

    fn advance(&mut self, t: &Tuning, input: &Frame) {
        for car in &mut self.cars {
            // 足し方は検算と同じにする。順番を変えると、最後の1ビットがずれる。
            car.pos += match car.state {
                State::Approach | State::Pass => t.ghost_rate * input.d,
                State::Wait => input.d,
                State::Target => input.d - t.smash_speed / t.hz,
                State::Link | State::Behind | State::Gone => 0.0,
            };
        }
        self.line_up(t, input.progress);
    }

    /// 連結中の過去車を、自車の前方へ、車間ごとに並べる。
    fn line_up(&mut self, t: &Tuning, progress: f64) {
        for (order, &i) in self.train.links.iter().enumerate() {
            self.cars[i].pos = progress + (order + 1) as f64 * t.spacing;
        }
    }

    /// 列の主が替わったら `true`。
    fn expire(&mut self, t: &Tuning, input: &Frame, out: &mut Outcome) -> bool {
        for (i, car) in self.cars.iter_mut().enumerate() {
            let reached = car.arrived && car.miss_at.is_some_and(|miss| car.pos >= miss);
            if reached && !matches!(car.state, State::Behind | State::Gone) {
                car.state = State::Gone;
                car.energy = 0.0;
                out.vanished |= 1 << i;
            }
        }
        if out.vanished == 0 {
            return false;
        }
        let lead = self.train.lead();
        let stays = |i: &usize| out.vanished & (1 << i) == 0;
        self.train.links.retain(stays);
        self.train.waiting.retain(stays);
        self.line_up(t, input.progress);
        if self.train.lead() == lead {
            return false;
        }
        let replaced = self.train.lead().is_some();
        self.train.changing = if replaced { t.lead_ticks } else { 0 };
        replaced
    }

    /// 戻り値は、この回に並んだ過去車。
    fn touch(&mut self, t: &Tuning, input: &Frame, gauge: &mut f64, out: &mut Outcome) -> u8 {
        let alone = self.train.links.is_empty();
        // 車体の位置を使うのは、自車との接触だけ。
        let partner = if alone {
            input.car_dist
        } else {
            self.train.head(t, input.progress)
        };
        for i in self.nearest_first() {
            let car = &mut self.cars[i];
            let near = (car.pos - partner).abs() <= t.contact_length;
            if car.state == State::Target {
                if near && input.lateral[i] <= t.smash_width {
                    *gauge = (*gauge + car.energy * t.smash_gain).min(t.gauge_max);
                    car.state = State::Gone;
                    car.energy = 0.0;
                    out.smashes |= 1 << i;
                    out.smashed = out.smashed.or(Some(i));
                } else if car.pos <= input.car_dist {
                    car.state = State::Behind;
                    car.back_in = t.return_ticks;
                    out.passed |= 1 << i;
                }
            } else if alone && car.state.loose() && near && input.lateral[i] <= t.push_width {
                car.pos = input.progress + t.spacing;
                car.arrived = true;
                self.train.waiting.retain(|&w| w != i);
                self.queue(i);
                out.pushes |= 1 << i;
                out.pushed = out.pushed.or(Some(i));
            }
        }
        out.pushes
    }

    /// 「近づく」の過去車が届く。
    fn arrive(&mut self, t: &Tuning, input: &Frame, fresh: &mut u8, out: &mut Outcome) {
        let head = self.train.head(t, input.progress);
        let led = !self.train.links.is_empty();
        for i in self.nearest_first() {
            if self.cars[i].state != State::Approach {
                continue;
            }
            let place = head + t.spacing * (self.train.waiting.len() + 1) as f64;
            if self.cars[i].pos > place + ROUNDING {
                break;
            }
            self.cars[i].arrived = true;
            out.arrived |= 1 << i;
            if led || input.fit[i] {
                self.queue(i);
                *fresh |= 1 << i;
            } else {
                self.cars[i].state = State::Pass;
            }
        }
    }

    /// 「通過中」の過去車が、通り過ぎるか、合わせ直されて並ぶ。
    fn pass(&mut self, t: &Tuning, input: &Frame, fresh: &mut u8, out: &mut Outcome) {
        let head = self.train.head(t, input.progress);
        let led = !self.train.links.is_empty();
        for i in 0..CARS {
            let car = &mut self.cars[i];
            if car.state != State::Pass {
                continue;
            }
            if car.pos <= input.progress {
                car.state = State::Behind;
                car.back_in = t.return_ticks;
                out.passed |= 1 << i;
            } else if car.pos > head && (led || input.fit[i]) {
                self.queue(i);
                *fresh |= 1 << i;
            }
        }
    }

    /// いちばん手前で待つ1台の、待ち時間を進めて、連結する。`locked` は、連結し直せない時間の中。
    fn link(&mut self, t: &Tuning, input: &Frame, fresh: u8, locked: bool, out: &mut Outcome) {
        let led = !self.train.links.is_empty();
        if !led {
            let cars = &mut self.cars;
            self.train.waiting.retain(|&i| {
                if !input.fit[i] {
                    cars[i].state = State::Pass;
                    cars[i].wait = 0;
                }
                input.fit[i]
            });
        }
        let Some(&next) = self.train.waiting.first() else {
            return;
        };
        let held = fresh & (1 << next) != 0 || input.nitro || locked || (led && !input.in_band);
        if held {
            return;
        }
        let car = &mut self.cars[next];
        car.wait += 1;
        if car.wait >= t.link_ticks {
            car.state = State::Link;
            self.train.waiting.remove(0);
            self.train.links.push(next);
            car.pos = self.train.head(t, input.progress);
            out.linked = Some(next);
        }
    }

    /// 「通り過ぎた」の過去車が、列の先頭の前方へ現れ直すか、消える。
    fn reappear(&mut self, t: &Tuning, input: &Frame, out: &mut Outcome) {
        let head = self.train.head(t, input.progress);
        for i in 0..CARS {
            let car = self.cars[i];
            if car.state != State::Behind || car.back_in > 0 {
                continue;
            }
            if car.respawns == 0 || input.progress >= input.length - t.return_cutoff {
                self.cars[i].state = State::Gone;
                out.expired |= 1 << i;
                continue;
            }
            let mut pos = head + t.return_gap;
            for other in self.nearest_first() {
                let other = &self.cars[other];
                let unlinked = other.state.loose() || other.state == State::Target;
                if unlinked && (other.pos - pos).abs() < t.spacing - ROUNDING {
                    pos = other.pos + t.spacing;
                }
            }
            let car = &mut self.cars[i];
            car.pos = pos;
            car.state = State::Approach;
            car.wait = 0;
            car.respawns -= 1;
            out.returned |= 1 << i;
        }
    }

    /// 列の過去車から、1回ぶんのエネルギーを受け取る。この回に加わった1台は、次の回から。
    fn flow(&mut self, t: &Tuning, linked: Option<usize>, gauge: &mut f64) {
        for &i in &self.train.links {
            if Some(i) == linked {
                continue;
            }
            let given = self.cars[i].energy.min(1.0 / t.hz / t.energy_time);
            self.cars[i].energy -= given;
            *gauge = (*gauge + given).min(t.gauge_max);
        }
    }

    /// 「並ぶ」にして、待ちの列へ、近い順に入れる。同じ位置なら、先に並んでいたほうが先。
    fn queue(&mut self, i: usize) {
        self.cars[i].state = State::Wait;
        self.cars[i].wait = 0;
        let pos = self.cars[i].pos;
        let cars = &self.cars;
        let at = self.train.waiting.partition_point(|&w| cars[w].pos <= pos);
        self.train.waiting.insert(at, i);
    }

    /// 4台の番号を、位置が手前の順に並べたもの。同じ位置なら、番号の順。
    fn nearest_first(&self) -> [usize; CARS] {
        let mut order = std::array::from_fn(|i| i);
        order.sort_unstable_by(|&a: &usize, &b: &usize| {
            let (left, right) = (self.cars[a].pos, self.cars[b].pos);
            left.total_cmp(&right).then(a.cmp(&b))
        });
        order
    }
}
