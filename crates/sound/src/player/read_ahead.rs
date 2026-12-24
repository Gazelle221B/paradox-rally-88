//! Stretch the incoming accompaniment once. Adjacent FFT windows overlap;
//! looking up a cached sample must never advance the second deck.
use crate::{
    blend::{FFT_SIZE, HOP},
    deck::Track,
    stretch::Stretch,
};

type Frame = [f32; 2];
const BACK: i64 = (FFT_SIZE - HOP) as i64;
const RING: usize = 2 * FFT_SIZE;

pub(super) struct ReadAhead {
    stretch: Stretch,
    ring: Box<[Frame]>,
    end: Option<i64>,
    step: f64,
}
impl ReadAhead {
    pub fn new(rate: u32) -> Self {
        Self {
            stretch: Stretch::new(rate),
            ring: vec![[0.; 2]; RING].into_boxed_slice(),
            end: None,
            step: 48_000. / f64::from(rate),
        }
    }
    pub fn invalidate(&mut self) {
        self.stretch.reset();
        self.end = None;
    }

    pub fn read(&self, frame: i64) -> Frame {
        self.ring[frame as usize % RING]
    }

    pub fn prepare(&mut self, frame: i64, position: f64, slope: f64, song: &Track, light: bool) {
        let first = self.end.unwrap_or(frame - BACK);
        for index in first..frame + FFT_SIZE as i64 {
            let wanted = position + (index - frame) as f64 * slope;
            let read = |pos: f64| song.playback(pos).accompaniment();
            let value = if light {
                read(wanted)
            } else {
                self.stretch.process(wanted, read)
            };
            self.ring[index as usize % RING] = value;
        }
        self.end = Some(frame + FFT_SIZE as i64);
    }

    // During the final few milliseconds undo any remaining WSOLA displacement.
    // The next frame at Exit will be the unmodified first sample of the peak.
    pub fn landing(&self, song: &Track, peak: u64, left: u64, frame: i64) -> Frame {
        let wet = self.read(frame);
        let remain = left as f64 * self.step;
        if remain >= 960. {
            return wet;
        }
        let straight = song.sample(peak as f64 - remain).accompaniment();
        let t = (remain / 960.) as f32;
        std::array::from_fn(|i| straight[i] + (wet[i] - straight[i]) * t)
    }
}
