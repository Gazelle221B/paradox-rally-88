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
        })
    }
    /// 画面に出したフレームの数。
    pub fn presented(&self) -> u64 {
        self.presented
    }
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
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
    pub fn frame(&mut self, play: &mut Play) -> Result<Shown, String> {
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
        self.gpu.render(&self.ctx, &view, &play.picture(aspect));
        target.present();
        self.presented += 1;
        Ok(Shown::Presented)
    }
}
