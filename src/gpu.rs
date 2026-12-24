//! 描く段。影 → 本描画(HDR)→ にじみ → 仕上げ。WebGPU、DX12、Vulkan で同じ物が動く。
use crate::{
    scene::{Batch, Globals, Instance, Models, Part, Picture},
    view,
};
use wgpu::{
    BindGroup, BindingResource::TextureView as Image, Buffer, BufferUsages as Use, Device,
    TextureFormat as Format, TextureUsages as Usage, TextureView as View, util::DeviceExt,
};
mod layout;
mod live;
mod material;
mod night;
mod timing;
pub(crate) mod tunnel;
use layout::{Layouts, Pipelines, bind};

const HDR: Format = Format::Rgba16Float;
const DEPTH: Format = Format::Depth32Float;
/// 仕上げの明るさの倍率。
const EXPOSURE: f32 = 0.85;

pub struct Context {
    pub device: Device,
    pub queue: wgpu::Queue,
    pub adapter: wgpu::Adapter,
}
impl Context {
    pub async fn request(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, String> {
        Self::request_power(instance, surface, false).await
    }
    pub async fn request_power(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        integrated: bool,
    ) -> Result<Self, String> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: if integrated {
                    wgpu::PowerPreference::LowPower
                } else {
                    wgpu::PowerPreference::HighPerformance
                },
                compatible_surface: surface,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .map_err(|e| e.to_string())?;
        // 機能は、あとから足せない。段ごとの時間の測定は、使える機器でだけ要求する。
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("pr88"),
                required_features: adapter.features()
                    & (wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TEXTURE_COMPRESSION_BC),
                ..Default::default()
            })
            .await
            .map_err(|e| e.to_string())?;
        Ok(Self {
            device,
            queue,
            adapter,
        })
    }
    /// GPU の名前と、使っている API。ブラウザは名前を教えないことがあり、そのときは API だけ。
    pub fn describe(&self) -> String {
        let info = self.adapter.get_info();
        if info.name.is_empty() {
            format!("{:?}", info.backend)
        } else {
            format!("{} / {:?}", info.name, info.backend)
        }
    }
    /// 段ごとの GPU の時間を測れるか。
    pub fn can_time(&self) -> bool {
        self.device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
    }
    /// 機器が作れる大きさに収める。
    pub fn fit(&self, w: u32, h: u32) -> (u32, u32) {
        let most = self.device.limits().max_texture_dimension_2d;
        (w.min(most), h.min(most))
    }
    pub fn configure(
        &self,
        surface: &wgpu::Surface<'_>,
        w: u32,
        h: u32,
    ) -> Result<wgpu::SurfaceConfiguration, String> {
        let (w, h) = self.fit(w, h);
        let formats = surface.get_capabilities(&self.adapter).formats;
        let mut config = surface
            .get_default_config(&self.adapter, w, h)
            .ok_or("この GPU では、画面に描けない")?;
        if let Some(format) = formats.iter().find(|f| !f.has_srgb_suffix()) {
            config.format = *format;
        }
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&self.device, &config);
        Ok(config)
    }
}
pub fn instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
}
pub fn target(
    d: &Device,
    label: &str,
    (width, height): (u32, u32),
    format: Format,
    usage: Usage,
) -> wgpu::Texture {
    d.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}
fn canvas(d: &Device, label: &str, size: (u32, u32), format: Format) -> View {
    let usage = Usage::RENDER_ATTACHMENT | Usage::TEXTURE_BINDING;
    target(d, label, size, format, usage).create_view(&Default::default())
}
fn instance_buffer(d: &Device, count: usize) -> Buffer {
    d.create_buffer(&wgpu::BufferDescriptor {
        label: Some("instances"),
        size: (count * size_of::<Instance>()) as u64,
        usage: Use::VERTEX | Use::COPY_DST,
        mapped_at_creation: false,
    })
}

/// 画面の大きさで変わる、描く先。
struct Targets {
    size: (u32, u32),
    color: View,
    depth: Option<View>,
    glow: View,
    scratch: View,
    from_color: BindGroup,
    from_glow: BindGroup,
    from_scratch: BindGroup,
    combined: BindGroup,
}
impl Targets {
    fn new(d: &Device, l: &Layouts, (w, h): (u32, u32)) -> Self {
        let small = (w.div_ceil(4), h.div_ceil(4));
        let color = canvas(d, "color", (w, h), HDR);
        let glow = canvas(d, "glow", small, HDR);
        let scratch = canvas(d, "glow scratch", small, HDR);
        let two = |a, b| bind(d, &l.two, &[Image(a), Image(b)]);
        Self {
            size: (w, h),
            from_color: two(&color, &color),
            from_glow: two(&glow, &glow),
            from_scratch: two(&scratch, &scratch),
            combined: two(&color, &glow),
            depth: Some(canvas(d, "depth", (w, h), DEPTH)),
            color,
            glow,
            scratch,
        }
    }
}

/// 1フレームに描いた数。
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub night: bool,
    pub avatar: bool,
    pub ancient: bool,
    pub extras_hi: bool,
    pub warp: bool,
    pub prop_triangles: u32,
    pub avatar_triangles: u32,
    pub hi: bool,
    pub reflection: bool,
    pub main_draws: u32,
    /// 本画面の車だけ。影や反射に描いた分、小窓、相棒は含めない。
    pub car_triangles: u32,
    pub texture_bytes: u64,
    pub geometry_bytes: u64,
    pub target_bytes: u64,
    pub gpu_stages_ms: Option<[f64; 4]>,
    pub draws: u32,
    pub triangles: u32,
    /// 影、本描画、明るい所、横ぼかし、縦ぼかし、仕上げの順。ミリ秒。
    pub gpu_pass_ms: Option<[f64; 6]>,
    /// LIVE のカメラと合成。既存の6段とは別に測る。
    pub live_gpu_ms: Option<f64>,
    /// 本体が確保した画像とバッファの概算。ドライバーの管理領域は含まない。
    pub gpu_bytes: u64,
    pub interval_ms: f64,
    pub update_ms: f64,
    pub picture_ms: f64,
    pub commands_ms: f64,
}

impl Stats {
    pub fn append(&self, state: &mut serde_json::Value) {
        state["night"] = self.night.into();
        state["avatar"] = self.avatar.into();
        state["ancientScenery"] = self.ancient.into();
        state["extraHi"] = self.extras_hi.into();
        state["warpDrawn"] = self.warp.into();
        state["propTriangles"] = self.prop_triangles.into();
        state["avatarTriangles"] = self.avatar_triangles.into();
        state["hi"] = self.hi.into();
        state["reflection"] = self.reflection.into();
        state["mainDraws"] = self.main_draws.into();
        state["carTriangles"] = self.car_triangles.into();
        state["textureBytes"] = self.texture_bytes.into();
        state["geometryBytes"] = self.geometry_bytes.into();
        state["targetBytes"] = self.target_bytes.into();
        state["gpuStagesMs"] = self.gpu_stages_ms.into();
        state["intervalMs"] = self.interval_ms.into();
        state["updateMs"] = self.update_ms.into();
        state["pictureMs"] = self.picture_ms.into();
        state["commandsMs"] = self.commands_ms.into();
        state["cpuMs"] = (self.update_ms + self.picture_ms + self.commands_ms).into();
        state["gpuPassMs"] = self.gpu_pass_ms.into();
        state["liveGpuMs"] = self.live_gpu_ms.into();
        state["gpuMs"] = self.gpu_pass_ms.map(|p| p.iter().sum::<f64>()).into();
        state["gpuBytes"] = self.gpu_bytes.into();
        state["draws"] = self.draws.into();
        state["triangles"] = self.triangles.into();
    }
}

pub struct Renderer {
    night: Option<Box<night::Night>>,
    live: live::Inset,
    timing: timing::Timing,
    tunnel: tunnel::Tunnel,
    overlay: crate::hud::Overlay,
    layouts: Layouts,
    pipes: Pipelines,
    targets: Targets,
    globals: Buffer,
    common: BindGroup,
    shadow: View,
    compare: wgpu::Sampler,
    lighting: BindGroup,
    vertices: Buffer,
    indices: Buffer,
    parts: Vec<Part>,
    instances: Buffer,
    items: Vec<Instance>,
    batches: Vec<Batch>,
    srgb: bool,
}
impl Renderer {
    /// `output` は、仕上げの絵を書く先の形式。
    pub fn new(ctx: &Context, output: Format, w: u32, h: u32, models: Models) -> Self {
        let d = &ctx.device;
        let layouts = Layouts::new(d);
        let globals = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene"),
            size: size_of::<Globals>() as u64,
            usage: Use::UNIFORM | Use::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = |compare| {
            d.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                compare,
                ..Default::default()
            })
        };
        let linear = sampler(None);
        let compare = sampler(Some(wgpu::CompareFunction::LessEqual));
        let common = bind(
            d,
            &layouts.common,
            &[
                globals.as_entire_binding(),
                wgpu::BindingResource::Sampler(&linear),
            ],
        );
        let shadow = canvas(d, "shadow", (view::SHADE_SIZE, view::SHADE_SIZE), DEPTH);
        let lighting = bind(
            d,
            &layouts.shadow,
            &[Image(&shadow), wgpu::BindingResource::Sampler(&compare)],
        );
        let filled = |label, usage, contents| {
            d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                usage,
                contents,
            })
        };
        Self {
            night: None,
            live: live::Inset::new(ctx, &layouts, &linear, &compare),
            timing: timing::Timing::new(ctx),
            tunnel: tunnel::Tunnel::new(d),
            overlay: crate::hud::Overlay::new(d, output),
            pipes: Pipelines::new(d, &layouts, output),
            targets: Targets::new(d, &layouts, (w, h)),
            layouts,
            globals,
            common,
            shadow,
            compare,
            lighting,
            vertices: filled(
                "vertices",
                Use::VERTEX,
                bytemuck::cast_slice(&models.vertices),
            ),
            indices: filled("indices", Use::INDEX, bytemuck::cast_slice(&models.indices)),
            parts: models.parts,
            instances: instance_buffer(d, 256),
            items: Vec::new(),
            batches: Vec::new(),
            srgb: output.has_srgb_suffix(),
        }
    }
    pub fn resize(&mut self, d: &Device, w: u32, h: u32) {
        if w != 0 && h != 0 && self.targets.size != (w, h) {
            self.targets = Targets::new(d, &self.layouts, (w, h));
            if let Some(n) = &mut self.night {
                n.resize(d, &self.targets);
                self.share_shadow(d);
            }
        }
    }
    /// 形の一覧だけを入れ替える。パイプライン、画面、計測は使い続ける。
    pub fn replace_models(&mut self, d: &Device, models: Models) {
        let filled = |label, usage, contents| {
            d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                usage,
                contents,
            })
        };
        self.vertices = filled(
            "vertices",
            Use::VERTEX,
            bytemuck::cast_slice(&models.vertices),
        );
        self.indices = filled("indices", Use::INDEX, bytemuck::cast_slice(&models.indices));
        self.parts = models.parts;
        self.live.invalidate();
    }
    /// 夜景と通常コースを同時に描くことはない。影の最初の1面を両方で使う。
    fn share_shadow(&mut self, d: &Device) {
        let n = self.night.as_ref().unwrap();
        self.shadow = n.first_shadow();
        self.lighting = bind(
            d,
            &self.layouts.shadow,
            &[
                Image(&self.shadow),
                wgpu::BindingResource::Sampler(&self.compare),
            ],
        );
        if n.has_multisample_depth() {
            self.targets.depth = None;
        }
    }
    fn prepare_depth(&mut self, d: &Device) {
        self.targets
            .depth
            .get_or_insert_with(|| canvas(d, "depth", self.targets.size, DEPTH));
    }
    pub fn load_night(
        &mut self,
        ctx: &Context,
        play: &mut crate::play::Play,
        car: &[u8],
        era: &[u8],
    ) -> Result<(), String> {
        self.prepare_depth(&ctx.device);
        let night = night::Night::new(self, ctx, play.visual(), car, era)?;
        self.night = Some(Box::new(night));
        self.share_shadow(&ctx.device);
        self.live.invalidate();
        play.enable_night();
        Ok(())
    }
    pub fn load_expedition(
        &mut self,
        ctx: &Context,
        play: &mut crate::play::Play,
        ancient: &[u8],
        model: &[u8],
    ) -> Result<(), String> {
        self.night
            .as_mut()
            .ok_or("先に車と街を読み込んでください")?
            .expedition(ctx, play, ancient, model)?;
        self.live.invalidate();
        Ok(())
    }
    pub fn upgrade_expedition(
        &mut self,
        ctx: &Context,
        ancient: &[u8],
        model: &[u8],
    ) -> Result<(), String> {
        self.night
            .as_mut()
            .ok_or("先に車と街を読み込んでください")?
            .details(ctx, ancient, model)
    }
    pub fn wants_hi(&self) -> bool {
        self.night.as_ref().is_some_and(|n| n.wants_hi())
    }
    pub fn upgrade_night(&mut self, ctx: &Context, car: &[u8], era: &[u8]) -> Result<(), String> {
        self.night
            .as_mut()
            .ok_or("基本の画像がありません")?
            .upgrade(ctx, car, era)
    }
    fn target_bytes(&self) -> u64 {
        let (w, h) = self.targets.size;
        let shared = self.shadow.texture().depth_or_array_layers() > 1;
        u64::from(w) * u64::from(h) * (8 + 4 * u64::from(self.targets.depth.is_some()))
            + u64::from(w.div_ceil(4)) * u64::from(h.div_ceil(4)) * 16
            + if shared {
                0
            } else {
                u64::from(view::SHADE_SIZE).pow(2) * 4
            }
            + live::TARGET_BYTES
    }
    fn allocated_bytes(&self) -> u64 {
        self.target_bytes()
            + self.vertices.size()
            + self.indices.size()
            + self.instances.size()
            + self.globals.size()
            + self.overlay.allocated_bytes()
            + self.timing.bytes()
            + self.live.buffer_bytes()
    }
    fn draw_models(&self, pass: &mut wgpu::RenderPass<'_>, shadow: bool, stats: &mut Stats) {
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_vertex_buffer(1, self.instances.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for batch in &self.batches {
            let part = &self.parts[batch.model.0];
            if batch.transparent || (shadow && !part.shadow) {
                continue;
            }
            pass.draw_indexed(part.indices.clone(), 0, batch.instances.clone());
            stats.draws += 1;
            stats.triangles += (part.indices.len() * batch.instances.len() / 3) as u32;
        }
    }
    pub fn render(&mut self, ctx: &Context, output: &View, picture: &Picture<'_>) -> Stats {
        self.timing.collect(ctx);
        let timed_slot = self.timing.free();
        let mut timed_pass = 0;
        let (w, h) = (self.targets.size.0 as f32, self.targets.size.1 as f32);
        if let Some(warp) = picture.warp {
            self.tunnel.upload(&ctx.queue, warp, self.targets.size);
        }
        let camera = &picture.camera;
        let globals = Globals {
            vp: camera.view,
            inv: camera.view.inverse(),
            shade: view::shade(picture.focus),
            eye: camera.eye.extend(picture.time),
            sun: view::sun().extend(0.),
            size: glam::Vec4::new(w, h, 1. / w, 1. / h),
            film: glam::Vec4::new(
                EXPOSURE,
                f32::from(self.srgb),
                picture.flash,
                if picture.hud.gentle {
                    1.
                } else if picture.warp.is_none()
                    && !picture.photo
                    && matches!(picture.hud.scene, crate::hud::Scene::Drive)
                {
                    -((picture.hud.mph as f32 - 79.) / 10.).clamp(0., 1.)
                } else {
                    0.
                },
            ),
        };
        picture.stage.gather(&mut self.items, &mut self.batches);
        let bytes: &[u8] = bytemuck::cast_slice(&self.items);
        if bytes.len() as u64 > self.instances.size() {
            self.instances = instance_buffer(&ctx.device, self.items.len().next_power_of_two());
        }
        ctx.queue.write_buffer(&self.instances, 0, bytes);
        if picture.night.is_some()
            && let Some(mut n) = self.night.take()
        {
            if n.has_multisample_depth() {
                self.targets.depth = None;
            }
            let result = n.render(self, ctx, output, picture, globals);
            self.night = Some(n);
            return result;
        }
        if let Some(n) = &mut self.night {
            n.reset();
            self.prepare_depth(&ctx.device);
        }
        ctx.queue
            .write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));

        let mut encoder = ctx.device.create_command_encoder(&Default::default());
        let mut stats = Stats {
            warp: picture.warp.is_some(),
            ..Stats::default()
        };
        self.live.update(
            ctx,
            &mut encoder,
            picture.live.as_ref(),
            picture.time,
            &self.pipes,
            &self.vertices,
            &self.indices,
            &self.parts,
            &mut stats,
        );
        let mut pass = |label: &str,
                        color: Option<&View>,
                        depth: Option<&View>,
                        draw: &mut dyn FnMut(&mut wgpu::RenderPass<'_>)| {
            let attachments = [color.map(|view| wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })];
            let mut r = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: if color.is_some() { &attachments } else { &[] },
                depth_stencil_attachment: depth.map(|view| {
                    wgpu::RenderPassDepthStencilAttachment {
                        view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.),
                            // あとで読む深度は、影だけ。
                            store: if color.is_none() {
                                wgpu::StoreOp::Store
                            } else {
                                wgpu::StoreOp::Discard
                            },
                        }),
                        stencil_ops: None,
                    }
                }),
                timestamp_writes: self.timing.writes(timed_slot, timed_pass),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            timed_pass += 1;
            r.set_bind_group(0, &self.common, &[]);
            draw(&mut r);
        };
        let t = &self.targets;
        pass("shadow", None, Some(&self.shadow), &mut |r| {
            r.set_pipeline(&self.pipes.shadow);
            self.draw_models(r, true, &mut stats);
        });
        pass("scene", Some(&t.color), t.depth.as_ref(), &mut |r| {
            r.set_bind_group(1, &self.lighting, &[]);
            r.set_pipeline(&self.pipes.plain);
            self.draw_models(r, false, &mut stats);
            if picture.warp.is_some() {
                self.tunnel.draw(r, 1);
                r.set_bind_group(0, &self.common, &[]);
                r.set_bind_group(1, &self.lighting, &[]);
            } else {
                r.set_pipeline(&self.pipes.sky);
                r.draw(0..3, 0..1);
            }
            for batch in self.batches.iter().filter(|b| b.transparent) {
                let part = &self.parts[batch.model.0];
                if batch.depth {
                    r.set_pipeline(&self.pipes.ghost_depth);
                    r.draw_indexed(part.indices.clone(), 0, batch.instances.clone());
                    stats.draws += 1;
                    stats.triangles += (part.indices.len() * batch.instances.len() / 3) as u32;
                }
                r.set_pipeline(&self.pipes.ghost);
                r.draw_indexed(part.indices.clone(), 0, batch.instances.clone());
                stats.draws += 1;
                stats.triangles += (part.indices.len() * batch.instances.len() / 3) as u32;
            }
        });
        for (label, target, input, pipe) in [
            ("bright", &t.glow, &t.from_color, &self.pipes.bright),
            ("blur x", &t.scratch, &t.from_glow, &self.pipes.blur_x),
            ("blur y", &t.glow, &t.from_scratch, &self.pipes.blur_y),
            ("film", output, &t.combined, &self.pipes.film),
        ] {
            pass(label, Some(target), None, &mut |r| {
                r.set_pipeline(pipe);
                r.set_bind_group(1, input, &[]);
                r.draw(0..3, 0..1);
            });
        }
        if picture.live.is_some() {
            self.live.composite(
                &mut encoder,
                output,
                t.size,
                &self.common,
                &self.pipes,
                &mut stats,
            );
        }
        let hud = self
            .overlay
            .draw(&ctx.queue, &mut encoder, output, t.size, &picture.hud);
        if hud != 0 {
            stats.draws += 1;
            stats.triangles += hud;
        }
        self.timing.resolve(&mut encoder, timed_slot);
        self.live.resolve(&mut encoder, picture.live.is_some());
        ctx.queue.submit([encoder.finish()]);
        self.timing.read(timed_slot);
        self.live.submitted(picture.live.is_some());
        stats.live_gpu_ms = self.live.elapsed(picture.live.is_some());
        stats.gpu_pass_ms = self.timing.latest();
        stats.target_bytes =
            self.target_bytes() + self.night.as_ref().map_or(0, |n| n.target_bytes());
        stats.gpu_bytes = self.allocated_bytes() + self.night.as_ref().map_or(0, |n| n.allocated());
        // 空、にじみの3段、仕上げは、三角形1枚ずつ。
        stats.draws += 5;
        stats.triangles += 5;
        stats
    }
}
