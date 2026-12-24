//! 同梱する走りを、同じ操作から録り直す。
use super::{Pilot, Skill};
use crate::{Phase, Race, assist::Assist, track::Era, tuning::Tuning, wire::Run};

pub fn record(era: Era) -> Result<Vec<Run>, String> {
    let mut runs = Vec::with_capacity(5);
    let turn = if era == Era::Ancient { 1. } else { -1. };
    for (i, offset) in [0.4 * turn, 0., -0.45 * turn, 0.2 * turn, 0.]
        .into_iter()
        .enumerate()
    {
        let mut race = Race::new(Tuning::load()?, era)?;
        race.set_assist(Assist::Off, false);
        race.enable_recording();
        race.release();
        let after_drop = race
            .track()
            .sections()
            .iter()
            .find(|s| s.id == "H")
            .ok_or("落下の先の区間がありません")?
            .start;
        let mut pilot = Pilot::new(Skill::Ideal, 88).with_lane(offset);
        let mut reset = false;
        for _ in 0..18_000 {
            let mut controls = pilot.controls(&race);
            if i == 4 && !reset && race.car().progress >= after_drop {
                controls.reset = true;
                reset = true;
            }
            race.step(controls);
            if matches!(race.phase(), Phase::Tunnel | Phase::Finished) {
                break;
            }
        }
        let run = race.completed_runs().first().cloned().ok_or_else(|| {
            format!(
                "同梱の走りがゲートに届きません {era:?}/{i}: {:?} {:?}",
                race.phase(),
                race.car()
            )
        })?;
        if run.clean() != (i != 4) {
            return Err(format!("{era:?} の走り{i}で予定外の事故がありました"));
        }
        if i == 4 && !reset {
            return Err("ミスありの走りで復帰していません".into());
        }
        runs.push(run);
    }
    Ok(runs)
}
