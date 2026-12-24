//! リングを満たし続ける。ミキサーはここにいる。機器の呼び出しの外なので、少し遅れても音は切れない。
use super::ring::{FRAMES, HEAD, Ring};
use sound::{Command, Mark, Mixer, ScheduledCommand, When};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel};

/// 命令の列の長さ。
const ORDERS: usize = 256;
/// 印の列の長さ。あふれた分は、ミキサーの中の列で待つ。
const MARKS: usize = 64;
/// 1回に作る量。命令は、かたまりとかたまりの間で効く。
const CHUNK: usize = 128;
/// 機器より先に作っておく秒数。途切れるたびに `MOST` まで増やす。
const LEAD: f32 = 0.030;
const MOST: f32 = 0.17;
/// この秒数ぶん途切れずに作れたら、先に作る量を減らす。
const CALM: usize = 20;
/// 続けてこの回数休んだら、機器は取りに来ていない(0.2〜0.3 秒)。
const STUCK: u32 = 64;

/// Web で次に音を取るまでの時間と出力の遅れを引く。音切れからの回復中は削らない。
fn web_target(ahead: usize, lead: usize, mixer: &Mixer, delay: u32, gulp: usize) -> usize {
    // 3拍の途中で短くすると、ポーズ明けの最後の拍で途切れることがある。
    if mixer.is_counting_in() {
        return ahead.max(lead);
    }
    let limit = (mixer.sample_rate() / 10) as usize;
    if ahead > lead || delay == 0 || delay as usize >= limit || gulp == 0 || gulp >= lead {
        return ahead;
    }
    // 機器の申告値だけでは、次の取り出しと出力の時刻の揺れを賄えない(D-062)。
    // 1回取り出しても、次のまとめ読みの最後の1かたまり以外は残す。
    let pull = gulp.next_multiple_of(CHUNK);
    let minimum = (2 * pull - CHUNK).max(HEAD as usize + CHUNK);
    let budget = (limit - delay as usize).saturating_sub(pull + 2 * CHUNK);
    ahead.min(budget.max(minimum))
}

/// 開いている機器1つの、本体の側。
pub struct Line {
    orders: SyncSender<ScheduledCommand>,
    pub marks: Receiver<Mark>,
    pub ring: Arc<Ring>,
    pub rate: u32,
}
impl Line {
    /// 待たずに渡す。列が満ちていれば false。
    pub fn tell(&self, order: ScheduledCommand) -> bool {
        self.orders.try_send(order).is_ok()
    }
}

/// 同じ機器の、ミキサーの側。
pub struct Source {
    orders: Receiver<ScheduledCommand>,
    marks: SyncSender<Mark>,
    pub ring: Arc<Ring>,
    pub rate: u32,
    mixer: Box<Mixer>,
    backlog: Backlog,
    /// 列に入りきらなかった印。
    held: Option<Mark>,
}

/// 作るのをやめた理由。
#[derive(Debug, PartialEq, Eq)]
pub enum End {
    /// 本体が手を離した。
    Left,
    /// リングが閉じたか、`tend` がやめた。
    Closed,
}

pub fn line(rate: u32) -> (Line, Source) {
    let (sender, orders) = sync_channel(ORDERS);
    let (post, marks) = sync_channel(MARKS);
    let ring = Arc::new(Ring::new());
    let line = Line {
        orders: sender,
        marks,
        ring: ring.clone(),
        rate,
    };
    let mut mixer = match super::songs::tracks() {
        Some(songs) => Mixer::with_songs(rate, songs),
        None => Mixer::new(rate),
    };
    if let Some(bank) = super::calls::bank() {
        mixer.set_calls(bank);
    }
    let source = Source {
        orders,
        marks: post,
        ring,
        rate,
        mixer: Box::new(mixer),
        backlog: Backlog(Vec::with_capacity(ORDERS)),
        held: None,
    };
    (line, source)
}

impl Source {
    /// 終わるまで作る。`tend` は毎回呼ばれ、続けるかどうかを返す。`true` を渡されたときは、
    /// することが無いので、数ミリ秒休む。
    pub fn run(&mut self, mut tend: impl FnMut(bool) -> bool) -> End {
        let ring = self.ring.clone();
        let mut chunk = [0.0; CHUNK * 2];
        let [lead, most] = [LEAD, MOST].map(|seconds| (self.rate as f32 * seconds) as usize);
        // 最初は lead。途切れずに CALM 秒たった後だけ、1回分短くできる。
        // レートの低い機器でも、鳴り始める量までは作る。
        let floor = lead.saturating_sub(CHUNK).max(HEAD as usize + CHUNK);
        let (mut ahead, mut calm, mut gaps, mut naps) = (lead, 0, ring.gaps(), 0);
        loop {
            loop {
                match self.orders.try_recv() {
                    Ok(order) => self.backlog.add(order),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return End::Left,
                }
            }
            if ring.gaps() != gaps {
                gaps = ring.gaps();
                if self.mixer.lab_active() {
                    self.mixer.lighten();
                }
                ahead += ahead / 2;
                calm = 0;
            } else if calm > CALM * self.rate as usize {
                ahead -= ahead / 4;
                calm = 0;
            }
            let least = floor.max(ring.gulp() + lead / 2);
            ahead = ahead.min(most).max(least).min(FRAMES - CHUNK);
            // ブラウザが再開直後にまとめて取る分だけ増やす。通常の先読みには残さない。
            let filled = ring.filled();
            let target = if cfg!(target_arch = "wasm32") {
                web_target(ahead, lead, &self.mixer, ring.delay(), ring.gulp())
            } else {
                ahead
            };
            let idle = filled + CHUNK > target && filled >= ring.prime().min(FRAMES - CHUNK);
            if idle {
                naps += 1;
                if naps > STUCK {
                    self.backlog.forget_hits();
                }
            } else {
                naps = 0;
                // 作る直前まで渡さない。機器が止まっている間に、ミキサーの列をあふれさせないため。
                for order in self.backlog.0.drain(..) {
                    self.mixer.submit(order);
                }
                #[cfg(all(feature = "dev", target_arch = "wasm32"))]
                let timing = (self.mixer.lab_active(), super::web::now_ms());
                self.mixer.render(&mut chunk);
                #[cfg(all(feature = "dev", target_arch = "wasm32"))]
                ring.record(
                    timing.0 || self.mixer.lab_active(),
                    CHUNK,
                    super::web::now_ms() - timing.1,
                );
            }
            // 音より先に渡す。本体が、印の届いていない位置を聞くことが無いように。
            self.post_marks();
            if !idle {
                ring.push(&chunk);
                calm += CHUNK;
            }
            if ring.closed() || !tend(idle) {
                return End::Closed;
            }
        }
    }

    fn post_marks(&mut self) {
        while let Some(mark) = self.held.take().or_else(|| self.mixer.pop_mark()) {
            if let Err(TrySendError::Full(mark)) = self.marks.try_send(mark) {
                self.held = Some(mark);
                return;
            }
        }
    }

    #[cfg(test)]
    pub fn order(&self) -> Option<ScheduledCommand> {
        self.orders.try_recv().ok()
    }
}

/// 次に作るかたまりを待つ命令。同じ位置で上書きされる状態は、最後の1つだけ残す。
struct Backlog(Vec<ScheduledCommand>);

impl Backlog {
    fn add(&mut self, order: ScheduledCommand) {
        if let Some(state) = state(&order) {
            self.0.retain(|old| self::state(old) != Some(state));
        }
        if self.0.len() == ORDERS {
            match self.0.iter().position(is_hit) {
                Some(oldest) => self.0.remove(oldest),
                None => return,
            };
        }
        self.0.push(order);
    }

    /// 機器が止まっている間の単発の音は、あとでまとめて鳴らさない。
    fn forget_hits(&mut self) {
        self.0.retain(|order| !is_hit(order));
    }
}

/// 次のかたまりの頭で効く、状態の命令の種類。
fn state(order: &ScheduledCommand) -> Option<u8> {
    if order.when != When::Now || order.id.is_some() {
        return None;
    }
    match order.command {
        Command::Engine(_) => Some(0),
        Command::Level(_) => Some(1),
        Command::BeatClick(_) => Some(2),
        Command::SnapWindow(_) => Some(3),
        Command::Links(_) => Some(4),
        Command::Progress(_) => Some(5),
        Command::Shape { .. } => Some(6),
        _ => None,
    }
}

fn is_hit(order: &ScheduledCommand) -> bool {
    matches!(order.command, Command::Hit { .. } | Command::Call(_))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::super::ring::Tap;
    use super::*;
    use sound::{EngineState, HitKind, MarkKind};

    const GULP: usize = 480;

    fn order(id: Option<u64>, command: Command) -> ScheduledCommand {
        ScheduledCommand {
            id,
            when: When::Now,
            command,
        }
    }
    const START: Command = Command::Start {
        generation: Some(1),
    };
    const HIT: Command = Command::Hit {
        kind: HitKind::MeterClick,
        pan: 0.0,
        gain: 1.0,
    };

    #[test]
    fn stalled_device_forgets_old_directions_and_paper() {
        let mut backlog = Backlog(Vec::with_capacity(ORDERS));
        for command in [
            START,
            Command::Call(sound::Call::Left),
            Command::Call(sound::Call::Paper),
            HIT,
        ] {
            backlog.add(order(None, command));
        }
        backlog.forget_hits();
        assert_eq!(backlog.0.len(), 1);
        assert_eq!(backlog.0[0].command, START);
    }

    /// 試験が動かす機器。取った音を、取った数の位置に並べる。
    struct Device {
        tap: Tap,
        ring: Arc<Ring>,
        heard: Vec<f32>,
    }
    impl Device {
        fn new(line: &Line) -> Self {
            Self {
                tap: Tap::new(line.ring.clone()),
                ring: line.ring.clone(),
                heard: Vec::new(),
            }
        }
        fn take(&mut self, frames: usize) {
            let before = self.ring.taken();
            let mut out = vec![0.0; frames * 2];
            self.tap.pour(&mut out, 2, |x| x);
            let taken = (self.ring.taken() - before) as usize;
            assert!(out[taken * 2..].iter().all(|x| *x == 0.0));
            self.heard.extend(&out[..taken * 2]);
        }
    }

    /// 途切れない機器で聞こえるはずの音と印。
    fn expected(rate: u32, frames: usize) -> (Vec<f32>, Vec<Mark>) {
        let mut mixer = Mixer::new(rate);
        mixer.submit(order(None, START));
        let mut out = vec![0.0; frames * 2];
        mixer.render(&mut out);
        (out, mixer.take_marks())
    }

    #[test]
    fn a10_a_dry_ring_stops_the_clock_and_keeps_every_position() {
        for rate in [16_000, 44_100, 48_000] {
            let (line, mut source) = line(rate);
            assert!(line.tell(order(None, START)));
            let (mut device, mut seams) = (Device::new(&line), vec![0]);
            let (mut call, mut marks, mut leads) = (0, Vec::new(), [0; 2]);
            source.run(|idle| {
                marks.extend(line.marks.try_iter());
                if !idle {
                    return true;
                }
                call += 1;
                if call == 100 {
                    // 作る側が遅れて、機器が全部取ってしまう。
                    leads[0] = line.ring.filled();
                    device.take(leads[0] + GULP);
                    let stopped = line.ring.taken();
                    assert_eq!((line.ring.gaps(), stopped), (1, line.ring.written()));
                    device.take(GULP);
                    assert_eq!((line.ring.gaps(), line.ring.taken()), (1, stopped));
                    seams.push(stopped as usize);
                } else {
                    device.take(GULP);
                }
                if call == 101 {
                    leads[1] = line.ring.filled() + GULP;
                }
                call < 400
            });
            assert!(leads[1] > leads[0], "先に作る量が増える {leads:?}");
            assert_eq!(line.ring.gaps(), 1);

            let frames = line.ring.written() as usize;
            let (sound, wanted) = expected(rate, frames);
            assert!(wanted.len() > 5);
            assert_eq!(marks, wanted, "{rate}");
            for (at, (heard, wanted)) in device.heard.iter().zip(&sound).enumerate() {
                // 継ぎ目の前後の 128 フレームは、音量を上げ下げしている。
                if seams.iter().all(|seam| (at / 2).abs_diff(*seam) > 128) {
                    assert_eq!(heard, wanted, "{rate}: {}", at / 2);
                }
            }
        }
    }

    #[test]
    fn a10_a_device_that_does_not_come_makes_the_mixer_wait() {
        let (line, mut source) = line(48_000);
        assert!(line.tell(order(None, START)));
        let mut device = Device::new(&line);
        let (mut call, mut still, mut marks) = (0, 0, Vec::new());
        source.run(|idle| {
            marks.extend(line.marks.try_iter());
            if !idle {
                return true;
            }
            call += 1;
            match call {
                100 => still = line.ring.written(),
                // 機器は止まり、本体は送り続ける。
                101..1_100 => {
                    assert_eq!((line.ring.written(), line.ring.gaps()), (still, 0));
                    assert!(line.tell(order(None, Command::Engine(EngineState::default()))));
                    assert!(line.tell(order(Some(1), HIT)));
                    if call == 300 {
                        assert!(line.tell(order(
                            Some(2),
                            Command::Pause {
                                generation: Some(2)
                            }
                        )));
                    }
                }
                _ => device.take(GULP),
            }
            call < 1_200
        });
        assert_eq!(line.ring.gaps(), 0);
        let done: Vec<_> = marks
            .iter()
            .filter(|mark| matches!(mark.kind, MarkKind::Done { .. }))
            .collect();
        assert_eq!(done.len(), 1, "たまった単発の音は鳴らさない");
        assert_eq!(done[0].kind, MarkKind::Done { id: 2 });
        assert_eq!(
            done[0].frame,
            u64::from(still),
            "止まった位置のすぐ先で効く"
        );
        let (sound, _) = expected(48_000, still as usize);
        assert_eq!(device.heard[2 * 128..sound.len()], sound[2 * 128..]);
    }

    #[test]
    fn web_budget_covers_output_jitter_but_preserves_start_and_recovery() {
        for (rate, gulp, delay) in [(48_000, 481, 3072), (44_100, 441, 2823)] {
            let lead = (rate as f32 * LEAD) as usize;
            let mixer = Mixer::new(rate);
            let target = |ahead, delay| web_target(ahead, lead, &mixer, delay, gulp);
            let actual = target(lead, delay) / CHUNK * CHUNK;
            assert_eq!(actual, 2 * 512 - CHUNK);
            assert_eq!(target(lead - CHUNK, delay) / CHUNK * CHUNK, actual);
            assert!(actual >= HEAD as usize + CHUNK);
            assert_eq!(web_target(lead, lead, &mixer, delay, 0), lead);
            assert_eq!(target(lead, 0), lead);
            assert_eq!(target(lead, rate / 10), lead);
            assert_eq!(target(lead - CHUNK, 500), lead - CHUNK);
            assert_eq!(target(lead * 3 / 2, delay), lead * 3 / 2);
            assert_eq!(web_target(lead, lead, &mixer, delay, 1024), lead);
        }
        // 申告 64 ms でも、出力時刻からは最大約 80 ms の遅れを観測した。
        let mixer = Mixer::new(48_000);
        let actual = web_target(1440, 1440, &mixer, 3072, 481) / CHUNK * CHUNK;
        assert!(actual + 3840 <= 4800);
        assert_eq!(
            web_target(1440, 1440, &mixer, 4799, 128),
            HEAD as usize + CHUNK
        );
    }

    #[test]
    fn web_keeps_the_start_reserve_until_all_three_count_beats_have_played() {
        for (rate, gulp, delay) in [(48_000, 481, 3072), (44_100, 441, 2823)] {
            let mut mixer = Mixer::new(rate);
            let lead = (rate as f32 * LEAD) as usize;
            let frames = (3 * 60 * rate).div_ceil(mixer.song().bpm) as usize;
            let target = |m: &Mixer| web_target(lead - CHUNK, lead, m, delay, gulp);
            for command in [START, Command::Resume] {
                mixer.submit(order(None, command));
                mixer.render(&mut vec![0.; 2 * frames]);
                assert_eq!(target(&mixer), lead);
                assert_eq!(web_target(2 * lead, lead, &mixer, delay, gulp), 2 * lead);
                mixer.render(&mut [0.; 2]);
                assert!(target(&mixer) < lead - CHUNK);
                mixer.submit(order(None, Command::Pause { generation: None }));
                mixer.render(&mut [0.; 2 * CHUNK]);
            }
        }
    }

    #[test]
    fn resume_reserve_covers_a_burst_without_lengthening_normal_play() {
        for (rate, partial) in [(44_100, 0), (48_000, 57)] {
            let (line, mut source) = line(rate);
            let mut device = Device::new(&line);
            let mut initial = 0;
            let mut step = 0;
            source.run(|idle| {
                if !idle {
                    return true;
                }
                match step {
                    0 => {
                        initial = line.ring.filled();
                        if partial > 0 {
                            device.take(partial);
                        }
                        line.ring.set_prime(3072);
                    }
                    1 => {
                        assert!((3072..3072 + CHUNK).contains(&line.ring.filled()));
                        assert_eq!(line.ring.taken() as usize, partial);
                        line.ring.set_prime(0);
                        for _ in 0..16 {
                            device.take(CHUNK);
                        }
                        if partial > 0 {
                            device.take(CHUNK - partial);
                        }
                    }
                    _ => {
                        assert_eq!(line.ring.filled(), initial);
                        return false;
                    }
                }
                step += 1;
                true
            });
            assert_eq!(step, 2);
            assert_eq!(line.ring.gaps(), 0);
        }
    }

    #[test]
    fn stable_device_trims_one_chunk_and_a_gap_increases_the_lead() {
        let (line, mut source) = line(48_000);
        let mut device = Device::new(&line);
        let (mut initial, mut stable, mut recovery) = (0, 0, 0);
        source.run(|idle| {
            if idle {
                let available = line.ring.filled();
                if initial == 0 {
                    initial = available;
                } else if stable == 0 && line.ring.taken() as usize > (CALM + 1) * 48_000 {
                    stable = available;
                    device.take(available + CHUNK);
                    return true;
                } else if stable > 0 {
                    recovery = available;
                    return false;
                }
                device.take(CHUNK);
            }
            true
        });
        assert_eq!(stable + CHUNK, initial);
        assert_eq!(line.ring.gaps(), 1);
        assert!(recovery > initial);
    }

    #[test]
    fn marks_wait_for_a_busy_reader_in_order() {
        let (line, mut source) = line(48_000);
        let mut device = Device::new(&line);
        let (mut sent, mut call) = (0, 0);
        source.run(|idle| {
            if idle {
                device.take(GULP);
                call += 1;
                if sent < 200 {
                    assert!(line.tell(order(Some(sent), HIT)));
                    sent += 1;
                }
            }
            call < 300
        });
        let mut marks: Vec<Mark> = line.marks.try_iter().collect();
        assert_eq!(marks.len(), MARKS);
        source.run(|_| {
            marks.extend(line.marks.try_iter());
            marks.len() < 200
        });
        let ids = marks.iter().map(|mark| match mark.kind {
            MarkKind::Done { id } => id,
            other => panic!("{other:?}"),
        });
        assert!(ids.eq(0..200));
    }

    #[test]
    fn a_full_backlog_gives_up_hits_first() {
        let mut backlog = Backlog(Vec::new());
        backlog.add(order(None, START));
        for id in 0..ORDERS as u64 {
            backlog.add(order(Some(id), HIT));
        }
        backlog.add(order(None, Command::Pause { generation: None }));
        assert_eq!(backlog.0.len(), ORDERS);
        assert_eq!(backlog.0[0].command, START);
        assert_eq!(backlog.0[1].id, Some(2));
        assert_eq!(
            backlog.0[ORDERS - 1].command,
            Command::Pause { generation: None }
        );
    }

    #[test]
    fn both_ends_can_finish() {
        let (first, mut source) = line(48_000);
        first.ring.close();
        assert_eq!(source.run(|_| true), End::Closed);
        let (second, mut source) = line(48_000);
        drop(second);
        assert_eq!(source.run(|_| true), End::Left);
    }
}
