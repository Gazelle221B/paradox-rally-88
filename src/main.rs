//! Windows 版の入口。開発用で、配らない。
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
            width: 1600,
            height: 900,
            frames: None,
            stats: false,
        };
        while let Some(name) = args.next() {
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
                "--capture" => options.capture = Some(value?.into()),
                "--width" => options.width = number(8192)?,
                "--height" => options.height = number(8192)?,
                "--frames" => options.frames = Some(number(1_000_000)?),
                "--era" | "--laps" | "--car" | "--scene" | "--assist" | "--first88" | "--pilot"
                | "--seed" | "--measure" => options.start.set(&name[2..], &value?)?,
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
        Ok(options)
    }
}
#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), String> {
    let options = Options::parse(std::env::args().skip(1))?;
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
        let test = parse("--era ancient --mute --laps 2 --car 2").unwrap();
        assert_eq!(test.start.era, rally::track::Era::Ancient);
        assert!(test.start.mute);
        assert_eq!(test.start.table.tuning().unwrap().laps, 2);
        assert!(parse("--tune").is_err());
        for bad in ["--width", "--width 0", "--height x", "--frames -1", "--wat"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
