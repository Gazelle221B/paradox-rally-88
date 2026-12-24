//! 音を作る。命令を受けて、音と印を返す。音の機器、ブラウザ、走りの計算を知らない。
//!
//! Pure-Rust, sample-accurate audio engine for PARADOX RALLY 88.
//!
//! - Renders interleaved stereo `f32` at any device sample rate (`8_000..=384_000 Hz`).
//! - Optional predecoded songs, no wall clock, no heap allocation while rendering.
//! - Exact rational sample clock with zero cumulative drift across hours.
//! - Bit-for-bit identical output and timing marks regardless of render buffer chunking.
#![forbid(unsafe_code)]

pub mod blend;
mod calls;
pub use calls::{Call, CallBank};
pub mod deck;
mod dsp;
mod engine;
mod hits;
pub mod library;
#[cfg(test)]
mod m2_tests;
mod mark;
mod player;
mod road;
mod song;
mod space;
pub mod stretch;
mod vocal;

pub use blend::BlendKind;
pub use engine::{EngineState, Surface};
pub use hits::HitKind;
pub use mark::{ExitKind, MARK_CAPACITY, Mark, MarkKind};
pub use song::{BeatSong, M0_BPM, M0_METER, SONG_RATE};
pub use space::CEILING;

use dsp::{ease, flush, sanitize_nonneg, sanitize_unit};
use engine::Engine;
use hits::Hits;
use mark::MarkQueue;
use player::Player;
use road::Road;
use song::{BeatClock, BeatSynth};
use space::Output;
use std::sync::Arc;
use vocal::Vocal;

/// Maximum pending scheduled commands held inside [`Mixer`] (matches `docs/tech/audio.md`).
pub const MAX_COMMANDS: usize = 256;

/// Default snap window in seconds (`効果音を拍へ寄せる幅` = 0.11 s per `docs/features/music/design.md`).
pub const DEFAULT_SNAP_SECS: f32 = 0.11;

/// Default successful tunnel minimum length in seconds (`docs/features/warp/design.md`).
pub const DEFAULT_TUNNEL_SUCCESS_SECS: f32 = 3.5;

/// Default missed tunnel minimum length in seconds (`docs/features/warp/design.md`).
pub const DEFAULT_TUNNEL_MISS_SECS: f32 = 2.0;

/// When a [`Command`] should take effect on the mixer's sample clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// Immediately at the next rendered device frame.
    Now,
    /// Exactly at device frame `n` (if `n` is already in the past, executes immediately).
    Frame(u64),
    /// At the next beat boundary at or after current frame (half-beat when BPM < 100).
    Beat,
    /// At the next bar/section boundary at or after current frame (every 2 beats when BPM < 100).
    Bar,
    /// At the next beat boundary if within the snap window (default 0.11 s); otherwise `Now`.
    Snap,
}

/// Gate crossing parameters passed with [`Command::Gate`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GateInfo {
    /// Device frame corresponding to the caller's "heard position" when crossing the gate.
    pub heard_frame: u64,
    /// `true` if >= 88.0 mph (warp success), `false` if missed.
    pub success: bool,
    /// `true` on final lap (lap 5 FINAL WARP): no tunnel exit is scheduled.
    pub final_lap: bool,
    /// `true` when the next era/song is still loading: holds until [`Command::Release`].
    pub wait: bool,
    /// Optional override for tunnel minimum duration in seconds.
    /// Defaults to `3.5 s` (success) or `2.0 s` (miss).
    pub tunnel_secs: Option<f32>,
}

/// Output volume sliders (`0.0..=1.0`). Internal mix headroom is conservative at `(1.0, 1.0, 1.0)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Levels {
    pub master: f32,
    pub music: f32,
    pub sfx: f32,
}

impl Levels {
    pub const fn new(master: f32, music: f32, sfx: f32) -> Self {
        Self { master, music, sfx }
    }

    fn sanitized(self) -> Self {
        Self {
            master: sanitize_unit(self.master, 1.0),
            music: sanitize_unit(self.music, 1.0),
            sfx: sanitize_unit(self.sfx, 1.0),
        }
    }
}

impl Default for Levels {
    fn default() -> Self {
        Self {
            master: 1.0,
            music: 1.0,
            sfx: 1.0,
        }
    }
}

/// Commands accepted by [`Mixer`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    /// Starts lap 1 / retry: 3-beat count-in, then starts the song at beat 0 (bar 0).
    /// Bumps generation by 1 when `generation` is `None`, or sets it to `Some(g)`.
    Start {
        generation: Option<u32>,
    },
    /// Pauses playback: 10 ms fade-out, stops song and vehicle audio, bumps/sets generation.
    Pause {
        generation: Option<u32>,
    },
    /// Resumes from pause: 3-beat count-in, then continues from the beat immediately before pause.
    Resume,
    /// Stops playback and returns to idle silence, bumping/setting generation.
    Stop {
        generation: Option<u32>,
    },
    /// Explicitly updates the active mark generation (e.g. after audio device reopen).
    SetGeneration(u32),
    /// Restores the beat clock on a fresh device without another count-in.
    Continue {
        generation: u32,
        beat: u64,
    },
    /// Restore the zero-based lap before Continue on a new device.
    Lap {
        lap: u8,
        origin: u64,
        order: [u8; library::LAPS],
    },
    /// Songs that finished loading replace the plan for laps that have not started.
    Songs([u8; library::LAPS]),
    /// The newest train size is sampled at the next musical grid line.
    Links(u8),
    /// Acknowledge the presentation change separately from the vocal envelope.
    Overdrive(bool),
    /// Play an optional local prerecorded call.
    Call(Call),
    /// Course break depth and filter opening, both 0..1.
    Shape {
        depth: f32,
        open: f32,
    },
    /// Begin introducing the next deck, followed by monotonic progress to the gate.
    Blend(BlendKind),
    Progress(f32),
    /// Linked cars grouped by the era of their recording.
    Motif([u8; library::ERAS]),
    /// Reports a gate crossing and schedules the tunnel exit on the first bar >= specified time.
    Gate(GateInfo),
    /// Releases a waiting tunnel (`GateInfo.wait == true`) to exit on the next bar boundary.
    Release,
    /// Updates continuous vehicle telemetry (engine, tire, wind).
    Engine(EngineState),
    /// Fires a synthesized one-shot sound effect.
    Hit {
        kind: HitKind,
        pan: f32,
        gain: f32,
    },
    /// Updates master/music/sfx levels (`0.0..=1.0`).
    Level(Levels),
    /// Enables or disables audible M0 beat-only clicks (clock and marks still advance).
    BeatClick(bool),
    /// Sets the `When::Snap` window in seconds (default `0.11`).
    SnapWindow(f32),
}

impl Command {
    /// Returns a coalescing tag for state-only commands so queue overflow preserves latest state.
    const fn state_slot(self) -> Option<u8> {
        match self {
            Command::Engine(_) => Some(1),
            Command::Level(_) => Some(2),
            Command::BeatClick(_) => Some(3),
            Command::SnapWindow(_) => Some(4),
            Command::Links(_) => Some(5),
            Command::Shape { .. } => Some(6),
            Command::Progress(_) => Some(7),
            Command::Motif(_) => Some(8),
            _ => None,
        }
    }

    const fn is_music_relative(when: When) -> bool {
        matches!(when, When::Beat | When::Bar | When::Snap)
    }
}

/// Command paired with scheduling time and an optional acknowledgement ID (`MarkKind::Done`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScheduledCommand {
    /// When `Some(id)`, the mixer emits `MarkKind::Done { id }` at the exact execution frame.
    pub id: Option<u64>,
    pub when: When,
    pub command: Command,
}

#[derive(Clone, Copy, Debug)]
struct QueuedEntry {
    seq: u64,
    id: Option<u64>,
    when: When,
    enqueued_at: u64,
    resolved_frame: Option<u64>,
    command: Command,
}

impl QueuedEntry {
    /// Earliest frame at which this entry requires attention (either resolution or execution).
    #[inline]
    const fn attention_frame(&self) -> u64 {
        match self.resolved_frame {
            Some(f) => f,
            None => self.enqueued_at,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayState {
    Idle,
    CountIn {
        resume_beat: u64,
        next_step: u64,
        is_start: bool,
    },
    Playing {
        next_beat: u64,
    },
    Paused {
        resume_beat: u64,
        was_start: bool,
        tunnel: TunnelPause,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TunnelState {
    None,
    Active { success: bool, exit_beat: u64 },
    Waiting { success: bool, earliest_frame: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TunnelPause {
    None,
    Active {
        success: bool,
        remaining_beats: u64,
    },
    Waiting {
        success: bool,
        remaining_min_frames: u64,
    },
}

/// Pure-Rust stereo audio mixer with sample-accurate clock, command scheduling, and marks.
pub struct Mixer {
    rate: u32,
    rate_f: f32,
    frame: u64,
    generation: u32,
    seq: u64,
    clock: BeatClock,
    player: Option<Box<Player>>,
    calls: calls::Calls,
    voice: Vocal,
    paused_at: u64,
    next_beat_frame: u64,
    half: Option<(u64, u64)>,
    play: PlayState,
    tunnel: TunnelState,
    beat_click_enabled: bool,
    snap_frames: u64,
    // Pause fade envelope on the race bus (10 ms fade-out, 4 ms fade-in).
    pause_gain: f32,
    pause_goal: f32,
    pause_step: f32,
    // Smoothed volume levels.
    levels_goal: Levels,
    master_now: f32,
    music_now: f32,
    sfx_now: f32,
    level_ease: f32,
    // Fixed-capacity command queue (zero runtime allocation).
    queue: [Option<QueuedEntry>; MAX_COMMANDS],
    next_action_frame: Option<u64>,
    dropped_commands: u64,
    // Fixed-capacity mark output queue.
    marks: MarkQueue,
    // Sound generators & output limiter.
    beat_synth: BeatSynth,
    engine: Engine,
    road: Road,
    hits: Hits,
    output: Output,
}

impl Mixer {
    /// Creates a new mixer at `sample_rate` Hz (clamped to `8_000..=384_000`) using the
    /// default M0 135 BPM 4/4 beat-only song.
    pub fn new(sample_rate: u32) -> Self {
        Self::with_song(sample_rate, BeatSong::m0_default())
    }

    /// Creates a new mixer with a custom [`BeatSong`] (useful for testing other BPMs/meters).
    pub fn with_song(sample_rate: u32, song: BeatSong) -> Self {
        let rate = sample_rate.clamp(8_000, 384_000);
        let rate_f = rate as f32;
        let snap_frames = (DEFAULT_SNAP_SECS as f64 * rate as f64).round() as u64;
        Self {
            rate,
            rate_f,
            frame: 0,
            generation: 0,
            seq: 0,
            clock: BeatClock::new(song, rate),
            player: None,
            calls: calls::Calls::default(),
            voice: Vocal::default(),
            paused_at: 0,
            next_beat_frame: 0,
            half: None,
            play: PlayState::Idle,
            tunnel: TunnelState::None,
            beat_click_enabled: true,
            snap_frames,
            pause_gain: 1.0,
            pause_goal: 1.0,
            pause_step: 0.0,
            levels_goal: Levels::default(),
            master_now: 1.0,
            music_now: 1.0,
            sfx_now: 1.0,
            level_ease: ease(0.015, rate_f),
            queue: [None; MAX_COMMANDS],
            next_action_frame: None,
            dropped_commands: 0,
            marks: MarkQueue::new(),
            beat_synth: BeatSynth::new(rate_f),
            engine: Engine::new(rate_f),
            road: Road::new(rate_f),
            hits: Hits::new(rate_f),
            output: Output::new(rate_f),
        }
    }

    /// Needs at least one loaded song. Opening a new output shares the PCM.
    pub fn with_songs(sample_rate: u32, songs: Arc<library::Library>) -> Self {
        let mut mixer = Self::new(sample_rate);
        if songs.first().is_none() {
            return mixer;
        }
        let mut player = Box::new(Player::new(mixer.rate, songs));
        player.select(&mut mixer.clock, 0, 0);
        mixer.player = Some(player);
        mixer.beat_click_enabled = false;
        mixer
    }

    pub fn lab_active(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.lab_active())
    }

    /// Switch to the three-band path on a slow device.
    pub fn lighten(&mut self) {
        if let Some(player) = &mut self.player {
            player.lighten();
        }
    }

    pub fn vocal_stage(&self) -> u8 {
        self.voice.stage
    }

    /// Device sample rate in Hz.
    #[inline]
    pub const fn sample_rate(&self) -> u32 {
        self.rate
    }

    /// Exact number of stereo frames rendered so far.
    #[inline]
    pub const fn frame(&self) -> u64 {
        self.frame
    }

    /// Active mark generation tag.
    #[inline]
    pub const fn generation(&self) -> u32 {
        self.generation
    }

    /// Active song configuration (default: 135 BPM, 4/4).
    #[inline]
    pub const fn song(&self) -> BeatSong {
        self.clock.song()
    }

    /// Returns `true` while paused.
    #[inline]
    pub const fn is_paused(&self) -> bool {
        matches!(self.play, PlayState::Paused { .. })
    }

    /// Start and resume both count three beats before the first racing beat.
    pub const fn is_counting_in(&self) -> bool {
        matches!(self.play, PlayState::CountIn { .. })
    }

    /// Returns `true` during count-in or active song playback.
    #[inline]
    pub const fn is_playing(&self) -> bool {
        matches!(
            self.play,
            PlayState::CountIn { .. } | PlayState::Playing { .. }
        )
    }

    /// Number of commands dropped due to queue overflow.
    #[inline]
    pub const fn dropped_commands(&self) -> u64 {
        self.dropped_commands
    }

    /// Number of marks overwritten due to mark buffer overflow.
    #[inline]
    pub const fn dropped_marks(&self) -> u64 {
        self.marks.dropped()
    }

    /// Number of unread marks currently buffered.
    #[inline]
    pub const fn marks_len(&self) -> usize {
        self.marks.len()
    }

    /// Pops one buffered mark (zero allocation).
    #[inline]
    pub fn pop_mark(&mut self) -> Option<Mark> {
        self.marks.pop()
    }

    /// Drains buffered marks into `out` without allocating, returning how many were written.
    #[inline]
    pub fn drain_marks(&mut self, out: &mut [Mark]) -> usize {
        self.marks.drain_into(out)
    }

    /// Convenience helper that drains all currently buffered marks into a `Vec`.
    /// For real-time audio threads, prefer [`Mixer::drain_marks`] or [`Mixer::pop_mark`].
    pub fn take_marks(&mut self) -> Vec<Mark> {
        let mut out = Vec::with_capacity(self.marks.len());
        while let Some(m) = self.marks.pop() {
            out.push(m);
        }
        out
    }

    /// Submits a scheduled command. Returns `false` if a one-shot command was dropped on overflow.
    pub fn submit(&mut self, cmd: ScheduledCommand) -> bool {
        let seq = self.seq;
        self.seq = self.seq.wrapping_add(1);

        let resolved_frame = match cmd.when {
            When::Now => Some(self.frame),
            When::Frame(n) => Some(n.max(self.frame)),
            When::Beat | When::Bar | When::Snap => None,
        };

        let entry = QueuedEntry {
            seq,
            id: cmd.id,
            when: cmd.when,
            enqueued_at: self.frame,
            resolved_frame,
            command: cmd.command,
        };

        // Find free slot.
        if let Some(slot) = self.queue.iter_mut().find(|s| s.is_none()) {
            *slot = Some(entry);
            self.note_action_frame(entry.attention_frame());
            return true;
        }

        // Queue full: coalesce state commands (keep latest), drop one-shot hits.
        if let Some(tag) = cmd.command.state_slot() {
            if let Some(slot) = self
                .queue
                .iter_mut()
                .find(|s| s.is_some_and(|e| e.command.state_slot() == Some(tag)))
            {
                *slot = Some(entry);
                self.recompute_next_action_frame();
                return true;
            }
            if let Some(slot) = self
                .queue
                .iter_mut()
                .find(|s| s.is_some_and(|e| matches!(e.command, Command::Hit { .. })))
            {
                *slot = Some(entry);
                self.dropped_commands += 1;
                self.recompute_next_action_frame();
                return true;
            }
        }

        self.dropped_commands += 1;
        false
    }

    /// Schedules `command` at `when` without a `Done` acknowledgement mark.
    #[inline]
    pub fn push(&mut self, when: When, command: Command) -> bool {
        self.submit(ScheduledCommand {
            id: None,
            when,
            command,
        })
    }

    /// Schedules `command` at `when` and emits `MarkKind::Done { id }` at the exact execution frame.
    #[inline]
    pub fn push_with_id(&mut self, id: u64, when: When, command: Command) -> bool {
        self.submit(ScheduledCommand {
            id: Some(id),
            when,
            command,
        })
    }

    /// Starts the M0 song (3-beat count-in, bumps generation).
    #[inline]
    pub fn start(&mut self) {
        self.push(When::Now, Command::Start { generation: None });
    }

    /// Starts the M0 song with a caller-supplied generation tag.
    #[inline]
    pub fn start_with_generation(&mut self, generation: u32) {
        self.push(
            When::Now,
            Command::Start {
                generation: Some(generation),
            },
        );
    }

    /// Pauses playback (10 ms fade-out, bumps generation).
    #[inline]
    pub fn pause(&mut self) {
        self.push(When::Now, Command::Pause { generation: None });
    }

    /// Pauses playback with a caller-supplied generation tag.
    #[inline]
    pub fn pause_with_generation(&mut self, generation: u32) {
        self.push(
            When::Now,
            Command::Pause {
                generation: Some(generation),
            },
        );
    }

    /// Resumes from pause with a 3-beat count-in back into the beat immediately before pause.
    #[inline]
    pub fn resume(&mut self) {
        self.push(When::Now, Command::Resume);
    }

    /// Stops playback and returns to idle silence (bumps generation).
    #[inline]
    pub fn stop(&mut self) {
        self.push(When::Now, Command::Stop { generation: None });
    }

    /// Updates the active generation (e.g. after audio device reopen).
    #[inline]
    pub fn set_generation(&mut self, generation: u32) {
        self.push(When::Now, Command::SetGeneration(generation));
    }

    /// Notifies a gate crossing (`When::Now`).
    #[inline]
    pub fn gate(&mut self, info: GateInfo) {
        self.push(When::Now, Command::Gate(info));
    }

    /// Releases a waiting tunnel (`GateInfo.wait == true`).
    #[inline]
    pub fn release(&mut self) {
        self.push(When::Now, Command::Release);
    }

    /// Updates continuous vehicle state (`When::Now`).
    #[inline]
    pub fn set_engine(&mut self, state: EngineState) {
        self.push(When::Now, Command::Engine(state));
    }

    /// Schedules a one-shot sound effect.
    #[inline]
    pub fn hit(&mut self, when: When, kind: HitKind, pan: f32, gain: f32) {
        self.push(when, Command::Hit { kind, pan, gain });
    }

    /// Schedules a latency-calibration click (`HitKind::MeterClick`, centered, full unit gain).
    #[inline]
    pub fn meter_click(&mut self, when: When) {
        self.push(
            when,
            Command::Hit {
                kind: HitKind::MeterClick,
                pan: 0.0,
                gain: 1.0,
            },
        );
    }

    /// Updates master/music/sfx output levels (`0.0..=1.0`).
    #[inline]
    pub fn set_levels(&mut self, levels: Levels) {
        self.push(When::Now, Command::Level(levels));
    }

    /// Enables or disables audible M0 beat-only clicks.
    #[inline]
    pub fn set_beat_click(&mut self, enabled: bool) {
        self.push(When::Now, Command::BeatClick(enabled));
    }

    /// Fills `out` with interleaved stereo `f32` samples (`[L0, R0, L1, R1, ...]`) in `[-CEILING, CEILING]`.
    ///
    /// If `out.len()` is odd, the trailing sample is zeroed. Output and marks are bit-for-bit
    /// independent of how rendering is sliced across calls.
    pub fn set_calls(&mut self, bank: Arc<CallBank>) {
        self.calls.set(bank);
    }

    pub fn render(&mut self, out: &mut [f32]) {
        let whole = out.len() & !1;
        let (stereo, odd) = out.split_at_mut(whole);
        odd.fill(0.0);

        for pair in stereo.as_chunks_mut::<2>().0 {
            // 1. Dispatch any commands scheduled/resolving at `self.frame`.
            if self.next_action_frame.is_some_and(|f| f <= self.frame) {
                self.dispatch_due_commands();
            }

            // 2. Advance beat/count-in/tunnel clock events at `self.frame`.
            self.step_clock();

            // 3. Smooth master/music/sfx levels and pause fade envelope per sample.
            self.step_envelopes();

            // 4. Synthesize one stereo sample from each bus.
            let (mut song_l, mut song_r, count_l, count_r) = self.beat_synth.sample();
            let weights = self.voice.weights(self.frame);
            let singing = self.player.is_some() && weights.iter().any(|w| *w > 0.0001);
            let mut mouth = 0;
            let mut viseme = 0;
            let mouth_tick = self.frame.is_multiple_of(u64::from(self.rate / 50).max(1));
            if let Some(player) = &mut self.player
                && (matches!(self.play, PlayState::Playing { .. }) || self.pause_step < 0.)
            {
                if mouth_tick {
                    mouth = player.mouth(self.frame, weights);
                    viseme = player.viseme(self.frame);
                }
                let music = player.sample(self.frame, weights);
                song_l += music[0];
                song_r += music[1];
                let band = player.take_band_step();
                if let Some(position) = band {
                    self.emit(self.frame, MarkKind::BandStep { position });
                }
            }
            let (call, spoken_mouth) = self.calls.sample(self.rate);
            if !singing {
                mouth = spoken_mouth;
                viseme = 0;
            }
            if mouth_tick && (self.player.is_some() || self.calls.available()) {
                self.emit(self.frame, MarkKind::Viseme { shape: viseme });
                self.emit(
                    self.frame,
                    MarkKind::Mouth {
                        level: if viseme == 5 { 0 } else { mouth },
                    },
                );
            }
            let (eng_l, eng_r) = self.engine.sample();
            let (road_l, road_r) = self.road.sample();
            let (race_hit_l, race_hit_r, direct_hit_l, direct_hit_r) = self.hits.sample();

            let music_gain = self.music_now;
            let sfx_gain = self.sfx_now;

            let race_l = song_l * music_gain + (eng_l + road_l + race_hit_l + call[0]) * sfx_gain;
            let race_r = song_r * music_gain + (eng_r + road_r + race_hit_r + call[1]) * sfx_gain;

            let direct_l = count_l * music_gain + direct_hit_l * sfx_gain;
            let direct_r = count_r * music_gain + direct_hit_r * sfx_gain;

            let (l, r) = self.output.process(
                race_l,
                race_r,
                self.pause_gain,
                direct_l,
                direct_r,
                self.master_now,
            );
            pair[0] = l;
            pair[1] = r;

            self.frame += 1;
        }
    }

    #[inline]
    fn note_action_frame(&mut self, frame: u64) {
        self.next_action_frame = Some(match self.next_action_frame {
            Some(cur) => cur.min(frame),
            None => frame,
        });
    }

    fn recompute_next_action_frame(&mut self) {
        let mut min_frame: Option<u64> = None;
        for entry in self.queue.iter().flatten() {
            let f = entry.attention_frame();
            min_frame = Some(match min_frame {
                Some(cur) => cur.min(f),
                None => f,
            });
        }
        self.next_action_frame = min_frame;
    }

    fn emit(&mut self, frame: u64, kind: MarkKind) {
        self.marks.push(Mark {
            frame,
            generation: self.generation,
            kind,
        });
    }

    /// Cancels earlier-queued music-relative commands (`Beat`, `Bar`, `Snap`, `Release`)
    /// when `Start`, `Pause`, or `Stop` resets/invalidates musical state.
    fn cancel_earlier_music_commands(&mut self, before_seq: u64) {
        for slot in &mut self.queue {
            if let Some(entry) = slot
                && entry.seq < before_seq
                && (Command::is_music_relative(entry.when)
                    || matches!(entry.command, Command::Release | Command::Call(_)))
            {
                *slot = None;
            }
        }
    }

    fn dispatch_due_commands(&mut self) {
        loop {
            // Pick the earliest-sequence entry that needs attention at `self.frame`.
            let mut best_idx: Option<usize> = None;
            let mut best_seq = u64::MAX;
            for (idx, slot) in self.queue.iter().enumerate() {
                if let Some(entry) = slot
                    && entry.attention_frame() <= self.frame
                    && entry.seq < best_seq
                {
                    best_seq = entry.seq;
                    best_idx = Some(idx);
                }
            }

            let Some(idx) = best_idx else {
                break;
            };

            let mut entry = self.queue[idx].take().expect("checked Some");
            if entry.resolved_frame.is_none() {
                // Resolve musical `When` against the live clock at `self.frame`.
                let target = match entry.when {
                    When::Beat => self.clock.next_beat_frame_at_or_after(self.frame),
                    When::Bar => self.clock.next_bar_at_or_after(self.frame).1,
                    When::Snap => self.clock.snap_frame(self.frame, self.snap_frames),
                    When::Now => self.frame,
                    When::Frame(n) => n.max(self.frame),
                };
                entry.resolved_frame = Some(target);
                if target > self.frame {
                    // Put back in queue until `target`.
                    self.queue[idx] = Some(entry);
                    continue;
                }
            }

            self.execute_command(entry);
        }

        self.recompute_next_action_frame();
    }

    fn execute_command(&mut self, entry: QueuedEntry) {
        let f = self.frame;
        match entry.command {
            Command::Start { generation } => {
                self.calls.clear(self.rate);
                self.generation = generation.unwrap_or_else(|| self.generation.wrapping_add(1));
                self.cancel_earlier_music_commands(entry.seq);
                self.tunnel = TunnelState::None;
                self.beat_synth.set_filter(18_000.0, 0.01);
                self.voice = Vocal::default();
                self.half = None;
                if let Some(p) = &mut self.player {
                    p.select(&mut self.clock, 0, 0);
                }
                self.clock.start_count_in(f, 0);
                let exit_frame = self.clock.frame_of_step(3);
                self.play = PlayState::CountIn {
                    resume_beat: 0,
                    next_step: 0,
                    is_start: true,
                };
                self.begin_pause_fade_in();
                self.emit(f, MarkKind::Start { exit_frame });
                self.emit(
                    f,
                    MarkKind::Plan {
                        kind: ExitKind::Start,
                        start_frame: f,
                        exit_frame: Some(exit_frame),
                    },
                );
                self.emit(
                    exit_frame,
                    MarkKind::Exit {
                        kind: ExitKind::Start,
                    },
                );
            }
            Command::Pause { generation } => {
                self.calls.clear(self.rate);
                self.generation = generation.unwrap_or_else(|| self.generation.wrapping_add(1));
                self.cancel_earlier_music_commands(entry.seq);
                let tunnel_snapshot = self.snapshot_tunnel_for_pause(f);
                if !self.is_paused() {
                    self.paused_at = f;
                }
                self.half = None;
                match self.play {
                    PlayState::Playing { .. } => {
                        let resume_beat = self.clock.beat_at_or_before(f);
                        self.play = PlayState::Paused {
                            resume_beat,
                            was_start: false,
                            tunnel: tunnel_snapshot,
                        };
                    }
                    PlayState::CountIn {
                        resume_beat,
                        is_start,
                        ..
                    } => {
                        self.play = PlayState::Paused {
                            resume_beat,
                            was_start: is_start,
                            tunnel: tunnel_snapshot,
                        };
                    }
                    PlayState::Paused { .. } | PlayState::Idle => {}
                }
                self.tunnel = TunnelState::None;
                self.begin_pause_fade_out();
            }
            Command::Resume => {
                if let PlayState::Paused {
                    resume_beat,
                    was_start,
                    tunnel,
                } = self.play
                {
                    self.clock.start_count_in(f, resume_beat);
                    let resume_frame = self.clock.frame_of_step(3);
                    self.voice.rebase(self.paused_at, resume_frame);
                    if let Some(p) = &mut self.player {
                        p.resume();
                    }
                    self.play = PlayState::CountIn {
                        resume_beat,
                        next_step: 0,
                        is_start: was_start,
                    };
                    self.begin_pause_fade_in();

                    match tunnel {
                        TunnelPause::None => {
                            let kind = if was_start {
                                ExitKind::Start
                            } else {
                                ExitKind::Resume
                            };
                            self.emit(
                                f,
                                MarkKind::Plan {
                                    kind,
                                    start_frame: f,
                                    exit_frame: Some(resume_frame),
                                },
                            );
                            self.emit(resume_frame, MarkKind::Exit { kind });
                        }
                        TunnelPause::Active {
                            success,
                            remaining_beats,
                        } => {
                            let exit_beat = resume_beat.saturating_add(remaining_beats);
                            let exit_frame = self.clock.frame_of_beat(exit_beat);
                            let kind = if success {
                                ExitKind::WarpSuccess
                            } else {
                                ExitKind::WarpMiss
                            };
                            self.tunnel = TunnelState::Active { success, exit_beat };
                            self.emit(
                                f,
                                MarkKind::Plan {
                                    kind,
                                    start_frame: f,
                                    exit_frame: Some(exit_frame),
                                },
                            );
                            self.emit(exit_frame, MarkKind::Exit { kind });
                        }
                        TunnelPause::Waiting {
                            success,
                            remaining_min_frames,
                        } => {
                            let kind = if success {
                                ExitKind::WarpSuccess
                            } else {
                                ExitKind::WarpMiss
                            };
                            self.tunnel = TunnelState::Waiting {
                                success,
                                earliest_frame: resume_frame.saturating_add(remaining_min_frames),
                            };
                            self.emit(
                                f,
                                MarkKind::Plan {
                                    kind,
                                    start_frame: f,
                                    exit_frame: None,
                                },
                            );
                        }
                    }
                }
            }
            Command::Stop { generation } => {
                self.calls.clear(self.rate);
                self.generation = generation.unwrap_or_else(|| self.generation.wrapping_add(1));
                self.cancel_earlier_music_commands(entry.seq);
                self.play = PlayState::Idle;
                self.tunnel = TunnelState::None;
                self.beat_synth.set_filter(18_000.0, 0.01);
                self.engine.set_state(EngineState::default());
                self.road.set_state(EngineState::default());
                self.begin_pause_fade_out();
            }
            Command::SetGeneration(generation) => {
                self.generation = generation;
            }
            Command::Continue { generation, beat } => {
                self.calls.clear(self.rate);
                self.generation = generation;
                self.clock.continue_at(f, beat);
                self.next_beat_frame = f;
                self.half = None;
                self.play = PlayState::Playing { next_beat: beat };
                self.begin_pause_fade_in();
            }
            Command::Lap { lap, origin, order } => {
                if let Some(p) = &mut self.player {
                    p.set_order(order);
                    p.select(&mut self.clock, lap.min(4), origin);
                }
            }
            Command::Songs(order) => {
                if let Some(p) = &mut self.player {
                    p.replan(order);
                }
            }
            Command::Links(n) => {
                let n = n.min(4);
                if n < self.voice.links {
                    self.hits.fire(HitKind::BreakNoise, 0., 1.);
                    self.emit(f, MarkKind::Break);
                }
                self.voice.links = n;
            }
            // Its Done mark drives the visual cue even when Links returns to the old value.
            Command::Overdrive(_) => {}
            Command::Call(cue) => {
                if !self.is_paused() && self.calls.start(cue, self.rate) {
                    self.emit(f, MarkKind::Call { cue });
                }
            }
            Command::Shape { depth, open } => {
                if let Some(p) = &mut self.player {
                    p.shape(depth, open);
                }
            }
            Command::Blend(kind) => {
                if matches!(self.tunnel, TunnelState::None)
                    && let Some(p) = &mut self.player
                {
                    p.begin(kind);
                }
            }
            Command::Progress(v) => {
                if let Some(p) = &mut self.player {
                    p.progress(v);
                }
            }
            Command::Motif(cars) => {
                if let Some(p) = &mut self.player {
                    p.motifs = cars.map(|n| n.min(4));
                }
            }
            Command::Gate(info) => {
                self.handle_gate(f, info);
            }
            Command::Release => {
                if let TunnelState::Waiting {
                    success,
                    earliest_frame,
                } = self.tunnel
                {
                    let target = earliest_frame.max(f);
                    let (exit_beat, exit_frame) = self.clock.next_bar_at_or_after(target);
                    let kind = if success {
                        ExitKind::WarpSuccess
                    } else {
                        ExitKind::WarpMiss
                    };
                    self.tunnel = TunnelState::Active { success, exit_beat };
                    self.emit(
                        f,
                        MarkKind::Plan {
                            kind,
                            start_frame: f,
                            exit_frame: Some(exit_frame),
                        },
                    );
                    self.emit(exit_frame, MarkKind::Exit { kind });
                }
            }
            Command::Engine(state) => {
                self.engine.set_state(state);
                self.road.set_state(state);
            }
            Command::Hit { kind, pan, gain } => {
                self.hits.fire(kind, pan, gain);
            }
            Command::Level(levels) => {
                self.levels_goal = levels.sanitized();
            }
            Command::BeatClick(enabled) => {
                self.beat_click_enabled = enabled;
            }
            Command::SnapWindow(secs) => {
                let secs = sanitize_nonneg(secs, DEFAULT_SNAP_SECS, 1.0);
                self.snap_frames = (secs as f64 * self.rate as f64).round() as u64;
            }
        }

        if let Some(id) = entry.id {
            self.emit(f, MarkKind::Done { id });
        }
    }

    fn snapshot_tunnel_for_pause(&self, frame: u64) -> TunnelPause {
        match self.tunnel {
            TunnelState::None => TunnelPause::None,
            TunnelState::Active { success, exit_beat } => {
                let current_beat = match self.play {
                    PlayState::Playing { .. } => self.clock.beat_at_or_before(frame),
                    PlayState::CountIn { resume_beat, .. } => resume_beat,
                    _ => 0,
                };
                let remaining_beats = exit_beat.saturating_sub(current_beat);
                TunnelPause::Active {
                    success,
                    remaining_beats,
                }
            }
            TunnelState::Waiting {
                success,
                earliest_frame,
            } => TunnelPause::Waiting {
                success,
                remaining_min_frames: earliest_frame.saturating_sub(frame),
            },
        }
    }

    fn handle_gate(&mut self, frame: u64, info: GateInfo) {
        if let Some(player) = &mut self.player {
            player.gate(info);
        }
        self.hits.fire(
            if info.success {
                HitKind::GateSuccess
            } else {
                HitKind::GateMiss
            },
            0.0,
            1.0,
        );

        if info.final_lap {
            if info.success {
                self.beat_synth.set_filter(18_000.0, 0.05);
            } else {
                self.beat_synth.set_filter(480.0, 0.15);
            }
            self.tunnel = TunnelState::None;
            return;
        }

        let default_secs = if info.success {
            DEFAULT_TUNNEL_SUCCESS_SECS
        } else {
            DEFAULT_TUNNEL_MISS_SECS
        };
        let tunnel_secs = info
            .tunnel_secs
            .map_or(default_secs, |s| sanitize_nonneg(s, default_secs, 30.0));
        let tunnel_frames = (tunnel_secs as f64 * self.rate as f64).ceil() as u64;
        let earliest = info.heard_frame.saturating_add(tunnel_frames).max(frame);
        if info.success
            && let Some(bpm) = self.player.as_ref().and_then(|p| p.ramp_target())
        {
            self.clock.ramp_to(frame, earliest, bpm);
        }
        let kind = if info.success {
            ExitKind::WarpSuccess
        } else {
            ExitKind::WarpMiss
        };

        if info.success {
            self.beat_synth.set_filter(1400.0, 0.25);
        } else {
            self.beat_synth.set_filter(480.0, 0.12);
        }

        if info.wait {
            self.tunnel = TunnelState::Waiting {
                success: info.success,
                earliest_frame: earliest,
            };
            self.emit(
                frame,
                MarkKind::Plan {
                    kind,
                    start_frame: frame,
                    exit_frame: None,
                },
            );
        } else {
            let (exit_beat, exit_frame) = self.clock.next_bar_at_or_after(earliest);
            self.tunnel = TunnelState::Active {
                success: info.success,
                exit_beat,
            };
            self.emit(
                frame,
                MarkKind::Plan {
                    kind,
                    start_frame: frame,
                    exit_frame: Some(exit_frame),
                },
            );
            self.emit(exit_frame, MarkKind::Exit { kind });
        }
    }

    fn begin_pause_fade_out(&mut self) {
        self.pause_goal = 0.0;
        let fade_frames = (0.010 * self.rate_f).round().max(1.0);
        self.pause_step = -(self.pause_gain / fade_frames).max(1.0 / fade_frames);
    }

    fn begin_pause_fade_in(&mut self) {
        self.pause_goal = 1.0;
        if self.pause_gain >= 1.0 {
            self.pause_gain = 1.0;
            self.pause_step = 0.0;
        } else {
            let fade_frames = (0.004 * self.rate_f).round().max(1.0);
            self.pause_step = ((1.0 - self.pause_gain) / fade_frames).max(1.0 / fade_frames);
        }
    }

    fn step_clock(&mut self) {
        let f = self.frame;
        match self.play {
            PlayState::Idle | PlayState::Paused { .. } => {}
            PlayState::CountIn {
                resume_beat,
                next_step,
                is_start,
            } => {
                if self.clock.frame_of_step(next_step) == f {
                    if next_step < 3 {
                        let remaining = (3 - next_step) as u8;
                        self.beat_synth.trigger_count(remaining);
                        self.emit(f, MarkKind::Count { remaining });
                        self.play = PlayState::CountIn {
                            resume_beat,
                            next_step: next_step + 1,
                            is_start,
                        };
                    } else {
                        // Count-in complete: enter Playing at `resume_beat`!
                        self.play = PlayState::Playing {
                            next_beat: resume_beat + 1,
                        };
                        self.on_song_beat(f, resume_beat, is_start, true);
                    }
                }
            }
            PlayState::Playing { next_beat } => {
                if let Some((half_frame, beat)) = self.half
                    && f == half_frame
                {
                    self.half = None;
                    self.vocal_grid(f, beat, true);
                }
                if self.next_beat_frame == f {
                    self.play = PlayState::Playing {
                        next_beat: next_beat + 1,
                    };
                    self.on_song_beat(f, next_beat, false, false);
                }
            }
        }
    }

    fn on_song_beat(&mut self, frame: u64, beat: u64, is_start_drop: bool, emit_anchor: bool) {
        // Check tunnel exit on this exact beat.
        let mut is_warp_drop = false;
        let mut is_warp_exit = false;
        if let TunnelState::Active { success, exit_beat } = self.tunnel
            && beat == exit_beat
        {
            is_warp_exit = true;
            if let Some(p) = &mut self.player {
                p.exit(&mut self.clock, frame, beat, success);
            }
            if success {
                self.voice.reward_until = beat + 2 * u64::from(self.song().meter);
                is_warp_drop = true;
                self.beat_synth.set_filter(18_000.0, 0.02);
                self.hits.fire(HitKind::WarpDrop, 0.0, 1.0);
            } else {
                // Missed warp opens filter smoothly over 4 bars.
                let four_bars_secs =
                    (4.0 * self.song().meter as f32 * 60.0) / (self.clock.song().bpm as f32);
                self.beat_synth.set_filter(18_000.0, four_bars_secs);
            }
            self.tunnel = TunnelState::None;
        }

        let jumped = self
            .player
            .as_mut()
            .is_some_and(|p| p.finish_lap(&mut self.clock, frame, beat));
        let in_bar = self.clock.in_bar(beat) as u8;
        let next_frame = self.clock.frame_of_beat(beat + 1);
        let next_len = (next_frame - frame) as u32;
        self.next_beat_frame = next_frame;
        self.half = self
            .song()
            .half_beat_grid()
            .then(|| (self.clock.midpoint(beat), beat));
        if let Some(p) = &mut self.player {
            p.beat(&self.clock, beat, frame, next_frame, self.tunnel);
        }
        self.vocal_grid(frame, beat, false);
        if is_warp_exit && self.player.is_some() {
            self.voice
                .enter_song(frame, u64::from(self.rate).div_ceil(50));
        }
        if self.beat_click_enabled {
            if is_start_drop || is_warp_drop {
                self.beat_synth.trigger_drop();
            } else {
                self.beat_synth.trigger_beat(in_bar == 0);
            }
        }

        self.emit(
            frame,
            MarkKind::Beat {
                beat,
                in_bar,
                next_len,
            },
        );
        if emit_anchor || is_warp_exit || jumped || self.clock.loops_at(beat) {
            let song_sample = self.clock.song_sample_of_beat(beat);
            self.emit(frame, MarkKind::Anchor { song_sample });
        }
    }

    fn vocal_grid(&mut self, frame: u64, beat: u64, half: bool) {
        if self.tunnel != TunnelState::None
            || self.voice.links == self.voice.stage && self.voice.reward_until == 0
        {
            return;
        }
        let end = if half {
            self.clock.midpoint(beat + 1)
        } else {
            self.clock
                .frame_of_beat(beat + if self.song().half_beat_grid() { 1 } else { 2 })
        };
        if let Some(links) = self
            .voice
            .update(frame, beat, u64::from(self.rate).div_ceil(50), end)
        {
            self.emit(frame, MarkKind::Stage { links });
        }
    }

    #[inline]
    fn step_envelopes(&mut self) {
        if self.pause_step != 0.0 {
            self.pause_gain += self.pause_step;
            if (self.pause_step < 0.0 && self.pause_gain <= self.pause_goal)
                || (self.pause_step > 0.0 && self.pause_gain >= self.pause_goal)
            {
                self.pause_gain = self.pause_goal;
                self.pause_step = 0.0;
                if self.pause_gain == 0.0 {
                    self.beat_synth.silence_song();
                    self.engine.silence();
                    self.road.silence();
                    self.hits.silence_race();
                    self.output.reset_rumble();
                    if matches!(self.play, PlayState::Idle) {
                        self.pause_gain = 1.0;
                        self.pause_goal = 1.0;
                    }
                }
            }
        }

        let k = self.level_ease;
        let approach = |now: &mut f32, goal: f32| {
            let next = *now + (goal - *now) * k;
            *now = if (goal - next).abs() < 1.0e-5 {
                goal
            } else {
                flush(next)
            };
        };
        approach(&mut self.master_now, self.levels_goal.master);
        approach(&mut self.music_now, self.levels_goal.music);
        approach(&mut self.sfx_now, self.levels_goal.sfx);
    }
}
