//! 過去車の屋根へ追随する印と、列・予告の表示。
use super::{
    Palette,
    letters::{self, heavy, plain},
};
use crate::{
    ink::{Ink, fade},
    view::Camera,
};
use glam::{Vec2, Vec3, vec2};
use rally::{Race, ghosts::State, notes::Subject, track::Drift};
use std::f32::consts::{FRAC_PI_2, TAU};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Mark {
    state: State,
    clean: bool,
    zone: [u8; 8],
    zone_len: u8,
    wait: f32,
    hint: Option<bool>,
    look: super::Look,
    screen: Option<Vec2>,
    depth: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Traffic {
    marks: [Option<Mark>; 4],
    links: u8,
    outside: f32,
    overdrive: bool,
    pulse: f32,
    pub(super) band: f32,
    vocal_only: bool,
    peril: bool,
    notice: Option<(f32, Option<Drift>, bool)>,
}
impl Traffic {
    pub fn new(race: &Race) -> Self {
        let Some(fleet) = race.fleet() else {
            return Self::default();
        };
        let t = race.tuning();
        let hint = race.nitro_hint();
        let marks = std::array::from_fn(|id| {
            let g = &fleet.cars[id];
            if matches!(g.state, State::Gone | State::Behind) {
                return None;
            }
            let mut zone = [0; 8];
            let name = g
                .miss_at
                .map(|s| race.track().section(s).id.as_bytes())
                .unwrap_or(&[]);
            let len = name.len().min(zone.len());
            zone[..len].copy_from_slice(&name[..len]);
            Some(Mark {
                state: g.state,
                clean: g.miss_at.is_none(),
                zone,
                zone_len: len as u8,
                wait: (f32::from(g.wait) / f32::from(t.link_ticks)).clamp(0., 1.),
                hint: hint.filter(|&(i, _)| i == id).map(|(_, queued)| queued),
                look: race.ghost_era(id).into(),
                screen: None,
                depth: 0.,
            })
        });
        let notice = race.notices().next().map(|n| {
            (
                n.side as f32,
                match n.subject {
                    Subject::Corner(d) => Some(d),
                    _ => None,
                },
                n.train,
            )
        });
        Self {
            marks,
            links: fleet.train.links.len() as u8,
            outside: f32::from(fleet.train.outside) / f32::from(t.break_ticks),
            overdrive: fleet.train.overdrive,
            pulse: 0.,
            band: 0.,
            vocal_only: false,
            peril: race.peril(),
            notice,
        }
    }

    /// 連結なしでも、ワープのごほうびで最初の2小節に歌が入る。
    pub fn music(mut self, stage: u8, live: bool, pulse: f32, band: f32) -> Self {
        self.vocal_only = self.links == 0 && stage > 0 && !live;
        self.links = stage;
        self.overdrive = live;
        self.pulse = pulse;
        self.band = band;
        self
    }

    /// カメラの射影と同じ座標を使う。屋根の位置は絵の移動を補間した後で受け取る。
    pub fn project(&mut self, camera: &Camera, aspect: f32, anchors: [Option<Vec3>; 4]) {
        let aspect = if aspect.is_finite() && aspect > 0. {
            aspect
        } else {
            16. / 9.
        };
        let height = 900_f32.max(1312. / aspect);
        let separation = vec2(225. / (height * aspect), 95. / height);
        for (mark, anchor) in self.marks.iter_mut().zip(anchors) {
            let Some(mark) = mark else {
                continue;
            };
            mark.screen = None;
            let Some(anchor) = anchor else {
                continue;
            };
            let clip = camera.view * anchor.extend(1.);
            if !clip.is_finite() || clip.w <= 0. || clip.z < 0. || clip.z > clip.w {
                continue;
            }
            let ndc = clip.truncate() / clip.w;
            if ndc.x.abs() > 0.92 || ndc.y.abs() > 0.78 {
                continue;
            }
            mark.screen = Some(vec2((ndc.x + 1.) * 0.5, (1. - ndc.y) * 0.5));
            mark.depth = clip.w;
        }
        // 重要な操作を隠さず、同じ場所へ重なる印は手前だけ残す。
        let mut order = [0, 1, 2, 3];
        order.sort_by(|&a, &b| {
            let rank = |i: usize| {
                self.marks[i].map(|m| {
                    (
                        u8::from(m.state != State::Target && m.hint.is_none()),
                        m.depth,
                    )
                })
            };
            match (rank(a), rank(b)) {
                (Some(a), Some(b)) => a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                _ => std::cmp::Ordering::Equal,
            }
        });
        let mut kept = [None; 4];
        for (slot, id) in order.into_iter().enumerate() {
            let Some(mark) = self.marks[id].as_mut() else {
                continue;
            };
            let Some(p) = mark.screen else {
                continue;
            };
            if kept.iter().flatten().any(|q: &Vec2| {
                (p.x - q.x).abs() < separation.x && (p.y - q.y).abs() < separation.y
            }) {
                mark.screen = None;
            } else {
                kept[slot] = Some(p);
            }
        }
    }
}

fn text(ink: &mut Ink, at: Vec2, size: f32, s: &str, color: [u8; 4], p: &Palette) {
    letters::write(ink, plain(size), at, 0.5, s, color, (2., p.ink));
}
pub(super) fn draw(ink: &mut Ink, p: &Palette, t: &Traffic) {
    let size = ink.size();
    for mark in t.marks.iter().flatten() {
        let Some(screen) = mark.screen else {
            continue;
        };
        // 印の下端にも屋根との間を空ける。車が遠いときも車体が文字で隠れない。
        let c = screen * size - vec2(0., if mark.hint.is_some() { 55. } else { 35. });
        // 記録した時代の色。近未来は、連結の印の橙と紛れない青緑にする。
        let color = match mark.look {
            super::Look::Y1980 => [104, 239, 255, 255],
            super::Look::Ancient => [255, 191, 85, 255],
            super::Look::Modern => [156, 240, 88, 255],
            super::Look::Near => [88, 255, 178, 255],
            super::Look::Far => [190, 160, 255, 255],
        };
        let linked = mark.state == State::Link;
        let target = mark.state == State::Target;
        let color = if target { [255, 114, 61, 255] } else { color };
        if linked && mark.clean {
            ink.arc(c + vec2(0., 14.), 6., (0., TAU), 5., p.ink);
            ink.arc(c + vec2(0., 14.), 6., (0., TAU), 2.5, color);
            continue;
        }
        // 括弧は線、出来は上の小さな輪。色だけに頼らない。
        for sign in [-1., 1.] {
            let x = c.x + sign * if linked || target { 52. } else { 38. };
            ink.line(
                &[
                    vec2(x - sign * 9., c.y - 13.),
                    vec2(x, c.y - 13.),
                    vec2(x, c.y + 13.),
                    vec2(x - sign * 9., c.y + 13.),
                ],
                6.,
                p.ink,
            );
            ink.line(
                &[
                    vec2(x - sign * 9., c.y - 13.),
                    vec2(x, c.y - 13.),
                    vec2(x, c.y + 13.),
                    vec2(x - sign * 9., c.y + 13.),
                ],
                3.,
                color,
            );
        }
        text(
            ink,
            c + vec2(0., 7.),
            17.,
            if target {
                "SMASH"
            } else if linked {
                "LINKED"
            } else {
                "LINK"
            },
            color,
            p,
        );
        let top = c + vec2(0., -33.);
        if mark.clean {
            ink.arc(top, 6., (0., TAU), 5., p.ink);
            ink.arc(top, 6., (0., TAU), 2., color);
        } else {
            ink.line(
                &[
                    top + vec2(-7., 0.),
                    top + vec2(-3., -5.),
                    top + vec2(2., 4.),
                    top + vec2(7., -2.),
                ],
                2.,
                color,
            );
            let zone = std::str::from_utf8(&mark.zone[..usize::from(mark.zone_len)]).unwrap_or("?");
            text(ink, top + vec2(25., 4.), 12., zone, color, p);
        }
        if mark.state == State::Wait && mark.wait > 0. {
            ink.arc(top, 12., (0., TAU), 5., p.ink);
            ink.arc(
                top,
                12.,
                (-FRAC_PI_2, -FRAC_PI_2 + TAU * mark.wait),
                3.,
                [255, 204, 75, 255],
            );
        }
        if let Some(queued) = mark.hint {
            text(
                ink,
                c + vec2(0., 36.),
                15.,
                "SHIFT = SMASH -1",
                fade(color, if queued { 0.45 } else { 1. }),
                p,
            );
        }
    }
    if t.links > 0 || t.overdrive {
        let at = vec2(size.x * 0.5, 57.);
        let caption = if t.overdrive {
            "OVERDRIVE"
        } else if t.vocal_only {
            "VOCAL"
        } else {
            "TRAIN"
        };
        let accent = if t.overdrive {
            [255, 187, 58, 255]
        } else {
            [112, 243, 255, 255]
        };
        letters::write(
            ink,
            heavy(25. + t.pulse * 1.5),
            at,
            0.5,
            caption,
            accent,
            (3., p.ink),
        );
        for id in 0..4 {
            let x = (id as f32 - 1.5) * 33.;
            let v = |w: f32, h: f32| {
                [
                    at + vec2(x - w + 2., 16. - h),
                    at + vec2(x + w + 2., 16. - h),
                    at + vec2(x + w - 2., 16. + h),
                    at + vec2(x - w - 2., 16. + h),
                ]
            };
            ink.polygon(&v(16., 7.), p.ink);
            ink.polygon(
                &v(13., 4.),
                if id < t.links {
                    accent
                } else {
                    fade(p.paper, 0.25)
                },
            );
        }
        if t.outside > 0. {
            text(ink, at + vec2(0., 43.), 13., "RETURN TO BAND", p.paper, p);
            ink.line(
                &[
                    at + vec2(-45., 51.),
                    at + vec2(-45. + 90. * (1. - t.outside.clamp(0., 1.)), 51.),
                ],
                3.,
                p.hot,
            );
        }
    }
    if let Some((side, corner, train)) = t.notice {
        let at = vec2(size.x * 0.5, if t.outside > 0. { 149. } else { 123. });
        let label = match corner {
            Some(Drift::Tight) => "TIGHT",
            Some(Drift::Normal) => "CORNER",
            Some(Drift::Gentle) => "BEND",
            None => "OBSTACLE",
        };
        let mut line = String::new();
        if side > 0. {
            line.push_str("< ");
        }
        line.push_str(label);
        if side < 0. {
            line.push_str(" >");
        }
        if train {
            line.push_str(" / TRAIN");
        }
        text(ink, at, 20., &line, p.paper, p);
    }
    if t.peril {
        text(ink, vec2(size.x * 0.5, 181.), 21., "!", p.hot, p);
    }
}

pub(super) fn beat(ink: &mut Ink, p: &Palette, t: &Traffic) {
    if t.pulse <= 0. {
        return;
    }
    let offset = if t.links > 0 || t.overdrive { 103. } else { 9. };
    for side in [-1., 1.] {
        let x = ink.size().x * 0.5 + side * offset;
        let from = vec2(x, 43.);
        let end = from + vec2(side * (9. + 15. * t.pulse), 0.);
        ink.line(&[from, end], 7., fade(p.ink, t.pulse * 0.85));
        ink.line(&[from, end], 3., fade(p.paper, t.pulse));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mark(state: State, hint: Option<bool>) -> Option<Mark> {
        Some(Mark {
            state,
            clean: true,
            zone: [0; 8],
            zone_len: 0,
            wait: 0.5,
            hint,
            look: super::super::Look::Y1980,
            screen: None,
            depth: 0.,
        })
    }
    fn camera() -> Camera {
        Camera::new(Vec3::ZERO, Vec3::NEG_Z, Vec3::Y, 70., 16. / 9.)
    }
    #[test]
    fn projection_rejects_behind_camera_and_nonfinite_positions() {
        let mut t = Traffic {
            marks: [mark(State::Approach, None); 4],
            ..Traffic::default()
        };
        t.project(
            &camera(),
            16. / 9.,
            [
                Some(Vec3::new(0., 0., -20.)),
                Some(Vec3::Z * 20.),
                Some(Vec3::splat(f32::NAN)),
                Some(Vec3::new(1e6, 0., -20.)),
            ],
        );
        assert_eq!(t.marks[0].unwrap().screen, Some(vec2(0.5, 0.5)));
        assert!(t.marks[1..].iter().flatten().all(|m| m.screen.is_none()));
    }
    #[test]
    fn target_takes_priority_then_nearer_car_when_labels_overlap() {
        let anchors = [Some(Vec3::NEG_Z * 10.), Some(Vec3::NEG_Z * 30.), None, None];
        let mut t = Traffic {
            marks: [
                mark(State::Wait, None),
                mark(State::Target, None),
                None,
                None,
            ],
            ..Traffic::default()
        };
        t.project(&camera(), 16. / 9., anchors);
        assert!(t.marks[0].unwrap().screen.is_none());
        assert!(t.marks[1].unwrap().screen.is_some());
        t.marks[1] = mark(State::Wait, None);
        t.project(&camera(), 16. / 9., anchors);
        assert!(t.marks[0].unwrap().screen.is_some());
        assert!(t.marks[1].unwrap().screen.is_none());
        t.marks[1] = mark(State::Wait, Some(true));
        t.project(&camera(), 16. / 9., anchors);
        assert!(t.marks[0].unwrap().screen.is_none());
        assert!(t.marks[1].unwrap().screen.is_some());
    }
    #[test]
    fn inactive_traffic_draws_nothing_and_full_display_is_finite() {
        let mut ink = Ink::default();
        ink.begin((1600, 900));
        draw(
            &mut ink,
            super::super::Look::Y1980.palette(),
            &Traffic::default(),
        );
        assert!(ink.points().is_empty());
        for size in [(1600, 900), (900, 1600), (3440, 1440)] {
            ink.begin(size);
            let mut m = mark(State::Wait, Some(false)).unwrap();
            m.screen = Some(vec2(0.4, 0.4));
            let t = Traffic {
                marks: [Some(m), None, None, None],
                links: 3,
                overdrive: true,
                pulse: 1.,
                band: 0.,
                vocal_only: false,
                outside: 0.5,
                peril: true,
                notice: Some((1., Some(Drift::Tight), true)),
            };
            draw(&mut ink, super::super::Look::Y1980.palette(), &t);
            assert!(!ink.points().is_empty());
            assert!(
                ink.points()
                    .iter()
                    .all(|p| p.pos.iter().all(|x| x.is_finite()))
            );
            assert!(ink.points().len() / 3 < 20_000);
        }
    }
}
