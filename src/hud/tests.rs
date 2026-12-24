use super::*;
use naga::valid;

/// 画面に出る場面を、ひととおり。
fn scenes() -> Vec<Hud> {
    let drive = Hud {
        scene: Scene::Drive,
        live: true,
        scatter: 0.51,
        mph: 128,
        target_mph: 88,
        nitro: 2.4,
        tanks: 3,
        burn: 0.5,
        lap: 5,
        laps: 5,
        total_millis: 5_999_999,
        return_hint: true,
        ..Hud::default()
    };
    let gate = |success, next| Scene::Gate {
        gate: Gate {
            success,
            lap: 5,
            lap_millis: 599_999,
            mph: 128,
            penalty_millis: 3000,
            from: Look::Y1980,
            next,
        },
        dark: 1.,
    };
    let list = [
        Scene::Ready,
        Scene::Count {
            number: 3,
            guide: true,
        },
        Scene::Count {
            number: 1,
            guide: false,
        },
        Scene::Drive,
        Scene::Fall {
            why: Fall::Return,
            dark: 0.5,
        },
        Scene::Fall {
            why: Fall::Crash,
            dark: 1.,
        },
        gate(true, Some(Look::Ancient)),
        gate(false, None),
        Scene::Finish { warped: 0b10101 },
    ];
    [
        Look::Y1980,
        Look::Ancient,
        Look::Modern,
        Look::Near,
        Look::Far,
    ]
    .into_iter()
    .flat_map(|look| {
        list.map(|scene| Hud {
            look,
            scene,
            ..drive
        })
    })
    .flat_map(|hud| [false, true].map(|paused| Hud { paused, ..hud }))
    .collect()
}
fn points(hud: &Hud, size: (u32, u32)) -> Vec<Point> {
    let mut ink = Ink::default();
    ink.begin(size);
    compose(&mut ink, hud);
    ink.points().to_vec()
}

#[test]
fn トンネルの帯は拍に従って色だけ変わり中央の表示を動かさない() {
    for size in [(800, 600), (1320, 743), (900, 1600), (3440, 1440)] {
        let mut hud = scenes()
            .into_iter()
            .find(|h| {
                !h.paused
                    && matches!(
                        h.scene,
                        Scene::Gate {
                            gate: Gate { success: true, .. },
                            ..
                        }
                    )
            })
            .unwrap();
        let before = points(&hud, size);
        hud.traffic.band = 0.5;
        let middle = points(&hud, size);
        hud.traffic.band = 0.9;
        let after = points(&hud, size);
        assert_eq!(middle.len(), before.len() + 40 * 2 * 3);
        assert_eq!(middle.len(), after.len());
        assert!(middle.iter().zip(&after).all(|(a, b)| a.pos == b.pos));
        assert!(middle.iter().zip(&after).any(|(a, b)| a.rgba != b.rgba));
        assert!(after.len() / 3 < 20_000);
        hud.paused = true;
        let paused = points(&hud, size);
        hud.traffic.band = 0.;
        assert_eq!(paused.len(), points(&hud, size).len());
    }
}

#[test]
fn g1_画面表示の_wgsl_が検査を通る() {
    let module = naga::front::wgsl::parse_str(SHADER)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(SHADER)));
    valid::Validator::new(valid::ValidationFlags::all(), valid::Capabilities::empty())
        .validate(&module)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(SHADER)));
    let mut names: Vec<_> = module.entry_points.iter().map(|e| &e.name).collect();
    names.sort();
    assert_eq!(names, ["hud_fs", "hud_srgb_fs", "hud_vs"]);
    // 頂点は、位置(f32 が2つ)と色(1バイトが4つ)。
    assert_eq!(size_of::<Point>(), 12);
    assert_eq!(std::mem::offset_of!(Point, rgba), 8);
}

#[test]
fn どの縦横比でも_画面の外へ欠けない() {
    for size in [
        (800, 600),
        (1280, 720),
        (1920, 1200),
        (2560, 1080),
        (3440, 1440),
    ] {
        for hud in scenes() {
            // 光の筋は、わざと画面の外まで伸ばす。
            if matches!(hud.scene, Scene::Gate { gate, .. } if gate.success) {
                continue;
            }
            for p in points(&hud, size) {
                let inside = p.pos.iter().all(|v| v.abs() <= 1.0001);
                assert!(inside, "{size:?} {:?} {:?}", hud.scene, p.pos);
            }
        }
    }
}

#[test]
fn おかしな値でも_数でない位置を出さず_三角形も増えすぎない() {
    for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1., 1e9] {
        for mut hud in scenes() {
            (hud.nitro, hud.burn) = (v, v);
            (hud.mph, hud.target_mph) = (u32::MAX, u32::MAX);
            (hud.lap, hud.laps) = (u16::MAX, u16::MAX);
            (hud.total_millis, hud.lap) = (u32::MAX, 0);
            if let Scene::Fall { dark, .. } | Scene::Gate { dark, .. } = &mut hud.scene {
                *dark = v;
            }
            let list = points(&hud, (1920, 1080));
            assert!(list.iter().all(|p| p.pos.iter().all(|v| v.is_finite())));
            assert!(
                list.len().is_multiple_of(3) && list.len() / 3 < 20_000,
                "{:?} paused={} triangles={}",
                hud.scene,
                hud.paused,
                list.len() / 3
            );
        }
    }
}

#[test]
fn 時計は_分と秒と千分の1秒に分かれる() {
    let text = |millis| {
        let (a, b) = meters::clock_text(millis);
        a + &b
    };
    assert_eq!(text(0), "0:00.000");
    assert_eq!(text(57_384), "0:57.384");
    assert_eq!(text(299_999), "4:59.999");
    assert_eq!(text(600_000), "10:00.000");
}

#[test]
fn 設定と結果の追加表示も縦横比と描画量の上限を守る() {
    for size in [(900, 1600), (1280, 720), (1600, 900), (3440, 1440)] {
        for assist_mode in 0..3 {
            for gentle in [false, true] {
                for scene in [Scene::Ready, Scene::Drive, Scene::Finish { warped: 31 }] {
                    for new_best in [false, true] {
                        let hud = Hud {
                            scene,
                            assist_mode,
                            gentle,
                            audio_sync_ms: if gentle { -100 } else { 200 },
                            can_assist: scene == Scene::Ready,
                            new_best,
                            best_lap: Some(u32::MAX),
                            paused: scene == Scene::Drive,
                            ..Hud::default()
                        };
                        let list = points(&hud, size);
                        assert!(
                            list.iter()
                                .all(|p| p.pos.iter().all(|v| v.is_finite() && v.abs() <= 1.0001)),
                            "{size:?} {scene:?}"
                        );
                        assert!(list.len() / 3 < 20_000);
                    }
                }
            }
        }
    }
}
