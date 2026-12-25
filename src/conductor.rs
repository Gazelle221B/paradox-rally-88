//! 走りと音の受け渡し。音の印は発進、再開、トンネル出口の回だけを選ぶ。
//! 走っている間の1回は、音の速さや機器にかかわらず常に1/60秒。
mod calls;
mod music;
mod position;
#[cfg(test)]
mod tests;

use crate::speakers::Speakers;
use position::{Cue, Position};
use rally::{EventKind, Phase, Race, lap::Passage, mishap::Cause, track::Era};
use serde_json::{Value, json};
use sound::{
    Command, EngineState, ExitKind, GateInfo, HitKind, Mark, MarkKind, ScheduledCommand, Surface,
    When,
};
use std::collections::VecDeque;

pub const COUNT_SECONDS: f64 = 3. * 60. / sound::M0_BPM as f64;

pub struct Conductor {
    output: Speakers,
    pos: Position,
    time: f64,
    generation: u32,
    playing: bool,
    waiting_start: bool,
    count_started: Option<f64>,
    resuming: bool,
    paused: bool,
    launch: Option<Cue>,
    exit: Option<Cue>,
    beats: VecDeque<(u64, u64)>,
    beat: u64,
    lap_origin: u64,
    audio_lap: u8,
    origin_exit: Option<(u32, u64)>,
    meter: bool,
    next_click: f64,
    clicks_ms: VecDeque<f64>,
    dropped: u32,
    music: music::Music,
    calls: calls::Guide,
    seed: u64,
    songs: [u8; sound::library::LAPS],
    /// 曲を選んだときに読めていた曲と、何レース目か。
    shelf: u32,
    turn: u32,
    turns: u32,
    warp_exits: VecDeque<Value>,
}

impl Conductor {
    pub fn new(mute: bool, meter: bool) -> Self {
        Self {
            output: Speakers::new(mute),
            pos: Position::default(),
            time: 0.,
            generation: 0,
            playing: false,
            waiting_start: false,
            count_started: None,
            resuming: false,
            paused: false,
            launch: None,
            exit: None,
            beats: VecDeque::with_capacity(8),
            beat: 0,
            lap_origin: 0,
            audio_lap: 0,
            origin_exit: None,
            meter,
            next_click: 0.,
            clicks_ms: VecDeque::with_capacity(120),
            dropped: 0,
            music: music::Music::default(),
            calls: calls::Guide::default(),
            seed: 88,
            songs: [0; sound::library::LAPS],
            shelf: 0,
            turn: 0,
            turns: 0,
            warp_exits: VecDeque::with_capacity(32),
        }
    }

    fn order(&mut self, command: Command) {
        if !self.output.send(ScheduledCommand {
            command,
            id: None,
            when: When::Now,
        }) {
            self.dropped += 1;
        }
    }

    fn invalidate(&mut self) -> u32 {
        self.generation = self.generation.wrapping_add(1);
        self.launch = None;
        self.exit = None;
        self.beats.clear();
        self.music.invalidate();
        self.generation
    }

    /// キーを受けた時点では、音のワーカーがまだ用意できていないこともある。
    pub fn begin(&mut self, resume: bool) {
        self.playing = true;
        self.count_started = Some(self.time);
        self.resuming = resume;
        if resume && self.paused && !self.waiting_start && self.pos.device != 0 {
            self.order(Command::Resume);
        } else {
            self.waiting_start = true;
            if !resume {
                self.beat = 0;
                self.lap_origin = 0;
                self.audio_lap = 0;
                self.origin_exit = None;
                self.music = music::Music::default();
                self.calls = calls::Guide::default();
            }
            self.invalidate();
        }
        self.paused = false;
    }

    pub fn pause(&mut self) {
        if !self.playing || self.paused {
            return;
        }
        self.paused = true;
        let generation = Some(self.invalidate());
        if self.pos.device != 0 {
            self.order(Command::Pause { generation });
        }
    }

    pub fn stop(&mut self) {
        crate::speakers::songs::unpin_race();
        if !self.playing {
            return;
        }
        self.playing = false;
        self.waiting_start = false;
        self.count_started = None;
        let generation = Some(self.invalidate());
        if self.pos.device != 0 {
            self.order(Command::Stop { generation });
        }
    }

    pub fn update(&mut self, dt: f32, counting: bool, race: &Race, tunnel: u16, sync_ms: i16) {
        self.time += f64::from(dt);
        self.output.pump();
        self.restock(race);
        let Some(clock) = self.output.clock() else {
            if self.pos.device != 0 {
                self.invalidate();
                self.pos = Position::default();
                self.waiting_start = self.playing;
            }
            self.music
                .fallback(race, dt, self.playing && !self.paused && !counting);
            return;
        };
        // 自分で機器を止めたときは、次の取得までの時間を補間しない。
        let elapsed = if self.paused { 0. } else { f64::from(dt) };
        if self.pos.update(clock, elapsed, sync_ms) {
            self.invalidate();
            self.waiting_start = self.playing;
        }
        if self.waiting_start && !self.paused && self.may_connect(counting) {
            self.waiting_start = false;
            self.restore_silent_lap(race);
            self.order(Command::Lap {
                lap: self.audio_lap,
                origin: self.lap_origin,
                order: self.songs,
            });
            self.music.sent = None;
            for command in self
                .reconnect_commands(counting, race, tunnel)
                .into_iter()
                .flatten()
            {
                self.order(command);
            }
        }
        while let Some(mark) = self.output.pop_mark() {
            self.receive(mark, counting);
        }
        while let Some(&(frame, beat)) = self.beats.front() {
            if frame > self.pos.nearest {
                break;
            }
            self.heard_beat(frame, beat);
            self.beats.pop_front();
        }
        self.music.hear(self.pos.nearest, self.pos.gaps);
        if self.meter && self.playing && !self.paused && !counting && self.time >= self.next_click {
            // id には、命令を出すときの機器の位置を入れる。Done は実際に音が始まった位置。
            let at = self.pos.taken.saturating_sub(u64::from(self.pos.delay));
            let hit = Command::Hit {
                kind: HitKind::MeterClick,
                pan: 0.,
                gain: 0.25,
            };
            if !self.output.send(ScheduledCommand {
                command: hit,
                id: Some(at),
                when: When::Frame(self.pos.written),
            }) {
                self.dropped += 1;
            }
            self.next_click = self.time + 0.4;
        }
    }

    fn restore_silent_lap(&mut self, race: &Race) {
        // After a whole silent warp there is no device beat to preserve. Re-anchor
        // the current lap at the last heard beat, without inventing elapsed audio.
        if race.phase() == Phase::Running {
            let lap = race.laps().number().saturating_sub(1) as u8;
            if lap != self.audio_lap {
                self.audio_lap = lap;
                self.lap_origin = self.beat;
            }
        }
    }
    fn heard_beat(&mut self, frame: u64, beat: u64) {
        self.beat = beat;
        if self.exit.is_some_and(|cue| cue.frame == frame)
            && self.origin_exit != Some((self.generation, frame))
        {
            self.origin_exit = Some((self.generation, frame));
            self.lap_origin = beat;
            self.audio_lap = self.audio_lap.saturating_add(1).min(4);
        }
    }

    fn receive(&mut self, mark: Mark, counting: bool) {
        if !mark.is_current(self.generation) || self.paused {
            return;
        }
        self.music.receive(mark, self.pos.rate);
        // Exit は先の印として送られ、その後に手前の Count や Beat が届く。
        match mark.kind {
            MarkKind::Exit {
                kind: ExitKind::Start | ExitKind::Resume,
            } if counting => {
                self.launch = Some(Cue::new(mark.frame, &self.pos, self.time));
            }
            MarkKind::Exit {
                kind: ExitKind::WarpSuccess | ExitKind::WarpMiss,
            } => {
                self.exit = Some(Cue::new(mark.frame, &self.pos, self.time));
            }
            MarkKind::Plan {
                kind: ExitKind::WarpSuccess | ExitKind::WarpMiss,
                start_frame,
                ..
            } if counting => {
                // トンネル内の再開。3拍の後も、出口の印まではトンネル内を走れる。
                let frame = start_frame + (COUNT_SECONDS * f64::from(self.pos.rate)).ceil() as u64;
                self.launch = Some(Cue::new(frame, &self.pos, self.time));
            }
            MarkKind::Beat { beat, .. } => {
                if self.beats.len() == 8 {
                    self.beats.pop_front();
                }
                self.beats.push_back((mark.frame, beat));
            }
            MarkKind::Done { id } if self.meter && id < (1u64 << 49) => {
                if self.clicks_ms.len() == 120 {
                    self.clicks_ms.pop_front();
                }
                self.clicks_ms.push_back(
                    mark.frame.saturating_sub(id) as f64 * 1000. / f64::from(self.pos.rate),
                );
            }
            _ => {}
        }
    }

    pub fn count_left(&self) -> Option<f64> {
        // 準備を待つのは0.25秒まで。途中から音が来ても3へ巻き戻さない。
        let fallback = self
            .count_started
            .map(|start| (COUNT_SECONDS + 0.25 - (self.time - start)).clamp(0., COUNT_SECONDS));
        match (self.launch, fallback) {
            (Some(cue), Some(limit)) => Some(cue.remaining(&self.pos, self.time).min(limit)),
            (Some(cue), None) => Some(cue.remaining(&self.pos, self.time)),
            (None, value) => value,
        }
    }

    fn reconnect_commands(&self, counting: bool, race: &Race, tunnel: u16) -> [Option<Command>; 6] {
        let generation = self.generation;
        let count = counting
            && self
                .count_started
                .is_some_and(|start| self.time - start <= 0.25);
        if count && !self.resuming {
            return [
                Some(Command::Start {
                    generation: Some(generation),
                }),
                None,
                None,
                None,
                None,
                None,
            ];
        }
        let gate = (race.phase() == Phase::Tunnel)
            .then(|| race.last_passage())
            .flatten()
            .map(|p| Command::Gate(self.gate_info(race, p, tunnel)));
        let blend = self.reconnect_blend();
        [
            Some(Command::Continue {
                // Gate が先に出す印は、続く Pause より古い世代にする。
                generation: if count {
                    generation.wrapping_sub(1)
                } else {
                    generation
                },
                beat: self.beat,
            }),
            blend.map(|(kind, _)| Command::Blend(kind)),
            blend.map(|(_, progress)| Command::Progress(progress)),
            gate,
            count.then_some(Command::Pause {
                generation: Some(generation),
            }),
            count.then_some(Command::Resume),
        ]
    }

    fn may_connect(&self, counting: bool) -> bool {
        // 準備が間に合わなかった音は、無音で進めたカウントの後から合流する。
        !counting
            || self
                .count_started
                .is_some_and(|start| self.time - start <= 0.25)
    }

    pub fn tunnel_left(&self) -> Option<f64> {
        self.exit.map(|cue| cue.remaining(&self.pos, self.time))
    }

    /// Called on the first road frame, once per exit. Uses the output device clock.
    pub fn road_exit(&mut self, lap: u16, success: bool) {
        let Some(cue) = self.exit.take() else { return };
        if self.pos.rate == 0 {
            return;
        }
        if self.warp_exits.len() == 32 {
            self.warp_exits.pop_front();
        }
        self.warp_exits.push_back(json!({
            "id": self.warp_exits.back().and_then(|r| r["id"].as_u64()).unwrap_or(0) + 1,
            "frame": cue.frame, "heard": self.pos.heard, "rate": self.pos.rate,
            "deltaMs": (self.pos.heard as f64 - cue.frame as f64) * 1000. / f64::from(self.pos.rate),
            "generation": self.generation, "deviceGeneration": self.pos.device,
            "gaps": self.pos.gaps, "lap": lap, "success": success,
            "fallback": self.pos.nearest < cue.frame,
        }));
    }

    fn gate(&mut self, race: &Race, p: Passage, already: u16) {
        self.exit = None;
        self.order(Command::Gate(self.gate_info(race, p, already)));
    }

    fn gate_info(&self, race: &Race, p: Passage, already: u16) -> GateInfo {
        let t = race.tuning();
        let ticks = if p.success {
            t.tunnel_ticks
        } else {
            t.miss_tunnel_ticks
        };
        GateInfo {
            heard_frame: self.pos.heard,
            success: p.success,
            final_lap: p.last,
            wait: false,
            tunnel_secs: Some((f64::from(ticks.saturating_sub(already)) / t.hz) as f32),
        }
    }

    fn hit(&mut self, kind: HitKind, pan: f32) {
        self.order(Command::Hit {
            kind,
            pan,
            gain: 1.,
        });
    }

    pub fn events(&mut self, race: &Race, horn: bool) {
        self.music_orders(race);
        if self.pos.device == 0 {
            return;
        }
        if horn {
            self.hit(HitKind::Horn, 0.);
        }
        let pan = |n: f64| (-n as f32 * 0.15).clamp(-0.8, 0.8);
        for event in race.events() {
            if let Some((when, cue)) = self.calls.select(event.kind, self.time) {
                self.scheduled(when, Command::Call(cue), None);
            }
            match event.kind {
                EventKind::Gate(p) => self.gate(race, p, 0),
                EventKind::NitroFired => self.hit(HitKind::Nitro, 0.),
                EventKind::ScrapeStarted => self.hit(HitKind::WallScrape, pan(race.car().n)),
                EventKind::Mishap(m) if m.cause != Cause::Reset => {
                    self.hit(HitKind::WallCrash, pan(m.before.n))
                }
                _ => {}
            }
        }
    }

    pub fn engine(&mut self, race: &Race, throttle: f64) {
        if self.pos.device == 0 || !self.playing || self.paused {
            return;
        }
        let c = race.car();
        let road = race.track().road(race.era(), c.s);
        let surface = if c.off_road(&road) {
            Surface::Offroad
        } else if race.era() == Era::Ancient {
            Surface::Dirt
        } else if race.era() == Era::FarFuture {
            // 磁力で浮いた光の道。舗装のざらつきを抑える。
            Surface::Ice
        } else {
            Surface::Asphalt
        };
        self.order(Command::Engine(EngineState {
            active: race.phase() == Phase::Running,
            speed_mps: c.v as f32,
            rpm: 0.,
            throttle: throttle as f32,
            slip: if c.touching {
                0.9
            } else {
                (c.slip.abs() as f32 * 2.5).min(1.)
            },
            surface,
        }));
    }

    pub fn observe(&self, state: &mut Value) {
        self.music.observe(state);
        let p = &self.pos;
        let audio = json!({
            "audioGeneration": p.device, "marksGeneration": self.generation,
            "rate": p.rate, "taken": p.taken, "written": p.written, "delay": p.delay,
            "lapOrigin":self.lap_origin,"audioLap":self.audio_lap,
            "heard": p.heard, "gaps": p.gaps, "beat": self.beat,
            "warpExits": self.warp_exits,
            "launchFrame": self.launch.map(|c|c.frame), "exitFrame": self.exit.map(|c|c.frame),
            "songsLoaded": crate::speakers::songs::loaded_count(),
            "clicksMs": self.clicks_ms, "audioDropped": self.dropped, "audioError": self.output.trouble()
        });
        if let (Value::Object(state), Value::Object(audio)) = (state, audio) {
            state.extend(audio);
        }
    }
}
