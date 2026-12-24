//! Optional verification using the owner's existing local songs. Never writes audio.
use sound::deck::{BeatGrid, Track};
use sound::library::Library;
use sound::{BlendKind, Command, ExitKind, GateInfo, Levels, Mark, MarkKind, Mixer, When};
use std::sync::{Arc, OnceLock};

/// 2曲を、5周で交互に使う並び。
fn laps([a, b]: [u8; 2]) -> [u8; 5] {
    [a, b, a, b, a]
}
fn fresh(rate: u32) -> Mixer {
    let songs = Library::new(2);
    for (i, track) in tracks().into_iter().enumerate() {
        assert!(songs.put(i, track));
    }
    Mixer::with_songs(rate, Arc::new(songs))
}
fn tracks() -> [Arc<Track>; 2] {
    static TRACKS: OnceLock<[Arc<Track>; 2]> = OnceLock::new();
    TRACKS
        .get_or_init(|| {
            let dir = std::env::var_os("PR88_TEST_SONG_DIR").expect("set PR88_TEST_SONG_DIR");
            ["eighties", "ancient"].map(|id| {
                let bytes =
                    std::fs::read(std::path::Path::new(&dir).join(format!("song-{id}.pak")))
                        .unwrap();
                let pak = pak::Pak::parse(&bytes).unwrap();
                Arc::new(
                    Track::read(|name| {
                        pak.read(pak.find(name).ok_or_else(|| format!("missing {name}"))?)
                    })
                    .unwrap(),
                )
            })
        })
        .clone()
}

fn mixer(rate: u32) -> Mixer {
    let mut m = fresh(rate);
    m.set_levels(Levels::new(1., 1., 0.));
    m.set_beat_click(false);
    m.start();
    m
}

fn render(m: &mut Mixer, frames: u64, chunk: usize) -> (Vec<f32>, Vec<Mark>) {
    let mut pcm = Vec::new();
    let mut marks = Vec::new();
    let mut buffer = vec![0.; chunk * 2];
    let mut left = frames;
    while left > 0 {
        let n = left.min(chunk as u64) as usize;
        m.render(&mut buffer[..n * 2]);
        assert!(
            buffer[..n * 2]
                .iter()
                .all(|x| x.is_finite() && x.abs() <= sound::CEILING + 1e-6)
        );
        pcm.extend_from_slice(&buffer[..n * 2]);
        marks.extend(m.take_marks());
        left -= n as u64;
    }
    (pcm, marks)
}

fn gate(m: &mut Mixer, success: bool, wait: bool) {
    m.gate(GateInfo {
        heard_frame: m.frame(),
        success,
        final_lap: false,
        wait,
        tunnel_secs: None,
    });
}

#[test]
#[ignore = "requires approved local PR88_TEST_SONG_DIR"]
fn starting_era_fixed_trials_and_reopened_devices_use_the_selected_song() {
    for (order, lap, side, peak) in [
        ([1, 0], 0, 1, 0),
        ([1, 0], 1, 0, 0),
        ([1, 0], 2, 1, 1),
        ([0, 0], 1, 0, 1),
        ([1, 1], 2, 1, 2),
        ([0, 1], 4, 0, 2),
    ] {
        let mut m = fresh(44100);
        let origin = u64::from(lap) * 137;
        m.push(
            When::Now,
            Command::Lap {
                lap,
                origin,
                order: laps(order),
            },
        );
        let grid = tracks()[side].grid().clone();
        let start = grid.down as usize + grid.peaks[peak] as usize * grid.meter as usize;
        if lap == 0 {
            m.start();
            let marks = render(&mut m, 2 * 44100, 128).1;
            assert!(marks.iter().any(|m| matches!(m.kind, MarkKind::Anchor { song_sample } if song_sample == grid.beats[start])));
        } else {
            m.push(
                When::Now,
                Command::Continue {
                    generation: 2,
                    beat: origin + 3,
                },
            );
            let marks = render(&mut m, 1, 128).1;
            let expected =
                BeatGrid::device_frame(grid.beats[start + 4] - grid.beats[start + 3], 44100);
            assert!(marks.iter().any(|m| matches!(m.kind, MarkKind::Beat { in_bar: 3, next_len, .. } if u64::from(next_len) == expected)));
        }
    }
}

#[test]
#[ignore = "requires approved local PR88_TEST_SONG_DIR"]
fn a4_reversing_within_one_beat_preserves_every_recorded_sample() {
    for rate in [44_100, 48_000] {
        for order in [[0, 1], [1, 0]] {
            let start = |links| {
                let mut m = fresh(rate);
                // Mute the immediate break cue, but check its timing below.
                m.set_levels(Levels::new(1., 1., 0.));
                m.set_beat_click(false);
                m.push(
                    When::Now,
                    Command::Lap {
                        lap: 0,
                        origin: 0,
                        order: laps(order),
                    },
                );
                m.push(
                    When::Now,
                    Command::Continue {
                        generation: 1,
                        beat: 0,
                    },
                );
                m.push(When::Now, Command::Links(links));
                m
            };
            let duration = 3 * u64::from(rate);
            for (from, to) in [(3, 2), (2, 3)] {
                let (original, marks) = render(&mut start(from), duration, 1024);
                let (first, second) = marks
                    .iter()
                    .find_map(|mark| match mark.kind {
                        MarkKind::Beat { next_len, .. } if mark.frame >= u64::from(rate) => {
                            let quarter = u64::from(next_len) / 4;
                            Some((mark.frame + quarter, mark.frame + 3 * quarter))
                        }
                        _ => None,
                    })
                    .unwrap();
                let mut changed = start(from);
                changed.push_with_id(1, When::Frame(first), Command::Links(to));
                changed.push_with_id(2, When::Frame(second), Command::Links(from));
                let (pcm, marks) = render(&mut changed, duration, 128);
                for (id, at) in [(1, first), (2, second)] {
                    assert!(
                        marks
                            .iter()
                            .any(|m| m.frame == at && m.kind == MarkKind::Done { id })
                    );
                }
                let lost = marks
                    .iter()
                    .filter(|m| m.kind == MarkKind::Break)
                    .map(|m| m.frame)
                    .collect::<Vec<_>>();
                assert_eq!(lost, [if from > to { first } else { second }]);
                assert_eq!(changed.vocal_stage(), from);
                assert!(original.iter().any(|x| x.abs() > 0.01));
                assert_eq!(pcm.len(), original.len());
                let changed_sample = pcm.iter().zip(&original).position(|(x, y)| x != y);
                assert_eq!(changed_sample, None, "{rate} Hz, {order:?}, {from} to {to}");
            }
        }
    }
}

#[test]
#[ignore = "requires approved local PR88_TEST_SONG_DIR"]
fn recorded_beats_keep_exact_device_positions_through_song_loops() {
    let song = tracks()[0].clone();
    let g = song.grid();
    let start = g.down as usize + g.peaks[0] as usize * g.meter as usize;
    let repeat = g.down as usize + *g.peaks.last().unwrap() as usize * g.meter as usize;
    let last = g.down as usize
        + (g.beats.len() - 1 - g.down as usize) / g.meter as usize * g.meter as usize;
    for rate in [44_100, 48_000] {
        let mut m = mixer(rate);
        let mut marks = Vec::new();
        // Keep only one second of PCM at a time while exercising ten minutes.
        for _ in 0..600 {
            marks.extend(render(&mut m, u64::from(rate), 1024).1);
        }
        let origin = marks
            .iter()
            .find(|m| {
                matches!(
                    m.kind,
                    MarkKind::Exit {
                        kind: ExitKind::Start
                    }
                )
            })
            .unwrap()
            .frame;
        let mut loops = 0;
        for mark in marks {
            if let MarkKind::Beat { beat, .. } = mark.kind {
                let absolute = start + beat as usize;
                let (i, turns) = if absolute < last {
                    (absolute, 0)
                } else {
                    (
                        repeat + (absolute - last) % (last - repeat),
                        1 + (absolute - last) / (last - repeat),
                    )
                };
                let source = g.beats[i] + turns as u64 * (g.beats[last] - g.beats[repeat]);
                assert_eq!(
                    mark.frame,
                    origin + BeatGrid::device_frame(source - g.beats[start], rate)
                );
                loops = loops.max(turns);
            }
        }
        assert!(loops >= 1);
    }
}

#[test]
#[ignore = "requires approved local PR88_TEST_SONG_DIR"]
fn each_successful_transition_anchors_the_incoming_peak_at_exit() {
    for rate in [44_100, 48_000] {
        for kind in [BlendKind::Lab, BlendKind::CutIn, BlendKind::Backspin] {
            let mut m = mixer(rate);
            render(&mut m, u64::from(rate) * 3, 128);
            m.push(When::Now, Command::Blend(kind));
            m.push(When::Now, Command::Progress(0.5));
            render(&mut m, u64::from(rate), 128);
            gate(&mut m, true, false);
            let (pcm, marks) = render(&mut m, u64::from(rate) * 7, 128);
            let exit = marks
                .iter()
                .find(|m| {
                    matches!(
                        m.kind,
                        MarkKind::Exit {
                            kind: ExitKind::WarpSuccess
                        }
                    )
                })
                .unwrap()
                .frame;
            let peak = tracks()[1].grid().peak_sample(0).unwrap();
            let mut positions: Vec<_> = marks
                .iter()
                .filter_map(|m| {
                    if let MarkKind::BandStep { position } = m.kind {
                        Some((m.frame, position))
                    } else {
                        None
                    }
                })
                .collect();
            if kind == BlendKind::Lab {
                assert!(positions.len() >= 4);
                assert_eq!(positions.pop(), Some((exit, 0)));
                assert!(
                    positions
                        .windows(2)
                        .all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1)
                );
            } else {
                assert!(positions.is_empty());
            }
            assert!(
                marks
                    .iter()
                    .any(|m| m.frame == exit && m.kind == MarkKind::Anchor { song_sample: peak }),
                "{rate} {kind:?}"
            );
            let rms =
                (pcm.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / pcm.len() as f64).sqrt();
            assert!(rms > 1e-5, "{rate} {kind:?} unexpectedly silent");
            eprintln!("{rate} {kind:?} RMS={rms:.6}");
        }
    }
}

#[test]
#[ignore = "requires approved local PR88_TEST_SONG_DIR"]
fn missed_transition_anchors_the_next_song_without_success_drop() {
    for rate in [44_100, 48_000] {
        let mut m = mixer(rate);
        render(&mut m, u64::from(rate) * 3, 128);
        gate(&mut m, false, false);
        let (_, marks) = render(&mut m, u64::from(rate) * 5, 128);
        let exit = marks
            .iter()
            .find(|m| {
                matches!(
                    m.kind,
                    MarkKind::Exit {
                        kind: ExitKind::WarpMiss
                    }
                )
            })
            .unwrap()
            .frame;
        assert!(marks.iter().any(|m| m.frame == exit
            && m.kind
                == MarkKind::Anchor {
                    song_sample: tracks()[1].grid().peak_sample(0).unwrap()
                }));
        assert!(!marks.iter().any(|m| matches!(
            m.kind,
            MarkKind::Exit {
                kind: ExitKind::WarpSuccess
            }
        )));
    }
}

#[test]
#[ignore = "requires approved local PR88_TEST_SONG_DIR"]
fn waiting_tunnel_stays_waiting_after_pause_until_released() {
    for rate in [44_100, 48_000] {
        let mut m = mixer(rate);
        render(&mut m, u64::from(rate) * 3, 128);
        gate(&mut m, true, true);
        render(&mut m, u64::from(rate), 128);
        m.pause();
        render(&mut m, u64::from(rate), 128);
        m.resume();
        let (_, before) = render(&mut m, u64::from(rate) * 5, 128);
        assert!(!before.iter().any(|m| matches!(
            m.kind,
            MarkKind::Exit {
                kind: ExitKind::WarpSuccess
            }
        )));
        m.release();
        let (_, after) = render(&mut m, u64::from(rate) * 3, 128);
        assert!(after.iter().any(|m| matches!(
            m.kind,
            MarkKind::Exit {
                kind: ExitKind::WarpSuccess
            }
        )));
    }
}

#[test]
#[ignore = "requires approved local PR88_TEST_SONG_DIR"]
fn actual_lab_audio_and_marks_are_independent_of_render_chunk_size() {
    fn run(chunk: usize) -> (Vec<f32>, Vec<Mark>) {
        let rate = 48_000;
        let mut m = mixer(rate);
        m.push(When::Frame(140_000), Command::Links(3));
        m.push(When::Frame(150_000), Command::Blend(BlendKind::Lab));
        m.push(When::Frame(160_000), Command::Progress(0.5));
        m.push(
            When::Frame(180_000),
            Command::Gate(GateInfo {
                heard_frame: 180_000,
                success: true,
                final_lap: false,
                wait: false,
                tunnel_secs: None,
            }),
        );
        render(&mut m, 480_000, chunk)
    }
    let reference = run(128);
    for chunk in [64, 1024] {
        assert_eq!(run(chunk), reference);
    }
}

/// Compare equally processed output buses, excluding the documented vocal ramp
/// and the output filter's initial state. Both references use the same decoder.
#[test]
#[ignore = "requires approved local PR88_TEST_SONG_DIR"]
fn transition_output_matches_the_original_songs_outside_the_blend() {
    fn relative_error_db(actual: &[f32], reference: &[f32]) -> f64 {
        assert_eq!(actual.len(), reference.len());
        let signal: f64 = reference.iter().map(|&x| f64::from(x).powi(2)).sum();
        assert!(signal > 1e-8, "reference must contain real signal");
        let error: f64 = actual
            .iter()
            .zip(reference)
            .map(|(&a, &b)| (f64::from(a) - f64::from(b)).powi(2))
            .sum();
        10. * (error / signal).max(1e-30).log10()
    }
    for rate in [44_100, 48_000] {
        for kind in [BlendKind::Lab, BlendKind::CutIn, BlendKind::Backspin] {
            let mut actual = mixer(rate);
            actual.push(When::Now, Command::Links(2));
            actual.push(When::Frame(u64::from(rate) * 3), Command::Blend(kind));
            actual.push(When::Frame(u64::from(rate) * 3), Command::Progress(0.5));
            actual.push(
                When::Frame(u64::from(rate) * 4),
                Command::Gate(GateInfo {
                    heard_frame: u64::from(rate) * 4,
                    success: true,
                    final_lap: false,
                    wait: false,
                    tunnel_secs: None,
                }),
            );
            let (pcm, marks) = render(&mut actual, u64::from(rate) * 12, 128);
            let mut outgoing = mixer(rate);
            outgoing.push(When::Now, Command::Links(2));
            let original = render(&mut outgoing, u64::from(rate) * 3, 128).0;
            let before_db = relative_error_db(&pcm[..original.len()], &original);
            assert!(before_db < -60., "{rate} {kind:?} before={before_db:.2}dB");

            let exit = marks
                .iter()
                .find(|m| {
                    matches!(
                        m.kind,
                        MarkKind::Exit {
                            kind: ExitKind::WarpSuccess
                        }
                    )
                })
                .unwrap()
                .frame;
            let mut incoming = fresh(rate);
            incoming.set_levels(Levels::new(1., 1., 0.));
            incoming.set_beat_click(false);
            incoming.push(
                When::Now,
                Command::Lap {
                    lap: 1,
                    origin: 0,
                    order: laps([0, 1]),
                },
            );
            incoming.push(
                When::Now,
                Command::Continue {
                    generation: 1,
                    beat: 0,
                },
            );
            incoming.push(When::Now, Command::Links(2));
            let reference = render(&mut incoming, u64::from(rate) * 3, 128).0;
            // A one-second settle exceeds the 20ms vocal ramp and 80ms limiter
            // release. This verifies bypass, not equality of filter histories.
            let start = rate as usize * 2;
            let end = rate as usize * 3 * 2;
            let at = exit as usize * 2;
            let song = &tracks()[1];
            let peak = song.grid().peak_sample(0).unwrap() as f64;
            let a = song
                .sample(peak - 48_000. / f64::from(rate))
                .accompaniment();
            let b = song.sample(peak).accompaniment();
            // At Exit, the next accompaniment continues through its peak. The
            // vocal starts from silence, even if we already had two links.
            // Compare the actual sample step to the recorded step, allowing
            // for the 5 ms crossfade tail and the output high-pass filter.
            let seam = (0..2)
                .map(|ch| ((pcm[at + ch] - pcm[at - 2 + ch]) - (b[ch] - a[ch])).abs())
                .fold(0_f32, f32::max);
            assert!(
                seam < 0.003,
                "{rate} {kind:?} unexpected step at exit: {seam}"
            );
            let after_db = relative_error_db(&pcm[at + start..at + end], &reference[start..end]);
            assert!(after_db < -60., "{rate} {kind:?} after={after_db:.2}dB");
            eprintln!(
                "A7 {rate} {kind:?} before={before_db:.2}dB step_error={seam:.6} after={after_db:.2}dB"
            );
        }
    }
}
