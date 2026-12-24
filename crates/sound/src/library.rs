//! Songs that can arrive while the race is running. A slot is written once and never replaced.
use crate::deck::Track;
use std::sync::{Arc, OnceLock};

/// Laps in one race. The player keeps one song index for each.
pub const LAPS: usize = 5;
/// The first slots hold one song per era. Linked cars borrow their drums.
pub const ERAS: usize = 4;

#[derive(Debug, Default)]
pub struct Library {
    slots: Vec<OnceLock<Arc<Track>>>,
}
impl Library {
    pub fn new(size: usize) -> Self {
        Self {
            slots: (0..size).map(|_| OnceLock::new()).collect(),
        }
    }
    /// Returns false when the slot does not exist or is already filled.
    pub fn put(&self, index: usize, track: Arc<Track>) -> bool {
        self.slots.get(index).is_some_and(|s| s.set(track).is_ok())
    }
    pub fn get(&self, index: usize) -> Option<&Arc<Track>> {
        self.slots.get(index)?.get()
    }
    pub fn first(&self) -> Option<&Arc<Track>> {
        self.slots.iter().find_map(OnceLock::get)
    }
    /// One bit for each loaded slot.
    pub fn loaded(&self) -> u32 {
        let bit = |i: usize| u32::from(self.get(i).is_some()) << i;
        (0..self.slots.len().min(32)).map(bit).sum()
    }
}
