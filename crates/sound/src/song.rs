//! Sample-accurate beat clock (zero fractional drift) and M0 135 BPM beat-only song synthesizer.
mod map;
use crate::deck::{BeatGrid, Track};
use crate::dsp::{Svf, ease, fall, flush, mix, sine, wrap};
use map::Mapping;
use std::sync::Arc;

/// Reference sample rate for song sample anchors (`song.json`).
pub const SONG_RATE: u32 = 48_000;
/// Default M0 beat-only song tempo.
pub const M0_BPM: u32 = 135;
/// Default beats per bar (4/4).
pub const M0_METER: u8 = 4;

/// Configuration for the beat-only M0 song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BeatSong {
    /// Tempo in beats per minute (clamped to `30..=300`).
    pub bpm: u32,
    /// Beats per bar (clamped to `1..=16`).
    pub meter: u8,
}

impl BeatSong {
    pub const fn new(bpm: u32, meter: u8) -> Self {
        let bpm = if bpm < 30 {
            30
        } else if bpm > 300 {
            300
        } else {
            bpm
        };
        let meter = if meter < 1 {
            1
        } else if meter > 16 {
            16
        } else {
            meter
        };
        Self { bpm, meter }
    }

    pub const fn m0_default() -> Self {
        Self {
            bpm: M0_BPM,
            meter: M0_METER,
        }
    }

    /// Per `docs/tech/audio.md` & `docs/features/music/design.md`:
    /// Songs below 100 BPM subdivide `When::Beat` to half-beats.
    #[inline]
    pub const fn half_beat_grid(&self) -> bool {
        self.bpm < 100
    }

    /// Beats per bar/section boundary (`When::Bar` and tunnel exits).
    /// Songs below 100 BPM use every 2 beats as a section boundary.
    #[inline]
    pub const fn section_beats(&self) -> u64 {
        if self.bpm < 100 { 2 } else { self.meter as u64 }
    }
}

impl Default for BeatSong {
    fn default() -> Self {
        Self::m0_default()
    }
}

/// Sample-accurate rational beat clock.
///
/// Every beat position is computed from an integer anchor frame using `u128` ceiling
/// division: `anchor + ceil(step * 60 * rate / bpm)`. Because positions are never updated
/// by repeatedly adding a rounded step, fractional error never accumulates even across hours.
#[derive(Debug)]
pub(crate) struct BeatClock {
    map: Option<Mapping>,
    song: BeatSong,
    rate: u32,
    /// Device frame corresponding to step 0 (the start of the current count-in or idle anchor).
    anchor_frame: u64,
    /// Step index at which `base_beat` begins (0 when idle, 3 after a 3-beat count-in).
    song_start_step: u64,
    /// Song beat index corresponding to `song_start_step`.
    base_beat: u64,
}

impl BeatClock {
    pub const fn new(song: BeatSong, rate: u32) -> Self {
        Self {
            map: None,
            song,
            rate,
            anchor_frame: 0,
            song_start_step: 0,
            base_beat: 0,
        }
    }

    pub const fn song(&self) -> BeatSong {
        self.song
    }

    pub fn select(&mut self, track: Arc<Track>, peak: usize, origin: u64) {
        let bpm = track.meta().bpm;
        // Keep the exact threshold even for measurements just below 100.
        let count_bpm = if bpm < 100. {
            bpm.round().min(99.)
        } else {
            bpm.round()
        };
        self.song = BeatSong::new(count_bpm as u32, track.grid().meter as u8);
        self.map = Some(Mapping::new(track, peak, origin));
    }

    pub fn in_bar(&self, beat: u64) -> u64 {
        self.map
            .as_ref()
            .map_or_else(|| beat % u64::from(self.song.meter), |map| map.in_bar(beat))
    }

    pub fn quiet(&self, beat: u64) -> bool {
        self.map.as_ref().is_some_and(|map| map.quiet(beat))
    }

    pub fn loops_at(&self, beat: u64) -> bool {
        self.map.as_ref().is_some_and(|map| map.loops_at(beat))
    }

    pub fn ramp_to(&mut self, frame: u64, earliest: u64, bpm: f64) {
        let first = self.beat_at_or_before(frame).saturating_add(1);
        let length = earliest.saturating_sub(self.frame_of_beat(first));
        if let Some(map) = &mut self.map {
            map.ramp(
                first,
                length * u64::from(SONG_RATE) / u64::from(self.rate),
                bpm,
            );
        }
    }

    /// Keep the fractional device-frame remainder across every normal beat.
    /// A retimed interval is instead read by WSOLA on its own beat grid.
    pub fn read_head(&self, beat: u64) -> (f64, Option<f64>) {
        let map = self.map.as_ref().expect("player always selects a track");
        let pos = map.source(beat) as f64;
        if map.retimed(beat) {
            let source = map.elapsed(beat + 1) - map.elapsed(beat);
            let frames = self.frame_of_beat(beat + 1) - self.frame_of_beat(beat);
            return (pos, Some(source as f64 / frames.max(1) as f64));
        }
        let elapsed = self.frame_of_beat(beat) - self.frame_of_beat(self.base_beat);
        let samples = map.elapsed(beat) - map.elapsed(self.base_beat);
        let remainder =
            elapsed as f64 * f64::from(SONG_RATE) / f64::from(self.rate) - samples as f64;
        (pos + remainder, None)
    }

    fn recorded_step(&self, step: u64, half: bool) -> Option<u64> {
        let map = self.map.as_ref()?;
        if step < self.song_start_step {
            return None;
        }
        let beat = self.base_beat.saturating_add(step - self.song_start_step);
        let start = map.time(self.base_beat);
        let here = map.time(beat);
        let count =
            (self.song_start_step * 60 * u64::from(self.rate)).div_ceil(u64::from(self.song.bpm));
        let offset = if half {
            let sum =
                u128::from(here - start) + u128::from(map.time(beat.saturating_add(1)) - start);
            (sum * u128::from(self.rate))
                .div_ceil(u128::from(SONG_RATE) * 2)
                .min(u128::from(u64::MAX)) as u64
        } else {
            BeatGrid::device_frame(here - start, self.rate)
        };
        Some(
            self.anchor_frame
                .saturating_add(count)
                .saturating_add(offset),
        )
    }

    /// Re-anchors the clock for a 3-beat count-in starting at `start_frame`,
    /// entering song beat `resume_beat` on step 3.
    pub fn start_count_in(&mut self, start_frame: u64, resume_beat: u64) {
        self.anchor_frame = start_frame;
        self.song_start_step = 3;
        self.base_beat = resume_beat;
    }

    /// 機器の入れ替え後は、最後に聞こえた拍からカウント無しで続ける。
    pub fn continue_at(&mut self, frame: u64, beat: u64) {
        self.anchor_frame = frame;
        self.base_beat = beat;
        self.song_start_step = 0;
    }

    /// Exact device frame of beat step `step` relative to `anchor_frame` (ceiling division).
    #[inline]
    pub fn frame_of_step(&self, step: u64) -> u64 {
        if let Some(frame) = self.recorded_step(step, false) {
            return frame;
        }
        let num = (step as u128) * 60u128 * (self.rate as u128);
        let den = self.song.bpm as u128;
        let offset = num.div_ceil(den) as u64;
        self.anchor_frame.saturating_add(offset)
    }

    /// Exact device frame of half-beat index `half_step` relative to `anchor_frame`.
    #[inline]
    pub fn frame_of_half_step(&self, half_step: u64) -> u64 {
        if let Some(frame) = self.recorded_step(half_step / 2, !half_step.is_multiple_of(2)) {
            return frame;
        }
        let num = (half_step as u128) * 30u128 * (self.rate as u128);
        let den = self.song.bpm as u128;
        let offset = num.div_ceil(den) as u64;
        self.anchor_frame.saturating_add(offset)
    }

    /// Exact device frame of a musical song beat `beat` (`beat >= self.base_beat`).
    #[inline]
    pub fn frame_of_beat(&self, beat: u64) -> u64 {
        let delta = beat.saturating_sub(self.base_beat);
        self.frame_of_step(self.song_start_step.saturating_add(delta))
    }

    pub fn midpoint(&self, beat: u64) -> u64 {
        self.frame_of_half_step(
            (self.song_start_step + beat.saturating_sub(self.base_beat)) * 2 + 1,
        )
    }

    /// Exact 48 kHz song sample position of song beat `beat`.
    #[inline]
    pub fn song_sample_of_beat(&self, beat: u64) -> u64 {
        if let Some(map) = &self.map {
            return map.source(beat);
        }
        let num = (beat as u128) * 60u128 * (SONG_RATE as u128);
        let den = self.song.bpm as u128;
        num.div_ceil(den) as u64
    }

    /// Smallest integer step `s` such that `frame_of_step(s) >= target_frame`.
    pub fn next_step_at_or_after(&self, target_frame: u64) -> u64 {
        if target_frame <= self.anchor_frame {
            return 0;
        }
        let delta = (target_frame - self.anchor_frame) as u128;
        if self.map.is_some() {
            // Validated recorded beats are at least 100 ms apart.
            let mut lo = 0;
            let mut hi = (delta * 10 / u128::from(self.rate)) as u64 + 4;
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if self.frame_of_step(mid) < target_frame {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            return lo;
        }
        let num = delta * (self.song.bpm as u128);
        let den = 60u128 * (self.rate as u128);
        // Estimate floor and step forward by at most 1-2 to satisfy ceiling condition exactly.
        let mut step = (num / den) as u64;
        while self.frame_of_step(step) < target_frame {
            step += 1;
        }
        while step > 0 && self.frame_of_step(step - 1) >= target_frame {
            step -= 1;
        }
        step
    }

    /// Smallest half-beat step `h` such that `frame_of_half_step(h) >= target_frame`.
    fn next_half_step_at_or_after(&self, target_frame: u64) -> u64 {
        if self.map.is_some() {
            let whole = self.next_step_at_or_after(target_frame) * 2;
            return if whole > 0 && self.frame_of_half_step(whole - 1) >= target_frame {
                whole - 1
            } else {
                whole
            };
        }
        if target_frame <= self.anchor_frame {
            return 0;
        }
        let delta = (target_frame - self.anchor_frame) as u128;
        let num = delta * (self.song.bpm as u128);
        let den = 30u128 * (self.rate as u128);
        let mut half = (num / den) as u64;
        while self.frame_of_half_step(half) < target_frame {
            half += 1;
        }
        while half > 0 && self.frame_of_half_step(half - 1) >= target_frame {
            half -= 1;
        }
        half
    }

    /// Next beat boundary at or after `frame` (half-beat when BPM < 100).
    pub fn next_beat_frame_at_or_after(&self, frame: u64) -> u64 {
        if self.song.half_beat_grid() {
            let h = self.next_half_step_at_or_after(frame);
            self.frame_of_half_step(h)
        } else {
            let s = self.next_step_at_or_after(frame);
            self.frame_of_step(s)
        }
    }

    /// Next bar/section boundary (in song beats) at or after `frame`.
    /// Returns `(song_beat_index, device_frame)`.
    pub fn next_bar_at_or_after(&self, frame: u64) -> (u64, u64) {
        let section = if self.map.as_ref().is_some_and(Mapping::subdivide) {
            2
        } else {
            self.song.section_beats()
        };
        let step = self.next_step_at_or_after(frame).max(self.song_start_step);
        let mut beat = self.base_beat + (step - self.song_start_step);
        let rem = self.in_bar(beat) % section;
        if rem != 0 {
            beat += section - rem;
        }
        let mut bar_frame = self.frame_of_beat(beat);
        while bar_frame < frame {
            beat += section;
            bar_frame = self.frame_of_beat(beat);
        }
        (beat, bar_frame)
    }

    /// Resolves `When::Snap`: snaps to next beat if within `snap_frames`, else `frame`.
    pub fn snap_frame(&self, frame: u64, snap_frames: u64) -> u64 {
        let next = self.next_beat_frame_at_or_after(frame);
        if next.saturating_sub(frame) <= snap_frames {
            next
        } else {
            frame
        }
    }

    /// Most recent song beat at or before `frame` (for pause/resume rewind < 1 beat).
    pub fn beat_at_or_before(&self, frame: u64) -> u64 {
        let start_frame = self.frame_of_step(self.song_start_step);
        if frame <= start_frame {
            return self.base_beat;
        }
        let next = self.next_step_at_or_after(frame);
        let current_step = if self.frame_of_step(next) == frame {
            next
        } else {
            next.saturating_sub(1)
        };
        if current_step <= self.song_start_step {
            self.base_beat
        } else {
            self.base_beat + (current_step - self.song_start_step)
        }
    }
}

/// Synthesized M0 beat-only song voice (downbeat thump + crisp beat click + count-in + drop).
///
/// Uses a smooth lowpass filter for tunnel / miss-muffle effects without external files.
pub(crate) struct BeatSynth {
    rate: f32,
    // Beat click tone
    click_phase: f32,
    click_step: f32,
    click_env: f32,
    click_decay: f32,
    click_gain: f32,
    // Downbeat/drop low punch
    body_phase: f32,
    body_freq: f32,
    body_end_freq: f32,
    body_pitch_decay: f32,
    body_env: f32,
    body_decay: f32,
    body_gain: f32,
    // Count-in tone (kept clean & distinct from beat ticks)
    count_phase: f32,
    count_step: f32,
    count_env: f32,
    count_decay: f32,
    count_gain: f32,
    // Tunnel/miss lowpass filter on the song bus
    filter: [Svf; 2],
    cutoff_now: f32,
    cutoff_goal: f32,
    cutoff_ease: f32,
    tune_counter: u32,
}

impl BeatSynth {
    pub fn new(rate: f32) -> Self {
        Self {
            rate,
            click_phase: 0.0,
            click_step: 880.0 / rate,
            click_env: 0.0,
            click_decay: fall(0.035, rate),
            click_gain: 0.0,
            body_phase: 0.0,
            body_freq: 120.0,
            body_end_freq: 52.0,
            body_pitch_decay: fall(0.04, rate),
            body_env: 0.0,
            body_decay: fall(0.09, rate),
            body_gain: 0.0,
            count_phase: 0.0,
            count_step: 1046.5 / rate,
            count_env: 0.0,
            count_decay: fall(0.04, rate),
            count_gain: 0.0,
            filter: [Svf::at(18_000.0, 0.7, rate); 2],
            cutoff_now: 18_000.0,
            cutoff_goal: 18_000.0,
            cutoff_ease: ease(0.06, rate),
            tune_counter: 0,
        }
    }

    /// Triggers a beat tick. `downbeat` adds a gentle warm kick body and higher click pitch.
    pub fn trigger_beat(&mut self, downbeat: bool) {
        self.click_phase = 0.0;
        if downbeat {
            self.click_step = 1174.66 / self.rate; // D6
            self.click_env = 1.0;
            self.click_decay = fall(0.045, self.rate);
            self.click_gain = 0.14;

            self.body_phase = 0.0;
            self.body_freq = 130.0;
            self.body_end_freq = 52.0;
            self.body_pitch_decay = fall(0.045, self.rate);
            self.body_env = 1.0;
            self.body_decay = fall(0.11, self.rate);
            self.body_gain = 0.17;
        } else {
            self.click_step = 880.0 / self.rate; // A5
            self.click_env = 1.0;
            self.click_decay = fall(0.030, self.rate);
            self.click_gain = 0.095;
        }
    }

    /// Triggers a drop accent on lap start or successful warp tunnel exit.
    pub fn trigger_drop(&mut self) {
        self.click_phase = 0.0;
        self.click_step = 1567.98 / self.rate; // G6
        self.click_env = 1.0;
        self.click_decay = fall(0.08, self.rate);
        self.click_gain = 0.18;

        self.body_phase = 0.0;
        self.body_freq = 170.0;
        self.body_end_freq = 48.0;
        self.body_pitch_decay = fall(0.08, self.rate);
        self.body_env = 1.0;
        self.body_decay = fall(0.22, self.rate);
        self.body_gain = 0.24;
    }

    /// Triggers a count-in click (`remaining` = 3, 2, 1).
    pub fn trigger_count(&mut self, remaining: u8) {
        self.count_phase = 0.0;
        let hz = match remaining {
            1 => 1318.51, // E6 on final count
            _ => 1046.50, // C6 on 3 and 2
        };
        self.count_step = hz / self.rate;
        self.count_env = 1.0;
        self.count_decay = fall(0.045, self.rate);
        self.count_gain = 0.16;
    }

    /// Sets the target lowpass cutoff (18 kHz = fully open, ~500 Hz = muffled).
    pub fn set_filter(&mut self, cutoff_hz: f32, transition_secs: f32) {
        self.cutoff_goal = cutoff_hz.clamp(220.0, 18_000.0);
        self.cutoff_ease = ease(transition_secs.max(0.01), self.rate);
    }

    /// Immediately resets song synthesis envelopes (called after pause fade reaches silence).
    pub fn silence_song(&mut self) {
        self.click_env = 0.0;
        self.body_env = 0.0;
        self.filter[0].reset();
        self.filter[1].reset();
    }

    /// Renders one stereo sample, returning `(song_l, song_r, count_l, count_r)`.
    /// Keeping count-in separate lets count-in clicks play crisply during unpause.
    #[inline]
    pub fn sample(&mut self) -> (f32, f32, f32, f32) {
        let mut song = 0.0f32;
        if self.click_env > 1.0e-5 {
            self.click_phase = wrap(self.click_phase + self.click_step);
            let s1 = sine(self.click_phase);
            let s2 = sine(wrap(self.click_phase * 2.0));
            song += (s1 * 0.8 + s2 * 0.2) * self.click_env * self.click_gain;
            self.click_env = flush(self.click_env * self.click_decay);
        } else {
            self.click_env = 0.0;
        }

        if self.body_env > 1.0e-5 {
            self.body_freq =
                self.body_end_freq + (self.body_freq - self.body_end_freq) * self.body_pitch_decay;
            self.body_phase = wrap(self.body_phase + self.body_freq / self.rate);
            song += sine(self.body_phase) * self.body_env * self.body_gain;
            self.body_env = flush(self.body_env * self.body_decay);
        } else {
            self.body_env = 0.0;
        }

        // Smooth filter cutoff and apply lowpass when muffled.
        self.cutoff_now += (self.cutoff_goal - self.cutoff_now) * self.cutoff_ease;
        if (self.cutoff_goal - self.cutoff_now).abs() < 1.0 {
            self.cutoff_now = self.cutoff_goal;
        }
        let (sl, sr) = if self.cutoff_now < 17_500.0 {
            if self.tune_counter.is_multiple_of(16) {
                self.filter[0].tune(self.cutoff_now, 0.75, self.rate);
                self.filter[1].tune(self.cutoff_now, 0.75, self.rate);
            }
            self.tune_counter = self.tune_counter.wrapping_add(1);
            let l = self.filter[0].low(song);
            let r = self.filter[1].low(song);
            (l, r)
        } else {
            self.tune_counter = 0;
            (song, song)
        };

        let mut count = 0.0f32;
        if self.count_env > 1.0e-5 {
            self.count_phase = wrap(self.count_phase + self.count_step);
            let tone = mix(
                sine(self.count_phase),
                sine(wrap(self.count_phase * 2.0)),
                0.22,
            );
            count = tone * self.count_env * self.count_gain;
            self.count_env = flush(self.count_env * self.count_decay);
        } else {
            self.count_env = 0.0;
        }

        (sl, sr, count, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beat_clock_has_zero_drift_over_ten_minutes() {
        for rate in [44_100u32, 48_000u32] {
            for bpm in [80u32, 128u32, 135u32, 174u32] {
                let clock = BeatClock::new(BeatSong::new(bpm, 4), rate);
                let beats_in_10_min = (bpm as u64) * 10;
                let expected = 600u64 * (rate as u64);
                assert_eq!(clock.frame_of_beat(beats_in_10_min), expected);
            }
        }
    }

    #[test]
    fn beat_clock_next_step_exact_around_boundaries() {
        for rate in [44_100u32, 48_000u32] {
            let clock = BeatClock::new(BeatSong::m0_default(), rate);
            for b in 1..20u64 {
                let f = clock.frame_of_beat(b);
                assert_eq!(clock.next_beat_frame_at_or_after(f - 1), f);
                assert_eq!(clock.next_beat_frame_at_or_after(f), f);
                assert_eq!(
                    clock.next_beat_frame_at_or_after(f + 1),
                    clock.frame_of_beat(b + 1)
                );
            }
        }
    }
}
