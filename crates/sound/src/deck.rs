//! Validated song metadata and aligned playback of existing recorded stems.
use std::{collections::BTreeMap, io::Cursor, sync::Arc};

mod viseme;
use lewton::inside_ogg::OggStreamReader;
use serde_json::Value;

pub const RATE: u32 = 48_000;
pub const MAX_FRAMES: u64 = RATE as u64 * 270;
const MAX_META: usize = 2 << 20;

/// Canonical metadata. All positions are source frames at 48 kHz.
#[derive(Clone, Debug)]
pub struct SongMeta {
    pub id: String,
    pub bpm: f64,
    pub beats: Vec<u64>,
    pub down: u32,
    pub meter: u32,
    pub peaks: Vec<u32>,
    pub cue: Vec<u32>,
    pub stems: BTreeMap<String, String>,
    /// Retains credits, lyrics and presentation metadata without losing fields.
    pub raw: Value,
}

impl SongMeta {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_META {
            return Err("song metadata exceeds 2 MiB".into());
        }
        let raw: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        let string = |key: &str| -> Result<String, String> {
            raw.get(key)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty() && s.len() <= 1024)
                .map(str::to_owned)
                .ok_or_else(|| format!("missing or invalid {key}"))
        };
        let id = string("id")?;
        if id.len() > 80
            || !id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        {
            return Err("invalid song id".into());
        }
        for key in ["title", "genre", "language", "key"] {
            string(key)?;
        }
        let bpm = raw["bpm"]
            .as_f64()
            .filter(|b| b.is_finite() && (30.0..=300.0).contains(b))
            .ok_or("invalid bpm")?;
        let integers = |key: &str| -> Result<Vec<u64>, String> {
            let a = raw[key]
                .as_array()
                .ok_or_else(|| format!("invalid {key}"))?;
            if a.len() > 4096 {
                return Err(format!("too many {key}"));
            }
            a.iter()
                .map(|v| v.as_u64().ok_or_else(|| format!("non-integer {key}")))
                .collect()
        };
        let beats = integers("beats")?;
        if beats.len() < 9
            || beats.last().copied().unwrap_or(0) > MAX_FRAMES
            || beats.windows(2).any(|b| {
                b[1] <= b[0] || b[1] - b[0] < RATE as u64 / 10 || b[1] - b[0] > RATE as u64 * 4
            })
        {
            return Err("invalid beat positions".into());
        }
        let meter = raw["meter"]
            .as_u64()
            .filter(|v| (1..=16).contains(v))
            .ok_or("invalid meter")? as u32;
        let down = raw["down"]
            .as_u64()
            .filter(|v| *v < meter as u64)
            .ok_or("invalid down")? as u32;
        if down as usize >= beats.len() - 1 {
            return Err("downbeat outside recorded beats".into());
        }
        let bars = (beats.len() - 1 - down as usize) / meter as usize;
        let peaks = integers("peaks")?;
        let cue = integers("cue")?;
        if peaks.is_empty()
            || peaks.len() != cue.len()
            || peaks.windows(2).any(|p| p[1] <= p[0])
            || peaks
                .iter()
                .zip(&cue)
                .any(|(&p, &c)| p >= bars as u64 || c > p)
        {
            return Err("invalid peaks or cues".into());
        }
        if let Some(quiet) = raw.get("quiet") {
            let q = quiet.as_array().ok_or("invalid quiet ranges")?;
            for range in q {
                let r = range
                    .as_array()
                    .filter(|a| a.len() == 2)
                    .ok_or("invalid quiet range")?;
                let (s, e) = (
                    r[0].as_u64().ok_or("invalid quiet start")?,
                    r[1].as_u64().ok_or("invalid quiet end")?,
                );
                if s >= e || e > bars as u64 {
                    return Err("quiet range outside bars".into());
                }
            }
        }
        let stems: BTreeMap<String, String> =
            serde_json::from_value(raw["stems"].clone()).map_err(|e| e.to_string())?;
        let keys: Vec<_> = stems.keys().map(String::as_str).collect();
        if keys != ["backing", "vocals"] && keys != ["bass", "drums", "other", "vocals"] {
            return Err("expected vocals plus backing or bass/drums/other".into());
        }
        if stems.values().any(|s| {
            s.is_empty()
                || s.len() > 128
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
                || s.starts_with('.')
                || s.contains("..")
        }) {
            return Err("unsafe stem filename".into());
        }
        Ok(Self {
            id,
            bpm,
            beats,
            down,
            meter,
            peaks: peaks.into_iter().map(|v| v as u32).collect(),
            cue: cue.into_iter().map(|v| v as u32).collect(),
            stems,
            raw,
        })
    }

    pub fn grid(&self) -> BeatGrid {
        BeatGrid {
            beats: self.beats.clone(),
            down: self.down,
            meter: self.meter,
            peaks: self.peaks.clone(),
            half: self.bpm < 100.0,
        }
    }
}

/// Irregular beat positions are authoritative. Conversion always uses the original position.
#[derive(Clone, Debug)]
pub struct BeatGrid {
    pub beats: Vec<u64>,
    pub down: u32,
    pub meter: u32,
    pub peaks: Vec<u32>,
    pub half: bool,
}
impl BeatGrid {
    pub fn beats(&self) -> &[u64] {
        &self.beats
    }
    pub fn previous(&self, pos48: f64) -> u64 {
        let n = self.beats.partition_point(|&p| (p as f64) <= pos48);
        self.beats[n.saturating_sub(1)]
    }
    /// At or after position. Half beat boundaries are exact midpoints of adjacent beats.
    pub fn next(&self, pos48: f64, half: bool) -> f64 {
        let n = self.beats.partition_point(|&p| (p as f64) < pos48);
        if half && n > 0 && n < self.beats.len() {
            let mid = (self.beats[n - 1] + self.beats[n]) as f64 * 0.5;
            if mid >= pos48 {
                return mid;
            }
        }
        self.beats[n.min(self.beats.len() - 1)] as f64
    }
    pub fn bar_sample(&self, bar: u32) -> Option<u64> {
        self.beats
            .get(self.down as usize + bar as usize * self.meter as usize)
            .copied()
    }
    pub fn peak_sample(&self, index: usize) -> Option<u64> {
        self.bar_sample(*self.peaks.get(index)?)
    }
    pub fn loop_start(&self) -> u64 {
        self.peak_sample(self.peaks.len() - 1)
            .expect("validated peak")
    }
    pub fn loop_end(&self) -> u64 {
        let bar = (self.beats.len() - 1 - self.down as usize) / self.meter as usize;
        self.bar_sample(bar as u32).expect("validated final bar")
    }
    pub fn wrap(&self, pos48: f64) -> f64 {
        let end = self.loop_end() as f64;
        if !pos48.is_finite() || pos48 < 0.0 {
            return 0.0;
        }
        if pos48 < end {
            pos48
        } else {
            let start = self.loop_start() as f64;
            start + (pos48 - end).rem_euclid(end - start)
        }
    }
    /// First device frame that reaches this original source sample.
    pub fn device_frame(sample48: u64, rate: u32) -> u64 {
        ((sample48 as u128 * rate as u128).div_ceil(RATE as u128)).min(u64::MAX as u128) as u64
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StemFrame {
    pub vocals: [f32; 2],
    pub bass: [f32; 2],
    pub drums: [f32; 2],
    pub other: [f32; 2],
    pub backing: [f32; 2],
}
impl StemFrame {
    pub fn accompaniment(&self) -> [f32; 2] {
        [
            self.backing[0] + self.bass[0] + self.drums[0] + self.other[0],
            self.backing[1] + self.bass[1] + self.drums[1] + self.other[1],
        ]
    }
}

#[derive(Debug)]
pub(crate) struct Clip {
    pub(crate) samples: Vec<i16>,
    pub(crate) channels: usize,
}

/// Inspect page framing before decoding so a truncated stream cannot masquerade as a short stem.
fn ogg_end(bytes: &[u8]) -> Result<u64, String> {
    let mut offset = 0;
    let mut serial = None;
    let mut sequence = 0_u32;
    while offset < bytes.len() {
        let header = bytes
            .get(offset..offset + 27)
            .ok_or("truncated Ogg header")?;
        if &header[..4] != b"OggS" || header[4] != 0 || header[5] & !7 != 0 {
            return Err("invalid Ogg page".into());
        }
        let stream = u32::from_le_bytes(header[14..18].try_into().unwrap());
        let seq = u32::from_le_bytes(header[18..22].try_into().unwrap());
        if seq != sequence
            || serial.is_some_and(|s| s != stream)
            || (sequence == 0) != (header[5] & 2 != 0)
        {
            return Err("chained or discontinuous Ogg pages".into());
        }
        serial = Some(stream);
        sequence = sequence.checked_add(1).ok_or("too many Ogg pages")?;
        let segments = header[26] as usize;
        let lacing = bytes
            .get(offset + 27..offset + 27 + segments)
            .ok_or("truncated Ogg lacing")?;
        let length = lacing.iter().map(|&n| n as usize).sum::<usize>();
        offset += 27 + segments + length;
        if offset > bytes.len() {
            return Err("truncated Ogg payload".into());
        }
        if header[5] & 4 != 0 {
            let end = u64::from_le_bytes(header[6..14].try_into().unwrap());
            if offset != bytes.len() || end == 0 || end > MAX_FRAMES {
                return Err("invalid final Ogg granule or trailing data".into());
            }
            return Ok(end);
        }
    }
    Err("missing Ogg end-of-stream page".into())
}

impl Clip {
    fn decode(bytes: &[u8]) -> Result<Self, String> {
        Self::read(bytes, MAX_FRAMES, false)
    }
    pub(crate) fn recording(bytes: &[u8]) -> Result<Self, String> {
        Self::read(bytes, 6 * u64::from(RATE), true)
    }
    fn read(bytes: &[u8], limit: u64, mono: bool) -> Result<Self, String> {
        let final_frame = ogg_end(bytes)?;
        if final_frame > limit {
            return Err("recording exceeds duration limit".into());
        }
        let mut reader = OggStreamReader::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
        let channels = reader.ident_hdr.audio_channels as usize;
        if reader.ident_hdr.audio_sample_rate != RATE
            || !(1..=2).contains(&channels)
            || (mono && channels != 1)
        {
            return Err("stem must be 48 kHz mono/stereo Vorbis".into());
        }
        const MAX_VORBIS_PAD: u64 = 8192;
        let serial = reader.stream_serial();
        let cap = (final_frame as usize + MAX_VORBIS_PAD as usize) * channels;
        let mut samples = Vec::with_capacity(cap);
        loop {
            let first_page = reader.get_last_absgp().is_none();
            let Some(mut packet) = reader.read_dec_packet_itl().map_err(|e| e.to_string())? else {
                break;
            };
            // Lewton normally trims the last packet against the preceding page.
            // Very short calls can have just one audio page. Only its last packet
            // may contain padding beyond the declared end.
            if mono
                && first_page
                && reader.get_last_absgp() == Some(final_frame)
                && samples.len() < final_frame as usize
            {
                packet.truncate(final_frame as usize - samples.len());
            }
            if reader.stream_serial() != serial
                || reader.ident_hdr.audio_channels as usize != channels
                || reader.ident_hdr.audio_sample_rate != RATE
            {
                return Err("chained stems are unsupported".into());
            }
            if packet.len() % channels != 0
                || samples.len() + packet.len() > (limit + MAX_VORBIS_PAD) as usize * channels
            {
                return Err("stem exceeds duration limit".into());
            }
            samples.extend(packet);
        }
        // Vorbis I §A.2: EOS page granule is authoritative. A trailing flush
        // packet can leave up to one block of encoder padding from the packet
        // before it untrimmed in lewton 0.10.2.
        let frames = samples.len() / channels;
        if reader.get_last_absgp() == Some(final_frame)
            && frames as u64 > final_frame
            && frames as u64 - final_frame <= MAX_VORBIS_PAD
        {
            samples.truncate(final_frame as usize * channels);
        }
        let frames = samples.len() / channels;
        if frames == 0
            || frames as u64 != final_frame
            || reader.get_last_absgp() != Some(frames as u64)
        {
            return Err("incomplete or inconsistent Vorbis granule position".into());
        }
        Ok(Self { samples, channels })
    }
    pub(crate) fn frames(&self) -> u64 {
        (self.samples.len() / self.channels) as u64
    }
    pub(crate) fn sample(&self, pos: f64) -> [f32; 2] {
        if !pos.is_finite() || pos < 0.0 || pos >= self.frames() as f64 {
            return [0.0; 2];
        }
        let i = pos as usize;
        let j = (i + 1).min(self.frames() as usize - 1);
        let t = (pos - i as f64) as f32;
        std::array::from_fn(|ch| {
            let c = ch.min(self.channels - 1);
            let a = self.samples[i * self.channels + c] as f32;
            let b = self.samples[j * self.channels + c] as f32;
            (a + (b - a) * t) / 32768.0
        })
    }
}

#[derive(Debug)]
pub struct Track {
    meta: SongMeta,
    grid: BeatGrid,
    clips: [Option<Clip>; 5],
    levels: Vec<u8>,
    visemes: Option<Vec<viseme::Cue>>,
    frames: u64,
}
impl Track {
    pub fn read(mut read: impl FnMut(&str) -> Result<Vec<u8>, String>) -> Result<Self, String> {
        let meta = SongMeta::parse(&read("song.json")?)?;
        let grid = meta.grid();
        let mut clips = std::array::from_fn(|_| None);
        let mut frames = None;
        for role in meta.stems.keys() {
            let clip = Clip::decode(&read(&format!("{role}.ogg"))?)?;
            if frames.is_some_and(|f| f != clip.frames()) {
                return Err("stems have different frame counts".into());
            }
            frames = Some(clip.frames());
            clips[role_index(role)] = Some(clip);
        }
        let frames = frames.ok_or("no stems")?;
        if meta.beats.last().copied().unwrap_or(0) >= frames {
            return Err("beat position outside stem".into());
        }
        let levels: Vec<u8> =
            serde_json::from_slice(&read("vocal-level")?).map_err(|e| e.to_string())?;
        if levels.len() != frames.div_ceil(960) as usize {
            return Err("vocal-level length differs from stem".into());
        }
        let visemes = viseme::parse(&meta.raw, frames)?;
        Ok(Self {
            meta,
            grid,
            clips,
            levels,
            visemes,
            frames,
        })
    }
    pub fn meta(&self) -> &SongMeta {
        &self.meta
    }
    pub fn grid(&self) -> &BeatGrid {
        &self.grid
    }
    pub fn frames(&self) -> u64 {
        self.frames
    }
    pub fn sample(&self, pos48: f64) -> StemFrame {
        let pos = self.grid.wrap(pos48);
        let sample = |index: usize| {
            self.clips[index]
                .as_ref()
                .map_or([0.0; 2], |c| c.sample(pos))
        };
        StemFrame {
            vocals: sample(0),
            bass: sample(1),
            drums: sample(2),
            other: sample(3),
            backing: sample(4),
        }
    }
    pub fn viseme(&self, pos48: f64) -> u8 {
        viseme::shape(self.visemes.as_deref(), self.grid.wrap(pos48))
    }
    pub fn vocal_level(&self, pos48: f64) -> u8 {
        self.levels
            .get((self.grid.wrap(pos48) / 960.0) as usize)
            .copied()
            .unwrap_or(0)
    }
    /// Cross into the pre-roll of the repeated peak over the last 5 ms.
    /// The first frame of the next peak, and all other PCM, stay untouched.
    pub(crate) fn playback(&self, position: f64) -> StemFrame {
        let pos = self.grid.wrap(position);
        let left = self.grid.loop_end() as f64 - pos;
        let mut a = self.sample(pos);
        let head = self.grid.loop_start() as f64;
        if left < 240. && head >= 240. {
            let b = self.sample(head - left);
            let t = (left / 240.) as f32;
            let fade = |x: &mut [f32; 2], y: [f32; 2]| {
                for c in 0..2 {
                    x[c] = y[c] + (x[c] - y[c]) * t;
                }
            };
            fade(&mut a.vocals, b.vocals);
            fade(&mut a.backing, b.backing);
            fade(&mut a.drums, b.drums);
            fade(&mut a.bass, b.bass);
            fade(&mut a.other, b.other);
        }
        a
    }
    #[cfg(test)]
    pub(crate) fn fixture(meta: SongMeta, frames: usize) -> Self {
        let grid = meta.grid();
        let mut clips = std::array::from_fn(|_| None);
        for role in meta.stems.keys() {
            clips[role_index(role)] = Some(Clip {
                samples: vec![0; frames],
                channels: 1,
            });
        }
        Self {
            meta,
            grid,
            clips,
            levels: vec![0; frames.div_ceil(960)],
            visemes: None,
            frames: frames as u64,
        }
    }
}

fn role_index(role: &str) -> usize {
    match role {
        "vocals" => 0,
        "bass" => 1,
        "drums" => 2,
        "other" => 3,
        "backing" => 4,
        _ => unreachable!("validated stem role"),
    }
}

/// One exact rational source position shared by all stems.
pub struct Deck {
    pub track: Arc<Track>,
    rate: u32,
    numerator: u128,
}
impl Deck {
    pub fn new(track: Arc<Track>, rate: u32) -> Self {
        Self {
            track,
            rate: rate.clamp(8000, 384000),
            numerator: 0,
        }
    }
    pub fn seek(&mut self, pos48: u64) {
        self.numerator = pos48 as u128 * self.rate as u128;
        self.wrap();
    }
    pub fn position(&self) -> f64 {
        self.numerator as f64 / self.rate as f64
    }
    pub fn sample(&self) -> StemFrame {
        self.track.sample(self.position())
    }
    pub fn advance(&mut self) {
        self.numerator += RATE as u128;
        self.wrap();
    }
    fn wrap(&mut self) {
        let end = self.track.grid.loop_end() as u128 * self.rate as u128;
        if self.numerator >= end {
            let start = self.track.grid.loop_start() as u128 * self.rate as u128;
            self.numerator = start + (self.numerator - end) % (end - start);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn metadata(four: bool) -> SongMeta {
        let stems = if four {
            serde_json::json!({"vocals":"vocals.flac","bass":"bass.flac","drums":"drums.flac","other":"other.flac"})
        } else {
            serde_json::json!({"vocals":"vocals.flac","backing":"backing.flac"})
        };
        let raw = serde_json::json!({"id":"fixture","title":"Numerical fixture","genre":"test","language":"en","key":"D","bpm":135.0,"beats":(0..33).map(|i| i*21333_u64+(i%3)*7).collect::<Vec<_>>(),"down":0,"meter":4,"peaks":[1,3],"cue":[0,2],"stems":stems,"quiet":[[0,1]]});
        SongMeta::parse(&serde_json::to_vec(&raw).unwrap()).unwrap()
    }
    #[test]
    fn passenger_uses_the_recorded_level_table_at_both_device_rates() {
        for rate in [44_100, 48_000] {
            let mut track = Track::fixture(metadata(false), 700_000);
            track.levels[0] = 204;
            let track = Arc::new(track);
            let songs = crate::library::Library::new(1);
            assert!(songs.put(0, track.clone()) && !songs.put(0, track));
            let mut player = crate::player::Player::new(rate, Arc::new(songs));
            // 読めていない曲の番号でも、読めている曲で鳴る。
            player.set_order([3, 1, 0, 1, 2]);
            assert_eq!(player.mouth(0, [0.; 4]), 0);
            assert_eq!(player.mouth(0, [1., 0., 0., 0.]), 204);
            let boundary = rate / 50;
            assert_eq!(player.mouth(u64::from(boundary - 1), [1., 0., 0., 0.]), 204);
            assert_eq!(player.mouth(u64::from(boundary), [1., 0., 0., 0.]), 0);
        }
    }

    #[test]
    fn metadata_rejects_invalid_grids_and_roles() {
        let m = metadata(false);
        for (key, value) in [
            ("beats", serde_json::json!([0, 1, 2, 3, 4, 5, 6, 7, 8])),
            ("peaks", serde_json::json!([3, 1])),
            ("cue", serde_json::json!([0])),
            ("down", serde_json::json!(4)),
            ("meter", serde_json::json!(0)),
            ("bpm", serde_json::json!(0)),
            (
                "stems",
                serde_json::json!({"vocals":"../private.flac","backing":"backing.flac"}),
            ),
            ("stems", serde_json::json!({"vocals":"vocals.flac"})),
            ("quiet", serde_json::json!([[3, 99]])),
        ] {
            let mut raw = m.raw.clone();
            raw[key] = value;
            assert!(
                SongMeta::parse(&serde_json::to_vec(&raw).unwrap()).is_err(),
                "{key}"
            );
        }
    }
    #[test]
    fn next_and_previous_use_recorded_beats_and_exact_half_points() {
        let grid = metadata(false).grid();
        for (&a, &b) in grid.beats.iter().zip(grid.beats.iter().skip(1)) {
            assert_eq!(grid.next(a as f64, false), a as f64);
            assert_eq!(grid.next(a as f64 + 0.1, false), b as f64);
            let midpoint = (a + b) as f64 / 2.0;
            assert_eq!(grid.next(a as f64 + 0.1, true), midpoint);
            assert_eq!(grid.next(midpoint, true), midpoint);
            assert_eq!(grid.next(midpoint + 0.1, true), b as f64);
            assert_eq!(grid.previous(b as f64 - 0.1), a);
        }
    }
    #[test]
    fn sample_conversion_is_first_device_frame_reaching_original_position() {
        for rate in [44100, 48000] {
            for source in (0..48_000 * 600_u64).step_by(21333) {
                let frame = BeatGrid::device_frame(source, rate);
                assert!(frame as u128 * 48000 >= source as u128 * rate as u128);
                if frame > 0 {
                    assert!((frame - 1) as u128 * 48000 < source as u128 * rate as u128);
                }
            }
        }
    }
    #[test]
    fn four_stems_remain_sample_aligned_after_ten_minutes_seeks_and_loops() {
        let meta = metadata(true);
        let frames = meta.beats.last().copied().unwrap() as usize + 1024;
        let mut track = Track::fixture(meta, frames);
        // Nonmusical integer marker data, identical in every role.
        for clip in track.clips.iter_mut().flatten() {
            for (i, v) in clip.samples.iter_mut().enumerate() {
                *v = (i % 97) as i16;
            }
        }
        let track = Arc::new(track);
        for rate in [44100, 48000] {
            let mut deck = Deck::new(track.clone(), rate);
            let start = track.grid.loop_start() as u128 * rate as u128;
            let end = track.grid.loop_end() as u128 * rate as u128;
            let mut expected = 0_u128;
            for i in 0..rate as u64 * 600 {
                if i % 1_000_003 == 0 {
                    let seek = (i * 41) % track.grid.loop_end();
                    deck.seek(seek);
                    expected = seek as u128 * rate as u128;
                }
                assert_eq!(deck.numerator, expected);
                let s = deck.sample();
                assert_eq!(s.vocals, s.bass);
                assert_eq!(s.vocals, s.drums);
                assert_eq!(s.vocals, s.other);
                deck.advance();
                expected += 48000;
                if expected >= end {
                    expected = start + (expected - end) % (end - start);
                }
            }
            assert_eq!(deck.numerator, expected);
        }
    }
    #[test]
    fn interpolation_handles_mono_stereo_and_nonfinite_positions() {
        let mono = Clip {
            samples: vec![0, 16384],
            channels: 1,
        };
        assert_eq!(mono.sample(0.5), [0.25, 0.25]);
        assert_eq!(mono.sample(f64::NAN), [0.0; 2]);
        let stereo = Clip {
            samples: vec![0, 8192, 16384, -8192],
            channels: 2,
        };
        assert_eq!(stereo.sample(0.5), [0.25, 0.0]);
    }
    #[test]
    fn invalid_source_and_ogg_fail_without_panicking() {
        assert!(Track::read(|_| Err("missing source".into())).is_err());
        for input in [b"".as_slice(), b"OggS", &[0; 64]] {
            assert!(Clip::decode(input).is_err());
        }
    }

    #[test]
    fn c12_timed_shapes_follow_the_same_source_position_at_both_rates() {
        let mut track = Track::fixture(metadata(false), 720_000);
        track.visemes = viseme::parse(
            &serde_json::json!({"visemes":[
                {"start":4800,"end":9600,"shape":"ih"},
                {"start":9600,"end":14400,"shape":"PP"}
            ]}),
            720_000,
        )
        .unwrap();
        let track = Arc::new(track);
        for rate in [44100, 48000] {
            let mut deck = Deck::new(track.clone(), rate);
            for frame in 0..rate / 2 {
                let pos = frame as f64 * 48000. / rate as f64;
                let expected = if pos < 4800. {
                    5
                } else if pos < 9600. {
                    1
                } else if pos < 14400. {
                    6
                } else {
                    5
                };
                assert_eq!(track.viseme(deck.position()), expected);
                deck.advance();
            }
        }
    }

    #[test]
    fn ogg_framing_requires_contiguous_pages_and_final_eos() {
        // Page headers alone test framing without creating recorded or musical content.
        let mut page = vec![0_u8; 27];
        page[..4].copy_from_slice(b"OggS");
        page[5] = 2 | 4;
        page[6..14].copy_from_slice(&960_u64.to_le_bytes());
        assert_eq!(ogg_end(&page).unwrap(), 960);
        for end in 0..page.len() {
            assert!(ogg_end(&page[..end]).is_err());
        }
        let mut changed = page.clone();
        changed[5] = 2;
        assert!(ogg_end(&changed).is_err());
        let mut changed = page.clone();
        changed[18] = 1;
        assert!(ogg_end(&changed).is_err());
        let mut changed = page.clone();
        changed.push(0);
        assert!(ogg_end(&changed).is_err());
        let mut changed = page.clone();
        changed[26] = 1;
        assert!(ogg_end(&changed).is_err());
        let mut changed = page;
        changed[6..14].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(ogg_end(&changed).is_err());
    }
}
