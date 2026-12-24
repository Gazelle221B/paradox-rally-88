//! 列(トレイン)の状態。連結の順、待ちの順、帯から外れた回数、OVERDRIVE の状態。
//!
//! 決まりと数値の正は `docs/features/train/design.md`。過去車の状態を動かすのは `ghosts`。

use crate::tuning::Tuning;

/// OVERDRIVE の状態に入る連結数。
const OVERDRIVE_LINKS: usize = 3;

/// 列が切れた理由。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Break {
    /// クラッシュ、落下、復帰。
    Accident,
    /// 帯から外れている時間が、【外れていてよい時間】に達した。
    Outside,
    /// 残骸に当たった。
    Wreck,
}

/// 過去車は、`Fleet::cars` の添字で指す。
#[derive(Clone, Debug, PartialEq)]
pub struct Train {
    /// 連結している過去車。連結した順で、先頭の要素が列の主。
    pub links: Vec<usize>,
    /// 「並ぶ」の過去車。自車に近い順で、待ち時間を数えるのは先頭の要素だけ。
    pub waiting: Vec<usize>,
    /// 帯から続けて外れている回数。
    pub outside: u16,
    /// 連結し直せない、残りの回数。0 より大きい値で終わった回の、次の回は、待ち時間を数えない。
    pub cooldown: u16,
    /// OVERDRIVE の状態(計算)。演出は、これを拍へ寄せて作る。
    pub overdrive: bool,
    /// OVERDRIVE の状態のまま、連結数が足りない回が続いた数。
    pub fading: u16,
    /// 新しい主のラインへ移り終わるまでの、残りの回数。主が替わった回の終わりに【主が替わるときの移り】の全部で、
    /// 0 なら移り終わっている。そのあいだは、外れている回数を数えない。
    pub changing: u16,
}

impl Train {
    pub(crate) fn new(cars: usize) -> Self {
        Self {
            links: Vec::with_capacity(cars),
            waiting: Vec::with_capacity(cars),
            outside: 0,
            cooldown: 0,
            overdrive: false,
            fading: 0,
            changing: 0,
        }
    }

    /// 列の主。帯は、この過去車のラインに沿う。
    pub fn lead(&self) -> Option<usize> {
        self.links.first().copied()
    }

    /// 列の先頭の位置。列が無ければ、自車の進んだ距離。
    pub fn head(&self, tuning: &Tuning, progress: f64) -> f64 {
        progress + self.links.len() as f64 * tuning.spacing
    }

    /// 帯から外れている回数を進める。切れる回なら `true`。
    /// `settling` は、列が新しい主のラインへ移っている途中。数えも、0 へ戻しもしない。
    pub(crate) fn drifted(&mut self, tuning: &Tuning, in_band: bool, settling: bool) -> bool {
        if self.links.is_empty() || in_band {
            self.outside = 0;
        } else if !settling {
            self.outside += 1;
        }
        self.outside >= tuning.break_ticks
    }

    /// 列も待ちも空にして、【連結し直せない時間】を数え始める。
    pub(crate) fn clear(&mut self, tuning: &Tuning) {
        self.links.clear();
        self.waiting.clear();
        self.outside = 0;
        self.changing = 0;
        self.cooldown = tuning.relink_ticks;
    }

    /// OVERDRIVE の状態を進める。入った回は `Some(true)`、出た回は `Some(false)`。
    pub(crate) fn drive(&mut self, tuning: &Tuning) -> Option<bool> {
        if self.links.len() >= OVERDRIVE_LINKS {
            self.fading = 0;
            return (!std::mem::replace(&mut self.overdrive, true)).then_some(true);
        }
        if !self.overdrive {
            return None;
        }
        self.fading += 1;
        if self.fading < tuning.overdrive_ticks {
            return None;
        }
        self.fading = 0;
        self.overdrive = false;
        Some(false)
    }
}
