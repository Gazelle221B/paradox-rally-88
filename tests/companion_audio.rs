//! Optional in-memory checks of a local call pack. No sound device or audio export.
use sound::{Call, CallBank, Command, Levels, Mark, MarkKind, Mixer, When};
use std::sync::{Arc, OnceLock};

fn local_bank() -> Arc<CallBank> {
    static BANK: OnceLock<Arc<CallBank>> = OnceLock::new();
    BANK.get_or_init(|| {
        let file = std::env::var_os("PR88_TEST_CALL_PAK").expect("set PR88_TEST_CALL_PAK");
        let bytes = std::fs::read(file).expect("read call pack");
        let archive = pak::Pak::parse(&bytes).expect("parse call pack");
        for cue in Call::ALL {
            let name = format!("voice/{}/01.ogg", cue.name());
            let entry = archive.find(&name).expect("every cue must be present");
            let ogg = archive.read(entry).expect("validate cue checksum");
            assert!(ogg.starts_with(b"OggS"), "cue must contain an Ogg stream");
        }
        Arc::new(
            CallBank::read(|name| {
                archive
                    .find(name)
                    .map(|entry| archive.read(entry))
                    .transpose()
            })
            .expect("decode all calls"),
        )
    })
    .clone()
}

fn mixer(rate: u32, bank: Option<Arc<CallBank>>) -> Mixer {
    let mut mixer = Mixer::new(rate);
    mixer.set_levels(Levels::new(1., 0., 1.));
    mixer.set_beat_click(false);
    if let Some(bank) = bank {
        mixer.set_calls(bank);
    }
    mixer
}

fn compare(a: &mut Mixer, b: &mut Mixer, frames: u64) -> (f64, Vec<Mark>) {
    let mut left = frames;
    let mut marks = Vec::new();
    let mut difference = 0.;
    let (mut x, mut y) = ([0.; 256], [0.; 256]);
    while left > 0 {
        let count = left.min(128) as usize;
        a.render(&mut x[..count * 2]);
        b.render(&mut y[..count * 2]);
        for (&a, &b) in x[..count * 2].iter().zip(&y[..count * 2]) {
            assert!(a.is_finite() && a.abs() <= sound::CEILING + 1e-6);
            difference += f64::from(a - b).powi(2);
        }
        marks.extend(a.take_marks());
        b.take_marks();
        left -= count as u64;
    }
    (difference, marks)
}

#[test]
fn no_bank_calls_produce_no_marks_or_audio_difference() {
    for rate in [44_100, 48_000] {
        let mut a = mixer(rate, None);
        let mut b = mixer(rate, None);
        for cue in Call::ALL {
            assert!(a.push(When::Now, Command::Call(cue)));
        }
        let (difference, marks) = compare(&mut a, &mut b, u64::from(rate));
        assert_eq!(difference, 0.);
        assert!(
            !marks
                .iter()
                .any(|m| matches!(m.kind, MarkKind::Call { .. }))
        );
    }
}

#[test]
#[ignore = "requires PR88_TEST_CALL_PAK"]
fn every_local_call_decodes_starts_and_changes_the_mix_at_both_device_rates() {
    let bank = local_bank();
    for rate in [44_100, 48_000] {
        for cue in Call::ALL {
            let mut a = mixer(rate, Some(bank.clone()));
            let mut b = mixer(rate, None);
            assert!(a.push(When::Frame(128), Command::Call(cue)));
            let (difference, marks) = compare(&mut a, &mut b, u64::from(rate) * 7);
            assert!(
                difference > 1e-8,
                "{} at {rate} must be audible",
                cue.name()
            );
            let starts: Vec<_> = marks
                .iter()
                .filter(|m| matches!(m.kind, MarkKind::Call { .. }))
                .collect();
            assert_eq!(starts.len(), 1);
            assert_eq!(starts[0].frame, 128);
            assert_eq!(starts[0].kind, MarkKind::Call { cue });
            let speaking = marks
                .iter()
                .any(|m| matches!(m.kind, MarkKind::Mouth{level} if level>0));
            assert_eq!(speaking, !matches!(cue, Call::Paper | Call::Scatter));
        }
    }
}

#[test]
#[ignore = "requires PR88_TEST_CALL_PAK"]
fn pause_and_restart_cancel_active_and_queued_local_calls() {
    for rate in [44_100, 48_000] {
        for reset in [
            Command::Pause {
                generation: Some(9),
            },
            Command::Start {
                generation: Some(9),
            },
            Command::Stop {
                generation: Some(9),
            },
        ] {
            let mut a = mixer(rate, Some(local_bank()));
            let mut b = mixer(rate, None);
            a.push(When::Now, Command::Call(Call::Link));
            let (_, first) = compare(&mut a, &mut b, u64::from(rate) / 20);
            assert!(
                first
                    .iter()
                    .any(|m| matches!(m.kind, MarkKind::Call { cue: Call::Link }))
            );
            a.push(
                When::Frame(a.frame() + u64::from(rate)),
                Command::Call(Call::Finish),
            );
            a.push(When::Now, reset);
            b.push(When::Now, reset);
            let (_, reset_marks) = compare(&mut a, &mut b, u64::from(rate) / 10);
            assert!(
                !reset_marks
                    .iter()
                    .any(|m| matches!(m.kind, MarkKind::Call { .. }))
            );
            let (tail, later) = compare(&mut a, &mut b, 2 * u64::from(rate));
            // The output filter can retain a sub-audible numerical tail after the call ends.
            assert!(
                tail < 1e-9,
                "reset must leave no old sample playing: {tail}"
            );
            assert!(
                !later
                    .iter()
                    .any(|m| matches!(m.kind, MarkKind::Call { .. }))
            );
            assert!(
                !later
                    .iter()
                    .any(|m| matches!(m.kind,MarkKind::Mouth{level} if level>0))
            );
        }
    }
}
