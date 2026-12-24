//! cargo run --release -p rally --example guests -- data/guests
use rally::{pilot::guests, track::Era, track::Track, tuning::Tuning, wire};
use std::{fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let directory = PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or("出力するフォルダを指定してください")?,
    );
    fs::create_dir_all(&directory)?;
    let track = Track::new(&Tuning::load()?)?;
    for (era, name) in [
        (Era::Y1980, "y1980"),
        (Era::Ancient, "ancient"),
        (Era::Modern, "modern"),
        (Era::NearFuture, "nearfut"),
        (Era::FarFuture, "farfut"),
    ] {
        let runs = guests::record(era)?;
        let bytes = wire::encode(&track, &runs)?;
        fs::write(directory.join(format!("{name}.pr88run")), &bytes)?;
        println!("{name}: {}周、{} bytes", runs.len(), bytes.len());
        for run in runs {
            println!(
                "  {} ms / clean {} / miss {:?}",
                run.time,
                run.clean(),
                run.miss
            );
        }
    }
    Ok(())
}
