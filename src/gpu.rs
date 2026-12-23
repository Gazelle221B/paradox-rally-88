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
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: surface,
                force_fallback_adapter: false,
            })
            .await
            .map_err(|e| e.to_string())?;
        // 機能は、あとから足せない。段ごとの時間の測定は、使える機器でだけ要求する。
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("pr88"),
                required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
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
        if let Some(format) = formats.iter().find(|f| !f.is_srgb()) {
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
    depth: View,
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
            depth: canvas(d, "depth", (w, h), DEPTH),
            color,
            glow,
            scratch,
        }
    }
}

/// 1フレームに描いた数。
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub draws: u32,
    pub triangles: u32,
}

pub struct Renderer {
    overlay: crate::hud::Overlay,
    layouts: Layouts,
    pipes: Pipelines,
    targets: Targets,
    globals: Buffer,
    common: BindGroup,
    shadow: View,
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
            overlay: crate::hud::Overlay::new(d, output),
            pipes: Pipelines::new(d, &layouts, output),
            targets: Targets::new(d, &layouts, (w, h)),
            layouts,
            globals,
            common,
            shadow,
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
            srgb: output.is_srgb(),
        }
    }
    pub fn resize(&mut self, d: &Device, w: u32, h: u32) {
        if w != 0 && h != 0 && self.targets.size != (w, h) {
            self.targets = Targets::new(d, &self.layouts, (w, h));
        }
    }
    fn draw_models(&self, pass: &mut wgpu::RenderPass<'_>, shadow: bool, stats: &mut Stats) {
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_vertex_buffer(1, self.instances.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for batch in &self.batches {
            let part = &self.parts[batch.model.0];
            if shadow && !part.shadow {
                continue;
            }
            pass.draw_indexed(part.indices.clone(), 0, batch.instances.clone());
            stats.draws += 1;
            stats.triangles += (part.indices.len() * batch.instances.len() / 3) as u32;
        }
    }
    pub fn render(&mut self, ctx: &Context, output: &View, picture: &Picture<'_>) -> Stats {
        let (w, h) = (self.targets.size.0 as f32, self.targets.size.1 as f32);
        let camera = &picture.camera;
        let globals = Globals {
            vp: camera.view,
            inv: camera.view.inverse(),
            shade: view::shade(picture.focus),
            eye: camera.eye.extend(picture.time),
            sun: view::sun().extend(0.),
            size: glam::Vec4::new(w, h, 1. / w, 1. / h),
            film: glam::Vec4::new(EXPOSURE, if self.srgb { 1. } else { 0. }, 0., 0.),
        };
        picture.stage.gather(&mut self.items, &mut self.batches);
        let bytes: &[u8] = bytemuck::cast_slice(&self.items);
        if bytes.len() as u64 > self.instances.size() {
            self.instances = instance_buffer(&ctx.device, self.items.len().next_power_of_two());
        }
        ctx.queue
            .write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        ctx.queue.write_buffer(&self.instances, 0, bytes);

        let mut encoder = ctx.device.create_command_encoder(&Default::default());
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
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            r.set_bind_group(0, &self.common, &[]);
            draw(&mut r);
        };
        let mut stats = Stats::default();
        let t = &self.targets;
        pass("shadow", None, Some(&self.shadow), &mut |r| {
            r.set_pipeline(&self.pipes.shadow);
            self.draw_models(r, true, &mut stats);
        });
        pass("scene", Some(&t.color), Some(&t.depth), &mut |r| {
            r.set_bind_group(1, &self.lighting, &[]);
            r.set_pipeline(&self.pipes.plain);
            self.draw_models(r, false, &mut stats);
            r.set_pipeline(&self.pipes.sky);
            r.draw(0..3, 0..1);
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
        let hud = self
            .overlay
            .draw(&ctx.queue, &mut encoder, output, t.size, &picture.hud);
        if hud != 0 {
            stats.draws += 1;
            stats.triangles += hud;
        }
        ctx.queue.submit([encoder.finish()]);
        // 空、にじみの3段、仕上げは、三角形1枚ずつ。
        stats.draws += 5;
        stats.triangles += 5;
        stats
    }
}
