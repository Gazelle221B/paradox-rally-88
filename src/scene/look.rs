//! 試走コースの、時代ごとの色。箱で走る間だけの、仮の値。
use super::Paint;
use rally::track::Era;

pub(super) struct Look {
    /// 進むと交互に替わる、2つの色。速さが目で分かるように、少しだけ変える。
    pub road: [Paint; 2],
    pub line: Paint,
    /// 中央の破線。
    pub dash: Paint,
    pub kerb: [Paint; 2],
    pub verge: [Paint; 2],
    pub wall: [Paint; 2],
    pub wall_top: Paint,
    /// 道の台の、横と裏。
    pub deck: Paint,
    pub pillar: Paint,
    pub arch: Paint,
    /// 曲がり角の矢印の、板と印。
    pub board: Paint,
    pub arrow: Paint,
    pub gate: Paint,
    pub gate_panel: Paint,
    pub number: Paint,
    pub lamp: Paint,
    pub ground: [Paint; 2],
    /// 遠くの稜線。手前、奥の順。
    pub ridge: [Paint; 2],
    pub block: [Paint; 3],
}

const fn matte(r: u8, g: u8, b: u8) -> Paint {
    Paint::matte([r, g, b])
}

const Y1980: Look = Look {
    road: [matte(58, 60, 68), matte(65, 67, 75)],
    line: matte(236, 234, 226),
    dash: matte(236, 234, 226),
    kerb: [matte(206, 38, 30), matte(238, 236, 230)],
    verge: [matte(96, 100, 92), matte(104, 108, 98)],
    wall: [matte(140, 142, 148), matte(150, 152, 158)],
    wall_top: matte(196, 196, 194),
    deck: matte(112, 114, 122),
    pillar: matte(126, 128, 134),
    arch: Paint::gloss([214, 66, 34]),
    board: Paint::light([252, 196, 24], 0.35),
    arrow: matte(20, 20, 26),
    gate: Paint::gloss([34, 42, 66]),
    gate_panel: matte(14, 16, 26),
    number: Paint::light([255, 158, 34], 2.4),
    lamp: Paint::light([255, 226, 170], 1.6),
    ground: [matte(92, 98, 92), matte(99, 105, 98)],
    ridge: [matte(60, 76, 84), matte(58, 74, 104)],
    block: [
        matte(118, 120, 128),
        matte(136, 134, 134),
        matte(104, 112, 126),
    ],
};

const ANCIENT: Look = Look {
    road: [matte(134, 104, 74), matte(142, 111, 79)],
    line: matte(176, 146, 106),
    dash: matte(120, 92, 66),
    kerb: [matte(92, 58, 42), matte(224, 208, 176)],
    verge: [matte(92, 84, 58), matte(99, 90, 62)],
    wall: [matte(110, 84, 66), matte(116, 90, 70)],
    wall_top: matte(150, 122, 92),
    deck: matte(92, 72, 60),
    pillar: matte(104, 82, 68),
    arch: matte(124, 98, 80),
    board: Paint::light([232, 206, 150], 0.25),
    arrow: matte(116, 30, 20),
    gate: matte(98, 80, 70),
    gate_panel: matte(44, 32, 28),
    number: Paint::light([255, 132, 40], 2.4),
    lamp: Paint::light([255, 150, 60], 1.6),
    ground: [matte(96, 90, 62), matte(103, 96, 66)],
    ridge: [matte(98, 66, 50), matte(86, 60, 66)],
    block: [matte(98, 78, 66), matte(112, 92, 76), matte(84, 70, 64)],
};

pub(super) fn look(era: Era) -> &'static Look {
    match era {
        Era::Ancient => &ANCIENT,
        _ => &Y1980,
    }
}
