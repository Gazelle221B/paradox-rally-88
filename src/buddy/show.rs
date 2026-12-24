//! 相棒の時刻は、音が聞こえる画面の回。事故だけは走りの計算の直後に止める。
use super::{Pose, paper::Sheets};
use rally::{EventKind, Phase, Race, mishap::Cause, track::Era};

const REACH: f32 = 0.6;
const RETREAT: f32 = 0.3;
const CLOSE_UP: f32 = 0.8;
const SCATTER: f32 = 0.88;

/// 聞こえる位置までの印を全部読んでから1回だけ渡す。同じ拍の出入りは相殺される。
#[derive(Default, Copy, Clone)]
pub(crate) struct Heard {
    pub serial: u64,
    pub phase: f32,
    pub mouth: f32,
    pub viseme: u8,
    pub links: u8,
    pub live: bool,
}

#[derive(Default)]
pub(crate) struct Show {
    pub pose: Pose,
    pub live: bool,
    pub sheets: Sheets,
    pub scatter_left: f32,
    pub clock: f64,
    first: Option<f32>,
    began: Option<u64>,
    blocked: Option<u64>,
    peril: bool,
    startled: f32,
    last_page: Option<u64>,
}

impl Show {
    /// 描かない回の危険、事故、復帰も見逃さない。車の補間とは独立。
    pub fn events(&mut self, race: &Race) {
        self.peril |= race.peril();
        for event in race.events() {
            match event.kind {
                EventKind::Mishap(m) => {
                    self.stow();
                    if m.cause == Cause::Crash {
                        self.scatter_left = SCATTER;
                        self.startled = 1.;
                    }
                }
                EventKind::Restarted | EventKind::Gate(_) => self.stow(),
                _ => {}
            }
        }
    }
    fn stow(&mut self) {
        self.pose.lean = 0.;
        self.pose.turn = 0.;
        self.live = false;
        self.peril = true;
        self.began = None;
        self.sheets = Sheets::default();
    }
    pub fn zoom(&self) -> f32 {
        self.first.map_or(0., |t| {
            (std::f32::consts::PI * t / CLOSE_UP).sin().max(0.).powi(2)
        })
    }
    pub fn scatter(&self) -> f32 {
        self.scatter_left / SCATTER
    }
    pub fn window(&self) -> bool {
        self.pose.lean > 0. || (self.pose.links >= 2 && !self.pose.startled)
    }
    pub fn advance(&mut self, dt: f32, music: Heard, race: &Race) -> bool {
        let running = race.phase() == Phase::Running;
        let car = race.car();
        let gate = race.track().length() - car.dist <= car.v.max(0.) * f64::from(RETREAT);
        let peril = std::mem::take(&mut self.peril) || race.peril();
        self.pose.ancient = race.era() == Era::Ancient;
        self.frame(dt, music, running, peril, gate)
    }
    /// 紙が新しく1枚出たときだけ true。
    fn frame(&mut self, dt: f32, music: Heard, running: bool, danger: bool, gate: bool) -> bool {
        self.clock += f64::from(dt);
        self.sheets.tick(dt);
        self.scatter_left = (self.scatter_left - dt).max(0.);
        self.startled = (self.startled - dt).max(0.);
        if let Some(t) = &mut self.first {
            *t = (*t + dt).min(CLOSE_UP);
        }
        if !running {
            self.stow();
            self.pose.links = 0;
            self.pose.mouth = 0.;
            self.blocked = Some(music.serial);
            return false;
        }
        let ending = self.live && !music.live;
        self.live = music.live;
        if danger || gate {
            self.blocked = Some(music.serial);
            if danger {
                self.startled = 0.24;
            }
        } else if self.blocked != Some(music.serial) {
            self.blocked = None;
        }
        let reach = self.live && self.blocked.is_none();
        let p = &mut self.pose;
        if reach {
            self.first.get_or_insert(0.);
            let began = *self.began.get_or_insert(music.serial);
            p.lean = (p.lean + dt / REACH).min(1.);
            p.turn = if music.serial.wrapping_sub(began) % 8 == 7 {
                (std::f32::consts::PI * music.phase).sin().max(0.)
            } else {
                0.
            };
        } else {
            p.lean = (p.lean - dt / RETREAT).max(0.);
            p.turn = 0.;
            if !self.live {
                self.began = None;
            }
        }
        p.links = if p.lean > 0. {
            music.links.max(3)
        } else {
            music.links
        };
        p.beat = music.phase;
        p.viseme = music.viseme;
        p.blink = (self.clock + 0.4) % 3.7 < 0.10;
        p.startled = self.startled > 0.;
        // 歌の弱い母音も 256px の枠で読めるよう、静かな部分を持ち上げる。
        let opening = (music.mouth * 2.).sqrt().min(1.);
        p.mouth += (opening - p.mouth) * (1. - (-dt / 0.04).exp());
        let full = reach && music.links == 4 && p.lean > 0.5;
        let new_page = full
            && self
                .last_page
                .is_none_or(|last| music.serial.wrapping_sub(last) >= 2);
        if new_page || (ending && !danger && !gate) {
            self.sheets.throw();
            self.last_page = Some(music.serial);
            return true;
        }
        if !self.live {
            self.last_page = None;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DT: f32 = 1. / 60.;
    fn live(serial: u64) -> Heard {
        Heard {
            serial,
            phase: 0.5,
            links: 3,
            live: true,
            mouth: 0.7,
            viseme: 0,
        }
    }
    #[test]
    fn c12_pose_uses_the_heard_shape_and_silent_level_does_not_open() {
        let mut show = Show::default();
        for shape in 0..20 {
            show.frame(
                DT,
                Heard {
                    viseme: shape,
                    mouth: 0.,
                    ..live(1)
                },
                true,
                false,
                false,
            );
            assert_eq!(show.pose.viseme, shape);
            assert_eq!(show.pose.mouth, 0.);
        }
        for _ in 0..60 {
            show.frame(DT, live(1), true, false, false);
        }
        assert!(show.pose.mouth > 0.9);
        for _ in 0..60 {
            show.frame(
                DT,
                Heard {
                    viseme: 5,
                    mouth: 0.,
                    ..live(1)
                },
                true,
                false,
                false,
            );
        }
        assert!(show.pose.mouth < 0.0001);
    }

    #[test]
    fn leans_for_36_frames_retreats_for_18_and_waits_for_a_new_beat_after_danger() {
        let mut s = Show::default();
        for i in 1..=36 {
            s.frame(DT, live(1), true, false, false);
            assert!((s.pose.lean - i as f32 / 36.).abs() < 1e-5);
        }
        for i in 1..=18 {
            s.frame(DT, live(2), true, true, false);
            assert!((s.pose.lean - (1. - i as f32 / 18.)).abs() < 1e-5);
        }
        s.frame(DT, live(2), true, false, false);
        assert_eq!(s.pose.lean, 0.);
        s.frame(DT, live(3), true, false, false);
        assert!(s.pose.lean > 0.);
        s.stow();
        assert_eq!(s.pose.lean, 0.);
        assert!(!s.live);
    }
    #[test]
    fn looks_back_for_one_beat_in_eight_and_approaches_only_once() {
        let mut s = Show::default();
        let mut max_zoom: f32 = 0.;
        for n in 0..19 {
            for _ in 0..26 {
                s.frame(DT, live(n), true, false, false);
                max_zoom = max_zoom.max(s.zoom());
                assert_eq!(s.pose.turn > 0.9, n % 8 == 7);
            }
        }
        assert!(max_zoom > 0.99);
        assert!(s.frame(DT, Heard::default(), true, false, false));
        assert!(!s.frame(DT, Heard::default(), true, false, false));
        for _ in 0..60 {
            s.frame(DT, live(23), true, false, false);
            assert!(s.zoom() < 1e-5);
        }
    }
    #[test]
    fn full_train_keeps_shedding_paper_but_tunnel_and_blackout_hide_the_panel() {
        let mut s = Show::default();
        let mut emitted = 0;
        for n in 0..180 {
            let song = Heard {
                links: 4,
                ..live(n / 24)
            };
            emitted += usize::from(s.frame(DT, song, true, false, false));
        }
        assert_eq!(emitted, 4);
        for _ in 0..18 {
            s.frame(DT, live(8), true, false, true);
        }
        assert!(s.pose.lean < 1e-5);
        s.frame(DT, live(8), false, false, false);
        assert!(!s.live && !s.window());
        assert_eq!(s.pose.lean, 0.);
        assert_eq!(s.sheets.len(), 0);
    }
}
