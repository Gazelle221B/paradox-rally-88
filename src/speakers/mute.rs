//! 音の機器を扱わない OS での代わり。いつまでも開かない。
use super::feeder::Line;

pub struct Outlet;

impl Outlet {
    pub fn new() -> Self {
        Self
    }
    pub fn opened(&mut self) -> Option<Result<Line, String>> {
        None
    }
}
