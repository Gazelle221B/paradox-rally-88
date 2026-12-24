//! 手元の画質測定。描画ごとに GPU の完了を待つ。表示間隔の試験とは別の結果。
use crate::{Options, capture::block};
use pr88::{
    gpu::{self, Context, Renderer},
    play::Play,
    scene::Models,
};
use serde_json::{Value, json};
use std::{io::Write, path::Path, time::Instant};

/// 表示用サーフェスへ提出した間隔。測っている間は数だけを保存し、JSON は最後に作る。
pub struct Trace {
    samples: Vec<gpu::Stats>,
    presented: u64,
    skipped: u32,
    light: bool,
    unpaced_mailbox: bool,
}
impl Trace {
    pub fn new(options: &Options) -> Self {
        Self {
            samples: Vec::with_capacity(options.frames.unwrap_or(0).min(20_000) as usize),
            presented: 0,
            skipped: 0,
            light: options.start.visual.light,
            unpaced_mailbox: options.mailbox,
        }
    }
    pub fn record(&mut self, screen: &pr88::screen::Screen, play: &Play) {
        if screen.presented() == self.presented {
            self.skipped += 1;
            return;
        }
        self.presented = screen.presented();
        let stats = screen.stats();
        if play.running() && stats.night && (stats.hi || self.light) && stats.interval_ms > 0. {
            self.samples.push(stats);
        }
    }
    pub fn save(
        &self,
        path: &Path,
        screen: &pr88::screen::Screen,
        refresh: Option<u32>,
    ) -> Result<(), String> {
        if self.samples.is_empty() {
            return Err("走行中の最終直線を測れませんでした。--frames を増やしてください".into());
        }
        let rows: Vec<_> = self
            .samples
            .iter()
            .map(|s| {
                let mut v = json!({});
                s.append(&mut v);
                v
            })
            .collect();
        let intervals: Vec<_> = self.samples.iter().map(|s| s.interval_ms).collect();
        let times = distribution(&intervals);
        let report = json!({"kind":"window surface (hidden)","presentMode":format!("{:?}",screen.present_mode()),"adapter":screen.adapter(),
            "resolution":screen.size(),"refreshMillihertz":refresh,"presented":self.presented,"skipped":self.skipped,
            "pacingLimitHz":screen.pacing_limit_hz(),"unpacedMailbox":self.unpaced_mailbox,
            "intervalMs":times,"measuredFrames":rows.len(),
            "fps":{"average":1000./times["mean"].as_f64().unwrap(),"minimum":1000./times["max"].as_f64().unwrap()},
            "summary":summarize(&rows),"frames":rows});
        let file = std::fs::File::create_new(path).map_err(|e| e.to_string())?;
        serde_json::to_writer(&file, &report).map_err(|e| e.to_string())?;
        println!("{}: {}", path.display(), times);
        Ok(())
    }
}

fn distribution(values: &[f64]) -> Value {
    let mut a: Vec<_> = values.iter().copied().filter(|x| x.is_finite()).collect();
    a.sort_by(f64::total_cmp);
    if a.is_empty() {
        return json!({"n":0,"mean":null,"p50":null,"p95":null,"max":null});
    }
    let q = |fraction: f64| {
        let at = (a.len() - 1) as f64 * fraction;
        let lo = at.floor() as usize;
        a[lo] + (a[at.ceil() as usize] - a[lo]) * (at - lo as f64)
    };
    json!({"n":a.len(),"mean":a.iter().sum::<f64>()/a.len() as f64,
        "p50":q(0.5),"p95":q(0.95),"max":a.last()})
}

fn summarize(rows: &[Value]) -> Value {
    let fields = [
        "completionMs",
        "cpuMs",
        "updateMs",
        "pictureMs",
        "commandsMs",
        "gpuWaitMs",
        "gpuMs",
        "liveGpuMs",
        "draws",
        "mainDraws",
        "triangles",
        "gpuBytes",
        "textureBytes",
        "geometryBytes",
        "targetBytes",
    ];
    let mut out = serde_json::Map::new();
    for name in fields {
        out.insert(
            name.into(),
            distribution(
                &rows
                    .iter()
                    .filter_map(|r| r[name].as_f64())
                    .collect::<Vec<_>>(),
            ),
        );
    }
    for (key, labels) in [
        ("gpuStagesMs", &["shadow", "mirror", "main", "post"][..]),
        (
            "gpuPassMs",
            &[
                "shadow+mirror",
                "main+motion",
                "bright",
                "blurX",
                "blurY",
                "film",
            ][..],
        ),
    ] {
        let stages: Vec<_> = labels.iter().enumerate().map(|(index, name)| {
            json!({"name":name,"ms":distribution(&rows.iter().filter_map(|r|r[key][index].as_f64()).collect::<Vec<_>>())})
        }).collect();
        out.insert(key.into(), stages.into());
    }
    if rows.first().is_some_and(|r| r["completionMs"].is_null()) {
        out.remove("completionMs");
        out.remove("gpuWaitMs");
        return out.into();
    }
    let total: f64 = rows.iter().filter_map(|r| r["completionMs"].as_f64()).sum();
    let max = rows
        .iter()
        .filter_map(|r| r["completionMs"].as_f64())
        .fold(0_f64, f64::max);
    out.insert(
        "throughputFps".into(),
        json!({
            "average":(total > 0.).then(|| rows.len() as f64*1000./total),
            "minimum":(max > 0.).then(|| 1000./max),
        }),
    );
    out.into()
}

pub fn run(options: &Options) -> Result<(), String> {
    let output = options
        .bench
        .as_ref()
        .ok_or("測定結果の保存先がありません")?;
    if output.exists() {
        return Err("同じ名前の測定結果が既にあります".into());
    }
    let wanted = options.frames.unwrap_or(600);
    if wanted == 0 {
        return Err("測るフレーム数が0です".into());
    }
    let began = Instant::now();
    let ctx = block(Context::request_power(
        &gpu::instance(),
        None,
        options.integrated,
    ))?;
    let (width, height) = (options.width, options.height);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu::target(
        &ctx.device,
        "benchmark",
        (width, height),
        format,
        wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    let view = target.create_view(&Default::default());
    let mut start = options.start.clone();
    start.mute = true;
    let mut models = Models::default();
    let mut play = Play::new(&mut models, start.clone())?;
    let mut renderer = Renderer::new(&ctx, format, width, height, models);
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let folder = exe.parent().ok_or("起動場所がありません")?.join("assets");
    let loading = Instant::now();
    let [car, era] = crate::native::night::pair(&folder, "")?.ok_or("基本の車と街がありません")?;
    renderer.load_night(&ctx, &mut play, &car, &era)?;
    let mut extra_bytes = 0;
    if let Some([terrain, buddy]) = crate::native::night::expedition(&folder, "")? {
        renderer.load_expedition(&ctx, &mut play, &terrain, &buddy)?;
        extra_bytes = terrain.len() + buddy.len();
    }
    let base_ms = loading.elapsed().as_secs_f64() * 1000.;
    let mut hi_bytes = 0;
    if !start.visual.light {
        let [car_hi, era_hi] =
            crate::native::night::pair(&folder, "-hi")?.ok_or("車と街の追加画像がありません")?;
        hi_bytes = car_hi.len() + era_hi.len();
        renderer.upgrade_night(&ctx, &car_hi, &era_hi)?;
        if let Some([terrain, buddy]) = crate::native::night::expedition(&folder, "-hi")? {
            renderer.upgrade_expedition(&ctx, &terrain, &buddy)?;
            hi_bytes += terrain.len() + buddy.len();
        }
    }
    ctx.device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| e.to_string())?;
    let load_ms = loading.elapsed().as_secs_f64() * 1000.;
    play.begin();
    let mut warmup = 0;
    let mut attempts = 0;
    let mut resets = 0;
    let mut trial_detailed = false;
    let mut rows = Vec::with_capacity(wanted as usize);
    let simulation_dt = 1. / 60.;
    let timeout = Instant::now();
    while rows.len() < wanted as usize {
        if timeout.elapsed().as_secs() > 600
            || attempts > wanted.saturating_mul(60).saturating_add(3600)
        {
            return Err(format!(
                "測る区間の描画を{}回しか記録できませんでした",
                rows.len()
            ));
        }
        attempts += 1;
        let begin = Instant::now();
        play.advance(simulation_dt);
        let advanced = Instant::now();
        let picture = play.picture(width as f32 / height as f32);
        let selected = Instant::now();
        let mut stats = renderer.render(&ctx, &view, &picture);
        let submitted = Instant::now();
        ctx.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        let end = Instant::now();
        stats.update_ms = advanced.duration_since(begin).as_secs_f64() * 1000.;
        stats.picture_ms = selected.duration_since(advanced).as_secs_f64() * 1000.;
        stats.commands_ms = submitted.duration_since(selected).as_secs_f64() * 1000.;
        let mut state = play.observe();
        stats.append(&mut state);
        // Offscreen completion includes GPU waiting. It is not a displayed interval.
        state["intervalMs"] = Value::Null;
        state["completionMs"] = (end.duration_since(begin).as_secs_f64() * 1000.).into();
        state["gpuWaitMs"] = (end.duration_since(submitted).as_secs_f64() * 1000.).into();
        state["attempt"] = attempts.into();
        // 80年代は最終直線、古代は景色が出ている間を測る。
        let night = if start.era == rally::track::Era::Ancient {
            state["ancientScenery"] == true
        } else {
            state["night"] == true
        };
        let running = state["phase"] == "running" || start.visual.photo.is_some();
        if night && running {
            trial_detailed = true;
            if warmup < 60 {
                warmup += 1;
            } else {
                rows.push(state.clone());
            }
        }
        if trial_detailed
            && (!night
                || matches!(
                    state["phase"].as_str(),
                    Some("finished" | "tunnel" | "blackout")
                ))
        {
            let mut next_models = Models::default();
            play = Play::new(&mut next_models, start.clone())?;
            play.enable_night();
            play.begin();
            resets += 1;
            trial_detailed = false;
        }
    }
    let report = json!({"version":1,"kind":"offscreen GPU completion throughput","presented":false,
        "adapter":ctx.describe(),"integratedRequested":options.integrated,"gpuTimestampAvailable":ctx.can_time(),
        "width":width,"height":height,"quality":if start.visual.light {"light"} else {"standard"},
        "mirror":start.visual.mirror(),"msaa":start.visual.msaa(),"blur":start.visual.blur(),
        "photo":start.visual.photo,"era":format!("{:?}",start.era),"simulationDt":simulation_dt,"warmupFrames":warmup,
        "measuredFrames":rows.len(),"attempts":attempts,"resets":resets,
        "basePackBytes":car.len()+era.len()+extra_bytes,"hiPackBytes":hi_bytes,"baseReadyMs":base_ms,"hiReadyMs":load_ms,
        "totalWallSeconds":began.elapsed().as_secs_f64(),"summary":summarize(&rows),"frames":rows,
        "limitations":["GPU completion throughput is not presented FPS or vsync pacing.",
            "GPU stage timestamps can lag the current frame.","No wasm memory or browser download timing in a native run.",
            "Integrated GPU request must be checked against the recorded adapter name.",
            "Aliasing, reflections and visual quality require the canonical screenshots."]});
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&mut file, &report).map_err(|e| e.to_string())?;
    file.write_all(b"\n").map_err(|e| e.to_string())?;
    println!(
        "{} {}x{} {} frames adapter={}",
        output.display(),
        width,
        height,
        wanted,
        ctx.describe()
    );
    Ok(())
}

#[cfg(test)]
mod scene;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn throughput_includes_wait_and_missing_data_is_unmeasured() {
        let rows = [
            json!({"completionMs":10.,"cpuMs":2.}),
            json!({"completionMs":20.,"cpuMs":3.}),
        ];
        let s = summarize(&rows);
        assert_eq!(s["completionMs"]["p50"], 15.);
        assert_eq!(s["completionMs"]["p95"], 19.5);
        assert_eq!(s["throughputFps"]["minimum"], 50.);
        assert_eq!(s["cpuMs"]["mean"], 2.5);
        assert!(s["gpuMs"]["mean"].is_null());
        assert!(summarize(&[])["throughputFps"]["average"].is_null());
    }
}
