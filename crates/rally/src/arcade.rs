//! 1レースの先客、記録と過去車。壁や過去車を要しない検算は従来の Race::new で走れる。
use crate::{
    Controls, EventKind, Phase, Race,
    assist::Assist,
    car::{Boost, Car},
    ghosts::{Fleet, Frame},
    hazards::{Field, Object},
    lap::Passage,
    mishap::{Cause, Mishap},
    nitro,
    notes::{self, Notes, Notice},
    record::{Line, Recorder},
    track::{Era, Track},
    tuning::Tuning,
    wire::Run,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trial {
    pub no_nitro: bool,
    pub no_slipstream: bool,
    pub no_drift: bool,
    pub fixed_ghosts: bool,
    pub ghosts_shown_only: bool,
}

impl Trial {
    /// ラインの代償を測る。同じ時代、同じ4台、同じ障害物で比べる。
    pub fn cost() -> Self {
        Self {
            no_nitro: true,
            no_slipstream: true,
            no_drift: true,
            fixed_ghosts: true,
            ghosts_shown_only: false,
        }
    }
}

#[derive(Clone, Debug)]
struct Echo {
    line: Line,
    era: Era,
    source: Option<u16>,
    miss: Option<f64>,
}

#[derive(Clone, Debug)]
struct Group {
    fleet: Fleet,
    echoes: [Echo; 4],
}

impl Group {
    fn new(t: &Tuning, era: Era, guests: &[Run], runs: &[Run], trial: Trial) -> Option<Self> {
        if guests.is_empty() {
            return None;
        }
        let prior = if trial.fixed_ghosts { &[] } else { runs };
        let mut local = prior.iter().enumerate().rev();
        let mut clean = guests.iter().filter(|r| r.era == era && r.clean());
        let mut imperfect = guests.iter().find(|r| r.era == era && !r.clean());
        let echoes = std::array::from_fn(|id| {
            let (run, source) = if let Some((lap, run)) = local.next() {
                (run, Some((lap + 1) as u16))
            } else {
                // 初回は輪とノイズの印を続けて見せる。代償測定は全車クリーン。
                let optional = (id == 1 && prior.is_empty() && !trial.fixed_ghosts)
                    .then(|| imperfect.take())
                    .flatten();
                (
                    optional
                        .or_else(|| clean.next())
                        .expect("各時代の先客を起動時に検査した"),
                    None,
                )
            };
            Echo {
                line: Line::from_run(run),
                era: run.era,
                source,
                miss: run.miss_at(),
            }
        });
        let fleet = Fleet::new(t, std::array::from_fn(|id| echoes[id].miss));
        Some(Self { fleet, echoes })
    }

    fn n(&self, t: &Tuning, track: &Track, era: Era, id: usize, s: f64) -> f64 {
        self.echoes[id].line.at(t, track, era, s)
    }
}

#[derive(Clone, Debug)]
pub(super) struct Arcade {
    era: Era,
    trial: Trial,
    guests: Vec<Run>,
    runs: Vec<Run>,
    recorder: Option<Recorder>,
    group: Option<Group>,
    pub(super) field: Field,
    notes: Notes,
    danger: bool,
    reserved: bool,
}

impl Arcade {
    fn new(t: &Tuning, track: &Track, era: Era, guests: Vec<Run>, trial: Trial) -> Self {
        let field = Field::new(t, track, era);
        let notes = Notes::new(track, era, &field);
        let group = Group::new(t, era, &guests, &[], trial);
        Self {
            era,
            trial,
            guests,
            runs: Vec::with_capacity(t.laps as usize),
            recorder: None,
            group,
            field,
            notes,
            danger: false,
            reserved: false,
        }
    }
    pub(super) fn start(&mut self, track: &Track, car: &Car, assist: Assist) {
        self.recorder = Some(Recorder::new(track, self.era, assist, car));
    }
    pub(super) fn mishap(&mut self, track: &Track, m: &Mishap) {
        if let Some(rec) = &mut self.recorder {
            rec.mishap(track, m);
        }
        if m.cause == Cause::Crash && !self.trial.fixed_ghosts {
            self.field.crash(m.lap, m.before.s, m.before.n);
        }
        self.reserved = false;
        self.danger = false;
    }
    pub(super) fn finish(
        &mut self,
        track: &Track,
        car: &Car,
        tick: u32,
        drift: bool,
        nitro: bool,
        gate: &Passage,
    ) {
        if let Some(rec) = self.recorder.take() {
            let end = rec.endpoint(track, car, tick, drift, nitro);
            self.runs.push(rec.finish(end, gate, false));
        }
        self.reserved = false;
        self.danger = false;
    }
}

impl Race {
    /// 同梱用の記録を録る。まだ先客が無い状態で、固定障害物と同じコースを走る。
    pub fn enable_recording(&mut self) {
        if self.phase == Phase::Countdown {
            self.arcade = Some(Box::new(Arcade::new(
                &self.tuning,
                &self.track,
                self.first,
                Vec::new(),
                Trial::default(),
            )));
        }
    }

    /// 同梱の記録を渡し、過去車が毎周4台出るレースにする。
    pub fn enable_arcade(&mut self, guests: Vec<Run>, trial: Trial) -> Result<(), String> {
        if self.phase != Phase::Countdown {
            return Err("走り始めた後は先客を入れ替えられません".into());
        }
        for era in [
            self.first,
            if trial.fixed_ghosts {
                self.first
            } else {
                self.second()
            },
        ] {
            if guests.iter().filter(|r| r.era == era && r.clean()).count() < 4 {
                return Err(format!("{} の先客が4台そろっていません", era.id()));
            }
        }
        self.arcade = Some(Box::new(Arcade::new(
            &self.tuning,
            &self.track,
            self.first,
            guests,
            trial,
        )));
        Ok(())
    }

    pub(super) fn prepare_traffic(&mut self) {
        let era = self.era();
        let lap = self.laps.number();
        let Some(a) = &mut self.arcade else { return };
        a.era = era;
        if a.trial.fixed_ghosts {
            a.trial.ghosts_shown_only = lap.is_multiple_of(2);
        }
        a.field.next_lap(&self.tuning, &self.track, era, lap);
        a.notes = Notes::new(&self.track, era, &a.field);
        a.group = Group::new(&self.tuning, era, &a.guests, &a.runs, a.trial);
    }

    pub fn completed_runs(&self) -> &[Run] {
        self.arcade.as_ref().map_or(&[], |a| &a.runs)
    }
    pub fn objects(&self) -> &[Object] {
        self.arcade.as_ref().map_or(&[], |a| a.field.objects())
    }
    pub fn trial(&self) -> Trial {
        self.arcade
            .as_ref()
            .map_or_else(Trial::default, |a| a.trial)
    }
    pub fn peril(&self) -> bool {
        self.arcade.as_ref().is_some_and(|a| a.danger)
    }
    pub fn notices(&self) -> impl Iterator<Item = &Notice> {
        self.arcade.iter().flat_map(|a| a.notes.active())
    }
    fn group(&self) -> Option<&Group> {
        self.arcade.as_ref()?.group.as_ref()
    }
    pub fn fleet(&self) -> Option<&Fleet> {
        Some(&self.group()?.fleet)
    }
    pub fn ghost_era(&self, id: usize) -> Era {
        self.group()
            .and_then(|g| g.echoes.get(id))
            .map_or_else(|| self.era(), |e| e.era)
    }
    pub fn ghost_source(&self, id: usize) -> Option<u16> {
        self.group()?.echoes.get(id)?.source
    }
    pub fn line_n(&self, id: usize, s: f64) -> f64 {
        self.group()
            .and_then(|g| g.echoes.get(id))
            .map_or(0., |e| e.line.at(&self.tuning, &self.track, self.era(), s))
    }
    pub fn band_n(&self, s: f64) -> Option<f64> {
        Some(self.line_n(self.fleet()?.train.lead()?, s))
    }
    pub fn ghost_n(&self, id: usize, s: f64) -> f64 {
        if let Some(f) = self.fleet()
            && f.train.links.contains(&id)
        {
            return self.band_n(s).unwrap_or_default();
        }
        self.line_n(id, s)
    }

    pub fn nitro_hint(&self) -> Option<(usize, bool)> {
        if self.phase != Phase::Running
            || self.arcade.as_ref().is_some_and(|a| a.reserved)
            || self.trial().no_nitro
            || self.trial().ghosts_shown_only
            || self.car.gauge < 1. - 1e-9
            || self.car.nitro_left > self.tuning.reserve_ticks
        {
            return None;
        }
        Some((
            self.fleet()?.candidate(&self.tuning, self.car.progress)?,
            self.car.nitro_left > 0,
        ))
    }

    pub(super) fn press_nitro(&mut self, pressed: bool) {
        if self.trial().no_nitro {
            return;
        }
        let mut fire = pressed;
        if let Some(a) = &mut self.arcade {
            if self.car.nitro_left == 0 {
                fire |= std::mem::take(&mut a.reserved);
            } else if pressed
                && self.car.nitro_left <= self.tuning.reserve_ticks
                && self.car.gauge >= 1. - 1e-9
            {
                a.reserved = true;
            }
        }
        if fire && nitro::press(&mut self.car, &self.tuning) {
            self.emit(EventKind::NitroFired);
            if let Some(a) = &mut self.arcade
                && !a.trial.ghosts_shown_only
                && let Some(g) = &mut a.group
                && let Some(id) = g.fleet.target(&self.tuning, self.car.progress)
            {
                self.emit(EventKind::Targeted(id));
            }
        }
    }

    pub(super) fn draft(&self) -> Boost {
        let t = &self.tuning;
        if self.trial().no_slipstream {
            return Boost::NONE;
        }
        let scale = 1.
            + match self.fleet().map(|f| f.train.links.len()) {
                Some(1) => t.slip_1,
                Some(2) => t.slip_2,
                Some(3) => t.slip_3,
                Some(4) => t.slip_4,
                _ => 0.,
            };
        Boost {
            speed: scale,
            acceleration: scale,
        }
    }

    pub(super) fn magnet(&self) -> f64 {
        if self.assist() == Assist::Off || self.trial().ghosts_shown_only {
            return 0.;
        }
        let Some(f) = self.fleet() else {
            return 0.;
        };
        let Some(id) = f.train.lead().or_else(|| f.train.waiting.first().copied()) else {
            return 0.;
        };
        let gap = self.line_n(id, self.car.s) - self.car.n;
        if gap.abs() > self.tuning.magnet_width {
            return 0.;
        }
        let pull = self.tuning.magnet_speed / self.tuning.hz;
        gap.clamp(-pull, pull)
    }

    pub(super) fn forecast(&mut self, held: Controls) {
        let boost = self.first_boost().and(self.draft());
        if let Some(a) = self.arcade.as_mut() {
            a.danger = notes::peril(
                &self.tuning,
                &self.track,
                a.era,
                &self.car,
                &a.field,
                held,
                boost,
            );
        }
    }

    pub(super) fn traffic_step(
        &mut self,
        previous: f64,
        drift: bool,
        nitro: bool,
        accident: bool,
        wreck: bool,
    ) {
        let (track, t, car) = (&self.track, &self.tuning, &mut self.car);
        let Some(a) = &mut self.arcade else {
            return;
        };
        let era = a.era;
        let tick = self.laps.ticks();
        let mut changes = None;
        if let Some(g) = &mut a.group {
            let train = &g.fleet.train;
            let blocked = car.blackout > 0 || a.trial.ghosts_shown_only;
            let width = if self.help.level == Assist::Off {
                t.link_width
            } else {
                t.magnet_width
            };
            let offset = |id| (car.n - g.n(t, track, era, id, car.s)).abs();
            let fit = std::array::from_fn(|id| !blocked && offset(id) <= width);
            let in_band = train.lead().is_none_or(|id| offset(id) <= t.band_width);
            let input = Frame {
                progress: car.progress,
                d: car.progress - previous,
                car_dist: car.dist,
                fit,
                in_band,
                nitro,
                accident,
                wreck,
                length: track.length(),
                ..Frame::default()
            };
            let echoes = &g.echoes;
            let out = g.fleet.step_on_road(t, input, &mut car.gauge, |fleet| {
                if blocked {
                    return [f64::INFINITY; 4];
                }
                let at = |i: usize, s: f64| echoes[i].line.at(t, track, era, s);
                let other = fleet.train.links.last().map_or(car.n, |&last| {
                    at(fleet.train.lead().unwrap(), fleet.cars[last].pos)
                });
                std::array::from_fn(|i| (at(i, fleet.cars[i].pos) - other).abs())
            });
            if out.pushed.is_some() {
                car.v = (car.v - t.push_loss * f64::from(out.pushes.count_ones())).max(0.);
                if car.progress > previous {
                    car.progress_v = car.v;
                }
            }
            if out != Default::default() {
                changes = Some(out);
            }
        }
        if let Some(rec) = &mut a.recorder {
            rec.sample(track, car, tick, drift, nitro);
        }
        let mut notes = [None; crate::MAX_EVENTS];
        let mut next = notes.iter_mut();
        let group = a.group.as_ref();
        a.notes.step(
            t,
            car,
            group.is_some_and(|g| g.fleet.train.overdrive),
            |s| {
                let g = group?;
                Some(g.n(t, track, era, g.fleet.train.lead()?, s))
            },
            |start, note| {
                if let Some(slot) = next.next() {
                    *slot = Some(EventKind::Notice { start, note });
                }
            },
        );
        if let Some(out) = changes {
            self.emit(EventKind::Traffic(out));
        }
        for ev in notes.into_iter().flatten() {
            self.emit(ev);
        }
    }
}

#[cfg(test)]
mod tests;
