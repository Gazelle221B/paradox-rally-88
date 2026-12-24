use super::*;
use crate::speakers::Clock;

fn ordered() -> Conductor {
    let mut c = Conductor::new(true, true);
    c.begin(false);
    c.pos.update(
        Clock {
            generation: 1,
            rate: 48000,
            delay: 0,
            taken: 2000,
            written: 3000,
            gaps: 0,
        },
        0.,
    );
    c.waiting_start = false;
    c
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
    assert_eq!(c.count_left(), None);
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
        conductor.update((now - previous).as_secs_f32(), false, &race, 0);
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
