//! Windows 版の入口。開発用で、配らない。
#[cfg(not(target_arch = "wasm32"))]
mod benchmark;
#[cfg(not(target_arch = "wasm32"))]
mod capture;
#[cfg(not(target_arch = "wasm32"))]
mod native;

/// 起動の引数。
#[cfg(not(target_arch = "wasm32"))]
struct Options {
    start: pr88::start::Start,
    /// 窓を出さずに描き、この PNG に書く。
    capture: Option<std::path::PathBuf>,
    /// 連続して PNG を書く場合の開始フレーム(1始まり)。
    sequence: Option<u32>,
    bench: Option<std::path::PathBuf>,
    integrated: bool,
    mailbox: bool,
    monitor_hz: Option<u32>,
    trace: Option<std::path::PathBuf>,
    width: u32,
    height: u32,
    /// この回数だけ描いて終わる。窓は見せない。
    frames: Option<u32>,
    stats: bool,
}
#[cfg(not(target_arch = "wasm32"))]
impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut options = Self {
            start: pr88::start::Start::load()?,
            capture: None,
            sequence: None,
            bench: None,
            integrated: false,
            mailbox: false,
            monitor_hz: None,
            trace: None,
            width: 1600,
            height: 900,
            frames: None,
            stats: false,
        };
        while let Some(name) = args.next() {
            if name == "--integrated" {
                options.integrated = true;
                continue;
            }
            if name == "--mailbox" {
                options.mailbox = true;
                continue;
            }
            if name == "--stats" {
                options.stats = true;
                continue;
            }
            if name == "--mute" {
                options.start.mute = true;
                continue;
            }
            let value = args.next().ok_or(format!("{name} の値が無い"));
            let number = |most: u32| {
                let text = value.clone()?;
                match text.parse() {
                    Ok(n) if (1..=most).contains(&n) => Ok(n),
                    _ => Err(format!("{name} は 1〜{most} の整数: {text}")),
                }
            };
            match name.as_str() {
                "--monitor-hz" => options.monitor_hz = Some(number(1000)?),
                "--trace" => options.trace = Some(value?.into()),
                "--sequence" => options.sequence = Some(number(1_000_000)?),
                "--bench" => options.bench = Some(value?.into()),
                "--capture" => options.capture = Some(value?.into()),
                "--width" => options.width = number(8192)?,
                "--height" => options.height = number(8192)?,
                "--frames" => options.frames = Some(number(1_000_000)?),
                "--era" | "--laps" | "--car" | "--scene" | "--assist" | "--first88" | "--pilot"
                | "--seed" | "--measure" | "--quality" | "--view" | "--photo" | "--mirror"
                | "--blur" | "--msaa" => options.start.set(&name[2..], &value?)?,
                "--tune" => {
                    let path = value?;
                    let json = std::fs::read_to_string(&path)
                        .map_err(|e| format!("調整値を読み込めません ({path}) {e}"))?;
                    options
                        .start
                        .table
                        .apply(json.trim_start_matches('\u{feff}'))?;
                    options.start.adjusted |= options.start.table.changes() != "{}";
                }
                _ => return Err(format!("知らない引数: {name}")),
            }
        }
        if options.sequence.is_some_and(|first| {
            options.capture.is_none() || options.frames.is_none_or(|end| first > end)
        }) {
            return Err("--sequence は --capture で新しいフォルダーを指定し、--frames 以下の開始位置を渡します".into());
        }
        if options.bench.is_some() && options.capture.is_some() {
            return Err("--bench と --capture は別々に使います".into());
        }
        if options.trace.is_some()
            && (options.frames.is_none() || options.capture.is_some() || options.bench.is_some())
        {
            return Err(
                "表示間隔の記録には --frames を指定します。--bench、--capture とは別に使います"
                    .into(),
            );
        }
        if options.bench.is_some()
            && options.start.gate_entry.is_none()
            && options.start.visual.photo.is_none()
        {
            return Err("--bench には --scene gate-40 または --photo が必要です".into());
        }
        if options.mailbox && options.trace.is_none() {
            return Err("--mailbox は表示間隔の測定専用です".into());
        }
        if options.monitor_hz.is_some() && options.trace.is_none() {
            return Err("測定用の画面を指定するには --trace も指定します".into());
        }
        if options.start.visual.light && options.capture.is_none() && options.bench.is_none() {
            let ratio = (1280. / options.width as f64)
                .min(720. / options.height as f64)
                .min(1.);
            let fit = |v: u32| ((v as f64 * ratio).round() as u32).max(1);
            (options.width, options.height) = (fit(options.width), fit(options.height));
        }
        Ok(options)
    }
}
#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), String> {
    let options = Options::parse(std::env::args().skip(1))?;
    if options.bench.is_some() {
        return benchmark::run(&options);
    }
    match &options.capture {
        Some(path) => capture::run(&options, path),
        None => native::run(options),
    }
}
#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 引数を読み_おかしな値は断る() {
        let parse = |line: &str| Options::parse(line.split_whitespace().map(String::from));
        let o = parse("--capture a.png --width 640 --height 360 --frames 3").unwrap();
        assert_eq!(o.capture, Some("a.png".into()));
        assert_eq!((o.width, o.height, o.frames), (640, 360, Some(3)));
        assert_eq!(parse("").unwrap().frames, None);
        assert!(parse("--mailbox").is_err());
        assert!(parse("--capture out --frames 3 --sequence 2").is_ok());
        assert!(parse("--capture out --frames 3 --sequence 4").is_err());
        assert!(parse("--sequence 1 --frames 2").is_err());
        assert!(parse("--capture out --sequence 0").is_err());
        assert!(parse("--capture out --bench test --scene gate-40").is_err());
        let light = parse("--quality light --width 1920 --height 1080").unwrap();
        assert_eq!((light.width, light.height), (1280, 720));
        assert!(
            parse("--trace t.json --frames 3 --mailbox")
                .unwrap()
                .mailbox
        );
        assert!(parse("--trace t.json --monitor-hz 0 --frames 3").is_err());
        assert!(parse("--trace t.json --frames 3 --bench b.json").is_err());
        let test = parse("--era ancient --mute --laps 2 --car 2").unwrap();
        assert_eq!(test.start.era, rally::track::Era::Ancient);
        assert!(test.start.mute);
        assert_eq!(test.start.table.tuning().unwrap().laps, 2);
        assert!(parse("--tune").is_err());
        assert!(parse("--trace test.json").is_err());
        assert!(parse("--bench test.json").is_err());
        let mode = parse("--quality light --frames 10 --trace timing.json --integrated").unwrap();
        assert!(mode.integrated && mode.start.visual.light);
        assert!(
            !mode.start.visual.mirror() && !mode.start.visual.msaa() && !mode.start.visual.blur()
        );
        assert!(parse("--bench test.json --scene gate-40").is_ok());
        for bad in ["--width", "--width 0", "--height x", "--frames -1", "--wat"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
