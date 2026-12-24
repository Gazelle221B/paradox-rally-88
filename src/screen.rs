//! 画面(窓か canvas)の描く先を持ち、大きさの変化と、描く先を失ったときの作り直しを受け持つ。
use crate::{
    gpu::{Context, Renderer},
    play::Play,
    scene::Models,
};
use wgpu::{CurrentSurfaceTexture as Acquired, Surface};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Presented,
    /// 隠れているか、作り直しの途中。次のフレームで、また試す。
    Skipped,
    /// 描く先を失った。[`Screen::replace_surface`] で渡し直す。
    Lost,
}

pub struct Screen {
    ctx: Context,
    gpu: Renderer,
    surface: Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    suspended: bool,
    stale: bool,
    presented: u64,
    stats: crate::gpu::Stats,
    pacing_millihertz: Option<u32>,
}
impl Screen {
    pub fn new(
        ctx: Context,
        surface: Surface<'static>,
        models: Models,
        (w, h): (u32, u32),
    ) -> Result<Self, String> {
        let config = ctx.configure(&surface, w.max(1), h.max(1))?;
        let gpu = Renderer::new(&ctx, config.format, config.width, config.height, models);
        Ok(Self {
            ctx,
            gpu,
            surface,
            config,
            suspended: w == 0 || h == 0,
            stale: false,
            presented: 0,
            stats: crate::gpu::Stats::default(),
            pacing_millihertz: None,
        })
    }
    /// 画面に出したフレームの数。
    pub fn presented(&self) -> u64 {
        self.presented
    }
    /// 開発用パネルと試走に同じ数を渡す。時刻の処理は走行計算の外に置く。
    pub fn observe(&self, play: &Play) -> serde_json::Value {
        let mut state = play.observe();
        self.stats.append(&mut state);
        state["frame"] = self.presented().into();
        state["width"] = self.config.width.into();
        state["height"] = self.config.height.into();
        state["pacingLimitHz"] = self.pacing_limit_hz().into();
        state
    }
    pub fn stats(&self) -> crate::gpu::Stats {
        self.stats
    }
    pub fn supports_bc(&self) -> bool {
        self.ctx
            .device
            .features()
            .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
    }
    pub fn wants_hi(&self) -> bool {
        self.gpu.wants_hi()
    }
    pub fn load_expedition(
        &mut self,
        play: &mut Play,
        ancient: &[u8],
        buddy: &[u8],
    ) -> Result<(), String> {
        self.gpu.load_expedition(&self.ctx, play, ancient, buddy)
    }
    pub fn upgrade_expedition(&mut self, ancient: &[u8], buddy: &[u8]) -> Result<(), String> {
        self.gpu.upgrade_expedition(&self.ctx, ancient, buddy)
    }
    pub fn load_night(&mut self, play: &mut Play, car: &[u8], era: &[u8]) -> Result<(), String> {
        self.gpu.load_night(&self.ctx, play, car, era)
    }
    pub fn upgrade_night(&mut self, car: &[u8], era: &[u8]) -> Result<(), String> {
        self.gpu.upgrade_night(&self.ctx, car, era)
    }
    pub fn replace_models(&mut self, models: Models) {
        self.gpu.replace_models(&self.ctx.device, models);
    }
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }
    /// 測定用。表示の順番を待たず、垂直帰線で一番新しい絵を出す。
    #[cfg(not(target_arch = "wasm32"))]
    pub fn measure_mailbox(&mut self) -> Result<(), String> {
        if !self
            .surface
            .get_capabilities(&self.ctx.adapter)
            .present_modes
            .contains(&wgpu::PresentMode::Mailbox)
        {
            return Err("この画面は Mailbox に対応していません".into());
        }
        self.config.present_mode = wgpu::PresentMode::Mailbox;
        self.surface.configure(&self.ctx.device, &self.config);
        Ok(())
    }
    pub fn present_mode(&self) -> wgpu::PresentMode {
        self.config.present_mode
    }
    pub fn pacing_limit_hz(&self) -> Option<f64> {
        self.pacing_millihertz.map(|rate| f64::from(rate) / 1000.)
    }
    /// 高い更新率では表示時刻に近い絵を選び、計測専用の指定だけ上限を外す。
    #[cfg(not(target_arch = "wasm32"))]
    pub fn desktop_pacing(&mut self, refresh: Option<u32>, uncapped: bool) -> Option<u32> {
        if uncapped {
            self.pacing_millihertz = None;
            return None;
        }
        let supports = self
            .surface
            .get_capabilities(&self.ctx.adapter)
            .present_modes
            .contains(&wgpu::PresentMode::Mailbox);
        let rate = desktop_pacing_rate(refresh, supports, uncapped);
        let mode = if rate.is_some() {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::AutoVsync
        };
        if mode != self.config.present_mode {
            self.config.present_mode = mode;
            if !self.suspended {
                self.surface.configure(&self.ctx.device, &self.config);
            }
        }
        self.pacing_millihertz = rate;
        rate
    }
    pub fn adapter(&self) -> String {
        self.ctx.describe()
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        self.suspended = w == 0 || h == 0;
        if self.suspended {
            return;
        }
        let (w, h) = self.ctx.fit(w, h);
        if !self.stale && self.size() == (w, h) {
            return;
        }
        (self.config.width, self.config.height) = (w, h);
        self.surface.configure(&self.ctx.device, &self.config);
        self.gpu.resize(&self.ctx.device, w, h);
        self.stale = false;
    }
    pub fn replace_surface(&mut self, surface: Surface<'static>) {
        self.surface = surface;
        self.surface.configure(&self.ctx.device, &self.config);
        self.stale = false;
    }
    pub fn frame(&mut self, play: &mut Play, dt: f32) -> Result<Shown, String> {
        let start = cpu_time();
        play.advance(dt);
        let update = (cpu_time() - start).max(0.);
        if self.suspended {
            return Ok(Shown::Skipped);
        }
        if self.stale {
            self.resize(self.config.width, self.config.height);
        }
        let target = match self.surface.get_current_texture() {
            Acquired::Success(t) => t,
            Acquired::Suboptimal(t) => {
                self.stale = true;
                t
            }
            Acquired::Occluded | Acquired::Timeout => return Ok(Shown::Skipped),
            Acquired::Outdated => {
                self.stale = true;
                return Ok(Shown::Skipped);
            }
            Acquired::Lost => return Ok(Shown::Lost),
            Acquired::Validation => return Err("描く先を取るときに、GPU の検査で失敗した".into()),
        };
        let view = target.texture.create_view(&Default::default());
        let aspect = self.config.width as f32 / self.config.height as f32;
        let begin = cpu_time();
        let picture = play.picture(aspect);
        let selected = cpu_time();
        self.stats = self.gpu.render(&self.ctx, &view, &picture);
        self.stats.interval_ms = f64::from(dt) * 1000.;
        self.stats.update_ms = update;
        self.stats.picture_ms = (selected - begin).max(0.);
        self.stats.commands_ms = (cpu_time() - selected).max(0.);
        self.ctx.queue.present(target);
        self.presented += 1;
        Ok(Shown::Presented)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn desktop_pacing_rate(refresh: Option<u32>, mailbox: bool, uncapped: bool) -> Option<u32> {
    refresh
        .filter(|rate| *rate >= 90_000 && mailbox && !uncapped)
        .map(|rate| rate.min(165_000))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod pacing_tests {
    use super::*;
    #[test]
    fn high_refresh_requires_mailbox_and_caps_the_real_refresh() {
        assert_eq!(
            desktop_pacing_rate(Some(144_000), true, false),
            Some(144_000)
        );
        assert_eq!(
            desktop_pacing_rate(Some(239_760), true, false),
            Some(165_000)
        );
        assert_eq!(desktop_pacing_rate(Some(89_999), true, false), None);
        assert_eq!(desktop_pacing_rate(Some(60_000), true, false), None);
        assert_eq!(desktop_pacing_rate(Some(165_000), false, false), None);
        assert_eq!(desktop_pacing_rate(None, true, false), None);
        assert_eq!(desktop_pacing_rate(Some(165_000), true, true), None);
    }
}

/// ミリ秒の単調時計。Web で Instant は使わない。
pub fn cpu_time() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.performance())
            .map_or(0., |p| p.now())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        static BEGIN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        BEGIN
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_secs_f64()
            * 1000.
    }
}
