//! Comprehensive integration tests for `sound` (M0 #10).
//!
//! Covers:
//! - A-5: exact `When::Frame(n)` scheduling and bit-for-bit chunk invariance (64/128/1024) at 44.1k & 48k
//! - `When::Now`, `When::Beat`, `When::Bar`, `When::Snap` (including `< 100 BPM` half-beat / 2-beat rules)
//! - Exact rational clock with zero drift over 10 minutes at 44.1k & 48k
//! - A-9: `Pause` (10 ms fade to silence), `Resume` (3-beat count-in, rewind to beat immediately before pause),
//!   generation invalidation of stale marks, tunnel pause recalculation, and waiting-tunnel pause + `Release`
//! - `Gate`: exit on first bar >= `heard_frame + tunnel_secs` (success & miss), final lap (no exit)
//! - `HitKind::MeterClick` exact sample-0 onset for latency measurement
//! - Engine response to RPM/speed & throttle with smooth transitions (no abrupt volume jumps)
//! - Tire, wind, horn, nitro, wall scrape/crash, gate sounds: audible, stereo, finite, bounded
//! - Silence (idle & muted = exact 0.0), conservative levels, NaN/Inf resilience, queue overflow
use sound::{
    BeatSong, CEILING, Command, EngineState, ExitKind, GateInfo, HitKind, Levels, M0_BPM,
    MAX_COMMANDS, Mark, MarkKind, Mixer, Surface, When,
};

fn render_chunked(
    mixer: &mut Mixer,
    total_frames: usize,
    chunk_frames: usize,
) -> (Vec<f32>, Vec<Mark>) {
    let mut audio = Vec::with_capacity(total_frames * 2);
    let mut marks = Vec::new();
    let mut buf = vec![0.0f32; chunk_frames * 2];
    let mut done = 0;
    while done < total_frames {
        let take = (total_frames - done).min(chunk_frames);
        mixer.render(&mut buf[..take * 2]);
        audio.extend_from_slice(&buf[..take * 2]);
        marks.extend(mixer.take_marks());
        done += take;
    }
    (audio, marks)
}

fn first_nonzero_frame(interleaved: &[f32]) -> Option<usize> {
    interleaved
        .as_chunks::<2>()
        .0
        .iter()
        .position(|lr| lr[0] != 0.0 || lr[1] != 0.0)
}

fn peak_abs(interleaved: &[f32]) -> f32 {
    interleaved.iter().fold(0.0f32, |acc, &x| acc.max(x.abs()))
}

fn rms(interleaved: &[f32]) -> f32 {
    if interleaved.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = interleaved.iter().map(|&x| (x as f64) * (x as f64)).sum();
    (sum_sq / interleaved.len() as f64).sqrt() as f32
}

/// A-5: `Frame(n)` takes effect at exact frame `n`, and chunk sizes 64/128/1024 produce
/// bit-for-bit identical audio and marks at both 44.1 kHz and 48 kHz.
#[test]
fn a5_frame_scheduling_and_chunk_invariance_44k_48k() {
    for rate in [44_100u32, 48_000u32] {
        // Test prime/odd target frames not divisible by 64, 128, or 1024.
        for target in [0u64, 1, 63, 64, 127, 129, 777, 1025, 4321] {
            let mut ref_audio = None;
            let mut ref_marks = None;
            let total = (target as usize) + 2048;

            for chunk in [64usize, 128, 1024] {
                let mut m = Mixer::new(rate);
                m.push_with_id(
                    42,
                    When::Frame(target),
                    Command::Hit {
                        kind: HitKind::MeterClick,
                        pan: 0.0,
                        gain: 1.0,
                    },
                );
                let (audio, marks) = render_chunked(&mut m, total, chunk);

                // Exact frame onset check (zero lookahead latency).
                assert_eq!(
                    first_nonzero_frame(&audio),
                    Some(target as usize),
                    "rate={rate} target={target} chunk={chunk}"
                );
                assert_eq!(
                    marks,
                    vec![Mark {
                        frame: target,
                        generation: 0,
                        kind: MarkKind::Done { id: 42 },
                    }],
                    "rate={rate} target={target} chunk={chunk}"
                );

                match (&ref_audio, &ref_marks) {
                    (None, None) => {
                        ref_audio = Some(audio);
                        ref_marks = Some(marks);
                    }
                    (Some(ra), Some(rm)) => {
                        assert_eq!(
                            &audio, ra,
                            "audio mismatch across chunk sizes: rate={rate} target={target} chunk={chunk}"
                        );
                        assert_eq!(
                            &marks, rm,
                            "marks mismatch across chunk sizes: rate={rate} target={target} chunk={chunk}"
                        );
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}

/// Complex full-scenario chunk invariance (Start, Engine, Hits, Beat/Bar/Snap, Gate, Pause, Resume)
/// must produce bit-for-bit identical audio and marks across 64/128/1024 chunks at 44.1k & 48k.
#[test]
fn complex_scenario_chunk_invariance_44k_48k() {
    for rate in [44_100u32, 48_000u32] {
        let total = (rate as usize) * 8; // 8 seconds
        let mut ref_audio = None;
        let mut ref_marks = None;

        for chunk in [64usize, 128, 1024] {
            let mut m = Mixer::new(rate);
            m.push_with_id(1, When::Frame(137), Command::Start { generation: None });
            m.push(
                When::Frame(200),
                Command::Engine(EngineState {
                    speed_mps: 32.0,
                    rpm: 0.0,
                    throttle: 0.8,
                    slip: 0.35,
                    surface: Surface::Asphalt,
                    active: true,
                }),
            );
            m.push_with_id(
                2,
                When::Frame(rate as u64 + 55),
                Command::Hit {
                    kind: HitKind::Nitro,
                    pan: -0.2,
                    gain: 0.9,
                },
            );
            m.push_with_id(
                3,
                When::Frame((rate as u64) * 2 + 333),
                Command::Pause { generation: None },
            );
            m.push_with_id(4, When::Frame((rate as u64) * 3 + 11), Command::Resume);
            m.push_with_id(
                5,
                When::Frame((rate as u64) * 5 + 77),
                Command::Gate(GateInfo {
                    heard_frame: (rate as u64) * 5,
                    success: true,
                    final_lap: false,
                    wait: false,
                    tunnel_secs: Some(1.0),
                }),
            );
            m.push_with_id(
                6,
                When::Frame((rate as u64) * 6 + 19),
                Command::Hit {
                    kind: HitKind::Horn,
                    pan: 0.4,
                    gain: 0.7,
                },
            );

            let (audio, marks) = render_chunked(&mut m, total, chunk);
            assert!(audio.iter().all(|x| x.is_finite()));
            assert!(peak_abs(&audio) <= CEILING + 1.0e-6);
            assert!(!marks.is_empty());

            match (&ref_audio, &ref_marks) {
                (None, None) => {
                    ref_audio = Some(audio);
                    ref_marks = Some(marks);
                }
                (Some(ra), Some(rm)) => {
                    assert_eq!(&audio, ra, "audio mismatch rate={rate} chunk={chunk}");
                    assert_eq!(&marks, rm, "marks mismatch rate={rate} chunk={chunk}");
                }
                _ => unreachable!(),
            }
        }
    }
}

/// Tests `When::Beat`, `When::Bar`, and `When::Snap` (inside and outside the 110 ms snap window),
/// plus `< 100 BPM` half-beat and 2-beat section rules.
#[test]
fn when_beat_bar_and_snap_resolution() {
    for rate in [44_100u32, 48_000u32] {
        let mut m = Mixer::new(rate);
        m.set_beat_click(false);
        m.start();

        // Count-in is 3 beats -> beat 0 starts at step 3.
        let beat0 = (3u128 * 60 * rate as u128).div_ceil(M0_BPM as u128) as u64;
        let beat1 = (4u128 * 60 * rate as u128).div_ceil(M0_BPM as u128) as u64;
        let bar1 = (7u128 * 60 * rate as u128).div_ceil(M0_BPM as u128) as u64; // beat 4

        // Render past beat 0 by 1000 frames (~20 ms after beat 0; > 400 ms before beat 1).
        render_chunked(&mut m, (beat0 + 1000) as usize, 128);
        let after_beat0 = m.frame();

        // Snap far from next beat (> 110 ms away) -> fires immediately (`Now`).
        m.push_with_id(
            10,
            When::Snap,
            Command::Hit {
                kind: HitKind::MeterClick,
                pan: 0.0,
                gain: 0.5,
            },
        );
        // Beat -> fires at beat 1.
        m.push_with_id(
            11,
            When::Beat,
            Command::Hit {
                kind: HitKind::Link,
                pan: 0.0,
                gain: 0.5,
            },
        );
        // Bar -> fires at beat 4 (bar 1).
        m.push_with_id(
            12,
            When::Bar,
            Command::Hit {
                kind: HitKind::Smash,
                pan: 0.0,
                gain: 0.5,
            },
        );

        // Advance to 50 ms before beat 1 (inside 110 ms snap window).
        let snap_probe = beat1 - (rate as u64 / 20);
        let to_probe = (snap_probe - m.frame()) as usize;
        let (_, mut marks) = render_chunked(&mut m, to_probe, 128);

        // Snap close to beat 1 (50 ms <= 110 ms) -> snaps to exact beat 1!
        m.push_with_id(
            13,
            When::Snap,
            Command::Hit {
                kind: HitKind::Ui,
                pan: 0.0,
                gain: 0.5,
            },
        );

        let to_end = (bar1 + 512 - m.frame()) as usize;
        let (_, more) = render_chunked(&mut m, to_end, 128);
        marks.extend(more);

        let done_frame = |id: u64| {
            marks
                .iter()
                .find(|mk| mk.kind == MarkKind::Done { id })
                .map(|mk| mk.frame)
                .unwrap_or_else(|| panic!("missing Done({id})"))
        };

        assert_eq!(done_frame(10), after_beat0, "far Snap should fire Now");
        assert_eq!(done_frame(11), beat1, "Beat should fire at exact beat 1");
        assert_eq!(done_frame(12), bar1, "Bar should fire at exact bar 1");
        assert_eq!(done_frame(13), beat1, "near Snap should snap to beat 1");
    }

    // Sub-100 BPM song (80 BPM): `When::Beat` uses half-beat grid, `When::Bar` uses 2-beat sections.
    let mut slow = Mixer::with_song(48_000, BeatSong::new(80, 4));
    slow.start();
    // At 80 BPM, 1 beat = 36_000 frames, half-beat = 18_000 frames, 3-beat count-in = 108_000 frames.
    render_chunked(&mut slow, 108_001, 128);
    slow.push_with_id(
        20,
        When::Beat,
        Command::Hit {
            kind: HitKind::Ui,
            pan: 0.0,
            gain: 0.5,
        },
    );
    slow.push_with_id(
        21,
        When::Bar,
        Command::Hit {
            kind: HitKind::Ui,
            pan: 0.0,
            gain: 0.5,
        },
    );
    let (_, marks) = render_chunked(&mut slow, 80_000, 128);
    let done = |id: u64| {
        marks
            .iter()
            .find(|mk| mk.kind == MarkKind::Done { id })
            .unwrap()
            .frame
    };
    assert_eq!(done(20), 108_000 + 18_000, "half-beat at 80 BPM");
    assert_eq!(done(21), 108_000 + 72_000, "2-beat section bar at 80 BPM");
}

/// 10-minute clock test at 44.1 kHz and 48 kHz: verify beat marks have ZERO accumulated drift.
#[test]
fn ten_minute_clock_has_zero_drift() {
    for rate in [44_100u32, 48_000u32] {
        // Use 128 BPM at 44.1 kHz (non-integer frames/beat = 20671.875) AND 135 BPM at 48 kHz (21333.333...)
        for bpm in [128u32, 135u32] {
            let mut m = Mixer::with_song(rate, BeatSong::new(bpm, 4));
            m.set_beat_click(false);
            m.start();

            let start_frame = (3u128 * 60 * rate as u128).div_ceil(bpm as u128) as u64;
            let ten_min_beats = (bpm as u64) * 10;
            let expected_last_beat_frame =
                ((3 + ten_min_beats) as u128 * 60 * rate as u128).div_ceil(bpm as u128) as u64;

            // Render in 1024-frame blocks for 10 min + count-in + margin.
            let total_frames = (expected_last_beat_frame as usize) + 1024;
            let mut buf = [0.0f32; 1024 * 2];
            let mut last_target_beat: Option<u64> = None;
            let mut beat0_frame: Option<u64> = None;

            let mut done = 0usize;
            while done < total_frames {
                let n = (total_frames - done).min(1024);
                m.render(&mut buf[..n * 2]);
                while let Some(mk) = m.pop_mark() {
                    if let MarkKind::Beat { beat, .. } = mk.kind {
                        if beat == 0 {
                            beat0_frame = Some(mk.frame);
                        }
                        if beat == ten_min_beats {
                            last_target_beat = Some(mk.frame);
                        }
                    }
                }
                done += n;
            }

            assert_eq!(beat0_frame, Some(start_frame), "rate={rate} bpm={bpm}");
            assert_eq!(
                last_target_beat,
                Some(expected_last_beat_frame),
                "rate={rate} bpm={bpm}"
            );
            // Elapsed frames between beat 0 and beat(10 min) must equal exact 600 * rate!
            assert_eq!(
                last_target_beat.unwrap() - beat0_frame.unwrap(),
                600u64 * rate as u64,
                "10-min drift detected at rate={rate} bpm={bpm}"
            );
        }
    }
}

/// A-9: Pause fades out in 10 ms to digital silence, bumps generation (invalidating stale marks),
/// and Resume plays 3-beat count-in before continuing from the beat immediately before pause.
#[test]
fn a9_pause_resume_and_generation_invalidation() {
    for rate in [44_100u32, 48_000u32] {
        let mut m = Mixer::new(rate);
        m.set_engine(EngineState {
            speed_mps: 30.0,
            rpm: 0.0,
            throttle: 0.7,
            slip: 0.2,
            surface: Surface::Asphalt,
            active: true,
        });
        m.start();
        let (_, start_marks) = render_chunked(&mut m, 64, 64);
        let gen_start = m.generation();
        assert_eq!(gen_start, 1);
        assert!(start_marks.iter().all(|mk| mk.is_current(gen_start)));
        assert!(
            start_marks
                .iter()
                .any(|mk| matches!(mk.kind, MarkKind::Start { .. }))
        );
        assert!(start_marks.iter().any(|mk| matches!(
            mk.kind,
            MarkKind::Exit {
                kind: ExitKind::Start
            }
        )));

        // Advance until midway between beat 2 and beat 3.
        let beat2 = (5u128 * 60 * rate as u128).div_ceil(M0_BPM as u128) as u64;
        let pause_at = beat2 + 4000; // clearly mid-beat (< 1 beat after beat 2)
        let to_pause = (pause_at - m.frame()) as usize;
        let (_, pre_pause_marks) = render_chunked(&mut m, to_pause, 128);
        assert!(pre_pause_marks.iter().all(|mk| mk.generation == gen_start));

        // Pause!
        m.pause();
        let (fade_audio, _) = render_chunked(&mut m, (rate as usize) / 20, 128); // 50 ms
        let gen_paused = m.generation();
        assert_eq!(gen_paused, gen_start + 1);
        assert!(m.is_paused());

        // Old marks from before pause are now invalid under current generation.
        assert!(pre_pause_marks.iter().all(|mk| !mk.is_current(gen_paused)));
        assert!(start_marks.iter().all(|mk| !mk.is_current(gen_paused)));

        // After the 10 ms fade-out (check from 15 ms onward), output must be digitally silent!
        let check_from = ((0.015 * rate as f32) as usize) * 2;
        assert!(
            fade_audio[check_from..].iter().all(|&x| x == 0.0),
            "expected exact silence after 10 ms pause fade at rate={rate}"
        );

        // Resume!
        let resume_at = m.frame();
        m.resume();
        let count_len = (3u128 * 60 * rate as u128).div_ceil(M0_BPM as u128) as u64;
        let expected_resume_frame = resume_at + count_len;

        let (_, resume_marks) = render_chunked(&mut m, (count_len as usize) + 25_000, 128);
        assert!(resume_marks.iter().all(|mk| mk.is_current(gen_paused)));

        // Verify 3-2-1 count-in marks.
        let counts: Vec<(u8, u64)> = resume_marks
            .iter()
            .filter_map(|mk| match mk.kind {
                MarkKind::Count { remaining } => Some((remaining, mk.frame)),
                _ => None,
            })
            .collect();
        assert_eq!(counts.len(), 3);
        assert_eq!(counts[0], (3, resume_at));
        assert_eq!(
            counts[1],
            (
                2,
                resume_at + (60u128 * rate as u128).div_ceil(M0_BPM as u128) as u64
            )
        );
        assert_eq!(
            counts[2],
            (
                1,
                resume_at + (120u128 * rate as u128).div_ceil(M0_BPM as u128) as u64
            )
        );

        // Verify Exit(Resume) at expected_resume_frame.
        assert!(resume_marks.iter().any(|mk| {
            mk.frame == expected_resume_frame
                && mk.kind
                    == MarkKind::Exit {
                        kind: ExitKind::Resume,
                    }
        }));

        // Verify song resumed at beat 2 (the beat immediately before pause_at)!
        let first_resumed_beat = resume_marks
            .iter()
            .find_map(|mk| match mk.kind {
                MarkKind::Beat { beat, in_bar, .. } => Some((mk.frame, beat, in_bar)),
                _ => None,
            })
            .expect("expected resumed Beat mark");
        assert_eq!(first_resumed_beat, (expected_resume_frame, 2, 2));
    }
}

/// A-9 tunnel pause & waiting-tunnel pause:
/// - Pausing inside a tunnel invalidates the old `Exit` mark (old generation) and re-emits a new
///   bar-aligned `Exit` mark on `Resume` after the 3-beat count-in.
/// - Pausing while waiting (`GateInfo.wait == true`) keeps waiting across `Resume` and emits no
///   `Exit` until `Release` arrives.
#[test]
fn a9_tunnel_and_waiting_pause_behavior() {
    // 1. Active tunnel pause
    let mut m = Mixer::new(48_000);
    m.start();
    // Run into beat 1.
    render_chunked(&mut m, 90_000, 128);
    let gen1 = m.generation();

    let heard = m.frame() - 1000;
    m.gate(GateInfo {
        heard_frame: heard,
        success: true,
        final_lap: false,
        wait: false,
        tunnel_secs: None, // default 3.5 s
    });
    let (_, gate_marks) = render_chunked(&mut m, 2048, 128);
    let old_exit = gate_marks
        .iter()
        .find(|mk| {
            matches!(
                mk.kind,
                MarkKind::Exit {
                    kind: ExitKind::WarpSuccess
                }
            )
        })
        .copied()
        .expect("expected initial WarpSuccess Exit");
    assert_eq!(old_exit.generation, gen1);
    assert!(old_exit.frame >= heard + (3.5 * 48_000.0) as u64);

    // Pause mid-tunnel before old_exit.
    m.pause();
    render_chunked(&mut m, 10_000, 128);
    let gen2 = m.generation();
    assert_ne!(gen2, gen1);
    assert!(!old_exit.is_current(gen2));

    // Resume: must emit a NEW WarpSuccess Exit (not Resume!) in gen2 after count-in.
    let resume_at = m.frame();
    m.resume();
    let (_, resume_marks) = render_chunked(&mut m, 300_000, 128);
    let new_exit = resume_marks
        .iter()
        .find(|mk| {
            matches!(
                mk.kind,
                MarkKind::Exit {
                    kind: ExitKind::WarpSuccess
                }
            )
        })
        .copied()
        .expect("expected re-emitted WarpSuccess Exit");
    assert_eq!(new_exit.generation, gen2);
    assert!(new_exit.frame > resume_at + 64_000);
    // Confirm the Beat mark at new_exit.frame is a bar downbeat (`in_bar == 0`).
    let exit_beat = resume_marks
        .iter()
        .find(|mk| mk.frame == new_exit.frame && matches!(mk.kind, MarkKind::Beat { .. }))
        .expect("expected Beat mark at new_exit.frame");
    assert!(matches!(exit_beat.kind, MarkKind::Beat { in_bar: 0, .. }));

    // 2. Waiting tunnel pause
    let mut w = Mixer::new(48_000);
    w.start();
    render_chunked(&mut w, 90_000, 128);
    w.gate(GateInfo {
        heard_frame: w.frame(),
        success: true,
        final_lap: false,
        wait: true,
        tunnel_secs: Some(1.0),
    });
    let (_, wait_marks) = render_chunked(&mut w, 4096, 128);
    assert!(wait_marks.iter().any(|mk| matches!(
        mk.kind,
        MarkKind::Plan {
            exit_frame: None,
            ..
        }
    )));
    assert!(
        !wait_marks
            .iter()
            .any(|mk| matches!(mk.kind, MarkKind::Exit { .. }))
    );

    w.pause();
    render_chunked(&mut w, 8192, 128);
    w.resume();
    let (_, after_resume) = render_chunked(&mut w, 200_000, 128);
    // Still waiting -> NO Exit mark emitted before Release!
    assert!(
        !after_resume
            .iter()
            .any(|mk| matches!(mk.kind, MarkKind::Exit { .. }))
    );

    // Now Release!
    let rel_at = w.frame();
    w.release();
    let (_, rel_marks) = render_chunked(&mut w, 120_000, 128);
    let rel_exit = rel_marks
        .iter()
        .find(|mk| {
            matches!(
                mk.kind,
                MarkKind::Exit {
                    kind: ExitKind::WarpSuccess
                }
            )
        })
        .expect("expected Exit after Release");
    assert!(rel_exit.frame >= rel_at);
    let rel_beat = rel_marks
        .iter()
        .find(|mk| mk.frame == rel_exit.frame && matches!(mk.kind, MarkKind::Beat { .. }))
        .expect("expected Beat at Release exit");
    assert!(matches!(rel_beat.kind, MarkKind::Beat { in_bar: 0, .. }));
}

/// Gate crossing schedules exit on the first bar boundary >= `heard_frame + tunnel_secs`,
/// and final lap emits no `Exit`.
#[test]
fn gate_exit_lands_on_first_bar_after_min_duration() {
    for rate in [44_100u32, 48_000u32] {
        for (success, min_secs) in [(true, 3.5f64), (false, 2.0f64)] {
            let mut m = Mixer::new(rate);
            m.start();
            render_chunked(&mut m, (rate as usize) * 2, 128);

            let heard = m.frame() - 500;
            m.gate(GateInfo {
                heard_frame: heard,
                success,
                final_lap: false,
                wait: false,
                tunnel_secs: None,
            });

            let min_exit = heard + (min_secs * rate as f64).ceil() as u64;
            let one_bar_max = ((4u128 * 60 * rate as u128).div_ceil(M0_BPM as u128)) as u64;

            let (_, marks) = render_chunked(&mut m, (rate as usize) * 6, 128);
            let want_kind = if success {
                ExitKind::WarpSuccess
            } else {
                ExitKind::WarpMiss
            };
            let exit = marks
                .iter()
                .find(|mk| mk.kind == MarkKind::Exit { kind: want_kind })
                .expect("expected gate Exit mark");

            assert!(exit.frame >= min_exit, "exit earlier than tunnel min");
            assert!(
                exit.frame < min_exit + one_bar_max,
                "exit more than 1 bar past tunnel min"
            );

            // Confirm exit coincides with a downbeat (`in_bar == 0`).
            let beat = marks
                .iter()
                .find(|mk| mk.frame == exit.frame && matches!(mk.kind, MarkKind::Beat { .. }))
                .expect("expected Beat mark at exit");
            assert!(matches!(beat.kind, MarkKind::Beat { in_bar: 0, .. }));
        }
    }

    // Final lap emits no Exit mark.
    let mut m = Mixer::new(48_000);
    m.start();
    render_chunked(&mut m, 90_000, 128);
    m.gate(GateInfo {
        heard_frame: m.frame(),
        success: true,
        final_lap: true,
        wait: false,
        tunnel_secs: None,
    });
    let (_, marks) = render_chunked(&mut m, 240_000, 128);
    assert!(
        !marks
            .iter()
            .any(|mk| matches!(mk.kind, MarkKind::Exit { .. }))
    );
}

/// Engine responds to RPM/speed and throttle, with smooth level transitions (no abrupt jumps).
#[test]
fn engine_responds_smoothly_to_speed_rpm_and_throttle() {
    let mut m = Mixer::new(48_000);
    m.set_beat_click(false);

    // Idle at standstill
    m.set_engine(EngineState {
        speed_mps: 0.0,
        rpm: 1200.0,
        throttle: 0.0,
        slip: 0.0,
        surface: Surface::Asphalt,
        active: true,
    });
    let (idle_audio, _) = render_chunked(&mut m, 24_000, 128);
    let idle_rms = rms(&idle_audio[12_000..]);
    assert!(idle_rms > 0.01 && idle_rms < 0.25, "idle_rms={idle_rms}");

    // Abrupt step to high RPM + full throttle: verify zero click/step jump and smooth rise.
    m.set_engine(EngineState {
        speed_mps: 42.0,
        rpm: 7200.0,
        throttle: 1.0,
        slip: 0.0,
        surface: Surface::Asphalt,
        active: true,
    });
    let (rev_audio, _) = render_chunked(&mut m, 24_000, 128);
    let rev_rms = rms(&rev_audio[12_000..]);
    assert!(
        rev_rms > idle_rms,
        "rev should be slightly stronger than idle: {idle_rms} -> {rev_rms}"
    );
    assert!(
        rev_rms < 0.30,
        "engine volume should stay conservative: {rev_rms}"
    );

    // Check sample-to-sample jump across the transition boundary and entire rev segment.
    let mut prev = idle_audio[idle_audio.len() - 2];
    let mut max_jump = 0.0f32;
    for pair in rev_audio.as_chunks::<2>().0 {
        max_jump = max_jump.max((pair[0] - prev).abs());
        prev = pair[0];
    }
    assert!(max_jump < 0.08, "abrupt engine jump detected: {max_jump}");

    // Check sliding 5 ms RMS windows don't jump suddenly on throttle release either.
    m.set_engine(EngineState {
        speed_mps: 42.0,
        rpm: 7200.0,
        throttle: 0.0,
        slip: 0.0,
        surface: Surface::Asphalt,
        active: true,
    });
    let (lift_audio, _) = render_chunked(&mut m, 24_000, 128);
    let mut prev_win = rms(&rev_audio[rev_audio.len() - 480..]);
    let mut max_rms_step = 0.0f32;
    for win in lift_audio.as_chunks::<480>().0 {
        let cur = rms(win);
        max_rms_step = max_rms_step.max((cur - prev_win).abs());
        prev_win = cur;
    }
    assert!(
        max_rms_step < 0.05,
        "abrupt RMS drop on throttle lift: {max_rms_step}"
    );
}

/// Tire, wind, and every M0 one-shot sound produce finite, bounded, audible stereo audio.
#[test]
fn tire_wind_and_all_hits_produce_finite_bounded_audio() {
    // Tire + wind check across surfaces
    for surface in [
        Surface::Asphalt,
        Surface::Dirt,
        Surface::Ice,
        Surface::Offroad,
    ] {
        let mut m = Mixer::new(48_000);
        m.set_engine(EngineState {
            speed_mps: 40.0,
            rpm: 0.0,
            throttle: 0.5,
            slip: 0.8,
            surface,
            active: true,
        });
        let (audio, _) = render_chunked(&mut m, 16_000, 128);
        assert!(audio.iter().all(|x| x.is_finite()));
        let p = peak_abs(&audio);
        assert!(p > 0.03 && p <= CEILING, "surface={surface:?} peak={p}");
    }

    // Every HitKind
    let kinds = [
        HitKind::MeterClick,
        HitKind::Horn,
        HitKind::Nitro,
        HitKind::WallScrape,
        HitKind::WallCrash,
        HitKind::GateSuccess,
        HitKind::GateMiss,
        HitKind::WarpDrop,
        HitKind::CountTick,
        HitKind::Link,
        HitKind::Smash,
        HitKind::BreakNoise,
        HitKind::Ui,
    ];
    for kind in kinds {
        let mut m = Mixer::new(48_000);
        m.hit(When::Now, kind, 0.25, 1.0);
        let (audio, _) = render_chunked(&mut m, 24_000, 128);
        assert!(audio.iter().all(|x| x.is_finite()), "{kind:?} non-finite");
        let p = peak_abs(&audio);
        assert!(p > 0.02 && p <= CEILING, "{kind:?} peak={p}");
    }
}

/// Idle and muted mixer produce exact digital silence (0.0); extreme/NaN inputs remain finite & bounded.
#[test]
fn silence_levels_nan_resilience_and_queue_overflow() {
    // Idle exact digital silence
    let mut idle = Mixer::new(48_000);
    let (audio, marks) = render_chunked(&mut idle, 4096, 128);
    assert!(audio.iter().all(|&x| x == 0.0));
    assert!(marks.is_empty());

    // Muted exact silence after short ramp
    let mut muted = Mixer::new(48_000);
    muted.set_levels(Levels::new(0.0, 1.0, 1.0));
    muted.start();
    muted.set_engine(EngineState {
        speed_mps: 45.0,
        rpm: 7000.0,
        throttle: 1.0,
        slip: 1.0,
        surface: Surface::Asphalt,
        active: true,
    });
    muted.hit(When::Now, HitKind::WallCrash, 0.0, 1.0);
    render_chunked(&mut muted, 16_000, 128); // let master ramp reach exact 0.0
    let (silent, _) = render_chunked(&mut muted, 4096, 128);
    assert!(
        silent.iter().all(|&x| x == 0.0),
        "muted output must be exact 0.0"
    );

    // NaN / Infinity / heavy overlap resilience
    let mut stress = Mixer::new(0); // clamped safely to 8_000 Hz
    assert_eq!(stress.sample_rate(), 8_000);
    stress.set_levels(Levels::new(f32::NAN, f32::INFINITY, f32::NEG_INFINITY));
    stress.set_engine(EngineState {
        speed_mps: f32::NAN,
        rpm: f32::INFINITY,
        throttle: f32::NAN,
        slip: f32::INFINITY,
        surface: Surface::Asphalt,
        active: true,
    });
    for _ in 0..(MAX_COMMANDS + 40) {
        stress.hit(When::Now, HitKind::WallCrash, f32::NAN, f32::INFINITY);
    }
    assert!(stress.dropped_commands() > 0);
    let mut odd_buf = [1.0f32; 257];
    stress.render(&mut odd_buf);
    assert_eq!(odd_buf[256], 0.0, "odd trailing sample must be zeroed");
    assert!(odd_buf.iter().all(|x| x.is_finite()));
    assert!(peak_abs(&odd_buf) <= CEILING + 1.0e-6);
}
