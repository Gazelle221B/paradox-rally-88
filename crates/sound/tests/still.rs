//! Proves the audio mixer performs zero heap allocations or deallocations during steady-state
//! command submission, rendering, and mark draining.
//!
//! Kept in its own integration test binary so the global allocator counter is isolated.
use sound::{Command, EngineState, GateInfo, HitKind, Levels, Mark, Mixer, Surface, When};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

static TOUCHED: AtomicUsize = AtomicUsize::new(0);

struct Counting;

// SAFETY: Every allocation/deallocation delegates directly to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        TOUCHED.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        TOUCHED.fetch_add(1, Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static HEAP: Counting = Counting;

fn assert_send<T: Send>(value: T) -> T {
    value
}

#[test]
fn rendering_and_commands_never_allocate() {
    let mut mixer = assert_send(Mixer::new(48_000));
    let mut out = [0.0f32; 128 * 2];
    let mut marks = [Mark {
        frame: 0,
        generation: 0,
        kind: sound::MarkKind::Done { id: 0 },
    }; 64];

    let hits = [
        HitKind::MeterClick,
        HitKind::Horn,
        HitKind::Nitro,
        HitKind::WallScrape,
        HitKind::WallCrash,
        HitKind::GateSuccess,
        HitKind::GateMiss,
        HitKind::Link,
        HitKind::Smash,
        HitKind::BreakNoise,
        HitKind::Ui,
    ];

    let before = TOUCHED.load(Ordering::SeqCst);

    mixer.start();
    for i in 0..4_000usize {
        let wave = (i % 400) as f32 / 400.0;
        mixer.set_engine(EngineState {
            speed_mps: wave * 45.0,
            rpm: 0.0,
            throttle: wave,
            slip: if i % 200 > 150 { 0.6 } else { 0.0 },
            surface: match (i / 1000) % 4 {
                0 => Surface::Asphalt,
                1 => Surface::Dirt,
                2 => Surface::Ice,
                _ => Surface::Offroad,
            },
            active: true,
        });
        mixer.set_levels(Levels::new(1.0, 0.8, 0.9));

        if i % 37 == 0 {
            mixer.push_with_id(
                i as u64,
                When::Snap,
                Command::Hit {
                    kind: hits[(i / 37) % hits.len()],
                    pan: wave * 2.0 - 1.0,
                    gain: 0.8,
                },
            );
        }
        if i == 1000 {
            mixer.gate(GateInfo {
                heard_frame: mixer.frame(),
                success: true,
                final_lap: false,
                wait: false,
                tunnel_secs: Some(1.0),
            });
        }
        if i == 1500 {
            mixer.pause();
        }
        if i == 1600 {
            mixer.resume();
        }

        mixer.render(&mut out);
        let _ = mixer.drain_marks(&mut marks);
    }

    assert_eq!(TOUCHED.load(Ordering::SeqCst) - before, 0);
}
