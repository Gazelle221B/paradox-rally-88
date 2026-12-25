//! ブラウザの外枠(`web/bridge.js`)との境目。
//! 主スレッドでは、計算のスレッドも GPU も、止まって待たない。
use crate::{
    gpu::{self, Context},
    play::Play,
    scene::Models,
    screen::{Screen, Shown},
};
use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::HtmlCanvasElement as Canvas;

fn fail(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

/// 起動の用意。`initThreadPool` が終わってから作る。
#[wasm_bindgen]
pub struct Boot {
    /// 仕事を受けて、返事をしたスレッドの数。
    awake: Arc<AtomicU32>,
    book: rally::save::Book,
    track: rally::track::Track,
}
#[wasm_bindgen]
impl Boot {
    /// `workers` は、外枠が用意したスレッドの数。
    #[wasm_bindgen(constructor)]
    pub fn new(workers: u32) -> Result<Boot, JsError> {
        console_error_panic_hook::set_once();
        let pool = rayon::current_num_threads();
        if pool != workers as usize {
            return Err(fail(format!(
                "スレッドの数が合わない: 外枠は {workers}、本体は {pool}"
            )));
        }
        let awake = Arc::new(AtomicU32::new(0));
        let count = awake.clone();
        rayon::spawn_broadcast(move |_| {
            count.fetch_add(1, Ordering::Relaxed);
        });
        let tuning = rally::tuning::Tuning::load().map_err(fail)?;
        Ok(Self {
            awake,
            book: rally::save::Book::default(),
            track: rally::track::Track::new(&tuning).map_err(fail)?,
        })
    }
    /// 鍵ごとに検査し、新しい版はこの起動中の上書きから保護する。
    pub fn restore(&mut self, key: &str, bytes: &[u8]) -> Result<(), JsError> {
        self.book.restore(&self.track, key, bytes).map_err(fail)
    }
    /// `options` は外枠から受け取った起動設定。
    pub async fn launch(self, canvas: Canvas, options: String) -> Result<Game, JsError> {
        let start = crate::start::Start::web(&options).map_err(fail)?;
        let instance = gpu::instance();
        let surface = instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))?;
        let ctx = Context::request(&instance, Some(&surface))
            .await
            .map_err(fail)?;
        let mut models = Models::default();
        let play = Play::with_book(&mut models, start, self.book).map_err(fail)?;
        let size = (canvas.width(), canvas.height());
        let screen = Screen::new(ctx, surface, models, size).map_err(fail)?;
        let adapter = match adapter_name().await {
            Some(name) => format!("{name} / {}", screen.adapter()),
            None => screen.adapter(),
        };
        Ok(Game {
            screen,
            play,
            canvas,
            instance,
            adapter,
            awake: self.awake,
        })
    }
}

/// GPU の会社と世代。wgpu は、ブラウザでは `description` だけを返し、それは空のことが多いので、
/// [`Context::request`] と同じ条件で、ブラウザに直接聞く。
async fn adapter_name() -> Option<String> {
    let get = |from: &JsValue, key: &str| Reflect::get(from, &key.into()).ok();
    let gpu = get(&get(&js_sys::global(), "navigator")?, "gpu")?;
    let ask: Function = get(&gpu, "requestAdapter")?.dyn_into().ok()?;
    let how = Object::new();
    Reflect::set(&how, &"powerPreference".into(), &"high-performance".into()).ok()?;
    let answer: Promise = ask.call1(&gpu, &how).ok()?.dyn_into().ok()?;
    let info = get(&JsFuture::from(answer).await.ok()?, "info")?;
    let words: Vec<_> = ["vendor", "architecture"]
        .iter()
        .filter_map(|key| get(&info, key)?.as_string())
        .filter(|word| !word.is_empty())
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

#[wasm_bindgen]
pub struct Game {
    screen: Screen,
    play: Play,
    canvas: Canvas,
    instance: wgpu::Instance,
    adapter: String,
    awake: Arc<AtomicU32>,
}
#[wasm_bindgen]
impl Game {
    pub fn supports_bc(&self) -> bool {
        self.screen.supports_bc()
    }
    pub fn wants_hi(&self) -> bool {
        self.screen.wants_hi()
    }
    pub fn load_expedition(&mut self, ancient: &[u8], model: &[u8]) -> Result<(), JsError> {
        self.screen
            .load_expedition(&mut self.play, ancient, model)
            .map_err(fail)
    }
    pub fn upgrade_expedition(&mut self, ancient: &[u8], model: &[u8]) -> Result<(), JsError> {
        self.screen.upgrade_expedition(ancient, model).map_err(fail)
    }
    pub fn load_night(&mut self, car: &[u8], era: &[u8]) -> Result<(), JsError> {
        self.screen
            .load_night(&mut self.play, car, era)
            .map_err(fail)
    }
    pub fn upgrade_night(&mut self, car: &[u8], era: &[u8]) -> Result<(), JsError> {
        self.screen.upgrade_night(car, era).map_err(fail)
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        self.screen.resize(w, h);
    }
    pub fn key(&mut self, code: &str, down: bool) -> bool {
        self.play.key(code, down)
    }
    pub fn begin(&mut self) {
        self.play.begin();
    }
    pub fn pad(&mut self, axes: &[f32], buttons: &[f32]) {
        self.play.pad(axes, buttons);
    }
    pub fn blur(&mut self) {
        self.play.blur();
    }
    /// 1フレーム進めて描く。`dt` は秒。走行中は外枠にカーソルを隠すよう知らせる。
    pub fn frame(&mut self, dt: f32) -> Result<u32, JsError> {
        if self.screen.frame(&mut self.play, dt).map_err(fail)? == Shown::Lost {
            let target = wgpu::SurfaceTarget::Canvas(self.canvas.clone());
            self.screen
                .replace_surface(self.instance.create_surface(target)?);
        }
        let mut flags = if self.play.paused() {
            4
        } else if self.play.running() {
            8
        } else {
            0
        };
        if self.play.wants_save() {
            flags |= 1;
        }
        if self.play.take_first_finish() {
            flags |= 16;
        }
        #[cfg(feature = "dev")]
        if self.play.has_report() {
            flags |= 32;
        }
        Ok(flags)
    }
    pub fn saves(&mut self) -> Array {
        self.play
            .saves()
            .into_iter()
            .map(|(key, bytes)| {
                let entry = Array::new();
                entry.push(&JsValue::from(key));
                entry.push(&Uint8Array::from(bytes.as_slice()));
                JsValue::from(entry)
            })
            .collect()
    }
    /// 試験と測定のための、読むだけの値。
    pub fn observe(&self) -> String {
        let mut state = self.screen.observe(&self.play);
        state["workers"] = self.awake.load(Ordering::Relaxed).into();
        state["adapter"] = self.adapter.as_str().into();
        state.to_string()
    }
}

#[cfg(feature = "dev")]
#[wasm_bindgen]
impl Game {
    pub fn orbit(&mut self, yaw: f32, elevation: f32, zoom: f32) {
        self.play.orbit(yaw, elevation, zoom);
    }
    pub fn report(&mut self) -> Option<String> {
        self.play.take_report()
    }
    pub fn tuning(&self) -> Result<String, JsError> {
        serde_json::to_string(self.play.table().entries()).map_err(fail)
    }

    pub fn changes(&self) -> String {
        self.play.table().changes()
    }

    pub fn tune(&mut self, name: &str, value: f64) -> Result<(), JsError> {
        let mut table = self.play.table().clone();
        table.set(name, value).map_err(fail)?;
        self.install(table)
    }

    pub fn apply_tuning(&mut self, json: &str) -> Result<(), JsError> {
        let mut table = rally::tuning::Table::load().map_err(fail)?;
        table
            .apply(json.trim_start_matches('\u{feff}'))
            .map_err(fail)?;
        self.install(table)
    }
}

#[cfg(feature = "dev")]
impl Game {
    fn install(&mut self, table: rally::tuning::Table) -> Result<(), JsError> {
        if let Some(models) = self.play.retune(table).map_err(fail)? {
            self.screen.replace_models(models);
        }
        Ok(())
    }
}

#[wasm_bindgen]
impl Game {
    pub fn use_menu(&mut self) {
        self.play.use_menu();
    }
    pub fn menu_state(&self) -> u8 {
        self.play.menu_state()
    }
    pub fn menu_view(&self) -> String {
        self.play.menu_view().to_string()
    }
    pub fn menu_action(&mut self, name: &str, value: &str) -> Result<(), JsError> {
        let v = serde_json::from_str(value).map_err(fail)?;
        self.play.menu_action(name, v).map_err(fail)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn jukebox_state(
        &mut self,
        active: bool,
        era: &str,
        beat_phase: f32,
        beat_index: u32,
        mouth: f32,
        viseme: u8,
        energy: f32,
        playing: bool,
    ) {
        self.play.set_jukebox(
            active, era, beat_phase, beat_index, mouth, viseme, energy, playing,
        );
    }
}
