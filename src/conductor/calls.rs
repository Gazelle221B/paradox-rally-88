//! 発声は表示と同じ出来事から選ぶ。聞き逃した予告を後から読まない。
use super::{Command, Conductor, EventKind, When};
use rally::{mishap::Cause, notes::Subject};
use sound::Call;

#[derive(Default)]
pub(super) struct Guide {
    last: Option<(Call, f64)>,
    awaiting_lean: bool,
}

impl Guide {
    pub(super) fn select(&mut self, event: EventKind, now: f64) -> Option<(When, Call)> {
        match event {
            EventKind::Traffic(t) if t.links.is_some() => {
                self.awaiting_lean = t.links == Some(3) && t.linked.is_some();
            }
            EventKind::Gate(_) | EventKind::Mishap(_) => self.awaiting_lean = false,
            _ => {}
        }
        let (when, cue) = match event {
            EventKind::Mishap(m) if m.cause == Cause::Crash => {
                return Some((When::Now, Call::Scatter));
            }
            EventKind::Finished => (When::Now, Call::Finish),
            EventKind::Gate(p) if !p.last => {
                (When::Now, if p.success { Call::Warp } else { Call::Miss })
            }
            EventKind::Traffic(t) if t.smashed.is_some() => (When::Snap, Call::Smash),
            EventKind::Traffic(t) if t.linked.is_some() => (
                When::Beat,
                match t.links {
                    Some(1) => Call::Link,
                    Some(4) => Call::Full,
                    _ => return None,
                },
            ),
            EventKind::Notice { start: true, note } => {
                let cue = match note.subject {
                    Subject::Corner(_) if note.side > 0. => Call::Left,
                    Subject::Corner(_) if note.side < 0. => Call::Right,
                    Subject::Corner(_) => return None,
                    Subject::Obstacle(_) => Call::Obstacle,
                };
                // 曲がり角や障害物が並ぶ区間で、同じ声を連呼しない。
                if self
                    .last
                    .is_some_and(|(last, t)| now - t < if last == cue { 3.2 } else { 1.05 })
                {
                    return None;
                }
                self.last = Some((cue, now));
                (When::Snap, cue)
            }
            _ => return None,
        };
        if matches!(cue, Call::Warp | Call::Miss) {
            self.last = None;
        }
        Some((when, cue))
    }
    // 3台目と危険の予告が重なったら予告を優先。身を乗り出した所で一度だけ喜ぶ。
    fn cheer(&mut self, lean: f32) -> bool {
        lean >= 0.25 && std::mem::take(&mut self.awaiting_lean)
    }
}

impl Conductor {
    pub(crate) fn movement(&mut self, lean: f32, paper: bool) {
        if !self.playing || self.paused || self.pos.device == 0 {
            return;
        }
        if self.calls.cheer(lean) {
            self.order(Command::Call(Call::Drive));
        }
        if paper {
            self.order(Command::Call(Call::Paper));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rally::{ghosts::Outcome, notes::Notice, track::Drift};
    #[test]
    fn guide_follows_the_sign_on_the_hud_and_never_replays_late() {
        let notice = |side, start| EventKind::Notice {
            start,
            note: Notice {
                s: 4.,
                side,
                train: false,
                subject: Subject::Corner(Drift::Tight),
            },
        };
        let mut g = Guide::default();
        assert_eq!(
            g.select(notice(1., true), 1.),
            Some((When::Snap, Call::Left))
        );
        assert_eq!(g.select(notice(-1., false), 1.3), None);
        assert_eq!(g.select(notice(-1., true), 1.6), None);
        assert_eq!(
            g.select(notice(-1., true), 2.4),
            Some((When::Snap, Call::Right))
        );
        assert_eq!(g.select(notice(-1., true), 4.5), None);
        assert_eq!(
            g.select(notice(1., true), 5.),
            Some((When::Snap, Call::Left))
        );
    }
    #[test]
    fn first_and_fourth_calls_follow_a_beat_and_third_waits_until_safe() {
        let mut g = Guide::default();
        for (n, call) in [None, Some(Call::Link), None, None, Some(Call::Full)]
            .into_iter()
            .enumerate()
        {
            let mut t = Outcome {
                links: Some(n),
                ..Default::default()
            };
            assert_eq!(g.select(EventKind::Traffic(t), 0.), None);
            t.linked = Some(0);
            assert_eq!(
                g.select(EventKind::Traffic(t), 0.),
                call.map(|cue| (When::Beat, cue))
            );
            assert!(!g.cheer(0.));
            assert_eq!(g.cheer(0.3), n == 3);
            assert!(!g.cheer(1.));
        }
    }
}
