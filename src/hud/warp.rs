//! Transparent transition captions leave the tube and car visible.
use super::{
    Gate, Hud, Look, Palette,
    letters::{self, heavy, plain},
    meters::{clock_text, era, slab},
};
use crate::ink::{Ink, fade};
use glam::vec2;
fn caption(ink: &mut Ink, p: &Palette, y: f32, text: &str, cap: f32, hot: bool) {
    letters::write(
        ink,
        plain(cap),
        vec2(ink.size().x * 0.5, y),
        0.5,
        text,
        if hot { p.hot } else { p.paper },
        (4., fade(p.ink, 0.9)),
    );
}
pub(super) fn gate(ink: &mut Ink, p: &Palette, h: &Hud, g: &Gate) {
    let x = ink.size().x * 0.5;
    let name = if g.next.is_none() {
        if g.success {
            "FINAL WARP"
        } else {
            "FINAL GATE MISSED"
        }
    } else if g.success {
        "WARP SUCCESS"
    } else {
        "GLITCH LANDING"
    };
    caption(ink, p, 165., name, 32., g.success);
    let (time, fraction) = clock_text(g.lap_millis);
    let mut summary = format!("LAP {}  {time}{fraction}   /   {} MPH", g.lap, g.mph);
    if let Some(c) = h.comparison {
        let (label, delta) = match c {
            super::Comparison::Best(d) => ("BEST", d),
            super::Comparison::Target(d) => ("TARGET", d),
        };
        summary.push_str(&format!("   {label} {:+.3}", delta as f64 / 1000.));
    }
    caption(ink, p, 207., &summary, 20., false);
    if !g.success {
        caption(
            ink,
            p,
            246.,
            &format!("+{:.1} S  /  EXIT 50 MPH", g.penalty_millis as f32 / 1000.),
            21.,
            true,
        );
    }
    let y = if g.success { 259. } else { 293. };
    if let Some(next) = g.next {
        era(
            ink,
            next,
            vec2(x, y),
            0.5,
            29.,
            next.palette().hot,
            (4., p.ink),
        );
        caption(ink, p, y + 34., road(next), 17., false);
        caption(
            ink,
            p,
            ink.size().y - 236.,
            "< >  CHOOSE EXIT LINE",
            17.,
            false,
        );
    } else {
        caption(
            ink,
            p,
            y,
            if g.success {
                "THE TRAIN RETURNS WITH YOU"
            } else {
                "SOLO RETURN"
            },
            17.,
            false,
        );
    }
    // Static accent rails, including gentle mode. No full-screen wash.
    for sign in [-1., 1.] {
        slab(ink, vec2(x + sign * 270. - 28., 141.), vec2(56., 3.), p.hot);
    }
}
fn road(look: Look) -> &'static str {
    match look {
        Look::Ancient => "LOOSE LAVA  /  LOW GRIP",
        Look::Y1980 => "WET ASPHALT  /  MID GRIP",
        Look::Modern => "DRY TARMAC  /  HIGH GRIP",
        Look::Near => "RAIN SKYWAY  /  HIGH GRIP",
        Look::Far => "LIGHT ROAD  /  MAX GRIP  /  NO RAILS",
    }
}
pub(super) fn launch(ink: &mut Ink, p: &Palette, h: &Hud, number: u8) {
    let x = ink.size().x * 0.5;
    caption(ink, p, 170., "NEXT ERA", 17., false);
    era(ink, h.look, vec2(x, 215.), 0.5, 30., p.hot, (4., p.ink));
    caption(ink, p, 247., road(h.look), 17., false);
    let n = number.clamp(1, 3);
    letters::write(
        ink,
        heavy(132.),
        vec2(x, ink.size().y * 0.46),
        0.5,
        &n.to_string(),
        p.paper,
        (9., p.ink),
    );
    for i in 0..3 {
        let lit = i >= n - 1;
        let center = vec2(x + (f32::from(i) - 1.) * 43., ink.size().y * 0.46 + 40.);
        slab(
            ink,
            center - vec2(15., 3.),
            vec2(30., 6.),
            if lit { p.hot } else { fade(p.paper, 0.28) },
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_faster_lap_has_a_negative_delta_and_saved_times_override_the_target() {
        use crate::hud::Comparison;
        use rally::track::Era;
        assert_eq!(
            Comparison::lap(Era::Y1980, 60_000, None),
            Comparison::Target(-240)
        );
        assert_eq!(
            Comparison::lap(Era::Ancient, 68_250, None),
            Comparison::Target(0)
        );
        assert_eq!(
            Comparison::lap(Era::Ancient, 63_434, Some(62_000)),
            Comparison::Best(1434)
        );
    }
    #[test]
    fn launch_numbers_and_gentle_captions_stay_in_safe_zones() {
        for size in [(1280, 720), (1920, 1080), (800, 600), (390, 844)] {
            for look in [
                Look::Y1980,
                Look::Ancient,
                Look::Modern,
                Look::Near,
                Look::Far,
            ] {
                for number in [0, 1, 2, 3, 255] {
                    let mut ink = Ink::default();
                    ink.begin(size);
                    let h = Hud {
                        look,
                        transition: true,
                        ..Default::default()
                    };
                    launch(&mut ink, look.palette(), &h, number);
                    assert!(
                        ink.points()
                            .iter()
                            .all(|p| p.pos.iter().all(|n| n.is_finite() && n.abs() <= 1.001))
                    );
                    let normal = ink.points().to_vec();
                    ink.begin(size);
                    launch(&mut ink, look.palette(), &Hud { gentle: true, ..h }, number);
                    assert!(
                        normal
                            .iter()
                            .zip(ink.points())
                            .all(|(a, b)| a.pos == b.pos && a.rgba == b.rgba)
                    );
                }
            }
        }
    }
    #[test]
    fn transition_captions_fit_without_screen_cover() {
        for size in [(1280, 720), (1920, 1080), (800, 600), (390, 844)] {
            for look in [
                Look::Y1980,
                Look::Ancient,
                Look::Modern,
                Look::Near,
                Look::Far,
            ] {
                for success in [false, true] {
                    for next in [None, Some(look)] {
                        let mut ink = Ink::default();
                        ink.begin(size);
                        let h = Hud {
                            look,
                            ..Default::default()
                        };
                        let g = Gate {
                            success,
                            from: Look::Y1980,
                            next,
                            lap: 5,
                            lap_millis: 67829,
                            mph: 96,
                            penalty_millis: 3000,
                        };
                        gate(&mut ink, look.palette(), &h, &g);
                        assert!(
                            ink.points()
                                .iter()
                                .all(|p| p.pos.iter().all(|n| n.is_finite() && n.abs() <= 1.001))
                        );
                        assert!(ink.points().len() / 3 < 20_000);
                    }
                }
            }
        }
    }
}
