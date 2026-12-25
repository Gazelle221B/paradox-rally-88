//! Race playback. Current and upcoming songs are immutable. A switch at Exit
//! replaces the beat map and the audio read head on the same device frame.
mod read_ahead;

use crate::{
    BlendKind, GateInfo, TunnelState,
    blend::{Blend, HOP},
    deck::Track,
    dsp::{Svf, sanitize_unit},
    library::{ERAS, LAPS, Library},
    song::BeatClock,
    vocal::VoiceBus,
};
use read_ahead::ReadAhead;
use std::sync::Arc;

type Frame = [f32; 2];

struct Transition {
    kind: BlendKind,
    start_beat: u64,
    exit: Option<(u64, u64)>, // beat and frame
    gate_beat: Option<f64>,
    half_step: f32,
    cue: usize,
    peak: u64,
    active: bool,
    next_window: u64,
}

pub(crate) struct Player {
    rate: u32,
    step: f64,
    songs: Arc<Library>,
    current: Option<Arc<Track>>,
    current_side: Option<usize>,
    incoming: Option<Arc<Track>>,
    incoming_side: Option<usize>,
    motif_tracks: [Option<Arc<Track>>; ERAS],
    order: [usize; LAPS],
    lap: u8,
    peak: usize,
    beat: u64,
    in_bar: usize,
    at: u64,
    span: u64,
    source: f64,
    slope: Option<f64>,
    quiet: bool,
    voice: VoiceBus,
    depth: f32,
    open: f32,
    depth_goal: f32,
    open_goal: f32,
    bass: [Svf; 2],
    filtered: Frame,
    pub motifs: [u8; ERAS],
    accents: [Svf; 2],
    transition: Option<Transition>,
    blend: Blend,
    ahead: ReadAhead,
    outgoing: ReadAhead,
    progress: f32,
    light: bool,
    last_gate: Option<bool>,
    muffled_until: Option<u64>,
    waited: bool,
    band: u16,
    band_mark: Option<u16>,
}

/// Borrows only the songs, so the rest of the player stays free to change.
fn resolve(songs: &Library, index: usize) -> Option<Arc<Track>> {
    songs.get(index).or_else(|| songs.first())
}

impl Player {
    pub fn new(rate: u32, songs: Arc<Library>) -> Self {
        let mut player = Self {
            rate,
            step: 48_000. / f64::from(rate),
            songs,
            current: None,
            current_side: None,
            incoming: None,
            incoming_side: None,
            motif_tracks: std::array::from_fn(|_| None),
            order: [0, 1, 0, 1, 0],
            lap: 0,
            peak: 0,
            beat: 0,
            in_bar: 0,
            at: 0,
            span: 1,
            source: 0.,
            slope: None,
            quiet: false,
            voice: VoiceBus::new(rate),
            depth: 0.,
            open: 1.,
            depth_goal: 0.,
            open_goal: 1.,
            bass: [Svf::at(200., 0.7, rate as f32); 2],
            filtered: [0.; 2],
            motifs: [0; ERAS],
            accents: [Svf::at(2_400., 0.65, rate as f32); 2],
            transition: None,
            blend: Blend::new(rate),
            ahead: ReadAhead::new(rate),
            outgoing: ReadAhead::new(rate),
            progress: 0.,
            light: false,
            last_gate: None,
            muffled_until: None,
            waited: false,
            band: 0,
            band_mark: None,
        };
        player.refresh_current();
        player.refresh_incoming();
        player.refresh_motifs();
        player
    }

    fn refresh_current(&mut self) {
        let side = self.side();
        self.current = resolve(&self.songs, side);
        self.current_side = self.current.is_some().then_some(side);
    }

    fn refresh_incoming(&mut self) {
        let side = self.next_side();
        self.incoming = resolve(&self.songs, side);
        self.incoming_side = self.incoming.is_some().then_some(side);
    }

    fn refresh_motifs(&mut self) {
        for (i, slot) in self.motif_tracks.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = self.songs.get(i);
            }
        }
    }

    fn current_track(&self) -> &Arc<Track> {
        self.current
            .as_ref()
            .expect("a player starts with a loaded song")
    }

    fn incoming_track(&self) -> &Arc<Track> {
        self.incoming
            .as_ref()
            .or(self.current.as_ref())
            .expect("a player starts with a loaded song")
    }

    fn side(&self) -> usize {
        self.order[usize::from(self.lap).min(LAPS - 1)]
    }

    fn next_side(&self) -> usize {
        self.order[usize::from(self.lap + 1).min(LAPS - 1)]
    }

    /// Each return to the same song starts from its next peak.
    fn peak_for(&self, lap: u8) -> usize {
        let lap = usize::from(lap).min(LAPS - 1);
        let song = self.order[lap];
        self.order[..lap].iter().filter(|&&s| s == song).count()
    }

    pub fn set_order(&mut self, order: [u8; LAPS]) {
        self.order = order.map(usize::from);
        self.refresh_current();
        self.refresh_incoming();
    }

    /// Never touches the lap being played, or the next one after its blend has begun.
    pub fn replan(&mut self, order: [u8; LAPS]) {
        let kept = usize::from(self.lap) + 1 + usize::from(self.transition.is_some());
        for (slot, song) in self.order.iter_mut().zip(order).skip(kept) {
            *slot = usize::from(song);
        }
        if self.transition.is_none() {
            self.refresh_incoming();
        }
        self.refresh_motifs();
    }
    pub fn select(&mut self, clock: &mut BeatClock, lap: u8, beat: u64) {
        self.lap = lap;
        self.peak = self.peak_for(lap);
        self.refresh_current();
        self.refresh_incoming();
        self.refresh_motifs();
        clock.select(self.current_track().clone(), self.peak, beat);
        self.voice.reset();
        self.transition = None;
        self.last_gate = None;
        self.muffled_until = None;
        self.waited = false;
        self.blend.reset();
        self.ahead.invalidate();
        self.progress = 0.;
        self.motifs = [0; ERAS];
        self.band = 0;
        self.band_mark = None;
        self.shape(0., 1.);
        self.depth = 0.;
        self.open = 1.;
        self.filtered = [0.; 2];
        for f in self.bass.iter_mut().chain(&mut self.accents) {
            f.reset();
        }
    }

    pub fn shape(&mut self, depth: f32, open: f32) {
        self.depth_goal = sanitize_unit(depth, 0.);
        self.open_goal = sanitize_unit(open, 1.);
    }

    pub fn progress(&mut self, v: f32) {
        self.progress = self.progress.max(sanitize_unit(v, 0.).min(0.5));
    }

    pub fn lab_active(&self) -> bool {
        self.blend.lab_active()
    }

    pub fn take_band_step(&mut self) -> Option<u16> {
        self.band_mark.take()
    }

    pub fn ramp_target(&self) -> Option<f64> {
        self.transition
            .as_ref()
            .filter(|t| matches!(t.kind, BlendKind::Lab | BlendKind::Light))
            .map(|_| self.incoming_track().meta().bpm)
    }

    pub fn lighten(&mut self) {
        self.light = true;
        if let Some(t) = &mut self.transition
            && t.kind == BlendKind::Lab
        {
            t.kind = BlendKind::Light;
            self.blend.begin(t.kind);
        }
    }

    pub fn begin(&mut self, mut kind: BlendKind) {
        if self.lap >= 4 || self.transition.is_some() {
            return;
        }
        if kind == BlendKind::Lab && self.light {
            kind = BlendKind::Light;
        }
        self.refresh_incoming();
        let next = self.incoming_track();
        let meta = next.meta();
        let peak = self.peak_for(self.lap + 1) % meta.peaks.len();
        self.transition = Some(Transition {
            kind,
            start_beat: self.beat + 1,
            exit: None,
            gate_beat: None,
            half_step: 0.,
            cue: (meta.down + meta.cue[peak] * meta.meter) as usize,
            peak: next.grid().peak_sample(peak).expect("validated peak"),
            active: kind != BlendKind::Backspin,
            next_window: 0,
        });
        self.ahead.invalidate();
        self.outgoing.invalidate();
        if kind != BlendKind::Backspin {
            self.blend.begin(kind);
        }
    }

    pub fn gate(&mut self, info: GateInfo) {
        if info.final_lap {
            self.last_gate = Some(info.success);
            self.transition = None;
            self.blend.finish();
            return;
        }
        let already = self.transition.is_some();
        self.begin(BlendKind::CutIn);
        if let Some(t) = &mut self.transition {
            t.gate_beat = Some(
                self.beat as f64
                    + info.heard_frame.saturating_sub(self.at).min(self.span) as f64
                        / self.span as f64,
            );
            if !info.success {
                t.kind = BlendKind::Failure;
                t.active = true;
                self.blend.begin(t.kind);
                if !already {
                    self.progress = 0.;
                }
            } else {
                self.progress = 0.5;
            }
        }
    }

    pub fn resume(&mut self) {
        self.ahead.invalidate();
        self.outgoing.invalidate();
        self.voice.reset();
        if let Some(t) = &mut self.transition {
            t.next_window = 0;
            t.exit = None;
            if t.active {
                self.blend.begin(t.kind);
            }
        }
    }

    pub fn exit(&mut self, clock: &mut BeatClock, frame: u64, beat: u64, success: bool) {
        self.lap = (self.lap + 1).min(4);
        self.peak = self.peak_for(self.lap);
        self.refresh_current();
        self.refresh_incoming();
        self.refresh_motifs();
        clock.select(self.current_track().clone(), self.peak, beat);
        clock.continue_at(frame, beat);
        self.transition = None;
        self.progress = 0.;
        self.waited = false;
        self.blend.finish();
        self.voice.reset();
        if self.band != 0 {
            self.band = 0;
            self.band_mark = Some(0);
        }
        self.muffled_until = (!success).then(|| beat + 4 * u64::from(clock.song().meter));
        self.shape(0., 1.);
    }

    pub fn finish_lap(&mut self, clock: &mut BeatClock, frame: u64, beat: u64) -> bool {
        match self.last_gate.take() {
            Some(true) => {
                self.peak += 1;
                clock.select(self.current_track().clone(), self.peak, beat);
                clock.continue_at(frame, beat);
                self.voice.reset();
                true
            }
            Some(false) => {
                self.shape(0., 0.);
                false
            }
            None => false,
        }
    }

    pub fn beat(
        &mut self,
        clock: &BeatClock,
        beat: u64,
        frame: u64,
        next: u64,
        tunnel: TunnelState,
    ) {
        self.beat = beat;
        self.in_bar = clock.in_bar(beat) as usize;
        self.at = frame;
        self.span = next.saturating_sub(frame).max(1);
        (self.source, self.slope) = clock.read_head(beat);
        self.quiet = clock.quiet(beat);
        let side = self.side();
        if self.current_side != Some(side) {
            self.refresh_current();
        }
        let next_side = self.next_side();
        if self.incoming_side != Some(next_side) {
            self.refresh_incoming();
        }
        if self
            .motifs
            .iter()
            .zip(&self.motif_tracks)
            .any(|(&cars, slot)| cars > 0 && slot.is_none())
        {
            self.refresh_motifs();
        }
        let incoming_arc = self.incoming.as_ref().or(self.current.as_ref());
        let Some(t) = &mut self.transition else {
            return;
        };
        let incoming = incoming_arc.expect("a player starts with a loaded song");
        let grid = incoming.grid();
        let n = grid.beats.len();
        match tunnel {
            TunnelState::Active { exit_beat, .. } => {
                let exit = clock.frame_of_beat(exit_beat);
                t.exit = Some((exit_beat, exit));
                if t.kind == BlendKind::Backspin
                    && !t.active
                    && exit.saturating_sub(frame) <= u64::from(self.rate) * 3 / 2
                {
                    self.blend.begin(t.kind);
                    t.active = true;
                }
                // Correct the initial five-bar estimate at the next bar. This is
                // a seek only if the upcoming peak would otherwise miss the exit.
                if t.kind != BlendKind::Failure && (self.in_bar == 0 || self.waited) {
                    let peak_index = grid.beats.partition_point(|&s| s < t.peak);
                    let desired = peak_index.saturating_sub((exit_beat - beat) as usize);
                    if t.cue + beat.saturating_sub(t.start_beat) as usize != desired {
                        t.cue = desired;
                        t.start_beat = beat;
                        self.ahead.invalidate();
                        t.next_window = 0;
                    }
                    self.waited = false;
                }
            }
            TunnelState::Waiting { earliest_frame, .. } if frame >= earliest_frame => {
                // Hold on the last complete bar of the incoming cue until Release.
                if self.in_bar == 0 && !self.waited {
                    self.waited = true;
                    t.cue = grid
                        .beats
                        .partition_point(|&s| s < t.peak)
                        .saturating_sub(grid.meter as usize);
                    t.start_beat = beat;
                    self.ahead.invalidate();
                    t.next_window = 0;
                }
            }
            _ => {}
        }
        if t.cue >= n - 1 {
            t.cue = grid.down as usize;
        }
    }

    // A one-bar percussion accent per linked car. For two stems, extract the
    // transient band from an existing bar instead of introducing another recording.
    fn accents(&mut self, phase: f64) -> Frame {
        if self.motifs == [0; ERAS] {
            return [0.; 2];
        }
        let mut sum = [0.; 2];
        for (i, &cars) in self.motifs.iter().enumerate() {
            let Some(track) = self.motif_tracks[i].as_ref().filter(|_| cars > 0) else {
                continue;
            };
            let g = track.grid();
            for car in 0..cars as usize {
                let index =
                    g.down as usize + car * g.meter as usize + self.in_bar % g.meter as usize;
                if index + 1 >= g.beats.len() {
                    continue;
                }
                let pos =
                    g.beats[index] as f64 + phase * (g.beats[index + 1] - g.beats[index]) as f64;
                let s = track.sample(pos);
                for (c, x) in sum.iter_mut().enumerate() {
                    *x += s.drums[c] + s.backing[c];
                }
            }
        }
        std::array::from_fn(|c| self.accents[c].high(sum[c]) * 0.354_813_4)
    }

    pub fn viseme(&self, frame: u64) -> u8 {
        let position =
            self.source + frame.saturating_sub(self.at) as f64 * self.slope.unwrap_or(self.step);
        self.current_track().viseme(position)
    }

    pub fn mouth(&self, frame: u64, weights: [f32; 4]) -> u8 {
        if self.quiet || !weights.iter().any(|w| *w > 0.0001) {
            return 0;
        }
        let position =
            self.source + frame.saturating_sub(self.at) as f64 * self.slope.unwrap_or(self.step);
        self.current_track().vocal_level(position)
    }

    pub fn sample(&mut self, frame: u64, weights: [f32; 4]) -> Frame {
        let offset = frame.saturating_sub(self.at);
        let phase = offset as f64 / self.span as f64;
        let beat = self.beat as f64 + phase;
        let pos = self.source + offset as f64 * self.slope.unwrap_or(self.step);
        let current_track = self
            .current
            .as_ref()
            .expect("a player starts with a loaded song");
        let stems = current_track.playback(pos);
        let vocals = if let Some(speed) = self.slope
            && let Some(t) = &self.transition
        {
            if frame >= t.next_window || offset == 0 {
                self.outgoing.prepare(
                    frame as i64,
                    pos,
                    speed,
                    current_track,
                    t.kind == BlendKind::Light,
                );
            }
            self.outgoing.vocals(frame as i64)
        } else {
            stems.vocals
        };
        let voice = self
            .voice
            .apply(if self.quiet { [0.; 2] } else { vocals }, weights);
        let slew = (4. / self.span as f32).min(1.);
        self.depth += (self.depth_goal - self.depth) * slew;
        self.open += (self.open_goal - self.open) * slew;
        let accents = self.accents(phase);
        let mut current = std::array::from_fn(|c| {
            let low = self.bass[c].low(stems.backing[c]);
            let rhythm = stems.bass[c] + stems.drums[c];
            stems.other[c] + stems.backing[c] - low * self.depth
                + rhythm * (1. - self.depth)
                + voice[c]
                + accents[c]
        });
        let mut result = current;
        if let Some(t) = &mut self.transition
            && t.active
        {
            let incoming = self
                .incoming
                .as_ref()
                .or(self.current.as_ref())
                .expect("a player starts with a loaded song");
            let grid = incoming.grid();
            let n = grid.beats.len();
            let elapsed = self.beat.saturating_sub(t.start_beat) as usize;
            let width = if self.waited {
                grid.meter as usize
            } else {
                n - 1 - t.cue
            };
            let i = t.cue + elapsed % width.min(n - 1 - t.cue).max(1);
            let slope = (grid.beats[i + 1] - grid.beats[i]) as f64 / self.span as f64;
            let next_pos = grid.beats[i] as f64 + offset as f64 * slope;
            let left = t
                .exit
                .map_or(u64::MAX, |(_, end)| end.saturating_sub(frame));
            let p = if let (Some((end, _)), Some(gate)) = (t.exit, t.gate_beat) {
                let through = ((beat - gate) / (end as f64 - gate).max(0.01)).clamp(0., 1.) as f32;
                if t.kind == BlendKind::Failure {
                    self.progress
                } else {
                    0.5 + through * 0.5
                }
            } else {
                self.progress
            };
            if offset == 0 || offset == self.span / 2 || t.next_window == 0 {
                t.half_step = t.half_step.max(p);
                if matches!(t.kind, BlendKind::Lab | BlendKind::Light) {
                    let position = (t.half_step * f32::from(u16::MAX)).round() as u16;
                    if position != self.band {
                        self.band = position;
                        self.band_mark = Some(position);
                    }
                }
            }
            let light = matches!(t.kind, BlendKind::Light | BlendKind::Backspin)
                || (t.kind == BlendKind::Failure && !self.blend.lab_active());
            if self.slope.is_some() {
                let aligned = self.outgoing.read(frame as i64);
                let original = stems.accompaniment();
                for c in 0..2 {
                    current[c] += aligned[c] - original[c];
                }
            }
            if frame >= t.next_window {
                self.ahead
                    .prepare(frame as i64, next_pos, slope, incoming, light);
                let outgoing = self
                    .current
                    .as_ref()
                    .expect("a player starts with a loaded song");
                self.blend.prepare_lab(t.half_step, |rel| {
                    let a = if self.slope.is_some() {
                        self.outgoing.read(frame as i64 + i64::from(rel))
                    } else {
                        outgoing
                            .playback(pos + f64::from(rel) * self.step)
                            .accompaniment()
                    };
                    (a, self.ahead.read(frame as i64 + i64::from(rel)))
                });
                t.next_window = frame + HOP as u64;
            }
            let incoming_pcm = self.ahead.landing(incoming, t.peak, left, frame as i64);
            result = self.blend.process(current, incoming_pcm, t.half_step, beat);
            // Remove any residual crossover or time-stretch displacement before
            // landing. At Exit normal playback starts at the exact recorded sample.
            if left < u64::from(self.rate) / 200 {
                let x = (left as f32 * 200. / self.rate as f32).clamp(0., 1.);
                for c in 0..2 {
                    result[c] = incoming_pcm[c] + (result[c] - incoming_pcm[c]) * x;
                }
            }
        } else {
            self.blend.remember(current);
        }

        let mut open = self.open;
        if let Some(end) = self.muffled_until {
            if self.beat >= end {
                self.muffled_until = None;
            } else {
                let length = f64::from(self.current_track().grid().meter) * 4.;
                open = open.min((1. - (end as f64 - beat) / length).clamp(0., 1.) as f32);
            }
        }
        if open < 0.9999 {
            let hz = 350. * 48.0_f32.powf(open);
            let alpha = 1. - (-std::f32::consts::TAU * hz / self.rate as f32).exp();
            for (c, x) in result.iter_mut().enumerate() {
                self.filtered[c] += alpha * (*x - self.filtered[c]);
                *x = self.filtered[c];
            }
        } else {
            self.filtered = result;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_late_song_never_replaces_the_lap_being_played() {
        let mut p = Player::new(48_000, Arc::new(Library::new(0)));
        p.set_order([0, 1, 0, 1, 0]);
        p.lap = 1;
        p.replan([4, 5, 2, 5, 3]);
        assert_eq!(p.order, [0, 1, 2, 5, 3]);
        assert_eq!([0, 1, 2, 3, 4].map(|lap| p.peak_for(lap)), [0; 5]);
        p.set_order([0, 1, 0, 1, 0]);
        assert_eq!([0, 1, 2, 3, 4].map(|lap| p.peak_for(lap)), [0, 0, 1, 1, 2]);
    }
}
