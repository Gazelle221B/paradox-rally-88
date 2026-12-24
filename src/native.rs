//! Windows 版の窓。
use crate::{Options, capture::block};
pub(crate) mod night;
pub(crate) mod storage;
use pr88::{
    gpu::{self, Context},
    play::Play,
    scene::Models,
    screen::{Screen, Shown},
};
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::PhysicalKey,
    window::{Window, WindowId},
};

struct Running {
    window: Arc<Window>,
    instance: wgpu::Instance,
    screen: Screen,
    play: Play,
    last: Instant,
    tried: u32,
    store: Option<storage::Store>,
    notified: bool,
    night: night::Pending,
    trace: Option<crate::benchmark::Trace>,
    drag: bool,
    cursor: Option<winit::dpi::PhysicalPosition<f64>>,
    next_draw: Instant,
    monitor_check: Instant,
    pacing_millihertz: Option<u32>,
}
impl Running {
    fn new(el: &ActiveEventLoop, options: &Options) -> Result<Self, String> {
        let unattended = options.frames.is_some();
        let attributes = Window::default_attributes()
            .with_title("PARADOX RALLY 88")
            .with_visible(false)
            .with_active(!unattended)
            .with_max_inner_size(if options.start.visual.light {
                PhysicalSize::new(1280u32, 720)
            } else {
                PhysicalSize::new(2560u32, 1440)
            })
            .with_inner_size(PhysicalSize::new(options.width, options.height));
        let attributes = if let Some(hz) = options.monitor_hz {
            let monitor = el
                .available_monitors()
                .find(|m| {
                    m.refresh_rate_millihertz()
                        .is_some_and(|mhz| (mhz + 500) / 1000 == hz)
                })
                .ok_or_else(|| format!("測定用の {hz} Hz の画面が見つかりません"))?;
            attributes
                .with_position(monitor.position())
                .with_decorations(false)
        } else {
            attributes
        };
        let window = Arc::new(el.create_window(attributes).map_err(|e| e.to_string())?);
        if options.trace.is_some() {
            let rate = window
                .current_monitor()
                .and_then(|m| m.refresh_rate_millihertz());
            println!("refresh_millihertz={rate:?}");
        }
        let instance = gpu::instance();
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let ctx = block(Context::request_power(
            &instance,
            Some(&surface),
            options.integrated,
        ))?;
        let mut models = Models::default();
        let mut start = options.start.clone();
        start.mute |= unattended && !start.measure_click;
        let track = rally::track::Track::new(&start.table.tuning()?)?;
        let (store, book, notice) = if unattended {
            (None, rally::save::Book::default(), None)
        } else {
            storage::Store::open(&track)
        };
        let mut play = Play::with_book(&mut models, start, book)?;
        if let Some(message) = &notice {
            eprintln!("{message}");
            window.set_title(&format!("PARADOX RALLY 88 — {message}"));
        }
        if options.start.pilot.is_some() || options.start.gate_entry.is_some() {
            play.begin();
        }
        let mut screen = Screen::new(ctx, surface, models, window.inner_size().into())?;
        if options.mailbox {
            screen.measure_mailbox()?;
        }
        let pacing_millihertz = screen.desktop_pacing(
            window
                .current_monitor()
                .and_then(|m| m.refresh_rate_millihertz()),
            options.mailbox,
        );
        let night = night::Pending::load(&mut screen, &mut play)?;
        let (w, h) = screen.size();
        println!("{w}x{h} adapter=\"{}\"", screen.adapter());
        if !unattended {
            window.set_visible(true);
        }
        Ok(Self {
            window,
            instance,
            screen,
            play,
            last: Instant::now(),
            tried: 0,
            store,
            notified: notice.is_some(),
            night,
            trace: options
                .trace
                .as_ref()
                .map(|_| crate::benchmark::Trace::new(options)),
            drag: false,
            cursor: None,
            next_draw: Instant::now(),
            monitor_check: Instant::now() + Duration::from_secs(1),
            pacing_millihertz,
        })
    }
    fn draw(&mut self) -> Result<(), String> {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32();
        self.last = now;
        self.tried += 1;
        match self.screen.frame(&mut self.play, dt)? {
            Shown::Presented => {
                if let Err(message) = self.night.presented(&mut self.screen) {
                    self.notify(&message);
                }
            }
            // 隠れている間は、画面の更新を待たずに戻るので、回しすぎないように休む。
            Shown::Skipped => thread::sleep(Duration::from_millis(50)),
            Shown::Lost => self.screen.replace_surface(
                self.instance
                    .create_surface(self.window.clone())
                    .map_err(|e| e.to_string())?,
            ),
        }
        if let Some(t) = &mut self.trace {
            t.record(&self.screen, &self.play);
        }
        if self.play.wants_save() {
            let entries = self.play.saves();
            if let Some(store) = &mut self.store
                && let Err(message) = store.write(entries)
            {
                self.notify(&message);
            }
        }
        if let Some(json) = self.play.take_report() {
            match storage::report(&json) {
                Ok(path) => println!("測定を保存しました {}", path.display()),
                Err(message) => self.notify(&message),
            }
        }
        Ok(())
    }
    fn notify(&mut self, message: &str) {
        if !self.notified {
            self.notified = true;
            eprintln!("{message}");
            self.window
                .set_title(&format!("PARADOX RALLY 88 — {message}"));
        }
    }
}

struct App {
    options: Options,
    running: Option<Running>,
    result: Result<(), String>,
}
impl App {
    fn stop(&mut self, el: &ActiveEventLoop, result: Result<(), String>) {
        self.result = result;
        el.exit();
    }
}
impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.running.is_none() {
            match Running::new(el, &self.options) {
                Ok(r) => self.running = Some(r),
                Err(e) => self.stop(el, Err(e)),
            }
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match (event, &mut self.running) {
            (WindowEvent::CloseRequested, _) => el.exit(),
            (WindowEvent::Resized(size), Some(r)) => r.screen.resize(size.width, size.height),
            (WindowEvent::Focused(false), Some(r)) => {
                r.drag = false;
                r.cursor = None;
                r.play.blur();
            }
            (WindowEvent::CursorMoved { position, .. }, Some(r))
                if r.play.visual().photo.is_some() =>
            {
                if let Some(prev) = r.cursor.replace(position)
                    && r.drag
                {
                    let scale = 4. / r.screen.size().1.max(1) as f32;
                    r.play.orbit(
                        (prev.x - position.x) as f32 * scale,
                        (position.y - prev.y) as f32 * scale,
                        0.,
                    );
                }
            }
            (WindowEvent::CursorLeft { .. }, Some(r)) => {
                r.drag = false;
                r.cursor = None;
            }
            (WindowEvent::MouseWheel { delta, .. }, Some(r)) if r.play.visual().photo.is_some() => {
                let lines = match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, n) => n,
                    winit::event::MouseScrollDelta::PixelDelta(p) => p.y as f32 / 100.,
                };
                r.play.orbit(0., 0., lines * 0.6);
            }
            (
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Left,
                    ..
                },
                Some(r),
            ) if r.play.visual().photo.is_some() => {
                r.drag = state == ElementState::Pressed;
            }
            (
                WindowEvent::KeyboardInput {
                    event,
                    is_synthetic: false,
                    ..
                },
                Some(r),
            ) if !event.repeat => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    // winit の KeyCode は DOM の event.code と同じ名前。
                    r.play
                        .key(&format!("{code:?}"), event.state == ElementState::Pressed);
                }
            }
            (
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                },
                Some(r),
            ) => r.play.begin(),
            _ => {}
        }
    }
    // 見せていない窓には、描き直しの知らせが来ない。どちらの窓も、ここで描く。
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(r) = self.running.as_mut().filter(|_| !el.exiting()) else {
            return;
        };
        let now = Instant::now();
        if now >= r.monitor_check {
            r.pacing_millihertz = r.screen.desktop_pacing(
                r.window
                    .current_monitor()
                    .and_then(|m| m.refresh_rate_millihertz()),
                self.options.mailbox,
            );
            r.monitor_check = now + Duration::from_secs(1);
        }
        if r.window.is_minimized() == Some(true) {
            r.next_draw = now + Duration::from_millis(100);
            el.set_control_flow(ControlFlow::WaitUntil(r.next_draw));
            return;
        }
        if r.pacing_millihertz.is_some() && now < r.next_draw {
            el.set_control_flow(ControlFlow::WaitUntil(r.next_draw));
            return;
        }
        if let Some(rate) = r.pacing_millihertz {
            r.next_draw = now + Duration::from_secs_f64(1000. / f64::from(rate));
            el.set_control_flow(ControlFlow::WaitUntil(r.next_draw));
        } else {
            el.set_control_flow(ControlFlow::Poll);
        }
        let drawn = r.draw();
        let (tried, presented) = (r.tried, r.screen.presented());
        if drawn.is_err() {
            self.stop(el, drawn);
        } else if self.options.frames.is_some_and(|n| tried >= n) {
            println!("frames={tried} presented={presented}");
            if self.options.start.measure_click || self.options.stats {
                println!("{}", r.screen.observe(&r.play));
            }
            if let (Some(trace), Some(path)) = (&r.trace, &self.options.trace) {
                let result = trace.save(
                    path,
                    &r.screen,
                    r.window
                        .current_monitor()
                        .and_then(|m| m.refresh_rate_millihertz()),
                );
                self.stop(el, result);
                return;
            }
            let shown = (presented > 0).then_some(());
            self.stop(el, shown.ok_or("1フレームも画面に出せなかった".into()));
        } else if self.options.stats && tried.is_multiple_of(60) {
            println!("{}", r.screen.observe(&r.play));
        }
    }
}

pub fn run(options: Options) -> Result<(), String> {
    let events = EventLoop::new().map_err(|e| e.to_string())?;
    events.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        options,
        running: None,
        result: Ok(()),
    };
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    app.result
}
