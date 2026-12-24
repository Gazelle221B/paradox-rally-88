//! ブラウザの外枠(`web/bridge.js`)との境目。
//! 主スレッドでは、計算のスレッドも GPU も、止まって待たない。
use crate::{
    gpu::{self, Context},
    play::Play,
    scene::Models,
    screen::{Screen, Shown},
};
use js_sys::{Function, Object, Promise, Reflect};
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
        Ok(Self { awake })
    }
    /// `options` は JSON のオブジェクト。いま読む項目は無い。
    pub async fn launch(self, canvas: Canvas, options: String) -> Result<Game, JsError> {
        serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&options)
            .map_err(|e| fail(format!("起動の設定を読めない: {e}")))?;
        let instance = gpu::instance();
        let surface = instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))?;
        let ctx = Context::request(&instance, Some(&surface))
            .await
            .map_err(fail)?;
        let mut models = Models::default();
        let play = Play::new(&mut models);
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
    pub fn resize(&mut self, w: u32, h: u32) {
        self.screen.resize(w, h);
    }
    /// 1フレーム進めて描く。`dt` は秒。返す印(docs/tech/platform.md)は、まだ立てる物が無い。
    pub fn frame(&mut self, dt: f32) -> Result<u32, JsError> {
        self.play.advance(dt);
        if self.screen.frame(&mut self.play).map_err(fail)? == Shown::Lost {
            let target = wgpu::SurfaceTarget::Canvas(self.canvas.clone());
            self.screen
                .replace_surface(self.instance.create_surface(target)?);
        }
        Ok(0)
    }
    /// 試験と測定のための、読むだけの値。
    pub fn observe(&self) -> String {
        let (width, height) = self.screen.size();
        serde_json::json!({
            "frame": self.screen.presented(),
            "workers": self.awake.load(Ordering::Relaxed),
            "adapter": self.adapter,
            "width": width,
            "height": height,
        })
        .to_string()
    }
}
