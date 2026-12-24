//! 道と車は描画の時刻に補間する。計器と判定は最後に計算を終えた回の値でそろえる。
use super::Drive;
use crate::hud::{Fall, Gate, Hud, Look, Scene};
use rally::{Phase, lap::shown_mph, mishap::Cause};

impl Drive {
    pub(super) fn tunnel_left(&self) -> u16 {
        self.audio
            .tunnel_left()
            .map(|seconds| (seconds * self.race.tuning().hz).ceil() as u16)
            .unwrap_or_else(|| self.gate_ticks().saturating_sub(self.tunnel))
    }

    pub(super) fn gate_ticks(&self) -> u16 {
        let t = self.race.tuning();
        if self.race.last_passage().is_some_and(|p| p.success) {
            t.tunnel_ticks
        } else {
            t.miss_tunnel_ticks
        }
    }

    pub(crate) fn hud(&self) -> Hud {
        let race = &self.race;
        let (t, c, laps) = (race.tuning(), race.car(), race.laps());
        let look = Look::from(race.era());
        let scene = if self.ready {
            Scene::Ready
        } else if self.count > 0 {
            let beats = f64::from(self.count) * 3. / (super::COUNT_SECONDS * t.hz);
            Scene::Count {
                number: (beats.ceil() as u8).clamp(1, 3),
                guide: !self.resuming,
            }
        } else {
            match race.phase() {
                Phase::Countdown | Phase::Running => Scene::Drive,
                Phase::Blackout => {
                    let cause = race.last_mishap().expect("暗転に入った理由").cause;
                    Scene::Fall {
                        why: match cause {
                            Cause::Crash => Fall::Crash,
                            Cause::Fall => Fall::Drop,
                            Cause::Reset => Fall::Return,
                        },
                        dark: fade(cause.blackout(t).saturating_sub(c.blackout), c.blackout),
                    }
                }
                Phase::Finished if self.finish_time >= 2. => Scene::Finish {
                    warped: self.warped,
                },
                Phase::Tunnel | Phase::Finished => {
                    let p = race.last_passage().expect("通ったゲート");
                    Scene::Gate {
                        gate: Gate {
                            success: p.success,
                            lap: p.lap,
                            lap_millis: p.millis(),
                            mph: shown_mph(p.speed),
                            penalty_millis: (t.miss_penalty * 1000.).round() as u32,
                            from: Look::from(race.era_at(p.lap)),
                            next: (!p.last).then_some(look),
                        },
                        dark: if p.last {
                            1.
                        } else {
                            fade(self.tunnel, self.tunnel_left())
                        },
                    }
                }
            }
        };
        Hud {
            overlay_menu: false,
            transition: self.warp_info().2 || matches!(scene, Scene::Gate { .. }),
            comparison: self.comparison,
            live: self.on_air(),
            scatter: self.show.scatter(),
            traffic: {
                let (stage, live, pulse, band) = self.audio.music_view();
                crate::hud::Traffic::new(&self.race).music(stage, live, pulse, band)
            },
            gentle: self.start.gentle,
            audio_sync_ms: self.start.audio_sync_ms,
            assist_mode: match self.start.assist {
                rally::assist::Assist::Easy => 0,
                rally::assist::Assist::Normal => 1,
                rally::assist::Assist::Off => 2,
            },
            can_assist: self.ready && !self.start.trial().fixed_ghosts,
            new_best: self.best,
            best_lap: self.book.best(self.race.era()),
            look,
            scene,
            mph: shown_mph(c.v),
            target_mph: shown_mph(t.warp_speed),
            nitro: c.gauge as f32,
            tanks: t.gauge_max as u8,
            burn: f32::from(c.nitro_left) / f32::from(t.nitro_ticks.max(1)),
            lap: laps.number(),
            laps: t.laps,
            total_millis: laps
                .total_millis()
                .saturating_add((f64::from(laps.ticks()) * 1000. / t.hz).round() as u32),
            return_hint: race.reset_hint(),
            paused: self.paused,
        }
    }
}

// 復帰や時代の切り替えで映る場所が跳ぶので、最初から背景を覆う。出口で静かに戻す。
fn fade(elapsed: u16, left: u16) -> f32 {
    let duration = f32::from(elapsed.saturating_add(left)) * 0.25;
    (f32::from(left) / duration.clamp(1., 12.)).min(1.)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::start::Start;
    const DT: f32 = 1. / 60.;

    #[test]
    fn 時代ごとの試走でゲートの成否と時計と再挑戦を照合する() {
        for era in ["1980", "ancient", "modern", "near", "far"] {
            // 現代・近未来・超未来の道は、前へ進むグリップが少し強い。
            let nitro = if matches!(era, "modern" | "near" | "far") {
                98
            } else {
                97
            };
            for (name, mph) in [("gate-40", 88), ("gate-30", 87), ("nitro-110", nitro)] {
                let mut start = Start::load().unwrap();
                start.set("era", era).unwrap();
                start.set("scene", name).unwrap();
                start.set("laps", "1").unwrap();
                let mut d = Drive::new(start).unwrap();
                assert_eq!(d.hud().scene, Scene::Ready);
                d.begin();
                assert_eq!(
                    d.hud().scene,
                    Scene::Count {
                        number: 3,
                        guide: true
                    }
                );
                for _ in 0..600 {
                    d.advance(DT);
                    if d.race.phase() == Phase::Finished {
                        break;
                    }
                }
                let Scene::Gate { gate, .. } = d.hud().scene else {
                    panic!("ゲート未通過")
                };
                assert_eq!(gate.mph, mph);
                assert_eq!(gate.success, mph >= d.hud().target_mph);
                assert_eq!(gate.next, None);
                let total = gate.lap_millis + if gate.success { 0 } else { gate.penalty_millis };
                assert_eq!(d.hud().total_millis, total);
                for _ in 0..125 {
                    d.advance(DT);
                }
                assert_eq!(
                    d.hud().scene,
                    Scene::Finish {
                        warped: u32::from(gate.success)
                    }
                );
                d.begin();
                assert_eq!((d.hud().total_millis, d.warped), (0, 0));
            }
        }
    }

    #[test]
    fn 暗転中の時計は進み_ポーズ中は止まる() {
        let mut d = Drive::new(Start::load().unwrap()).unwrap();
        d.begin();
        while d.count > 0 {
            d.advance(DT);
        }
        d.key("KeyR", true);
        d.advance(DT);
        assert!(matches!(
            d.hud().scene,
            Scene::Fall {
                why: Fall::Return,
                ..
            }
        ));
        let before = d.hud().total_millis;
        for _ in 0..30 {
            d.advance(DT);
        }
        assert_eq!(d.hud().total_millis, before + 500);
        d.blur();
        d.advance(0.15);
        assert!(d.hud().paused);
        assert_eq!(d.hud().total_millis, before + 500);
        d.begin();
        assert!(matches!(d.hud().scene, Scene::Count { guide: false, .. }));
    }
}

#[cfg(test)]
mod settings_tests {
    use super::*;
    use crate::start::Start;
    #[test]
    fn 実際の設定キーの結果と変更できる場面を表示へ渡す() {
        let mut d = Drive::new(Start::load().unwrap()).unwrap();
        assert!(d.hud().can_assist);
        assert_eq!(d.hud().assist_mode, 0);
        d.key("KeyH", true);
        assert_eq!(d.hud().assist_mode, 1);
        d.key("KeyH", false);
        d.key("KeyL", true);
        assert!(d.hud().gentle);
        d.key("KeyL", false);
        d.ready = false;
        d.paused = true;
        assert!(!d.hud().can_assist);
        d.key("KeyH", true);
        assert_eq!(d.hud().assist_mode, 1);
        d.key("KeyL", true);
        assert!(!d.hud().gentle);
        d.best = true;
        assert!(d.hud().new_best);
    }
}
