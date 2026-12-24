//! Device time stays monotone even when a song loops or a new peak is selected.
use crate::deck::Track;
use std::sync::Arc;

#[derive(Debug)]
pub(super) struct Mapping {
    track: Arc<Track>,
    /// Absolute beat number of the peak selected on this lap.
    origin: u64,
    first: usize,
    repeat: usize,
    last: usize,
    ramp: Option<Ramp>,
}

impl Mapping {
    pub fn new(track: Arc<Track>, peak: usize, origin: u64) -> Self {
        let g = track.grid();
        let meter = g.meter as usize;
        let down = g.down as usize;
        let first = down + g.peaks[peak % g.peaks.len()] as usize * meter;
        let repeat = down + *g.peaks.last().unwrap() as usize * meter;
        let last = down + (g.beats.len() - 1 - down) / meter * meter;
        Self {
            track,
            origin,
            first,
            repeat,
            last,
            ramp: None,
        }
    }

    fn indices(&self, beat: u64) -> (usize, u64) {
        let n = beat
            .saturating_sub(self.origin)
            .saturating_add(self.first as u64);
        if n < self.last as u64 {
            return (n as usize, 0);
        }
        let tail = n - self.last as u64;
        let period = (self.last - self.repeat) as u64;
        (self.repeat + (tail % period) as usize, 1 + tail / period)
    }

    /// Unrolled 48 kHz position. Round only once, after subtracting the anchor.
    pub fn elapsed(&self, beat: u64) -> u64 {
        let (index, turns) = self.indices(beat);
        let b = self.track.grid().beats();
        b[index].saturating_add(turns.saturating_mul(b[self.last] - b[self.repeat]))
    }

    pub fn source(&self, beat: u64) -> u64 {
        self.track.grid().beats()[self.indices(beat).0]
    }

    /// Audio time follows a shared grid inside a Lab tunnel. Source positions
    /// still come from the recording, including across repeats. The first
    /// already-announced interval must never change.
    pub fn ramp(&mut self, first: u64, duration: u64, bpm: f64) {
        let from = self.elapsed(first);
        let to = 48_000. * 60. / bpm;
        let mut ramp = Ramp {
            first,
            samples: [0; 302],
            len: 0,
            to,
            subdivide: bpm < 100.,
        };
        ramp.samples[0] = from;
        while ramp.samples[ramp.len] - from < duration && ramp.len + 1 < ramp.samples.len() {
            let beat = first + ramp.len as u64;
            let old = (self.elapsed(beat + 1) - self.elapsed(beat)) as f64;
            let start = (ramp.samples[ramp.len] - from) as f64;
            let x = ((start + to * 0.5) / duration as f64).clamp(0., 1.);
            let w = x * x * (3. - 2. * x);
            let span = old + (to - old) * w;
            ramp.samples[ramp.len + 1] = ramp.samples[ramp.len] + span.round() as u64;
            ramp.len += 1;
        }
        self.ramp = Some(ramp);
    }

    pub fn time(&self, beat: u64) -> u64 {
        if let Some(r) = &self.ramp
            && beat >= r.first
        {
            let offset = beat - r.first;
            let i = offset.min(r.len as u64) as usize;
            return r.samples[i].saturating_add(((offset - i as u64) as f64 * r.to).round() as u64);
        }
        self.elapsed(beat)
    }

    pub fn retimed(&self, beat: u64) -> bool {
        self.ramp.as_ref().is_some_and(|r| beat >= r.first)
    }

    pub fn subdivide(&self) -> bool {
        self.ramp.as_ref().is_some_and(|r| r.subdivide)
    }

    pub fn loops_at(&self, beat: u64) -> bool {
        let (index, turns) = self.indices(beat);
        index == self.repeat && turns != 0
    }

    pub fn in_bar(&self, beat: u64) -> u64 {
        beat.saturating_sub(self.origin) % u64::from(self.track.grid().meter)
    }

    /// Only checked at beat boundaries, including after a seek.
    pub fn quiet(&self, beat: u64) -> bool {
        let g = self.track.grid();
        let bar = (self.indices(beat).0 - g.down as usize) / g.meter as usize;
        self.track.meta().raw["quiet"]
            .as_array()
            .is_some_and(|ranges| {
                ranges.iter().any(|r| {
                    let start = r[0].as_u64().unwrap_or_default();
                    let end = r[1].as_u64().unwrap_or_default();
                    (start..end).contains(&(bar as u64))
                })
            })
    }
}

// At the minimum validated spacing (100 ms), even a 30 s hold fits.
// Kept inline so the sound worker doesn't allocate on Gate.
#[derive(Debug)]
struct Ramp {
    first: u64,
    samples: [u64; 302],
    len: usize,
    to: f64,
    subdivide: bool,
}
