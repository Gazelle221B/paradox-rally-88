//! Heard-time music indicators and bounded measurement records.
use super::*;
use crate::speakers::songs;
const LINK_ID: u64 = 1 << 50;
const LIVE_ID: u64 = 1 << 49;
fn now() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.performance())
            .map_or(0., |p| p.now())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_secs_f64()
            * 1000.
    }
}
#[derive(Default)]
pub(super) struct Music {
    pub sent: Option<(u8, bool, [u8; sound::library::ERAS])>,
    stage: u8,
    mouth: u8,
    viseme: u8,
    phase: f32,
    silent_seconds: f64,
    live: bool,
    pulse: f32,
    band: f32,
    frame: u64,
    length: u32,
    serial: u64,
    seq: u64,
    pending: Vec<Mark>,
    links: VecDeque<Value>,
    beats: VecDeque<Value>,
    calls: VecDeque<Value>,
    blend_lap: u16,
    blend_start: f64,
    progress: f32,
    shape: Option<(bool, bool)>,
    last_break: Option<u64>,
}
impl Music {
    pub fn invalidate(&mut self) {
        self.pending.clear();
        self.mouth = 0;
        self.viseme = 0;
        self.last_break = None;
        self.band = 0.;
        self.sent = None;
        self.shape = None;
        for row in &mut self.links {
            if row["heardAt"].is_null() {
                row["interrupted"] = json!(true);
            }
        }
    }
    pub fn fallback(&mut self, race: &Race, dt: f32, active: bool) {
        let links = race.fleet().map_or(0, |f| f.train.links.len() as u8);
        let live = race.fleet().is_some_and(|f| f.train.overdrive);
        self.silent_step(links, live, dt, active);
    }
    fn silent_step(&mut self, links: u8, live: bool, dt: f32, active: bool) {
        self.mouth = 0;
        self.viseme = 0;
        self.band = 0.;
        if !active {
            return;
        }
        let period = 60. / f64::from(sound::M0_BPM);
        let before = (self.silent_seconds / period).floor() as u64;
        self.silent_seconds += f64::from(dt.max(0.));
        let after = (self.silent_seconds / period).floor() as u64;
        if after > before {
            self.serial += after - before;
            self.stage = links;
            self.live = live;
        }
        self.phase = (self.silent_seconds / period).fract() as f32;
        self.pulse = (1. - self.phase * 4.).clamp(0., 1.);
    }
    pub fn receive(&mut self, m: Mark, rate: u32) {
        match m.kind {
            MarkKind::Beat { next_len, .. } => {
                self.length = next_len;
                self.pending.push(m);
            }
            MarkKind::Stage { .. }
            | MarkKind::BandStep { .. }
            | MarkKind::Viseme { .. }
            | MarkKind::Mouth { .. }
            | MarkKind::Call { .. } => self.pending.push(m),
            MarkKind::Done { id } if id & LIVE_ID != 0 && id & LINK_ID == 0 => self.pending.push(m),
            _ => {}
        }
        match m.kind {
            MarkKind::Done { id } if id & LINK_ID != 0 => {
                if let Some(r) = self.links.iter_mut().find(|r| r["id"].as_u64() == Some(id)) {
                    r["commandFrame"] = json!(m.frame);
                    r["rate"] = json!(rate);
                    r["limitFrames"] = json!(self.length);
                }
                if self.last_break == Some(m.frame) {
                    self.response(m.frame, true);
                }
            }
            MarkKind::Break => {
                self.last_break = Some(m.frame);
                self.response(m.frame, true);
            }
            MarkKind::Stage { .. } => self.response(m.frame, false),
            _ => {}
        }
    }
    fn response(&mut self, frame: u64, drop: bool) {
        for r in &mut self.links {
            if r["responseFrame"].is_null()
                && !r["cancelled"].as_bool().unwrap_or(false)
                && r["closedAt"].is_null()
                && !r["interrupted"].as_bool().unwrap_or(false)
                && r["commandFrame"]
                    .as_u64()
                    .is_some_and(|f| if drop { f == frame } else { f <= frame })
                && r["kind"].as_str() == Some(if drop { "decrease" } else { "increase" })
            {
                r["responseFrame"] = json!(frame);
            }
        }
    }
    pub fn hear(&mut self, nearest: u64, gaps: u32) {
        let at = now();
        self.pending.sort_by_key(|m| m.frame);
        let n = self.pending.partition_point(|m| m.frame <= nearest);
        for m in self.pending.drain(..n) {
            match m.kind {
                MarkKind::Beat { next_len, .. } => {
                    self.frame = m.frame;
                    self.length = next_len;
                    self.serial += 1;
                    if cfg!(any(feature = "dev", test)) {
                        close_grid(&mut self.links, m.frame, m.generation);
                        self.beats.push_back(json!({"id":self.serial,"frame":m.frame,"presentedAt":at,"generation":m.generation,"paused":false,"gaps":gaps}));
                        if self.beats.len() > 64 {
                            self.beats.pop_front();
                        }
                    }
                }
                MarkKind::Stage { links } => self.stage = links,
                MarkKind::Call { cue } => {
                    if self.calls.len() == 32 {
                        self.calls.pop_front();
                    }
                    self.calls.push_back(
                        json!({"cue":cue.name(),"frame":m.frame,"generation":m.generation}),
                    );
                }
                MarkKind::Mouth { level } => self.mouth = level,
                MarkKind::Viseme { shape } => self.viseme = shape.min(19),
                MarkKind::BandStep { position } => {
                    self.band = f32::from(position) / f32::from(u16::MAX)
                }
                MarkKind::Done { id } if id & LIVE_ID != 0 && id & LINK_ID == 0 => {
                    self.live = id & 1 != 0
                }
                _ => {}
            }
        }
        for r in &mut self.links {
            if r["heardAt"].is_null() && r["responseFrame"].as_u64().is_some_and(|f| f <= nearest) {
                r["heardAt"] = json!(at);
            }
        }
        self.phase = if self.length == 0 {
            0.
        } else {
            (nearest.saturating_sub(self.frame) as f32 / self.length as f32).clamp(0., 1.)
        };
        self.pulse = if self.length == 0 {
            0.
        } else {
            (1. - nearest.saturating_sub(self.frame) as f32 / (self.length as f32 * 0.25))
                .clamp(0., 1.)
        };
    }
    pub fn observe(&self, v: &mut Value) {
        v["viseme"] = json!(self.viseme);
        v["mouth"] = json!(f32::from(self.mouth) / 255.);
        v["beatPhase"] = json!(self.phase);
        v["vocalStage"] = json!(self.stage);
        v["liveOverdrive"] = json!(self.live);
        v["beatFrame"] = json!(self.frame);
        v["beatLength"] = json!(self.length);
        v["beatSerial"] = json!(self.serial);
        v["bandPosition"] = json!(self.band);
        v["heardCalls"] = json!(self.calls);
        #[cfg(feature = "dev")]
        {
            v["musicLinks"] = json!(self.links);
            v["musicBeats"] = json!(self.beats);
        }
    }
}
impl Conductor {
    pub(super) fn reconnect_blend(&self) -> Option<(sound::BlendKind, f32)> {
        (self.music.blend_lap == u16::from(self.audio_lap) + 1 && self.music.blend_lap > 0).then(
            || {
                (
                    transition(self.seed, self.music.blend_lap),
                    self.music.progress,
                )
            },
        )
    }
    /// レースごとに曲を替える。計測用の走りだけは、いつも同じ曲にする。
    pub fn setlist(&mut self, seed: u64, race: &Race) {
        self.seed = seed;
        self.turn = self.turns;
        self.turns += u32::from(!race.trial().fixed_ghosts);
        self.shelf = songs::loaded();
        self.songs = self.plan(race);
        songs::protect(self.songs);
    }
    fn plan(&self, race: &Race) -> [u8; sound::library::LAPS] {
        let eras = std::array::from_fn(|i| race.era_at(i as u16 + 1));
        let songs = songs::plan(self.shelf, self.turn, eras);
        if race.trial().fixed_ghosts {
            return [songs[0]; sound::library::LAPS];
        }
        songs
    }
    /// 走っている間に読めた曲を、まだ混ざり始めていない周に入れる。
    pub(super) fn restock(&mut self, race: &Race) {
        let loaded = songs::loaded();
        if loaded == self.shelf {
            return;
        }
        self.shelf = loaded;
        let next = self.plan(race);
        let kept = if self.playing && !self.waiting_start {
            usize::from(self.audio_lap) + 2
        } else {
            0
        };
        for (slot, song) in self.songs.iter_mut().zip(next).skip(kept) {
            *slot = song;
        }
        songs::protect(self.songs);
        if self.playing && self.pos.device != 0 {
            self.order(Command::Songs(self.songs));
        }
    }
    pub(crate) fn passenger(&self) -> crate::buddy::Heard {
        crate::buddy::Heard {
            viseme: self.music.viseme,
            serial: self.music.serial,
            phase: self.music.phase,
            mouth: if self.paused || !self.playing {
                0.
            } else {
                f32::from(self.music.mouth) / 255.
            },
            links: self.music.stage,
            live: self.music.live,
        }
    }
    pub fn music_view(&self) -> (u8, bool, f32, f32) {
        (
            self.music.stage,
            self.music.live,
            self.music.pulse,
            self.music.band,
        )
    }
    pub(super) fn scheduled(&mut self, when: When, command: Command, id: Option<u64>) {
        if !self.output.send(ScheduledCommand { when, command, id }) {
            self.dropped += 1;
        }
    }
    pub(super) fn music_orders(&mut self, race: &Race) {
        if self.pos.device == 0 || !self.playing || self.paused {
            return;
        }
        let fleet = race.fleet();
        let links = fleet.map_or(0, |f| f.train.links.len() as u8);
        let live = fleet.is_some_and(|f| f.train.overdrive);
        let mut cars = [0; sound::library::ERAS];
        if let Some(f) = fleet {
            for &id in &f.train.links {
                cars[songs::motif(race.ghost_era(id))] += 1;
            }
        }
        let state = (links, live, cars);
        let old = self.music.sent;
        if old.map(|s| s.0) != Some(links) {
            self.music.seq += 1;
            let id = LINK_ID | self.music.seq;
            if cfg!(any(feature = "dev", test)) && old.is_some() {
                self.music.links.push_back(json!({
                    "id":id, "generation":self.generation, "requestAt":now(), "commandFrame":null,
                    "responseFrame":null, "heardAt":null, "rate":self.pos.rate,
                    "limitFrames":self.music.length, "cancelled":false,
                    "from":old.map(|s| s.0), "to":links,
                    "kind":if old.is_some_and(|o|o.0>links){"decrease"}else{"increase"}
                }));
                if self.music.links.len() > 64 {
                    self.music.links.pop_front();
                }
            }
            self.scheduled(When::Now, Command::Links(links), Some(id));
        }
        if old.map(|s| s.1) != Some(live) {
            self.music.seq += 1;
            self.scheduled(
                When::Beat,
                Command::Overdrive(live),
                Some(LIVE_ID | (self.music.seq << 1) | u64::from(live)),
            );
        }
        if old.map(|s| s.2) != Some(cars) {
            self.scheduled(When::Beat, Command::Motif(cars), None);
        }
        self.music.sent = Some(state);
        let section = race.track().section(race.car().s);
        let shape = (section.zone.bowl, section.zone.final_straight);
        if self.music.shape != Some(shape) {
            self.music.shape = Some(shape);
            self.scheduled(
                When::Beat,
                Command::Shape {
                    depth: if shape.0 { 1. } else { 0. },
                    open: if shape.0 { 0.25 } else { 1. },
                },
                None,
            );
        }
        let lap = race.laps().number();
        if race.phase() == Phase::Running
            && lap < race.tuning().laps
            && shape.1
            && race.car().v >= 80. * rally::tuning::MPH
        {
            if self.music.blend_lap != lap {
                self.music.blend_lap = lap;
                self.music.blend_start = race.car().s;
                self.music.progress = 0.;
                let kind = transition(self.seed, lap);
                self.scheduled(When::Beat, Command::Blend(kind), None);
            }
            let left = section.start + section.length - self.music.blend_start;
            let progress = if left > 0. {
                ((race.car().s - self.music.blend_start) / left * 0.5) as f32
            } else {
                0.5
            };
            self.music.progress = self.music.progress.max(progress.clamp(0., 0.5));
            self.order(Command::Progress(self.music.progress));
        }
    }
}

/// Only a proven round trip is a cancellation. A missing response for a net
/// change remains incomplete and cannot be matched with a later beat.
fn close_grid(rows: &mut VecDeque<Value>, frame: u64, generation: u32) {
    let due = |r: &Value| {
        r["closedAt"].is_null()
            && r["generation"].as_u64() == Some(u64::from(generation))
            && r["commandFrame"].as_u64().is_some_and(|f| f <= frame)
    };
    let mut changes = rows.iter().filter(|r| due(r));
    let Some(first) = changes.next() else { return };
    let mut previous = first["to"].as_u64();
    let mut complete = first["from"].is_u64() && previous.is_some();
    for next in changes {
        complete &= next["from"].as_u64() == previous && next["to"].is_u64();
        previous = next["to"].as_u64();
    }
    let returned = complete && previous == first["from"].as_u64();
    for row in rows.iter_mut().filter(|r| due(r)) {
        row["closedAt"] = json!(frame);
        row["cancelled"] = json!(returned);
    }
}

fn transition(seed: u64, lap: u16) -> sound::BlendKind {
    match (lap.saturating_sub(1) % 3, seed.count_ones() % 2) {
        (0, _) => sound::BlendKind::Lab,
        (1, 0) | (2, 1) => sound::BlendKind::CutIn,
        _ => sound::BlendKind::Backspin,
    }
}

#[cfg(test)]
mod passenger;

#[cfg(test)]
mod tests {
    use super::*;
    fn mark(frame: u64, kind: MarkKind) -> Mark {
        Mark {
            frame,
            kind,
            generation: 1,
        }
    }
    #[test]
    fn heard_cues_wait_until_nearest_frame_and_same_frame_live_cancels() {
        let mut music = Music::default();
        music.receive(mark(100, MarkKind::Stage { links: 3 }), 48000);
        music.receive(mark(100, MarkKind::Done { id: LIVE_ID | 3 }), 48000);
        music.receive(mark(100, MarkKind::Done { id: LIVE_ID | 4 }), 48000);
        music.hear(99, 0);
        assert_eq!(music.stage, 0);
        assert!(!music.live);
        music.hear(100, 0);
        assert_eq!(music.stage, 3);
        assert!(!music.live);
    }
    #[test]
    fn silent_passenger_quantizes_edges_and_cancels_within_a_beat() {
        let mut music = Music::default();
        music.silent_step(3, true, 0.1, true);
        assert!(!music.live);
        music.silent_step(2, false, 0.1, true);
        music.silent_step(2, false, 0.25, true);
        assert!(!music.live);
        assert_eq!(music.stage, 2);
        let serial = music.serial;
        music.silent_step(3, true, 0.1, true);
        assert_eq!(music.serial, serial);
        music.silent_step(3, true, 0.4, true);
        assert!(music.live);
        assert_eq!(music.stage, 3);
        music.silent_step(2, false, 0.1, true);
        assert!(music.live);
        music.silent_step(2, false, 0.4, true);
        assert!(!music.live);
        assert_eq!(music.mouth, 0);
    }

    #[test]
    fn silent_passenger_clock_freezes_during_pause_and_count() {
        let mut music = Music::default();
        music.silent_step(3, true, 0.2, true);
        let state = (music.serial, music.phase, music.silent_seconds);
        music.silent_step(0, false, 20., false);
        assert_eq!(state, (music.serial, music.phase, music.silent_seconds));
        music.silent_step(3, true, 0.25, true);
        assert_eq!(music.serial, state.0 + 1);
        assert!(music.live);
    }

    #[test]
    fn c12_viseme_changes_on_heard_frame_and_clears_with_generation() {
        let mut music = Music::default();
        for shape in 0..20 {
            let at = 100 + u64::from(shape) * 100;
            music.receive(mark(at, MarkKind::Viseme { shape }), 48000);
            music.hear(at - 1, 0);
            assert_eq!(music.viseme, shape.saturating_sub(1));
            music.hear(at, 0);
            assert_eq!(music.viseme, shape);
        }
        music.receive(mark(3000, MarkKind::Viseme { shape: 3 }), 48000);
        music.invalidate();
        music.hear(4000, 0);
        assert_eq!(music.viseme, 0);
    }

    #[test]
    fn vocal_amplitude_is_applied_only_at_its_heard_position_and_cleared_on_pause() {
        let mut music = Music::default();
        music.receive(mark(100, MarkKind::Mouth { level: 204 }), 48000);
        music.hear(99, 0);
        assert_eq!(music.mouth, 0);
        music.hear(100, 0);
        assert_eq!(music.mouth, 204);
        music.receive(mark(200, MarkKind::Mouth { level: 0 }), 48000);
        music.hear(200, 0);
        assert_eq!(music.mouth, 0);
        music.mouth = 204;
        music.receive(mark(300, MarkKind::Mouth { level: 255 }), 48000);
        music.invalidate();
        music.hear(400, 0);
        assert_eq!(music.mouth, 0);
    }

    #[test]
    fn crossing_position_follows_the_heard_half_beat_and_clears_at_exit() {
        let mut music = Music::default();
        music.receive(mark(1024, MarkKind::BandStep { position: 32768 }), 48000);
        music.receive(mark(2048, MarkKind::BandStep { position: 0 }), 48000);
        music.hear(1023, 0);
        assert_eq!(music.band, 0.);
        music.hear(1024, 0);
        assert!((music.band - 0.5).abs() < 0.0001);
        music.hear(2048, 0);
        assert_eq!(music.band, 0.);
    }
    #[test]
    fn invalidated_generation_cannot_change_the_display() {
        let mut music = Music::default();
        music.receive(mark(100, MarkKind::Stage { links: 4 }), 48000);
        music.invalidate();
        music.hear(1000, 0);
        assert_eq!(music.stage, 0);
    }
    #[test]
    fn break_before_ack_has_zero_frame_reaction_and_increases_share_stage() {
        let mut m = Music::default();
        for (id, kind) in [
            (LINK_ID | 1, "decrease"),
            (LINK_ID | 2, "increase"),
            (LINK_ID | 3, "increase"),
        ] {
            m.links.push_back(json!({"id":id,"kind":kind,"commandFrame":null,"responseFrame":null,"heardAt":null,"cancelled":false}));
        }
        m.receive(mark(10, MarkKind::Break), 48000);
        m.receive(mark(10, MarkKind::Done { id: LINK_ID | 1 }), 48000);
        assert_eq!(m.links[0]["responseFrame"], 10);
        for (id, frame) in [(LINK_ID | 2, 20), (LINK_ID | 3, 30)] {
            m.receive(mark(frame, MarkKind::Done { id }), 48000);
        }
        m.receive(mark(100, MarkKind::Stage { links: 3 }), 48000);
        m.hear(100, 0);
        assert_eq!(m.links[1]["responseFrame"], 100);
        assert_eq!(m.links[2]["responseFrame"], 100);
    }
    #[test]
    fn only_a_proven_round_trip_can_cancel_link_measurements() {
        for (sequence, expected) in [
            (vec![(2, 3)], false),
            (vec![(2, 3), (3, 2)], true),
            (vec![(3, 2), (2, 3)], true),
            (vec![(2, 3), (4, 2)], false),
        ] {
            let mut m = Music::default();
            for (i, (from, to)) in sequence.into_iter().enumerate() {
                m.links
                    .push_back(json!({"generation":1,"from":from,"to":to,"kind":"increase",
                    "commandFrame":i+5,"responseFrame":null,"cancelled":false}));
            }
            m.receive(
                mark(
                    100,
                    MarkKind::Beat {
                        beat: 2,
                        in_bar: 2,
                        next_len: 100,
                    },
                ),
                48000,
            );
            m.hear(100, 0);
            assert!(m.links.iter().all(|r| r["cancelled"] == expected));
            m.receive(mark(200, MarkKind::Stage { links: 3 }), 48000);
            assert!(m.links.iter().all(|r| r["responseFrame"].is_null()));
        }
    }
    #[test]
    fn setlist_is_repeatable_starts_with_lab_and_never_repeats_adjacent() {
        for seed in 0..32 {
            let a: Vec<_> = (1..=4).map(|lap| transition(seed, lap)).collect();
            assert_eq!(a[0], sound::BlendKind::Lab);
            assert!(a.windows(2).all(|w| w[0] != w[1]));
            assert_eq!(
                a,
                (1..=4).map(|lap| transition(seed, lap)).collect::<Vec<_>>()
            );
        }
    }
    #[test]
    fn reconnect_preserves_blend_and_rejects_previous_lap() {
        let mut c = Conductor::new(true, false);
        c.audio_lap = 1;
        c.lap_origin = 120;
        c.music.blend_lap = 2;
        c.music.blend_start = 2200.;
        c.music.progress = 0.43;
        let before = c.reconnect_blend();
        assert!(before.is_some());
        c.pause();
        c.invalidate();
        assert_eq!(c.reconnect_blend(), before);
        c.audio_lap = 2;
        assert!(c.reconnect_blend().is_none());
        c.begin(false);
        assert!(c.reconnect_blend().is_none());
    }
    #[test]
    fn beat_history_is_bounded_and_preserves_exact_position() {
        let mut music = Music::default();
        for n in 0..100 {
            music.receive(
                mark(
                    n * 100,
                    MarkKind::Beat {
                        beat: n,
                        in_bar: (n % 4) as u8,
                        next_len: 100,
                    },
                ),
                48000,
            );
            music.hear(n * 100, 2);
        }
        assert_eq!(music.beats.len(), 64);
        assert_eq!(music.frame, 9900);
        assert_eq!(music.serial, 100);
        assert_eq!(music.length, 100);
    }
}
