//! 音を機器へ届ける。本体を待たせない。
//!
//! 本体は毎フレーム [`Speakers::pump`] を呼び、命令を [`Speakers::send`] で送り、印を
//! [`Speakers::pop_mark`] で受け取る。ミキサーは [`feeder`] が専用のスレッドで動かし、機器より
//! 少し先まで作って [`ring`] に入れる。機器の側は、リングから写すだけ。
//!
//! Windows は `device`(cpal)、ブラウザは `web`(AudioWorklet)。ほかの OS は音なし。
//! 時計と世代の決まりは docs/tech/audio.md にある。
mod calls;
#[cfg(windows)]
mod device;
#[cfg_attr(not(any(windows, target_arch = "wasm32")), allow(dead_code))]
mod feeder;
#[cfg(not(any(windows, target_arch = "wasm32")))]
mod mute;
#[cfg_attr(not(any(windows, target_arch = "wasm32")), allow(dead_code))]
mod ring;
pub(crate) mod songs;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(windows)]
use device::Outlet;
use feeder::Line;
#[cfg(not(any(windows, target_arch = "wasm32")))]
use mute::Outlet;
use sound::{Command, Mark, ScheduledCommand};
#[cfg(target_arch = "wasm32")]
use web::Outlet;

/// 機器の側から見た音の時計。数はどれも、機器のレートのフレーム。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    /// Optional device position projected onto the current drawing frame.
    pub presented: Option<u32>,
    pub rate: u32,
    /// 機器が取った数。32 ビットでひと回りする。音が途切れている間は進まない。
    pub taken: u32,
    /// ミキサーが作った数。印の位置([`Mark::frame`])の下 32 ビットと、同じ数え方。
    pub written: u32,
    /// 取られてから耳に届くまでの、機器が申告する遅れ。
    pub delay: u32,
    /// リングが空になった回数。
    pub gaps: u32,
    /// 機器の世代。1 から始まり、開き直すたびに1つ増える。`taken` と `written` は 0 に戻る。
    pub generation: u32,
}

pub struct Speakers {
    /// 音なしのときは無い。
    outlet: Option<Outlet>,
    line: Option<Line>,
    generation: u32,
    /// 機器が替わっても引き継ぐ設定。エンジンは本体が毎フレーム送り、曲の状態は
    /// 本体が世代を見て送り直すので、ここでは覚えない。
    kept: [Option<Command>; 3],
    /// 覚えた設定を、いまの機器へまだ伝えていない。
    owed: bool,
    trouble: Option<String>,
}

impl Speakers {
    /// すぐ戻る。音は、機器が開いてから出る。ブラウザでは `web/audio.js` の `enableAudio` のあと。
    pub fn new(mute: bool) -> Self {
        Self {
            outlet: (!mute).then(Outlet::new),
            line: None,
            generation: 0,
            kept: [None; 3],
            owed: false,
            trouble: None,
        }
    }

    /// 機器が開いたか、無くなったかを見る。毎フレーム、時計と印を読む前に1回呼ぶ。
    pub fn pump(&mut self) {
        if self.line.as_ref().is_some_and(|line| line.ring.closed()) {
            self.line = None;
        }
        while let Some(news) = self.outlet.as_mut().and_then(Outlet::opened) {
            match news {
                Ok(line) => self.connect(line),
                Err(reason) => self.trouble = Some(reason),
            }
        }
        if self.owed
            && let Some(line) = &self.line
        {
            let mut kept = self.kept.iter().flatten();
            self.owed = !kept.all(|&command| line.tell(now(command)));
        }
    }

    /// 前の機器の印は、ここで列ごと捨てる。
    fn connect(&mut self, line: Line) {
        self.line = Some(line);
        self.generation = self.generation.wrapping_add(1);
        self.owed = true;
        self.trouble = songs::trouble().or_else(calls::trouble);
    }

    /// 待たずに送る。機器が無いときと、列が満ちているときは false。音量などの設定だけは、
    /// そのときも覚えておき、あとで伝える。
    pub fn send(&mut self, order: ScheduledCommand) -> bool {
        let slot = match order.command {
            Command::Level(_) => Some(0),
            Command::BeatClick(_) => Some(1),
            Command::SnapWindow(_) => Some(2),
            _ => None,
        };
        let sent = self.line.as_ref().is_some_and(|line| line.tell(order));
        if let Some(slot) = slot {
            self.kept[slot] = Some(order.command);
            self.owed |= !sent;
        }
        sent
    }

    /// いまの機器の印を、作られた順に1つ取り出す。`Pause` などの前の印かどうかは、
    /// 印の世代を見て、受け取る側が決める。
    pub fn pop_mark(&mut self) -> Option<Mark> {
        self.line.as_ref()?.marks.try_recv().ok()
    }

    /// 機器が無いときは `None`。
    pub fn clock(&self) -> Option<Clock> {
        let Line { ring, rate, .. } = self.line.as_ref()?;
        // `taken` を先に読む。逆にすると、`written` を追い越して見えることがある。
        let taken = ring.taken();
        Some(Clock {
            #[cfg(target_arch = "wasm32")]
            presented: web::presented(),
            #[cfg(not(target_arch = "wasm32"))]
            presented: None,
            rate: *rate,
            taken,
            written: ring.written(),
            delay: ring.delay(),
            gaps: ring.gaps(),
            generation: self.generation,
        })
    }

    /// 機器を開けなかった理由。開けば消える。
    pub fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }
}

fn now(command: Command) -> ScheduledCommand {
    ScheduledCommand {
        id: None,
        when: sound::When::Now,
        command,
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::feeder::{Source, line};
    use super::ring::Tap;
    use super::*;
    use sound::{Levels, MarkKind, When};

    /// 試験が動かす機器で、`seconds` 秒ぶん鳴らす。
    fn play(source: &mut Source, tap: &mut Tap, seconds: f32) {
        let mut calls = (seconds * source.rate as f32) as usize / 480;
        source.run(|idle| {
            if idle {
                tap.pour(&mut [0.0; 960], 2, |x| x);
                calls -= 1;
            }
            calls > 0
        });
    }
    fn open(speakers: &mut Speakers, rate: u32) -> (Source, Tap) {
        let (line, source) = line(rate);
        let tap = Tap::new(line.ring.clone());
        speakers.connect(line);
        speakers.pump();
        (source, tap)
    }
    fn start(speakers: &mut Speakers, generation: u32) -> bool {
        speakers.send(now(Command::Start {
            generation: Some(generation),
        }))
    }

    #[test]
    fn a10_marks_of_a_lost_device_never_arrive() {
        let mut speakers = Speakers::new(true);
        assert!(!start(&mut speakers, 1) && speakers.clock().is_none());

        let (mut source, mut tap) = open(&mut speakers, 48_000);
        assert!(start(&mut speakers, 7));
        play(&mut source, &mut tap, 0.5);
        let old = speakers.clock().unwrap();
        assert_eq!((old.generation, old.rate, old.gaps), (1, 48_000, 0));
        assert!(old.taken > 20_000 && old.written >= old.taken);
        let first = speakers.pop_mark().unwrap();
        assert_eq!((first.frame, first.generation), (0, 7));

        // まだ読んでいない印を残したまま、機器が無くなる。
        source.ring.close();
        speakers.pump();
        assert!(speakers.clock().is_none() && speakers.pop_mark().is_none());
        assert!(!start(&mut speakers, 8), "機器が無い");

        let (mut source, mut tap) = open(&mut speakers, 44_100);
        assert_eq!(speakers.pop_mark(), None);
        let clock = speakers.clock().unwrap();
        assert_eq!((clock.generation, clock.rate), (2, 44_100));
        assert_eq!((clock.taken, clock.written), (0, 0));
        assert!(start(&mut speakers, 9));
        play(&mut source, &mut tap, 0.5);
        let marks: Vec<Mark> = std::iter::from_fn(|| speakers.pop_mark()).collect();
        assert!(matches!(marks[0].kind, MarkKind::Start { .. }) && marks[0].frame == 0);
        assert!(marks.iter().all(|mark| mark.generation == 9));
    }

    #[test]
    fn settings_reach_every_device() {
        let mut speakers = Speakers::new(true);
        let level = Command::Level(Levels::new(0.0, 0.5, 0.5));
        assert!(!speakers.send(now(Command::Level(Levels::default()))));
        assert!(!speakers.send(now(level)));
        assert!(!speakers.send(now(Command::BeatClick(false))));
        for _ in 0..2 {
            let (source, _tap) = open(&mut speakers, 48_000);
            let told: Vec<_> = std::iter::from_fn(|| source.order()).collect();
            assert_eq!(told, [now(level), now(Command::BeatClick(false))]);
            speakers.pump();
            assert_eq!(source.order(), None, "1回だけ");
        }
        // 列が満ちて送れなかった設定も、空いてから届く。
        let (source, _tap) = open(&mut speakers, 48_000);
        while speakers.send(now(Command::Release)) {}
        let window = Command::SnapWindow(0.05);
        assert!(!speakers.send(now(window)));
        while source.order().is_some() {}
        speakers.pump();
        assert!(std::iter::from_fn(|| source.order()).any(|order| order == now(window)));
    }

    #[test]
    fn done_marks_tell_where_a_command_took_effect() {
        let mut speakers = Speakers::new(true);
        let (mut source, mut tap) = open(&mut speakers, 48_000);
        assert!(speakers.send(ScheduledCommand {
            id: Some(5),
            when: When::Frame(1_000),
            command: Command::Stop { generation: None },
        }));
        play(&mut source, &mut tap, 0.1);
        let mark = speakers.pop_mark().unwrap();
        assert_eq!((mark.frame, mark.kind), (1_000, MarkKind::Done { id: 5 }));
    }

    /// 本物の機器で、時計が進むことだけを見る。音量は 0。機器の無い CI では回さない。
    #[cfg(windows)]
    #[test]
    #[ignore = "本物の音の機器が要る"]
    fn the_real_device_takes_frames() {
        use std::{thread::sleep, time::Duration, time::Instant};
        let mut speakers = Speakers::new(false);
        speakers.send(now(Command::Level(Levels::new(0.0, 0.0, 0.0))));
        let begun = Instant::now();
        while speakers.clock().is_none_or(|clock| clock.taken == 0) {
            assert!(begun.elapsed().as_secs() < 5, "{:?}", speakers.trouble());
            sleep(Duration::from_millis(10));
            speakers.pump();
        }
        let (before, at) = (speakers.clock().unwrap(), Instant::now());
        sleep(Duration::from_secs(2));
        let after = speakers.clock().unwrap();
        let seconds = f64::from(after.taken - before.taken) / f64::from(after.rate);
        let error = seconds - at.elapsed().as_secs_f64();
        println!("{after:?} error={error:.4}s");
        assert!(error.abs() < 0.05 && after.delay > 0 && after.gaps == 0);
    }
}
