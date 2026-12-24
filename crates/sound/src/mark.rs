//! Generation-tagged timing marks produced by the mixer.
//!
//! Marks carry the exact device frame at which an audio event occurs and the generation
//! active when the mark was emitted. Callers should discard marks whose `generation`
//! does not match the current active generation (e.g. after `Pause`, `Start`, or device reopen).

/// Fixed capacity of the internal mark ring queue (no heap allocation).
pub const MARK_CAPACITY: usize = 256;

/// Reason an exit mark was scheduled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitKind {
    /// Lap 1 start or retry, immediately after the 3-beat count-in.
    Start,
    /// Unpause resume, immediately after the 3-beat count-in.
    Resume,
    /// Successful warp tunnel exit (bar boundary with drop).
    WarpSuccess,
    /// Missed warp tunnel exit (bar boundary without drop).
    WarpMiss,
}

/// Payload of a timing mark emitted by [`crate::Mixer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    /// A local prerecorded cue actually started.
    Call { cue: crate::Call },
    /// Emitted when `Start` begins, reporting the scheduled song-start/exit frame.
    Start { exit_frame: u64 },
    /// Emitted on each beat of a 3-beat count-in (`remaining` = 3, 2, 1).
    Count { remaining: u8 },
    /// Emitted at every musical beat boundary while the song is playing.
    Beat {
        /// Zero-based beat index from the beginning of the song.
        beat: u64,
        /// Zero-based beat position within the bar (`0..meter`).
        in_bar: u8,
        /// Exact device frames until the next beat boundary.
        next_len: u32,
    },
    /// Links a device frame to the 48 kHz song sample position.
    Anchor { song_sample: u64 },
    /// The vocal envelope starts moving at this frame, on the beat grid.
    Stage { links: u8 },
    /// Recorded vocal amplitude at this device frame, normalized to 0..255.
    Mouth { level: u8 },
    /// Mouth shape at the same audible source position as Mouth.
    Viseme { shape: u8 },
    /// Half-beat position of the Lab crossover, scaled to 0..=65535.
    /// Zero also clears the indicator when leaving the transition.
    BandStep { position: u16 },
    /// Instant loss cue, independent of the next vocal change.
    Break,
    /// Announces a start/resume/tunnel plan. `exit_frame` is `None` while waiting for `Release`.
    Plan {
        kind: ExitKind,
        start_frame: u64,
        exit_frame: Option<u64>,
    },
    /// Exact device frame where simulation should begin or exit the tunnel.
    Exit { kind: ExitKind },
    /// Confirms that the command with `id` took effect at `mark.frame`.
    Done { id: u64 },
}

/// A single timing mark emitted by [`crate::Mixer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    /// Exact device frame at which this event sounds or takes effect.
    pub frame: u64,
    /// Generation tag active when this mark was emitted.
    pub generation: u32,
    /// Event payload.
    pub kind: MarkKind,
}

impl Mark {
    /// Returns `true` if this mark belongs to `generation`.
    #[inline]
    pub const fn is_current(&self, generation: u32) -> bool {
        self.generation == generation
    }
}

/// Fixed-capacity ring queue for marks (zero runtime heap allocations).
pub(crate) struct MarkQueue {
    buf: [Option<Mark>; MARK_CAPACITY],
    head: usize,
    len: usize,
    dropped: u64,
}

impl MarkQueue {
    pub const fn new() -> Self {
        Self {
            buf: [None; MARK_CAPACITY],
            head: 0,
            len: 0,
            dropped: 0,
        }
    }

    pub fn push(&mut self, mark: Mark) {
        if self.len == MARK_CAPACITY {
            // Overwrite oldest mark so fresh timing marks are never blocked.
            self.buf[self.head] = Some(mark);
            self.head = (self.head + 1) % MARK_CAPACITY;
            self.dropped += 1;
        } else {
            let tail = (self.head + self.len) % MARK_CAPACITY;
            self.buf[tail] = Some(mark);
            self.len += 1;
        }
    }

    pub fn pop(&mut self) -> Option<Mark> {
        if self.len == 0 {
            return None;
        }
        let mark = self.buf[self.head].take();
        self.head = (self.head + 1) % MARK_CAPACITY;
        self.len -= 1;
        mark
    }

    pub fn drain_into(&mut self, out: &mut [Mark]) -> usize {
        let mut written = 0;
        while written < out.len() {
            let Some(mark) = self.pop() else {
                break;
            };
            out[written] = mark;
            written += 1;
        }
        written
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn dropped(&self) -> u64 {
        self.dropped
    }
}
