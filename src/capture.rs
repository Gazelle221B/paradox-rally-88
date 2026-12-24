//! 窓を出さずに描いて、PNG に書く。
use crate::Options;
use pr88::{
    gpu::{self, Context, Renderer},
    play::Play,
    scene::Models,
};
use std::{
    future::Future,
    path::Path,
    sync::{Arc, mpsc},
    task::{Context as Task, Poll, Wake, Waker},
    thread,
};

struct Parker(thread::Thread);
impl Wake for Parker {
    fn wake(self: Arc<Self>) {
        self.0.unpark()
    }
}
/// 終わるまで、このスレッドで待つ。
pub fn block<T>(f: impl Future<Output = T>) -> T {
    let waker = Waker::from(Arc::new(Parker(thread::current())));
    let mut task = Task::from_waker(&waker);
    let mut f = std::pin::pin!(f);
    loop {
        match f.as_mut().poll(&mut task) {
            Poll::Ready(out) => return out,
            Poll::Pending => thread::park(),
        }
    }
}

fn save(ctx: &Context, texture: &wgpu::Texture, path: &Path) -> Result<(), String> {
    let text = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let (w, h) = (texture.width(), texture.height());
    let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("capture"),
        size: row as u64 * h as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = ctx.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        texture.size(),
    );
    ctx.queue.submit([encoder.finish()]);
    let (tx, rx) = mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |v| {
        let _ = tx.send(v);
    });
    ctx.device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| text(&e))?;
    rx.recv().map_err(|e| text(&e))?.map_err(|e| text(&e))?;
    let pixels = buffer.slice(..).get_mapped_range().map_err(|e| text(&e))?;
    let rgb: Vec<u8> = pixels
        .chunks_exact(row as usize)
        .flat_map(|line| line[..w as usize * 4].as_chunks::<4>().0)
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    let file = std::fs::File::create(path).map_err(|e| text(&e))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| text(&e))?;
    writer.write_image_data(&rgb).map_err(|e| text(&e))?;
    writer.finish().map_err(|e| text(&e))
}

pub fn run(options: &Options, path: &Path) -> Result<(), String> {
    let ctx = block(Context::request_power(
        &gpu::instance(),
        None,
        options.integrated,
    ))?;
    let (w, h) = (options.width, options.height);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
    let texture = gpu::target(&ctx.device, "capture", (w, h), format, usage);
    let view = texture.create_view(&Default::default());
    let mut models = Models::default();
    let mut start = options.start.clone();
    start.mute = true;
    let mut play = Play::new(&mut models, start)?;
    if options.start.gate_entry.is_some() || options.start.pilot.is_some() {
        play.begin();
    }
    let mut renderer = Renderer::new(&ctx, format, w, h, models);
    let folder = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .ok_or("起動場所がありません")?
        .join("assets");
    if let Some([car, era]) = crate::native::night::pair(&folder, "")? {
        renderer.load_night(&ctx, &mut play, &car, &era)?;
        if let Some([scene, model]) = crate::native::night::expedition(&folder, "")? {
            renderer.load_expedition(&ctx, &mut play, &scene, &model)?;
            if !play.visual().light
                && let Some([scene, model]) = crate::native::night::expedition(&folder, "-hi")?
            {
                renderer.upgrade_expedition(&ctx, &scene, &model)?;
            }
        }
        if !play.visual().light
            && let Some([car, era]) = crate::native::night::pair(&folder, "-hi")?
        {
            renderer.upgrade_night(&ctx, &car, &era)?;
        }
    }
    let mut stats = gpu::Stats::default();
    let frames = options.frames.unwrap_or(1);
    if options.sequence.is_some() {
        std::fs::create_dir(path).map_err(|e| {
            format!(
                "新しい連番の保存先を用意できません ({}) {e}",
                path.display()
            )
        })?;
    }
    let mut report_failed = false;
    for frame in 1..=frames {
        let begin = pr88::screen::cpu_time();
        play.advance(1. / 60.);
        if let Some(json) = play.take_report() {
            match crate::native::storage::report(&json) {
                Ok(report) => println!("測定を保存しました {}", report.display()),
                Err(message) if !report_failed => {
                    report_failed = true;
                    eprintln!("測定を保存できません {message}");
                }
                Err(_) => {}
            }
        }
        let advanced = pr88::screen::cpu_time();
        let picture = play.picture(w as f32 / h as f32);
        let selected = pr88::screen::cpu_time();
        stats = renderer.render(&ctx, &view, &picture);
        stats.update_ms = advanced - begin;
        stats.picture_ms = selected - advanced;
        stats.commands_ms = pr88::screen::cpu_time() - selected;
        if options.sequence.is_some_and(|first| frame >= first) {
            save(&ctx, &texture, &path.join(format!("{frame:06}.png")))?;
        }
    }
    if options.sequence.is_none() {
        save(&ctx, &texture, path)?;
    }
    if options.stats {
        let mut state = play.observe();
        stats.append(&mut state);
        state["frame"] = frames.into();
        // 窓を出さず、表示を待たずに描くので、画面の間隔は測れない。
        state["intervalMs"] = serde_json::Value::Null;
        println!("{state}");
    }
    println!(
        "{} {w}x{h} adapter=\"{}\" gpu_timing={} draws={} triangles={}",
        path.display(),
        ctx.describe(),
        ctx.can_time(),
        stats.draws,
        stats.triangles
    );
    Ok(())
}
