//! 試走コースの、時代ごとの色。箱で走る間だけの、仮の値。
use super::{BEACON, Paint};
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
    /// 壁の上端で光る線。左、右の順。
    pub rail: Option<[Paint; 2]>,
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
    rail: None,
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
    rail: None,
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

/// 照明を受けず、自分で光る線と灯り。
const fn beacon(r: u8, g: u8, b: u8, glow: f32) -> Paint {
    Paint {
        rgb: [r, g, b],
        glow,
        material: BEACON,
    }
}
const NEAR: Look = Look {
    road: [matte(44, 50, 58), matte(48, 54, 62)],
    line: matte(120, 240, 226),
    dash: matte(255, 176, 92),
    kerb: [matte(30, 150, 146), matte(38, 44, 52)],
    verge: [matte(70, 78, 86), matte(76, 84, 92)],
    wall: [matte(92, 104, 116), matte(100, 112, 124)],
    wall_top: matte(150, 166, 176),
    rail: Some([beacon(46, 232, 214, 1.5), beacon(255, 142, 46, 1.5)]),
    deck: matte(58, 66, 76),
    pillar: matte(72, 80, 90),
    arch: Paint::gloss([52, 150, 150]),
    board: Paint::gloss([12, 18, 26]),
    arrow: beacon(255, 142, 46, 2.4),
    gate: Paint::gloss([28, 36, 46]),
    gate_panel: matte(10, 14, 20),
    number: beacon(255, 150, 54, 2.2),
    lamp: beacon(255, 196, 130, 2.4),
    ground: [matte(60, 70, 78), matte(64, 74, 82)],
    ridge: [matte(50, 64, 74), matte(46, 60, 72)],
    block: [matte(70, 80, 92), matte(84, 80, 80), matte(62, 74, 84)],
};
const FAR: Look = Look {
    road: [matte(20, 26, 60), matte(24, 30, 68)],
    line: matte(150, 210, 255),
    dash: matte(190, 150, 255),
    kerb: [beacon(110, 200, 255, 1.6), beacon(178, 120, 255, 1.6)],
    verge: [matte(30, 34, 60), matte(34, 38, 66)],
    wall: [matte(90, 96, 130), matte(98, 104, 140)],
    wall_top: matte(150, 160, 210),
    rail: None,
    deck: Paint::gloss([26, 28, 52]),
    pillar: matte(120, 126, 150),
    arch: Paint::gloss([150, 160, 210]),
    board: Paint::gloss([16, 14, 36]),
    arrow: beacon(170, 220, 255, 2.4),
    gate: Paint::gloss([176, 184, 214]),
    gate_panel: matte(12, 10, 28),
    number: beacon(190, 160, 255, 2.2),
    lamp: beacon(150, 220, 255, 2.2),
    ground: [matte(20, 22, 40), matte(22, 24, 44)],
    ridge: [matte(20, 22, 40), matte(22, 24, 44)],
    block: [
        matte(120, 126, 150),
        matte(130, 136, 160),
        matte(110, 118, 146),
    ],
};

const MODERN: Look = Look {
    road: [matte(52, 56, 62), matte(58, 62, 68)],
    line: matte(242, 242, 238),
    dash: matte(244, 192, 42),
    kerb: [matte(228, 232, 224), matte(118, 130, 122)],
    verge: [matte(76, 98, 62), matte(84, 106, 68)],
    wall: [matte(216, 222, 224), matte(204, 210, 214)],
    wall_top: matte(236, 240, 240),
    rail: None,
    deck: matte(122, 128, 126),
    pillar: matte(134, 140, 138),
    arch: Paint::gloss([204, 46, 36]),
    board: Paint::light([250, 200, 28], 0.15),
    arrow: matte(20, 22, 26),
    gate: Paint::gloss([32, 54, 48]),
    gate_panel: matte(16, 24, 22),
    number: Paint::light([255, 206, 56], 2.0),
    lamp: Paint::light([255, 244, 214], 1.2),
    ground: [matte(56, 86, 48), matte(62, 92, 52)],
    ridge: [matte(46, 78, 62), matte(64, 96, 112)],
    block: [
        matte(108, 118, 114),
        matte(122, 128, 124),
        matte(96, 108, 104),
    ],
};
pub(super) fn look(era: Era) -> &'static Look {
    match era {
        Era::Ancient => &ANCIENT,
        Era::Modern => &MODERN,
        Era::NearFuture => &NEAR,
        Era::FarFuture => &FAR,
        _ => &Y1980,
    }
}
