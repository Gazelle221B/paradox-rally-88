//! G-5。実際の車と街で本描画と全段の予算を両方調べる。絵の合否は人が決める。
use super::*;
use pr88::start::Start;
use std::path::PathBuf;

#[test]
#[ignore = "BC対応GPUと手元の車と街が必要。PR88_ART_DIR に4本の pak のある場所を指定"]
fn drawing_budget_and_live_with_local_assets() {
    let folder = PathBuf::from(std::env::var_os("PR88_ART_DIR").unwrap());
    let [car, era] = crate::native::night::pair(&folder, "").unwrap().unwrap();
    let [car_hi, era_hi] = crate::native::night::pair(&folder, "-hi").unwrap().unwrap();
    let ctx = block(Context::request(&gpu::instance(), None)).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let output = |size| {
        gpu::target(
            &ctx.device,
            "G-5",
            size,
            format,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        )
        .create_view(&Default::default())
    };
    for (mode, light, mirror) in [
        ("standard", false, true),
        ("light", true, false),
        ("no-mirror", false, false),
    ] {
        let size = if light { (1280, 720) } else { (1920, 1080) };
        let mut start = Start::load().unwrap();
        start.mute = true;
        if light {
            start.set("quality", "light").unwrap();
        }
        if !mirror {
            start.set("mirror", "0").unwrap();
        }
        let mut trial = start.clone();
        trial.set("scene", "gate-40").unwrap();
        let mut models = Models::default();
        let mut play = Play::new(&mut models, trial).unwrap();
        let mut renderer = Renderer::new(&ctx, format, size.0, size.1, models);
        renderer.load_night(&ctx, &mut play, &car, &era).unwrap();
        let view = output(size);
        play.begin();
        let base = renderer.render(&ctx, &view, &play.picture(16. / 9.));
        assert!(!base.hi);
        assert!(base.target_bytes <= if light { 22_000_000 } else { 195_000_000 });
        assert_eq!(renderer.wants_hi(), !light);
        if !light {
            renderer.upgrade_night(&ctx, &car_hi, &era_hi).unwrap();
        }
        let (mut frames, mut peak) = (0, [0; 3]);
        let limits = if light {
            [200, 350, 500_000]
        } else {
            [250, 600, 1_500_000]
        };
        for step in 0..550 {
            play.advance(1. / 60.);
            if !play.running() || step % 7 != 0 {
                continue;
            }
            let s = renderer.render(&ctx, &view, &play.picture(16. / 9.));
            if !s.night {
                continue;
            }
            assert_eq!(s.hi, !light);
            assert_eq!(s.car_triangles, if light { 36_269 } else { 107_872 });
            assert_eq!(s.reflection, mirror);
            for (i, n) in [s.main_draws, s.draws, s.triangles].into_iter().enumerate() {
                assert!(
                    n > 0 && n <= limits[i],
                    "{mode}, tick={step}, item={i}, value={n}"
                );
                peak[i] = peak[i].max(n);
            }
            frames += 1;
        }
        assert!(frames >= 30);
        println!(
            "{mode} n={frames} peak={peak:?} target={} B",
            base.target_bytes
        );

        // 時代が変わっても自車・ガラス・詳細画像は残り、夜の店と濡れた路面は消える。
        let mut past = start.clone();
        past.era = rally::track::Era::Ancient;
        let mut ancient = Play::new(&mut Models::default(), past).unwrap();
        ancient.enable_night();
        let old = renderer.render(&ctx, &view, &ancient.picture(16. / 9.));
        assert!(!old.night && !old.reflection);
        assert_eq!(old.car_triangles, if light { 36_269 } else { 107_872 });
        assert_eq!(old.hi, !light);
        assert!(
            old.main_draws <= limits[0] && old.draws <= limits[1] && old.triangles <= limits[2]
        );
        let mut back = Play::new(&mut Models::default(), start.clone()).unwrap();
        back.enable_night();
        let again = renderer.render(&ctx, &view, &back.picture(16. / 9.));
        assert!(again.texture_bytes > 0);
        assert_eq!(again.target_bytes, base.target_bytes);
        assert_eq!(old.target_bytes, again.target_bytes);
        assert_eq!(old.car_triangles, again.car_triangles);

        // カメラが動く LIVE と、同じフレームを再利用する回。鏡なしでも小窓は1倍。
        start.set("first88", "off").unwrap();
        start.set("laps", "2").unwrap();
        start.pilot = Some(rally::pilot::Skill::Ideal);
        start.seed = 88;
        let mut pilot = Play::new(&mut Models::default(), start).unwrap();
        pilot.enable_night();
        pilot.begin();
        let mut tested = false;
        for _ in 0..3800 {
            pilot.advance(1. / 60.);
            let p = pilot.picture(16. / 9.);
            if p.live.is_some() {
                let a = renderer.render(&ctx, &view, &p);
                assert!(a.texture_bytes > 0);
                let b = renderer.render(&ctx, &view, &p);
                assert!(a.draws > b.draws && a.triangles > b.triangles + 30_000);
                assert!(a.draws <= limits[1] && a.triangles <= limits[2]);
                renderer.resize(&ctx.device, 640, 360);
                renderer.render(&ctx, &output((640, 360)), &p);
                tested = true;
                break;
            }
        }
        assert!(tested, "no live camera in {mode}");
        ctx.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
    }
}

/// 相棒を乗せて、5時代を回る5周を通す。小窓が開いている回も数える。
#[test]
#[ignore = "BC対応GPUと手元の8本の pak が必要。PR88_ART_DIR に置き場を指定"]
fn five_eras_with_the_companion_stay_in_budget() {
    let folder = PathBuf::from(std::env::var_os("PR88_ART_DIR").unwrap());
    let night = |suffix| {
        crate::native::night::pair(&folder, suffix)
            .unwrap()
            .unwrap()
    };
    let extra = |suffix| {
        crate::native::night::expedition(&folder, suffix)
            .unwrap()
            .unwrap()
    };
    let ctx = block(Context::request(&gpu::instance(), None)).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    for light in [false, true] {
        let size = if light { (1280, 720) } else { (1920, 1080) };
        let mut start = Start::load().unwrap();
        start.mute = true;
        for (key, value) in [
            ("first88", "off"),
            ("laps", "5"),
            ("quality", if light { "light" } else { "standard" }),
        ] {
            start.set(key, value).unwrap();
        }
        start.pilot = Some(rally::pilot::Skill::Ideal);
        start.seed = 88;
        let mut models = Models::default();
        let mut play = Play::new(&mut models, start).unwrap();
        let mut renderer = Renderer::new(&ctx, format, size.0, size.1, models);
        let [car, city] = night("");
        renderer.load_night(&ctx, &mut play, &car, &city).unwrap();
        let [land, model] = extra("");
        renderer
            .load_expedition(&ctx, &mut play, &land, &model)
            .unwrap();
        if !light {
            let [car, city] = night("-hi");
            renderer.upgrade_night(&ctx, &car, &city).unwrap();
            let [land, model] = extra("-hi");
            renderer.upgrade_expedition(&ctx, &land, &model).unwrap();
        }
        let view = gpu::target(
            &ctx.device,
            "M4 budget",
            size,
            format,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        )
        .create_view(&Default::default());
        let limits = if light {
            [200, 350, 500_000]
        } else {
            [250, 600, 1_500_000]
        };
        // `start::ERAS` の順に5時代、最後がトンネル。
        let (mut peak, mut seen, mut live) = ([[0; 3]; 6], [0; 6], 0);
        play.begin();
        for tick in 0..40_000 {
            play.advance(1. / 60.);
            let picture = play.picture(16. / 9.);
            let inset = picture.live.is_some();
            if tick % 3 != 0 && !inset {
                continue;
            }
            let s = renderer.render(&ctx, &view, &picture);
            ctx.device
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            let world = if s.warp {
                5
            } else {
                let era = play.observe()["era"].clone();
                let eras = pr88::start::ERAS.iter();
                eras.map(|e| e.id()).position(|id| era == id).unwrap()
            };
            assert_eq!(s.ancient, world == 1);
            seen[world] += 1;
            live += u32::from(inset);
            assert!(s.avatar && s.avatar_triangles > 40_000);
            for (top, n) in peak[world]
                .iter_mut()
                .zip([s.main_draws, s.draws, s.triangles])
            {
                *top = n.max(*top);
            }
            if play.observe()["phase"] == "finished" {
                break;
            }
        }
        println!("light={light} seen={seen:?} live={live} peak={peak:?} limits={limits:?}");
        assert!(seen.iter().all(|&n| n > 30) && live > 30);
        for row in peak {
            assert!(row.iter().zip(limits).all(|(n, limit)| *n <= limit));
        }
    }
}
