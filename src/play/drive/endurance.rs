//! 固定60 Hzで、外枠から記録終了までを通す。手触りの評価には使わない。
use super::*;
use rally::track::Era;

fn run(cost: bool) {
    let mut start = Start::load().unwrap();
    start.set("pilot", "ideal").unwrap();
    start.set("measure", "m1").unwrap();
    start.mute = true;
    if cost {
        start.set("scene", "cost").unwrap();
        start.set("laps", "20").unwrap();
    }
    let laps = if cost { 20 } else { 5 };
    let mut drive = Drive::new(start).unwrap();
    // 以前の本物の記録を読んだ状態でも、自動運転は更新を作らない。
    let mut old_run = rally::wire::decode(
        drive.race.track(),
        include_bytes!("../../../data/guests/y1980.pr88run"),
    )
    .unwrap()
    .remove(0);
    old_run.time = 50000;
    let old_bytes = rally::wire::encode(drive.race.track(), &[old_run]).unwrap();
    drive
        .book
        .restore(drive.race.track(), "run/y1980/ghost", &old_bytes)
        .unwrap();
    drive
        .book
        .restore(
            drive.race.track(),
            "profile",
            br#"{"v":1,"completed":true,"best":{"y1980":50000},"totals":{}}"#,
        )
        .unwrap();
    let old_best = drive.book.best(Era::Y1980);
    assert_eq!(old_best, Some(50000));
    assert!(!drive.book.pending());
    drive.begin();
    for _ in 0..(laps * 12000) {
        drive.advance(1. / 60.);
        if drive.race.phase() == Phase::Finished {
            break;
        }
    }
    assert_eq!(
        drive.race.phase(),
        Phase::Finished,
        "{}周目 {:?} {}m",
        drive.race.laps().number(),
        drive.race.phase(),
        drive.race.car().dist
    );
    assert_eq!(drive.race.completed_runs().len(), laps);
    assert!(drive.measure.is_none(), "終了時に計測を確定する");
    assert!(!drive.first_finish);
    assert!(!drive.best);
    assert_eq!(drive.book.best(Era::Y1980), old_best);
    assert_eq!(drive.book.best(Era::Ancient), None);
    assert!(!drive.book.pending());
    assert!(drive.book.saves().is_empty());
    let report = drive.report.as_ref().expect("完走した計測JSON");
    let data: Value = serde_json::from_str(report).unwrap();
    assert_eq!(data["v"], 1);
    assert_eq!(data["finished"], true);
    assert_eq!(data["dropped_events"], 0);
    assert_eq!(data["settings"]["pilot"], true);
    assert_eq!(
        data["settings"]["scene"],
        if cost { "cost" } else { "arcade" }
    );
    if cost {
        assert_eq!(data["settings"]["assist"], "Off");
    }
    let tour = rally::setlist::setlist(drive.start.seed, &crate::start::ERAS).unwrap();
    let measured = data["laps"].as_array().unwrap();
    assert_eq!(measured.len(), laps);
    for (i, (lap, recorded)) in measured.iter().zip(drive.race.completed_runs()).enumerate() {
        assert_eq!(lap["lap"], i + 1);
        let era = if cost { Era::Y1980 } else { tour[i] };
        assert_eq!(recorded.era, era);
        assert_eq!(lap["era"], era.id());
        assert_eq!(lap["gate"]["time"], recorded.time);
        let points = lap["points"].as_array().unwrap();
        assert_eq!(points.len(), recorded.points.len());
        assert!(points.len() > 2);
        assert_eq!(points[0]["tick"], 0);
        for (out, original) in points.iter().zip(&recorded.points) {
            assert_eq!(out["dist"], original.dist);
            assert_eq!(out["tick"], original.tick);
            assert_eq!(out["side"], original.side);
            assert_eq!(out["yaw"], original.yaw);
            assert_eq!(out["flags"], original.flags);
        }
        assert_eq!(points.last().unwrap()["dist"], recorded.length);
        assert_eq!(lap["ghosts"].as_array().unwrap().len(), 4);
        assert_eq!(lap["trial"]["ghosts_shown_only"], cost && i % 2 == 1);
        assert_eq!(lap["trial"]["fixed_ghosts"], cost);
        assert!(!lap["events"].as_array().unwrap().is_empty());
    }
    assert_eq!(
        measured.last().unwrap()["gate"]["total"],
        drive.race.laps().total_millis()
    );
    if let Some(dir) = std::env::var_os("PR88_TEST_REPORT_DIR") {
        let path = std::path::PathBuf::from(dir);
        assert!(path.is_absolute(), "試験結果の出力には絶対パスを指定する");
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(
            path.join(if cost { "cost20.json" } else { "arcade5.json" }),
            report,
        )
        .unwrap();
    }
    let report = drive.report.clone();
    for _ in 0..180 {
        drive.advance(1. / 60.);
    }
    assert_eq!(drive.report, report, "結果画面では計測を書き換えない");
    assert!(!drive.book.pending());
}

#[test]
fn measured_arcade_finishes_five_laps_without_saving_the_pilot() {
    run(false);
}

#[test]
fn measured_cost_finishes_twenty_laps_and_keeps_every_lap() {
    run(true);
}
