//! C-9(ii)。ミキサーの本物の印を、ひとつ前の音の位置とちょうどの位置で読む。
use super::*;
use crate::buddy::Show;
use sound::{BeatSong, Mixer};

fn stream(rate: u32, bpm: u32) -> Mixer {
    let mut m = Mixer::with_song(rate, BeatSong::new(bpm, 4));
    m.set_beat_click(false);
    m.push(
        When::Now,
        Command::Continue {
            generation: 7,
            beat: 0,
        },
    );
    m.push(When::Now, Command::Links(2));
    m
}
fn play(m: &mut Mixer, end: u64) {
    let mut output = [0.; 2048];
    while m.frame() < end {
        let frames = (end - m.frame()).min(1024) as usize;
        m.render(&mut output[..frames * 2]);
    }
}
fn observer(rate: u32) -> Conductor {
    let mut c = Conductor::new(true, false);
    c.playing = true;
    c.generation = 7;
    c.pos.rate = rate;
    c
}
fn road() -> Race {
    let mut r = Race::new(rally::tuning::Tuning::load().unwrap(), Era::Y1980).unwrap();
    r.release();
    r
}

#[test]
fn c9_ii_motion_starts_on_the_heard_frame_in_both_directions() {
    let road = road();
    let t = road.tuning();
    for rate in [44_100, 48_000] {
        let grace = (f64::from(t.overdrive_ticks) * f64::from(rate) / t.hz).ceil() as u64;
        for bpm in [80, 135] {
            let period =
                (u64::from(rate) * 60).div_ceil(u64::from(bpm) * if bpm < 100 { 2 } else { 1 });
            for i in 0..64 {
                let mut mixer = stream(rate, bpm);
                let mut c = observer(rate);
                let mut show = Show::default();
                let at = period + period * i / 64;
                play(&mut mixer, at);
                let enter = LIVE_ID | 3;
                let leave = LIVE_ID | 4;
                mixer.push_with_id(LINK_ID | 1, When::Now, Command::Links(3));
                mixer.push_with_id(enter, When::Beat, Command::Overdrive(true));
                let loss = at + period + 1;
                play(&mut mixer, loss);
                mixer.push(When::Now, Command::Links(2));
                play(&mut mixer, loss + grace);
                mixer.push_with_id(leave, When::Beat, Command::Overdrive(false));
                play(&mut mixer, loss + grace + period + 2);
                let marks = mixer.take_marks();
                let first = |kind| {
                    marks
                        .iter()
                        .find(|m| m.kind == kind)
                        .expect("印が必要")
                        .frame
                };
                let start = first(MarkKind::Done { id: enter });
                let end = first(MarkKind::Done { id: leave });
                assert_eq!(start, first(MarkKind::Stage { links: 3 }));
                assert!((at..=at + period).contains(&start));
                assert!((loss + grace..=loss + grace + period).contains(&end));
                for mark in marks {
                    c.receive(mark, false);
                }
                for (frame, live) in [
                    (start - 1, false),
                    (start, true),
                    (end - 1, true),
                    (end, false),
                ] {
                    c.music.hear(frame, 0);
                    let before = show.pose.lean;
                    show.advance(1. / 60., c.passenger(), &road);
                    assert_eq!(show.live, live);
                    if frame == start - 1 {
                        assert_eq!(show.pose.lean, 0.);
                    }
                    if frame == start {
                        assert!(show.pose.lean > 0.);
                    }
                    if frame == end {
                        assert!(show.pose.lean < before);
                    }
                }
            }
        }
    }
}

#[test]
fn c9_ii_same_grid_reversal_never_leaves_the_seat() {
    let mut m = stream(48000, 135);
    let mut c = observer(48000);
    let road = road();
    play(&mut m, 22000);
    for (id, links, od) in [(3, 3, true), (4, 2, false)] {
        m.push(When::Now, Command::Links(links));
        m.push_with_id(LIVE_ID | id, When::Beat, Command::Overdrive(od));
    }
    play(&mut m, 43_000);
    let mut frames = Vec::new();
    for mark in m.take_marks() {
        if matches!(mark.kind,MarkKind::Done{id} if id&LIVE_ID!=0) {
            frames.push(mark.frame);
        }
        c.receive(mark, false);
    }
    assert_eq!(frames, vec![frames[0]; 2]);
    c.music.hear(frames[0], 0);
    let mut show = Show::default();
    show.advance(1. / 60., c.passenger(), &road);
    assert_eq!(show.pose.lean, 0.);
    assert!(!show.live);
}
