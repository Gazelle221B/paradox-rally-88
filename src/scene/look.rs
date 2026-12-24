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

/// 古代の岩。路面と同じ岩の肌で描き、溶岩の照り返しを受ける。
const fn rock(r: u8, g: u8, b: u8) -> Paint {
    Paint {
        rgb: [r, g, b],
        glow: 0.,
        material: 6,
    }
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
    road: [matte(146, 140, 133), matte(152, 145, 137)],
    line: matte(176, 146, 106),
    dash: matte(120, 92, 66),
    kerb: [matte(92, 58, 42), matte(224, 208, 176)],
    verge: [rock(84, 70, 60), rock(84, 70, 60)],
    wall: [rock(61, 58, 56), rock(72, 64, 56)],
    wall_top: matte(121, 99, 73),
    deck: rock(64, 59, 55),
    pillar: rock(84, 70, 62),
    arch: matte(124, 98, 80),
    board: Paint::light([232, 206, 150], 0.25),
    arrow: matte(116, 30, 20),
    gate: matte(98, 80, 70),
    gate_panel: matte(44, 32, 28),
    number: Paint::light([255, 132, 40], 2.4),
    lamp: Paint::light([255, 150, 60], 1.6),
    ground: [matte(96, 90, 62), matte(103, 96, 66)],
    ridge: [matte(98, 66, 50), matte(86, 60, 66)],
    block: [rock(98, 78, 66), rock(112, 92, 76), rock(84, 70, 64)],
};

pub(super) fn look(era: Era) -> &'static Look {
    match era {
        Era::Ancient => &ANCIENT,
        _ => &Y1980,
    }
}
