//! 大量の試走。時代 × 補助の段階 × 腕前ごとに、1周を決めた回数だけ走らせて、表にする。
//!
//! `cargo run --release -p rally --example laps -- <回数>`
//!
//! 見張りのための物で、面白さや、初めての人が届くかどうかの証明にはならない。
//! 初回の88アシストは切り、ニトロとドリフトは使わない。

use rally::assist::Assist;
use rally::mishap::Cause;
use rally::pilot::{Pilot, Skill};
use rally::track::Era;
use rally::tuning::{MPH, Table, Tuning};
use rally::{EventKind, Phase, Race};

/// これだけ走っても終わらない周は、打ち切る(回)。
const LIMIT: u32 = 60 * 60 * 5;

const SKILLS: [(&str, Skill); 4] = [
    ("理想", Skill::Ideal),
    ("人 1.0", Skill::Human(1.0)),
    ("人 0.5", Skill::Human(0.5)),
    ("人 0.0", Skill::Human(0.0)),
];

#[derive(Default)]
struct Tally {
    seconds: Vec<f64>,
    speed: f64,
    reached: u32,
    crashes: u32,
    falls: u32,
    resets: u32,
    scrapes: u32,
    unfinished: u32,
}

impl Tally {
    fn lap(&mut self, tuning: Tuning, era: Era, assist: Assist, skill: Skill, seed: u64) {
        let mut race = Race::new(tuning, era).expect("既定のコース");
        race.set_assist(assist, false);
        race.release();
        let mut pilot = Pilot::new(skill, seed);
        for _ in 0..LIMIT {
            for event in race.step(pilot.controls(&race)) {
                match event.kind {
                    EventKind::ScrapeStarted => self.scrapes += 1,
                    EventKind::Mishap(mishap) => match mishap.cause {
                        Cause::Crash => self.crashes += 1,
                        Cause::Fall => self.falls += 1,
                        Cause::Reset => self.resets += 1,
                    },
                    EventKind::Gate(passage) => {
                        self.seconds.push(passage.seconds);
                        self.speed += passage.speed / MPH;
                        self.reached += u32::from(passage.success);
                    }
                    _ => {}
                }
            }
            if race.phase() == Phase::Finished {
                return;
            }
        }
        self.unfinished += 1;
    }

    fn row(&self, count: u32) -> String {
        let laps = self.seconds.len() as f64;
        let mean = self.seconds.iter().sum::<f64>() / laps;
        let least = self.seconds.iter().copied().fold(f64::INFINITY, f64::min);
        let most = self.seconds.iter().copied().fold(0.0, f64::max);
        let per_lap = |events: u32| f64::from(events) / f64::from(count);
        format!(
            "{mean:.2} | {least:.2} | {most:.2} | {:.1} | {:.0}% | {:.2} | {:.2} | {:.2} | {:.2} | {}",
            self.speed / laps,
            100.0 * per_lap(self.reached),
            per_lap(self.crashes),
            per_lap(self.falls),
            per_lap(self.resets),
            per_lap(self.scrapes),
            self.unfinished,
        )
    }
}

fn main() -> Result<(), String> {
    let wanted = std::env::args().nth(1);
    let count: u32 = match wanted.as_deref().map(str::parse) {
        None => 10,
        Some(Ok(count)) if count > 0 => count,
        Some(_) => return Err("使い方: laps <1 以上の回数>".into()),
    };
    let mut table = Table::load()?;
    table.set("周回", 1.0)?;
    let tuning = table.tuning()?;

    println!("{count} 周ずつ。種は 0 から。クラッシュ、落下、復帰、こすりは、1周あたりの回数。");
    println!("「ふつう」は、過去車が無い間、「なし」と同じ走りになる。\n");
    println!(
        "| 時代 | 補助 | 腕前 | 平均(秒) | 最短 | 最長 | ゲート(mph) | 88 | クラッシュ | 落下 | 復帰 | こすり | 終わらず |"
    );
    println!("|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|");
    for (era, era_name) in [(Era::Y1980, "1970〜80年代"), (Era::Ancient, "古代")] {
        for (assist, assist_name) in [
            (Assist::Easy, "やさしい"),
            (Assist::Normal, "ふつう"),
            (Assist::Off, "なし"),
        ] {
            for (skill_name, skill) in SKILLS {
                let mut tally = Tally::default();
                for seed in 0..count {
                    tally.lap(tuning, era, assist, skill, seed.into());
                }
                println!(
                    "| {era_name} | {assist_name} | {skill_name} | {} |",
                    tally.row(count)
                );
            }
        }
    }
    Ok(())
}
