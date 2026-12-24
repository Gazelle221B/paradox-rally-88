//! 32ビットで一周する機器の時計を延ばす。発音したとみなす位置を求める。
use crate::speakers::Clock;

#[derive(Debug, Default)]
pub(super) struct Position {
    pub device: u32,
    pub taken: u64,
    pub written: u64,
    pub rate: u32,
    pub delay: u32,
    pub gaps: u32,
    smooth: f64,
    stalled: f64,
    pub heard: u64,
    pub nearest: u64,
}

impl Position {
    /// 新しい機器なら true。機器をまたいで時刻の差を取らない。
    pub fn update(&mut self, c: Clock, dt: f64, sync_ms: i16) -> bool {
        let changed = self.device != c.generation;
        let old = if changed { 0 } else { self.taken };
        let delta = c.taken.wrapping_sub(old as u32);
        self.taken = old + u64::from(delta);
        self.written = self.taken + u64::from(c.written.wrapping_sub(c.taken));
        self.rate = c.rate;
        self.device = c.generation;
        self.delay = c.delay;
        let hz = f64::from(c.rate);
        self.stalled = if changed || delta != 0 {
            0.
        } else {
            self.stalled + dt
        };
        let estimate = self.smooth + dt * hz;
        let error = self.taken as f64 - estimate;
        let next = if changed || c.gaps != self.gaps || (delta != 0 && error.abs() > hz * 0.05) {
            self.taken as f64
        } else if delta == 0 {
            if self.stalled <= 0.05 {
                estimate
            } else {
                self.smooth
            }
        } else {
            estimate + 0.1 * error
        };
        self.smooth = if changed { next } else { next.max(self.smooth) };
        self.gaps = c.gaps;
        // getOutputTimestamp includes the output path. Subtracting delay a
        // second time here would make the music indicators lag the sound.
        let heard = c
            .presented
            .map(|p| c.taken.wrapping_sub(p))
            .filter(|&age| age <= c.rate / 2)
            .map_or_else(
                || (self.smooth.round() as u64).saturating_sub(u64::from(c.delay)),
                |age| self.taken.saturating_sub(u64::from(age)),
            );
        // 正の補正なら光を遅らせる。機器が示す時刻と、音を作る位置はそのままにする。
        let offset = (hz * f64::from(sync_ms) / 1000.).round() as i64;
        let heard = heard.saturating_add_signed(-offset);
        self.heard = if changed {
            heard
        } else {
            heard.max(self.heard)
        };
        // 描画の最寄りの回。長く止まった分を先読みには使わない。
        self.nearest = self.heard + (dt.min(1. / 30.) * 0.5 * hz).round() as u64;
        changed
    }
}

/// 音が来ないときに、走りまで止めない。予定から0.25秒後を上限にする。
#[derive(Clone, Copy, Debug)]
pub(super) struct Cue {
    pub frame: u64,
    deadline: f64,
}

impl Cue {
    pub fn new(frame: u64, position: &Position, now: f64) -> Self {
        let left = frame.saturating_sub(position.heard) as f64 / f64::from(position.rate);
        Self {
            frame,
            deadline: now + left + 0.25,
        }
    }

    pub fn remaining(self, position: &Position, now: f64) -> f64 {
        let left = self.frame.saturating_sub(position.nearest) as f64 / f64::from(position.rate);
        left.min((self.deadline - now).max(0.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn clock(taken: u32) -> Clock {
        Clock {
            presented: None,
            rate: 48000,
            taken,
            written: taken.wrapping_add(2048),
            delay: 480,
            gaps: 0,
            generation: 1,
        }
    }

    #[test]
    fn sync_shifts_visual_marks_once_on_both_clocks_and_keeps_the_device_grid() {
        for rate in [44_100, 48_000] {
            for presented in [None, Some(rate - 480)] {
                let c = Clock {
                    rate,
                    presented,
                    ..clock(rate)
                };
                for ms in [-100, 0, 10, 200] {
                    let mut p = Position::default();
                    p.update(c, 0., ms);
                    assert_eq!(
                        p.heard,
                        (i64::from(rate - 480) - i64::from(ms) * i64::from(rate) / 1000) as u64
                    );
                    assert_eq!(p.nearest, p.heard);
                    assert_eq!(p.taken, u64::from(rate));
                    assert_eq!(p.written, u64::from(rate + 2048));
                    let previous = p.heard;
                    p.update(c, 0., 200);
                    assert_eq!(p.heard, previous);
                    p.update(
                        Clock {
                            generation: 2,
                            ..clock(64)
                        },
                        0.,
                        200,
                    );
                    assert_eq!(p.heard, 0);
                }
            }
        }
    }

    #[test]
    fn device_timestamp_crosses_wrap_once_and_never_rewinds() {
        let mut p = Position::default();
        p.update(
            Clock {
                presented: Some(u32::MAX - 930),
                ..clock(u32::MAX - 128)
            },
            0.,
            0,
        );
        let first = p.heard;
        assert_eq!(first, u64::from(u32::MAX - 930));
        p.update(
            Clock {
                presented: Some(u32::MAX - 1030),
                ..clock(128)
            },
            0.005,
            0,
        );
        assert_eq!(p.heard, first);
        p.update(
            Clock {
                presented: Some(36),
                ..clock(1024)
            },
            0.016,
            0,
        );
        assert_eq!(p.heard, (1 << 32) + 36);
        p.update(
            Clock {
                presented: Some(10_000),
                ..clock(2_048)
            },
            0.016,
            0,
        );
        assert!(p.heard > (1 << 32) + 36 && p.heard <= p.taken);
    }

    #[test]
    fn 一周する手前でも作った位置と聞こえた位置が合う() {
        let mut p = Position::default();
        assert!(p.update(clock(u32::MAX - 255), 0., 0));
        assert_eq!(p.written, (1 << 32) + 1792);
        assert!(!p.update(clock(544), 1. / 60., 0));
        assert_eq!(p.taken, (1 << 32) + 544);
        assert_eq!(p.heard, (1 << 32) + 64);
        assert_eq!(p.nearest, p.heard + 400);
        assert!(p.update(
            Clock {
                generation: 2,
                ..clock(64)
            },
            1. / 60.,
            0
        ));
        assert_eq!(p.heard, 0);
        assert_eq!(p.taken, 64);
    }
    #[test]
    fn 描画が速くても機器の取得の間を埋めて逆行しない() {
        for quantum in [480, 1024] {
            for fps in [60., 144., 165., 240.] {
                let mut p = Position::default();
                let mut sum = 0.;
                let mut count = 0;
                let mut previous = 0;
                for i in 0..(fps as u32 * 20) {
                    let time = f64::from(i) / fps + 0.00137;
                    let taken = ((time * 48000.) as u32 / quantum + 1) * quantum;
                    p.update(
                        Clock {
                            delay: quantum,
                            ..clock(taken)
                        },
                        1. / fps,
                        0,
                    );
                    assert!(p.heard >= previous);
                    if i > fps as u32 * 5 {
                        let lag = (time * 48000. - p.heard as f64) / 48.;
                        sum += lag;
                        count += 1;
                        assert!((p.heard - previous) as f64 <= 48000. / fps * 1.25 + 1.);
                    }
                    previous = p.heard;
                }
                let lag = sum / f64::from(count);
                assert!(
                    lag.abs() < f64::from(quantum) / 96. + 4.,
                    "{quantum} / {fps} Hz lag {lag}"
                );
            }
        }
    }

    #[test]
    fn 音が止まったら予定の四分の一秒後までに出る() {
        let mut p = Position::default();
        p.update(clock(960), 0., 0);
        let cue = Cue::new(p.heard + 48000, &p, 0.);
        for _ in 0..120 {
            p.update(clock(960), 1. / 60., 0);
        }
        assert!((480..=2880).contains(&p.heard));
        let stopped = p.heard;
        p.update(clock(960), 1. / 60., 0);
        assert_eq!(p.heard, stopped);
        assert!(cue.remaining(&p, 1.24) > 0.);
        assert_eq!(cue.remaining(&p, 1.25), 0.);
    }
}
