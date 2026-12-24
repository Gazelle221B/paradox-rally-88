//! ニトロ1本を使うことと、効いている間の倍率。予約は arcade、供給と狙いは ghosts。
//!
//! 1回の中では、入力の段で [`press`]、自車を動かす段で [`burn`] を、この順に1度ずつ呼ぶ。
//! 押した回から効き、【ニトロ1本・時間】の回数だけ続く。

use crate::car::{Boost, Car};
use crate::tuning::Tuning;

/// 足し込んで溜めた1本が、丸めで1本に届かないのを防ぐ幅。検算と同じ。
const ROUNDING: f64 = 1e-9;

/// ニトロのボタンを押した。1本使えたら `true`。
/// 効いている間と、1本に足りないときは、何も減らない。
pub fn press(car: &mut Car, tuning: &Tuning) -> bool {
    if car.nitro_left > 0 || car.gauge < 1.0 - ROUNDING {
        return false;
    }
    car.gauge = (car.gauge - 1.0).max(0.0);
    car.nitro_left = tuning.nitro_ticks;
    true
}

/// この回の倍率を返し、残りの回数を1つ減らす。
pub fn burn(car: &mut Car, tuning: &Tuning) -> Boost {
    if car.nitro_left == 0 {
        return Boost::NONE;
    }
    car.nitro_left -= 1;
    Boost {
        speed: tuning.nitro_speed,
        acceleration: tuning.nitro_acceleration,
    }
}
