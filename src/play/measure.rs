//! 試走の素材だけを集める。分析は tools/measure-m1.mjs で行う。
use rally::{EventKind, Race};
use serde_json::{Value, json};

pub struct Measure {
    settings: Value,
    laps: Vec<Value>,
    first_step: u32,
}

impl Measure {
    pub fn new(start: &crate::start::Start) -> Self {
        let mut settings = json!({"build":env!("CARGO_PKG_VERSION"),"era":start.era.id(),
            "car":2,"assist":format!("{:?}",start.assist),"changes":start.table.changes(),
            "first88":start.first88,"gentle":start.gentle,
            "audioSyncMs":start.audio_sync_ms,
            "adjusted":start.adjusted,"pilot":false,"scene":start.scene_name()});
        #[cfg(any(not(target_arch = "wasm32"), feature = "dev"))]
        {
            settings["seed"] = json!(start.seed);
            settings["pilot"] = json!(start.pilot.is_some());
            settings["pilot_kind"] = json!(start.pilot.map(|p| format!("{p:?}")));
        }
        Self {
            settings,
            laps: Vec::new(),
            first_step: 0,
        }
    }

    pub fn step(&mut self, race: &Race) {
        for e in race.events() {
            if let EventKind::LapStarted { lap, era } = e.kind {
                self.first_step = e.step - 1;
                let trial = race.trial();
                let sections: Vec<_> = race
                    .track()
                    .sections()
                    .iter()
                    .map(|s| {
                        json!({
                            "id":s.id,"start":s.start,"length":s.length,"corner":s.curvature != 0.
                        })
                    })
                    .collect();
                let ghosts: Vec<_> = (0..race.fleet().map_or(0, |_| 4))
                    .map(|i| {
                        let length = race.track().length();
                        let mut line: Vec<_> = (0..=(length / 2.).floor() as usize)
                            .map(|k| {
                                let s = k as f64 * 2.;
                                json!([s, race.line_n(i, s)])
                            })
                            .collect();
                        line.push(json!([length, race.line_n(i, length)]));
                        json!({"era":race.ghost_era(i).id(),"source":race.ghost_source(i),
                        "miss":race.fleet().unwrap().cars[i].miss_at,"line":line})
                    })
                    .collect();
                let objects:Vec<_> = race.objects().iter().map(|o|json!({"s":o.s,"n":o.n,
                    "half_length":o.half_length,"half_width":o.half_width,"kind":format!("{:?}",o.kind)})).collect();
                self.laps.push(json!({"lap":lap,"era":era.id(),"sections":sections,"ghosts":ghosts,
                    "objects":objects,"events":[],"points":[],"gate":null,
                    "hz":race.tuning().hz,"band_width":race.tuning().band_width,"car_width":race.tuning().car_width,
                    "trial":{"no_nitro":trial.no_nitro,"no_slipstream":trial.no_slipstream,
                        "no_drift":trial.no_drift,"fixed_ghosts":trial.fixed_ghosts,"ghosts_shown_only":trial.ghosts_shown_only}}));
            }
            let Some(lap) = self.laps.last_mut() else {
                continue;
            };
            let tick = e.step.saturating_sub(self.first_step);
            let mut event = match e.kind {
                EventKind::Gate(g) => {
                    lap["gate"] = json!({"time":g.millis(),"speed":g.speed,"success":g.success,"total":g.total_millis});
                    lap["elapsed_ticks"] = json!(tick);
                    json!({"type":"gate"})
                }
                EventKind::Mishap(m) => json!({"type":"mishap","cause":format!("{:?}",m.cause)}),
                EventKind::Targeted(id) => json!({"type":"target","id":id}),
                EventKind::WreckHit(id) => json!({"type":"wreck","id":id}),
                EventKind::Traffic(o) => json!({"type":"traffic","links":o.links,"linked":o.linked,
                    "smashes":o.smashes,"pushes":o.pushes,"broke":o.broke.map(|v|format!("{v:?}")),
                    "overdrive":o.overdrive,"arrived":o.arrived,"passed":o.passed,
                    "returned":o.returned,"vanished":o.vanished,"expired":o.expired}),
                EventKind::Notice { start, note } => {
                    json!({"type":"notice","start":start,"ahead_s":note.s,
                    "side":note.side,"train":note.train,"subject":format!("{:?}",note.subject)})
                }
                other => json!({"type":"other","kind":format!("{other:?}")}),
            };
            event["tick"] = json!(tick);
            event["number"] = json!(e.number);
            event["s"] = json!(race.car().progress);
            lap["events"].as_array_mut().unwrap().push(event);
        }
    }

    pub fn finish(mut self, race: &Race, reference: bool) -> String {
        // 周の途中でやめると完走した点列がない。最後の出来事より後も列は続き得る。
        if let Some(lap) = self.laps.last_mut()
            && lap["gate"].is_null()
        {
            lap["elapsed_ticks"] = json!(race.laps().ticks());
        }
        for (i, run) in race.completed_runs().iter().enumerate() {
            if let Some(lap) = self
                .laps
                .iter_mut()
                .find(|v| v["lap"].as_u64() == Some(i as u64 + 1))
            {
                let points:Vec<_>=run.points.iter().map(|p|json!({"dist":p.dist,"tick":p.tick,"side":p.side,
                    "yaw":p.yaw,"flags":p.flags,"n":f64::from(p.side)/8192.*race.track().road(run.era,f64::from(p.dist)/1000.).half_width})).collect();
                lap["points"] = json!(points);
                lap["clean"] = json!(run.clean());
            }
        }
        json!({"v":1,"settings":self.settings,"reference":reference,"dropped_events":race.dropped_events(),
            "finished":race.phase()==rally::Phase::Finished,"laps":self.laps}).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rally::pilot::{Pilot, Skill};

    #[test]
    fn completed_run_exports_the_exact_integer_points_and_gate() {
        let mut start = crate::start::Start::load().unwrap();
        start.table.set("周回", 1.).unwrap();
        let mut race = start.race().unwrap();
        race.enable_recording();
        let mut measure = Measure::new(&start);
        let mut pilot = Pilot::new(Skill::Ideal, 88);
        race.release();
        for _ in 0..12000 {
            let input = pilot.controls(&race);
            race.step(input);
            measure.step(&race);
            if race.phase() == rally::Phase::Finished {
                break;
            }
        }
        assert_eq!(race.phase(), rally::Phase::Finished);
        let report: Value = serde_json::from_str(&measure.finish(&race, false)).unwrap();
        assert_eq!(report["v"], 1);
        assert_eq!(
            report["laps"][0]["gate"]["time"],
            race.completed_runs()[0].time
        );
        assert_eq!(
            report["laps"][0]["points"].as_array().unwrap().len(),
            race.completed_runs()[0].points.len()
        );
        for (out, p) in report["laps"][0]["points"]
            .as_array()
            .unwrap()
            .iter()
            .zip(&race.completed_runs()[0].points)
        {
            assert_eq!(out["dist"], p.dist);
            assert_eq!(out["tick"], p.tick);
        }
        assert_eq!(report["dropped_events"], 0);
        assert!(report["finished"].as_bool().unwrap());
        let lap = &report["laps"][0];
        let events = lap["events"].as_array().unwrap();
        let notice = events.iter().find(|e| e["type"] == "notice").unwrap();
        assert!(notice["ahead_s"].as_f64().unwrap() > notice["s"].as_f64().unwrap());
        assert_eq!(
            lap["elapsed_ticks"],
            events.iter().find(|e| e["type"] == "gate").unwrap()["tick"]
        );
    }

    #[test]
    fn partial_lap_is_explicit_and_cost_settings_are_captured() {
        let mut start = crate::start::Start::load().unwrap();
        start.set("scene", "cost").unwrap();
        let mut race = start.race().unwrap();
        let mut measure = Measure::new(&start);
        race.release();
        race.step(rally::Controls::default());
        measure.step(&race);
        let report: Value = serde_json::from_str(&measure.finish(&race, true)).unwrap();
        assert_eq!(report["settings"]["scene"], "cost");
        assert_eq!(report["settings"]["assist"], "Off");
        assert_eq!(report["settings"]["era"], "y1980");
        assert_eq!(report["laps"][0]["gate"], Value::Null);
        assert_eq!(report["laps"][0]["elapsed_ticks"], 1);
        assert_eq!(report["laps"][0]["points"], json!([]));
        assert_eq!(report["reference"], true);
    }
}
