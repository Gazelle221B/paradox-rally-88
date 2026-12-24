use rally::{
    pilot::guests,
    track::{Era, Track},
    tuning::Tuning,
    wire,
};

#[test]
fn recorded_guests_reproduce_without_repairing_their_points() {
    let track = Track::new(&Tuning::load().unwrap()).unwrap();
    for (era, bytes) in [
        (
            Era::Y1980,
            include_bytes!("../../../data/guests/y1980.pr88run").as_slice(),
        ),
        (
            Era::Ancient,
            include_bytes!("../../../data/guests/ancient.pr88run").as_slice(),
        ),
        (
            Era::Modern,
            include_bytes!("../../../data/guests/modern.pr88run").as_slice(),
        ),
        (
            Era::NearFuture,
            include_bytes!("../../../data/guests/nearfut.pr88run").as_slice(),
        ),
        (
            Era::FarFuture,
            include_bytes!("../../../data/guests/farfut.pr88run").as_slice(),
        ),
    ] {
        let generated = guests::record(era).unwrap();
        assert_eq!(generated.len(), 5);
        assert_eq!(generated.iter().filter(|r| r.clean()).count(), 4);
        assert_eq!(track.section(generated[4].miss_at().unwrap()).id, "H");
        assert!(generated.iter().all(|r| r.storable()));
        assert_eq!(wire::encode(&track, &generated).unwrap(), bytes);
        assert_eq!(wire::decode(&track, bytes).unwrap(), generated);
        for pair in generated[..4].windows(2) {
            assert_ne!(pair[0].points, pair[1].points);
        }
    }
}
