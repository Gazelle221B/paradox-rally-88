use super::*;
use crate::speakers::Clock;

fn ordered() -> Conductor {
    let mut c = Conductor::new(true, true);
    c.begin(false);
    c.pos.update(
        Clock {
            presented: None,
            generation: 1,
            rate: 48000,
            delay: 0,
            taken: 2000,
            written: 3000,
            gaps: 0,
        },
        0.,
        0,
    );
    c.waiting_start = false;
    c
}

#[test]
fn 機器の準備が遅くてもカウントは増えず期限までに発進する() {
    for delay in [0., 0.2, 1.] {
        let race = crate::start::Start::load().unwrap().race().unwrap();
        let mut c = Conductor::new(true, false);
        c.begin(false);
        let mut last = COUNT_SECONDS;
        for tick in 0..110 {
            c.time = f64::from(tick) / 60.;
            if (c.time - delay).abs() < 0.001 {
                c.pos.rate = 48000;
                c.pos.device = 1;
                let commands = c.reconnect_commands(true, &race, 0);
                let starts = commands
                    .into_iter()
                    .flatten()
                    .any(|v| matches!(v, Command::Start { .. }));
                assert_eq!(starts, delay <= 0.25);
                assert_eq!(c.may_connect(true), delay <= 0.25);
                assert!(c.may_connect(false));
                if starts {
                    c.receive(
                        Mark {
                            generation: c.generation,
                            frame: ((COUNT_SECONDS + delay) * 48000.) as u64,
                            kind: MarkKind::Exit {
                                kind: ExitKind::Start,
                            },
                        },
                        true,
                    );
                }
            }
            c.pos.nearest = (c.time * 48000.) as u64;
            c.pos.heard = c.pos.nearest;
            let left = c.count_left().unwrap();
            assert!(left <= last + 1e-9);
            last = left;
            if c.time >= COUNT_SECONDS + 0.25 {
                assert_eq!(left, 0.);
            }
        }
    }
}

#[test]
fn 新しい機器で再開しても拍を保った三拍が出る() {
    let race = crate::start::Start::load().unwrap().race().unwrap();
    let mut c = ordered();
    c.beat = 11;
    c.pause();
    c.waiting_start = true;
    c.begin(true);
    assert_eq!(c.beat, 11);
    let commands = c.reconnect_commands(true, &race, 0);
    for rate in [44100, 48000] {
        let mut mixer = sound::Mixer::new(rate);
        for command in commands.into_iter().flatten() {
            mixer.push(When::Now, command);
        }
        let mut beats = Vec::new();
        let mut exits = 0;
        for _ in 0..((rate * 2) / 128) {
            mixer.render(&mut [0.; 256]);
            for m in mixer.take_marks() {
                if let MarkKind::Beat { beat, .. } = m.kind {
                    beats.push(beat);
                }
                if matches!(
                    m.kind,
                    MarkKind::Exit {
                        kind: ExitKind::Resume
                    }
                ) {
                    exits += 1;
                }
            }
        }
        assert_eq!(beats[0], 11);
        assert_eq!(exits, 1);
    }
}

#[test]
fn トンネル中の機器交換後の再開は古い出口を無視する() {
    let t = rally::tuning::Table::load().unwrap().tuning().unwrap();
    let track = rally::track::Track::new(&t).unwrap();
    let mut race = Race::at(t, Era::Y1980, track.length() - 0.1, 40.).unwrap();
    race.release();
    race.step(rally::Controls {
        throttle: 1.,
        ..Default::default()
    });
    assert_eq!(race.phase(), Phase::Tunnel);
    let mut c = ordered();
    c.beat = 11;
    c.pause();
    c.waiting_start = true;
    c.begin(true);
    for rate in [44100, 48000] {
        let mut mixer = sound::Mixer::new(rate);
        for command in c.reconnect_commands(true, &race, 40).into_iter().flatten() {
            mixer.push(When::Now, command);
        }
        let mut exits = Vec::new();
        let mut first_beat = None;
        for _ in 0..((rate * 15) / 128) {
            mixer.render(&mut [0.; 256]);
            for mark in mixer.take_marks() {
                if !mark.is_current(c.generation) {
                    continue;
                }
                if let MarkKind::Beat { beat, .. } = mark.kind {
                    first_beat.get_or_insert(beat);
                }
                if let MarkKind::Exit {
                    kind: ExitKind::WarpSuccess,
                } = mark.kind
                {
                    exits.push(mark.frame);
                }
            }
        }
        assert_eq!(first_beat, Some(11));
        assert_eq!(exits.len(), 1);
        assert!(exits[0] > (COUNT_SECONDS * f64::from(rate)) as u64);
    }
}

#[test]
fn 出口より後から届く手前の印も処理する() {
    let mut c = ordered();
    let generation = c.generation;
    let exit = Mark {
        generation,
        frame: 5000,
        kind: MarkKind::Exit {
            kind: ExitKind::Start,
        },
    };
    c.receive(exit, true);
    c.receive(
        Mark {
            generation,
            frame: 2300,
            kind: MarkKind::Done { id: 1340 },
        },
        true,
    );
    assert_eq!(c.clicks_ms[0], 20.);
    assert_eq!(c.count_left(), Some(0.0625));
    c.pause();
    c.receive(exit, true);
    c.begin(true);
    c.receive(exit, true);
    assert_eq!(c.count_left(), Some(COUNT_SECONDS));
    c.receive(
        Mark {
            generation: c.generation,
            ..exit
        },
        true,
    );
    assert_eq!(c.count_left(), Some(0.0625));
}

#[test]
fn トンネルで止めると古い出口を捨て_再開の三拍の後にもトンネルが続く() {
    let mut c = ordered();
    let kind = ExitKind::WarpSuccess;
    let old = Mark {
        generation: c.generation,
        frame: 8000,
        kind: MarkKind::Exit { kind },
    };
    c.receive(old, false);
    assert!(c.exit.is_some());
    c.pause();
    assert!(c.exit.is_none());
    c.begin(true);
    c.receive(old, true);
    assert!(c.exit.is_none());
    let generation = c.generation;
    c.receive(
        Mark {
            generation,
            frame: 3000,
            kind: MarkKind::Plan {
                kind,
                start_frame: 3000,
                exit_frame: Some(98000),
            },
        },
        true,
    );
    c.receive(
        Mark {
            generation,
            frame: 98000,
            kind: old.kind,
        },
        true,
    );
    assert_eq!(c.launch.unwrap().frame, 67000);
    assert_eq!(c.exit.unwrap().frame, 98000);
    assert!(c.count_left().unwrap() < c.tunnel_left().unwrap());
}

#[test]
fn レートの異なる機器で最後の拍からカウント無しで続ける() {
    for rate in [44100, 48000] {
        let mut mixer = sound::Mixer::new(rate);
        mixer.push(
            When::Now,
            Command::Continue {
                generation: 12,
                beat: 44,
            },
        );
        mixer.render(&mut [0.; 256]);
        let marks = mixer.take_marks();
        assert!(
            marks
                .iter()
                .all(|m| m.generation == 12 && !matches!(m.kind, MarkKind::Count { .. }))
        );
        assert!(
            marks
                .iter()
                .any(|m| matches!(m.kind, MarkKind::Beat { beat: 44, .. }) && m.frame == 0)
        );
    }
}

/// Windows で使っている出力へ、音量0で送る。パソコンの音量は変更しない。
#[test]
#[cfg(windows)]
#[ignore = "本物の音の機器が要る"]
fn windowsの機器でクリックの遅れを測る() {
    use std::time::{Duration, Instant};
    let mut conductor = Conductor::new(false, true);
    let race = crate::start::Start::load().unwrap().race().unwrap();
    conductor.output.send(ScheduledCommand {
        command: Command::Level(sound::Levels::new(0., 0., 0.)),
        when: When::Now,
        id: None,
    });
    let start = Instant::now();
    let mut previous = start;
    loop {
        let now = Instant::now();
        assert!(
            now.duration_since(start).as_secs() < 35,
            "{:?}",
            conductor.output.trouble()
        );
        conductor.update((now - previous).as_secs_f32(), false, &race, 0, 0);
        previous = now;
        if !conductor.playing && conductor.pos.taken > u64::from(conductor.pos.rate) / 2 {
            conductor.begin(false);
        }
        if conductor.clicks_ms.len() >= 50 {
            break;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    let mut samples: Vec<_> = conductor.clicks_ms.iter().copied().collect();
    samples.sort_by(f64::total_cmp);
    let p = &conductor.pos;
    println!(
        "Windows rate={} delay={} gaps={} min={:.3} median={:.3} p95={:.3} max={:.3} ms",
        p.rate, p.delay, p.gaps, samples[0], samples[24], samples[47], samples[49]
    );
    assert_eq!(conductor.dropped, 0);
    assert!(samples[0] > 0.);
}
#[test]
fn lap_origin_changes_at_heard_warp_beat_and_ignores_other_anchors() {
    let mut c = ordered();
    let generation = c.generation;
    c.receive(
        Mark {
            generation,
            frame: 4000,
            kind: MarkKind::Exit {
                kind: ExitKind::WarpSuccess,
            },
        },
        false,
    );
    c.receive(
        Mark {
            generation,
            frame: 3000,
            kind: MarkKind::Anchor {
                song_sample: 123456,
            },
        },
        false,
    );
    c.heard_beat(3000, 10);
    assert_eq!((c.audio_lap, c.lap_origin), (0, 0));
    c.receive(
        Mark {
            generation,
            frame: 4000,
            kind: MarkKind::Beat {
                beat: 12,
                in_bar: 0,
                next_len: 20000,
            },
        },
        false,
    );
    assert_eq!((c.audio_lap, c.lap_origin), (0, 0));
    c.heard_beat(4000, 12);
    c.heard_beat(4000, 12);
    assert_eq!((c.audio_lap, c.lap_origin), (1, 12));
    c.receive(
        Mark {
            generation,
            frame: 5000,
            kind: MarkKind::Anchor { song_sample: 100 },
        },
        false,
    );
    c.heard_beat(5000, 13);
    assert_eq!((c.audio_lap, c.lap_origin), (1, 12));
    c.pause();
    c.begin(true);
    assert_eq!((c.audio_lap, c.lap_origin), (1, 12));
    c.begin(false);
    assert_eq!((c.audio_lap, c.lap_origin), (0, 0));
}
#[test]
fn stale_exit_cannot_move_lap_origin_after_pause() {
    let mut c = ordered();
    let old = c.generation;
    c.pause();
    c.begin(true);
    c.receive(
        Mark {
            generation: old,
            frame: 4000,
            kind: MarkKind::Exit {
                kind: ExitKind::WarpSuccess,
            },
        },
        false,
    );
    c.heard_beat(4000, 12);
    assert_eq!((c.audio_lap, c.lap_origin), (0, 0));
}
