//! Optional locally supplied prerecorded calls. Decoding happens before rendering.
use crate::deck::Clip;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Call {
    Link,
    Drive,
    Smash,
    Warp,
    Miss,
    Left,
    Right,
    Obstacle,
    Full,
    Finish,
    Paper,
    Scatter,
}
impl Call {
    pub const ALL: [Self; 12] = [
        Self::Link,
        Self::Drive,
        Self::Smash,
        Self::Warp,
        Self::Miss,
        Self::Left,
        Self::Right,
        Self::Obstacle,
        Self::Full,
        Self::Finish,
        Self::Paper,
        Self::Scatter,
    ];
    pub const fn name(self) -> &'static str {
        match self {
            Self::Link => "link",
            Self::Drive => "drive",
            Self::Smash => "smash",
            Self::Warp => "warp",
            Self::Miss => "miss",
            Self::Left => "left",
            Self::Right => "right",
            Self::Obstacle => "obstacle",
            Self::Full => "full",
            Self::Finish => "finish",
            Self::Paper => "paper",
            Self::Scatter => "scatter",
        }
    }
    fn effect(self) -> bool {
        matches!(self, Self::Paper | Self::Scatter)
    }
    fn priority(self) -> u8 {
        match self {
            Self::Finish => 5,
            Self::Obstacle | Self::Miss => 4,
            Self::Left | Self::Right | Self::Warp => 3,
            Self::Drive | Self::Full | Self::Smash | Self::Scatter => 2,
            _ => 1,
        }
    }
}
struct Recording {
    clip: Clip,
    gain: f32,
    mouth: Vec<u8>,
}
pub struct CallBank {
    clips: [Option<Recording>; 12],
}
impl CallBank {
    pub fn read(
        mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>, String>,
    ) -> Result<Self, String> {
        let mut clips = std::array::from_fn(|_| None);
        for cue in Call::ALL {
            let path = format!("voice/{}/01.ogg", cue.name());
            if let Some(bytes) = read(&path)? {
                if bytes.len() > 2 * 1024 * 1024 {
                    return Err(format!("{path}: clip exceeds 2 MiB"));
                }
                let clip = Clip::recording(&bytes).map_err(|e| format!("{path}: {e}"))?;
                let mut peak = 0_f32;
                let mut mouth = Vec::new();
                for start in (0..clip.frames()).step_by(960) {
                    let mut energy = 0.;
                    let count = (clip.frames() - start).min(960);
                    for f in start..start + count {
                        let x = clip.sample(f as f64)[0];
                        peak = peak.max(x.abs());
                        energy += x * x;
                    }
                    mouth.push(((energy / count as f32).sqrt() * 6. * 255.).min(255.) as u8);
                }
                clips[cue as usize] = Some(Recording {
                    clip,
                    gain: (0.4 / peak.max(0.001)).min(1.),
                    mouth,
                });
            }
        }
        Ok(Self { clips })
    }
}
#[derive(Clone, Copy)]
struct Playing {
    cue: Call,
    position: f64,
    age: u64,
}
#[derive(Default)]
struct Lane {
    active: Option<Playing>,
    last: [f32; 2],
    tail: [f32; 2],
    tail_left: u32,
}
impl Lane {
    fn clear(&mut self, rate: u32) {
        self.active = None;
        self.tail = self.last;
        self.tail_left = (rate / 200).max(1);
    }
    fn start(&mut self, cue: Call, rate: u32) -> bool {
        if self
            .active
            .is_some_and(|old| old.cue.priority() >= cue.priority())
        {
            return false;
        }
        self.clear(rate);
        self.active = Some(Playing {
            cue,
            position: 0.,
            age: 0,
        });
        true
    }
    fn sample(&mut self, bank: &CallBank, rate: u32) -> ([f32; 2], u8) {
        let fade = (rate / 200).max(1);
        let mut out = [0.; 2];
        let mut mouth = 0;
        if let Some(active) = &mut self.active {
            let clip = bank.clips[active.cue as usize]
                .as_ref()
                .expect("validated cue");
            let left =
                ((clip.clip.frames() as f64 - active.position) * f64::from(rate) / 48_000.).max(0.);
            let gain = (active.age as f32 / fade as f32).min(1.)
                * (left as f32 / fade as f32).min(1.)
                * clip.gain;
            out = clip.clip.sample(active.position).map(|x| x * gain);
            mouth = clip
                .mouth
                .get(active.position as usize / 960)
                .copied()
                .unwrap_or(0);
            active.position += 48_000. / f64::from(rate);
            active.age += 1;
            if active.position >= clip.clip.frames() as f64 {
                self.active = None;
                mouth = 0;
            }
        }
        if self.tail_left > 0 {
            for (x, tail) in out.iter_mut().zip(self.tail) {
                *x += tail * self.tail_left as f32 / fade as f32;
            }
            self.tail_left -= 1;
        }
        self.last = out;
        (out, mouth)
    }
}
#[derive(Default)]
pub(crate) struct Calls {
    bank: Option<Arc<CallBank>>,
    speech: Lane,
    paper: Lane,
}
impl Calls {
    pub fn available(&self) -> bool {
        self.bank.is_some()
    }
    pub fn set(&mut self, bank: Arc<CallBank>) {
        self.bank = Some(bank);
        self.speech = Lane::default();
        self.paper = Lane::default();
    }
    pub fn start(&mut self, cue: Call, rate: u32) -> bool {
        if !self
            .bank
            .as_ref()
            .is_some_and(|b| b.clips[cue as usize].is_some())
        {
            return false;
        }
        if cue.effect() {
            self.paper.start(cue, rate)
        } else {
            self.speech.start(cue, rate)
        }
    }
    pub fn clear(&mut self, rate: u32) {
        self.speech.clear(rate);
        self.paper.clear(rate);
    }
    pub fn sample(&mut self, rate: u32) -> ([f32; 2], u8) {
        let Some(bank) = &self.bank else {
            return ([0.; 2], 0);
        };
        let (voice, mouth) = self.speech.sample(bank, rate);
        let (paper, _) = self.paper.sample(bank, rate);
        (std::array::from_fn(|c| voice[c] + paper[c]), mouth)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, MarkKind, Mixer, When};
    fn bank() -> Arc<CallBank> {
        Arc::new(CallBank {
            clips: std::array::from_fn(|_| {
                Some(Recording {
                    // Constant numerical fixture, never saved or played through a device.
                    clip: Clip {
                        samples: vec![1000; 4800],
                        channels: 1,
                    },
                    gain: 1.,
                    mouth: vec![100; 5],
                })
            }),
        })
    }
    #[test]
    fn paths_and_missing_clips_are_optional_but_malformed_audio_is_rejected() {
        let mut requested = Vec::new();
        let bank = CallBank::read(|path| {
            requested.push(path.to_owned());
            Ok(None)
        })
        .unwrap();
        assert_eq!(requested.len(), 12);
        for (path, cue) in requested.iter().zip(Call::ALL) {
            assert_eq!(path, &format!("voice/{}/01.ogg", cue.name()));
        }
        assert!(bank.clips.iter().all(Option::is_none));
        assert!(CallBank::read(|_| Ok(Some(vec![0; 32]))).is_err());
    }
    #[test]
    fn priorities_do_not_overlap_speech_and_paper_has_no_mouth() {
        for rate in [44_100, 48_000] {
            let mut calls = Calls::default();
            calls.set(bank());
            assert!(calls.start(Call::Link, rate));
            for _ in 0..rate / 100 {
                calls.sample(rate);
            }
            assert!(!calls.start(Call::Link, rate));
            assert!(calls.start(Call::Paper, rate));
            assert!(calls.start(Call::Obstacle, rate));
            assert!(!calls.start(Call::Drive, rate));
            assert!(calls.start(Call::Finish, rate));
            let before = calls.speech.last[0];
            let (next, mouth) = calls.sample(rate);
            assert!((next[0] - before).abs() < 0.04);
            assert_eq!(mouth, 100);
            calls.clear(rate);
            for _ in 0..rate / 100 {
                calls.sample(rate);
            }
            assert_eq!(calls.sample(rate), ([0.; 2], 0));
            assert!(calls.start(Call::Scatter, rate));
            assert_eq!(calls.sample(rate).1, 0);
        }
    }
    #[test]
    fn playback_duration_and_mark_frame_follow_the_device_rate() {
        for rate in [44_100, 48_000] {
            let mut mixer = Mixer::new(rate);
            mixer.set_calls(bank());
            mixer.push(When::Frame(17), Command::Call(Call::Link));
            let mut block = [0.; 2];
            let mut starts = Vec::new();
            for _ in 0..rate / 5 {
                mixer.render(&mut block);
                starts.extend(
                    mixer
                        .take_marks()
                        .into_iter()
                        .filter(|m| matches!(m.kind, MarkKind::Call { .. })),
                );
            }
            assert_eq!(starts.len(), 1);
            assert_eq!(starts[0].frame, 17);
            assert_eq!(starts[0].kind, MarkKind::Call { cue: Call::Link });
            assert!(mixer.calls.speech.active.is_none());
            assert_eq!(mixer.calls.speech.last, [0.; 2]);
        }
    }
    #[test]
    fn pause_cancels_current_and_stale_frame_scheduled_speech() {
        let mut mixer = Mixer::new(48_000);
        mixer.set_calls(bank());
        mixer.push(When::Frame(100), Command::Call(Call::Finish));
        mixer.push(When::Now, Command::Call(Call::Link));
        mixer.push(When::Frame(50), Command::Pause { generation: None });
        mixer.render(&mut [0.; 800]);
        let starts: Vec<_> = mixer
            .take_marks()
            .into_iter()
            .filter(|m| matches!(m.kind, MarkKind::Call { .. }))
            .collect();
        assert_eq!(starts.len(), 1);
        assert_eq!(starts[0].kind, MarkKind::Call { cue: Call::Link });
        assert!(mixer.calls.speech.active.is_none());
        mixer.push(When::Now, Command::Resume);
        mixer.render(&mut [0.; 800]);
        assert!(
            !mixer
                .take_marks()
                .iter()
                .any(|m| matches!(m.kind, MarkKind::Call { .. }))
        );
    }
}
