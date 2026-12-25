//! Songs that can arrive while the race is running.
//! Slots written with [`Library::put`] stay filled; [`Library::put_lru`] caps memory by evicting
//! the least recently used unpinned slot while keeping [`Library::loaded`] lock-free.
//! Locking uses non-blocking `try_lock` + spin so the browser main thread never traps in `Atomics.wait`.
use crate::deck::Track;
use std::sync::{
    Arc, Mutex, MutexGuard, TryLockError,
    atomic::{AtomicU32, Ordering},
};

/// Laps in one race. The player keeps one song index for each.
pub const LAPS: usize = 5;
/// The first slots hold one song per era. Linked cars borrow their drums.
pub const ERAS: usize = 5;

#[derive(Debug, Default)]
struct Inner {
    slots: Vec<Option<Arc<Track>>>,
    touched: Vec<u64>,
    tick: u64,
}

#[derive(Debug, Default)]
pub struct Library {
    inner: Mutex<Inner>,
    mask: AtomicU32,
}
impl Library {
    pub fn new(size: usize) -> Self {
        Self {
            inner: Mutex::new(Inner {
                slots: vec![None; size],
                touched: vec![0; size],
                tick: 0,
            }),
            mask: AtomicU32::new(0),
        }
    }
    fn lock(&self) -> MutexGuard<'_, Inner> {
        loop {
            match self.inner.try_lock() {
                Ok(guard) => return guard,
                Err(TryLockError::Poisoned(e)) => return e.into_inner(),
                Err(TryLockError::WouldBlock) => std::hint::spin_loop(),
            }
        }
    }
    /// Returns false when the slot does not exist or is already filled.
    pub fn put(&self, index: usize, track: Arc<Track>) -> bool {
        let mut inner = self.lock();
        let Some(slot) = inner.slots.get_mut(index) else {
            return false;
        };
        if slot.is_some() {
            return false;
        }
        *slot = Some(track);
        inner.tick = inner.tick.wrapping_add(1);
        inner.touched[index] = inner.tick;
        if index < 32 {
            self.mask.fetch_or(1 << index, Ordering::Release);
        }
        true
    }
    /// Inserts or refreshes `index`, then evicts least-recently-used unpinned slots until
    /// at most `max_loaded` slots remain resident (never evicting `index` or bits returned by
    /// `pinned`). Evicted tracks are dropped after releasing the lock.
    pub fn put_lru(
        &self,
        index: usize,
        track: Arc<Track>,
        max_loaded: usize,
        pinned: impl FnOnce() -> u32,
    ) -> bool {
        let mut dropped = Vec::new();
        {
            let mut inner = self.lock();
            if index >= inner.slots.len() {
                return false;
            }
            if let Some(prev) = inner.slots[index].replace(track) {
                dropped.push(prev);
            }
            inner.tick = inner.tick.wrapping_add(1);
            inner.touched[index] = inner.tick;
            let pinned_mask = pinned();
            let mut mask = if index < 32 { 1u32 << index } else { 0 };
            for (i, s) in inner.slots.iter().enumerate() {
                if s.is_some() && i < 32 {
                    mask |= 1 << i;
                }
            }
            let mut loaded = inner.slots.iter().filter(|s| s.is_some()).count();
            while loaded > max_loaded {
                let victim = inner
                    .slots
                    .iter()
                    .enumerate()
                    .filter(|(i, s)| {
                        s.is_some() && *i != index && (*i >= 32 || (pinned_mask & (1u32 << i)) == 0)
                    })
                    .min_by_key(|(i, _)| inner.touched[*i])
                    .map(|(i, _)| i);
                let Some(victim) = victim else {
                    break;
                };
                if let Some(old) = inner.slots[victim].take() {
                    dropped.push(old);
                }
                inner.touched[victim] = 0;
                if victim < 32 {
                    mask &= !(1 << victim);
                }
                loaded -= 1;
            }
            self.mask.store(mask, Ordering::Release);
        }
        drop(dropped);
        true
    }
    pub fn get(&self, index: usize) -> Option<Arc<Track>> {
        let inner = self.lock();
        inner.slots.get(index)?.clone()
    }
    pub fn first(&self) -> Option<Arc<Track>> {
        let inner = self.lock();
        inner.slots.iter().find_map(Clone::clone)
    }
    /// One bit for each loaded slot. Lock-free for the audio/render threads.
    pub fn loaded(&self) -> u32 {
        self.mask.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck::SongMeta;

    fn dummy_track(id: &str) -> Arc<Track> {
        let raw = serde_json::json!({
            "id": id, "title": "T", "genre": "g", "language": "en", "key": "Dm",
            "bpm": 120.0, "beats": (0..17).map(|i| i * 24000u64).collect::<Vec<_>>(),
            "down": 0, "meter": 4, "peaks": [1], "cue": [0],
            "stems": {"vocals": "vocals.flac", "backing": "backing.flac"}
        });
        let meta = SongMeta::parse(&serde_json::to_vec(&raw).unwrap()).unwrap();
        Arc::new(Track::fixture(meta, 450_000))
    }

    #[test]
    fn put_rejects_overwrite_and_tracks_bitmask() {
        let lib = Library::new(4);
        assert_eq!(lib.loaded(), 0);
        assert!(lib.put(1, dummy_track("a")));
        assert_eq!(lib.loaded(), 0b0010);
        assert!(!lib.put(1, dummy_track("b")));
        assert_eq!(lib.get(1).unwrap().meta().id, "a");
        assert!(!lib.put(4, dummy_track("c")));
        assert_eq!(lib.first().unwrap().meta().id, "a");
    }

    #[test]
    fn put_lru_evicts_oldest_unpinned_and_keeps_pinned() {
        let lib = Library::new(8);
        let pinned = 0b0011;
        assert!(lib.put_lru(0, dummy_track("s0"), 4, || pinned));
        assert!(lib.put_lru(1, dummy_track("s1"), 4, || pinned));
        assert!(lib.put_lru(2, dummy_track("s2"), 4, || pinned));
        assert!(lib.put_lru(3, dummy_track("s3"), 4, || pinned));
        assert_eq!(lib.loaded(), 0b0000_1111);
        // Slot 2 is oldest unpinned, so slot 4 evicts slot 2.
        assert!(lib.put_lru(4, dummy_track("s4"), 4, || pinned));
        assert_eq!(lib.loaded(), 0b0001_1011);
        assert!(lib.get(2).is_none());
        // Slot 3 is now oldest unpinned; refreshing slot 4 keeps slot 3 oldest.
        assert!(lib.put_lru(5, dummy_track("s5"), 4, || pinned));
        assert_eq!(lib.loaded(), 0b0011_0011);
        assert!(lib.get(0).is_some() && lib.get(1).is_some());
        assert!(lib.get(3).is_none());
    }
}
