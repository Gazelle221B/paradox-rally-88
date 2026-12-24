//! Windows の音。cpal で鳴らし、機器が無くなったら、次の機器を探す。
use super::feeder::{End, Line, line};
use super::ring::Tap;
use cpal::platform::DeviceInner::Wasapi;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, FromSample, OutputCallbackInfo, SampleFormat, SizedSample, Stream};
use cpal::{StreamConfig, StreamError};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::thread::{self, Builder};
use std::time::{Duration, Instant};

/// リングが満ちている間の休み。機器が取ると、その前に起きる。
const NAP: Duration = Duration::from_millis(5);
/// 無くなった機器を開き直すまでの間。
const AGAIN: Duration = Duration::from_millis(700);
/// 既定の機器が替わったかを見る間隔。
const LOOK: Duration = Duration::from_secs(2);
/// これだけ取りに来なければ、機器は無くなった。
const DEAD: Duration = Duration::from_secs(3);

type News = Result<Line, String>;

pub struct Outlet(Receiver<News>);

impl Outlet {
    pub fn new() -> Self {
        let (reporter, news) = sync_channel(2);
        let ours = reporter.clone();
        let thread = Builder::new().name("pr88-sound".into());
        if let Err(e) = thread.spawn(move || keep_playing(&reporter)) {
            let _ = ours.try_send(Err(e.to_string()));
        }
        Self(news)
    }

    /// 前に呼んでから開いた機器か、開けなかった理由。
    pub fn opened(&mut self) -> Option<News> {
        self.0.try_recv().ok()
    }
}

/// 音のスレッドの一生。本体と一緒に終わる。
fn keep_playing(news: &SyncSender<News>) {
    loop {
        match play(news) {
            Ok(End::Left) => return,
            Ok(End::Closed) => {}
            Err(reason) => {
                if let Err(TrySendError::Disconnected(_)) = news.try_send(Err(reason)) {
                    return;
                }
            }
        }
        thread::sleep(AGAIN);
    }
}

/// 既定の機器を開き、無くなるまで音を送る。開くのに時間がかかり、開いたスレッドから
/// 動かせないので、本体のスレッドではしない。
fn play(news: &SyncSender<News>) -> Result<End, String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or("音の出力先が見つからない")?;
    let offer = device.default_output_config().map_err(|e| e.to_string())?;
    let (line, mut source) = line(offer.sample_rate().0);
    let ring = line.ring.clone();
    let lost = Arc::new(AtomicBool::new(false));
    let open = match offer.sample_format() {
        SampleFormat::F32 => open::<f32>,
        SampleFormat::F64 => open::<f64>,
        SampleFormat::I16 => open::<i16>,
        SampleFormat::I32 => open::<i32>,
        SampleFormat::U8 => open::<u8>,
        other => return Err(format!("未対応の出力形式 {other}")),
    };
    let stream = open(&device, &offer.into(), Tap::new(ring.clone()), &lost)?;
    stream.play().map_err(|e| e.to_string())?;
    if news.send(Ok(line)).is_err() {
        return Ok(End::Left);
    }
    let (mut beats, mut called, mut looked) = (0, Instant::now(), Instant::now());
    let end = source.run(|idle| {
        if idle {
            thread::park_timeout(NAP);
        }
        let now = Instant::now();
        if ring.beats() != beats {
            beats = ring.beats();
            called = now;
        }
        if now - looked > LOOK {
            looked = now;
            let default = host.default_output_device();
            if !default.is_some_and(|default| same(&default, &device)) {
                return false;
            }
        }
        !lost.load(Relaxed) && now - called < DEAD
    });
    ring.close();
    Ok(end)
}

fn same(a: &Device, b: &Device) -> bool {
    matches!((a.as_inner(), b.as_inner()), (Wasapi(a), Wasapi(b)) if a == b)
}

fn open<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: &StreamConfig,
    mut tap: Tap,
    lost: &Arc<AtomicBool>,
) -> Result<Stream, String> {
    let (channels, rate) = (config.channels as usize, config.sample_rate.0);
    let lost = lost.clone();
    let feeder = thread::current();
    device
        .build_output_stream(
            config,
            move |out: &mut [T], info: &OutputCallbackInfo| {
                let time = info.timestamp();
                tap.pour(out, channels, T::from_sample);
                let ahead = time.playback.duration_since(&time.callback);
                tap.set_delay(
                    ahead.map_or(0, |d| (d.as_secs_f64() * f64::from(rate)).round() as u32),
                );
                feeder.unpark();
            },
            move |_: StreamError| lost.store(true, Relaxed),
            None,
        )
        .map_err(|e| e.to_string())
}
