//! Sample-domain contracts, independent of the browser and of private audio.
use super::*;

fn boundary(rate: u32, bpm: u32, grid: u64) -> u64 {
    let divisor = if bpm < 100 { 2 } else { 1 };
    (grid * u64::from(rate) * 60).div_ceil(u64::from(bpm) * divisor)
}

fn advance(m: &mut Mixer, end: u64, chunk: usize) {
    let mut buf = [0.; 2048];
    while m.frame() < end {
        let n = (end - m.frame()).min(chunk as u64) as usize;
        m.render(&mut buf[..2 * n]);
    }
}

fn playing(rate: u32, bpm: u32, n: u8) -> Mixer {
    let mut m = Mixer::with_song(rate, BeatSong::new(bpm, 4));
    m.set_beat_click(false);
    m.push(
        When::Now,
        Command::Continue {
            generation: 5,
            beat: 0,
        },
    );
    m.push(When::Now, Command::Links(n));
    m
}

#[test]
fn a2_c9_first_grid_at_all_offsets_matches_done_and_reaches_gain_after_20_ms() {
    for rate in [44_100, 48_000] {
        for bpm in [80, 135] {
            let grid = |i| boundary(rate, bpm, i);
            let boundary = grid(1);
            for chunk in [64, 128, 1024] {
                let offsets = (0..64).map(|i| boundary + (grid(2) - boundary) * i / 64);
                for frame in offsets.chain([boundary - 1, boundary, boundary + 1]) {
                    let mut m = playing(rate, bpm, 2);
                    advance(&mut m, frame, chunk);
                    m.take_marks();
                    assert_eq!(m.vocal_stage(), 2);
                    m.push_with_id(11, When::Now, Command::Links(3));
                    m.push_with_id(12, When::Beat, Command::Overdrive(true));
                    let expected = if frame <= boundary { boundary } else { grid(2) };
                    advance(&mut m, expected + 1, chunk);
                    let marks = m.take_marks();
                    for (at, kind) in [
                        (frame, MarkKind::Done { id: 11 }),
                        (expected, MarkKind::Done { id: 12 }),
                        (expected, MarkKind::Stage { links: 3 }),
                    ] {
                        assert!(
                            marks.contains(&Mark {
                                frame: at,
                                kind,
                                generation: 5
                            }),
                            "{marks:?}"
                        );
                    }
                    assert_eq!(m.vocal_stage(), 3);
                    let end = expected + u64::from(rate) / 50;
                    assert_eq!(m.voice.weights(expected)[0], 1.);
                    assert!(m.voice.weights(expected + 1)[0] > 1.);
                    assert!(m.voice.weights(end - 1)[0] < m.voice.weights(end)[0]);
                    assert_eq!(m.voice.weights(end)[0], 1.258_925_4);
                }
            }
        }
    }
}

#[test]
fn a3_immediate_loss_then_exact_two_step_fade_even_on_a_slow_track() {
    for rate in [44_100, 48_000] {
        for bpm in [80, 99, 100, 135, 180] {
            let grid = |i| boundary(rate, bpm, i);
            for offset in [-1, 0, 1, 79] {
                let mut m = playing(rate, bpm, 3);
                let change = grid(2).checked_add_signed(offset).unwrap();
                advance(&mut m, change, 128);
                m.take_marks();
                m.push_with_id(20, When::Now, Command::Links(0));
                let mut pair = [0.; 2];
                m.render(&mut pair);
                assert!(
                    pair.iter().any(|s| *s != 0.),
                    "loss must be audible immediately"
                );
                let step = if offset > 0 { 3 } else { 2 };
                let (start, end) = (grid(step), grid(step + 2));
                advance(&mut m, end + 1, 1024);
                let marks = m.take_marks();
                let at = |kind| marks.iter().find(|m| m.kind == kind).unwrap().frame;
                assert_eq!(at(MarkKind::Break), change);
                assert_eq!(at(MarkKind::Done { id: 20 }), change);
                assert_eq!(at(MarkKind::Stage { links: 0 }), start);
                assert_eq!(m.voice.weights(start)[0], 1.258_925_4);
                assert!(m.voice.weights(end - 1)[0] > 0.);
                assert_eq!(m.voice.weights(end), [0.; 4]);
            }
        }
    }
}

#[test]
fn a4_same_beat_reversal_leaves_envelope_and_stage_untouched() {
    for (from, to) in [(3, 2), (2, 3)] {
        let mut m = playing(48_000, 135, from);
        advance(&mut m, 22_000, 64);
        let before = m.voice.weights(m.frame());
        m.take_marks();
        m.push(When::Now, Command::Links(to));
        m.push(When::Frame(30_000), Command::Links(from));
        for frame in 22_000..44_000 {
            m.render(&mut [0.; 2]);
            assert_eq!(m.voice.weights(frame), before);
        }
        let marks = m.take_marks();
        assert_eq!(
            marks
                .iter()
                .filter(|m| matches!(m.kind, MarkKind::Break))
                .count(),
            1
        );
        assert!(
            !marks
                .iter()
                .any(|m| matches!(m.kind, MarkKind::Stage { .. }))
        );
    }
}

#[test]
fn a11_gate_selects_first_section_after_minimum_for_64_offsets_and_both_outcomes() {
    for rate in [44_100, 48_000] {
        for bpm in [80, 90, 99, 100, 105, 120, 135, 150, 165, 180] {
            let section = if bpm < 100 { 2 } else { 4 };
            let bar = |n: u64| (n * section * 60 * u64::from(rate)).div_ceil(u64::from(bpm));
            for success in [false, true] {
                let duration = if success { 3.5 } else { 2. };
                let minimum = (duration * f64::from(rate)) as u64;
                for phase in 0..64 {
                    let frame = bar(1) * phase / 64;
                    let mut m = playing(rate, bpm, 0);
                    m.render(&mut [0.; 2]);
                    m.take_marks();
                    m.handle_gate(
                        frame,
                        GateInfo {
                            heard_frame: frame,
                            success,
                            final_lap: false,
                            wait: false,
                            tunnel_secs: None,
                        },
                    );
                    let exit = m
                        .take_marks()
                        .into_iter()
                        .find(|m| matches!(m.kind, MarkKind::Exit { .. }))
                        .unwrap()
                        .frame;
                    let expected = (1..16).map(bar).find(|&x| x >= frame + minimum).unwrap();
                    assert_eq!(exit, expected);
                    assert!(exit - frame <= minimum + u64::from(rate) * 24 / 10);
                }
            }
        }
    }
}

fn recorded() -> Arc<deck::Track> {
    // Unequal beat lengths, nonzero pickup, two section markers and a short final loop.
    let beats = (0..22)
        .map(|i| 300 + 20_000 * i + i % 4 * 37)
        .collect::<Vec<_>>();
    let data = serde_json::json!({
        "id":"fixture","title":"test","genre":"test","language":"en","key":"test",
        "bpm":144,"beats":beats,"meter":4,"down":1,"peaks":[1,3],"cue":[0,1],
        "stems":{"vocals":"a.flac","backing":"b.flac"},"quiet":[[2,3]]
    });
    let info = deck::SongMeta::parse(data.to_string().as_bytes()).unwrap();
    Arc::new(deck::Track::fixture(info, 440_000))
}

#[test]
fn a11_shared_grid_stays_bounded_and_approaches_the_incoming_tempo() {
    for rate in [44_100, 48_000] {
        for from in [80, 99, 100, 135, 180] {
            let beats: Vec<_> = (0..=32)
                .map(|n| (n * 60 * 48_000_u64).div_ceil(from))
                .collect();
            let data = serde_json::json!({
                "id":"grid","title":"test","genre":"test","language":"en","key":"test",
                "bpm":from,"beats":beats,"meter":4,"down":0,"peaks":[0],"cue":[0],
                "stems":{"vocals":"a.flac","backing":"b.flac"}
            });
            let meta = deck::SongMeta::parse(data.to_string().as_bytes()).unwrap();
            let track = Arc::new(deck::Track::fixture(meta, beats[32] as usize + 1));
            for to in [80, 99, 100, 135, 180] {
                for offset in 0..64 {
                    let mut clock = song::BeatClock::new(BeatSong::default(), rate);
                    clock.select(track.clone(), 0, 0);
                    let first = clock.frame_of_beat(1);
                    let frame = offset * first / 64;
                    let earliest = frame + 35 * u64::from(rate) / 10;
                    clock.ramp_to(frame, earliest, f64::from(to));
                    assert_eq!(first, clock.frame_of_beat(1));
                    let (end, at) = clock.next_bar_at_or_after(earliest);
                    assert!(
                        (earliest..=earliest + 24 * u64::from(rate) / 10).contains(&at),
                        "{from} to {to}, {offset}, {at} vs {earliest}"
                    );
                    let target = f64::from(rate) * 60. / f64::from(to);
                    let mut previous = (first as f64 - target).abs();
                    for beat in 1..end {
                        let span = clock.frame_of_beat(beat + 1) - clock.frame_of_beat(beat);
                        let error = (span as f64 - target).abs();
                        assert!(error <= previous + 3., "{from} to {to} at {beat}");
                        previous = error;
                        assert!(clock.read_head(beat).1.is_some());
                    }
                    let final_interval = clock.frame_of_beat(end + 1) - at;
                    assert!((final_interval as f64 - target).abs() < 2.);
                    let remaining = end - 2;
                    let before_pause = at - clock.frame_of_beat(2);
                    clock.start_count_in(2_000_000, 2);
                    let after_pause = clock.frame_of_beat(2 + remaining) - clock.frame_of_beat(2);
                    assert!(after_pause.abs_diff(before_pause) <= 1);
                }
            }
        }
    }
}

#[test]
fn a6_fractional_read_position_is_continuous_at_normal_beats_and_loops() {
    for rate in [44_100, 48_000] {
        let mut clock = song::BeatClock::new(BeatSong::default(), rate);
        let track = recorded();
        clock.select(track.clone(), 0, 0);
        clock.start_count_in(400, 0);
        let base = clock.frame_of_beat(0);
        let head = clock.song_sample_of_beat(0);
        for beat in 0..2048 {
            let elapsed = clock.frame_of_beat(beat) - base;
            let expected = track
                .grid()
                .wrap(head as f64 + elapsed as f64 * 48_000. / f64::from(rate));
            let (pos, slope) = clock.read_head(beat);
            assert!(slope.is_none());
            assert!((expected - pos).abs() < 1e-6);
        }
    }
}

#[test]
fn a6_a9_pause_rewinds_on_the_recorded_grid_and_reissues_the_tunnel_exit() {
    for rate in [44_100, 48_000] {
        let track = recorded();
        let songs = library::Library::new(2);
        assert!((0..2).all(|i| songs.put(i, track.clone())));
        let mut m = Mixer::with_songs(rate, Arc::new(songs));
        m.start_with_generation(7);
        advance(&mut m, 2 * u64::from(rate), 128);
        m.take_marks();
        m.push(When::Beat, Command::Blend(BlendKind::Lab));
        m.gate(GateInfo {
            heard_frame: m.frame(),
            success: true,
            final_lap: false,
            wait: false,
            tunnel_secs: None,
        });
        advance(&mut m, 3 * u64::from(rate), 128);
        let last = m
            .take_marks()
            .into_iter()
            .filter_map(|m| match m.kind {
                MarkKind::Beat { beat, .. } => Some(beat),
                _ => None,
            })
            .next_back()
            .unwrap();
        m.pause_with_generation(8);
        advance(&mut m, 4 * u64::from(rate), 128);
        m.resume();
        advance(&mut m, 6 * u64::from(rate), 128);
        let marks = m.take_marks();
        assert!(marks.iter().all(|m| m.is_current(8)));
        assert_eq!(
            marks
                .iter()
                .filter(|m| matches!(m.kind, MarkKind::Count { .. }))
                .count(),
            3
        );
        let anchor = marks
            .iter()
            .find_map(|m| match m.kind {
                MarkKind::Anchor { song_sample } => Some(song_sample),
                _ => None,
            })
            .unwrap();
        assert_eq!(anchor, track.grid().beats()[5 + last as usize]);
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
        advance(&mut m, exit + 1, 128);
        assert_eq!(m.vocal_stage(), 2);
        assert!(m.take_marks().iter().any(|m| m.frame == exit && matches!(m.kind,
            MarkKind::Anchor { song_sample } if song_sample == track.grid().peak_sample(0).unwrap())));
        let reward_end = m.clock.frame_of_beat(m.voice.reward_until);
        advance(&mut m, reward_end, 1024);
        assert_eq!(m.vocal_stage(), 2);
        m.render(&mut [0.; 2]);
        assert_eq!(m.vocal_stage(), 0);
    }
}
