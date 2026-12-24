//! 30 Hz で描き直す、助手席の専用カメラ。
use super::*;
use crate::scene::Live;

pub(super) const SIZE: u32 = 256;

pub(super) struct Inset {
    timing: timing::Timing,
    slot: Option<usize>,
    color: View,
    depth: View,
    shadow: View,
    globals: Buffer,
    common: BindGroup,
    lighting: BindGroup,
    image: BindGroup,
    instances: Buffer,
    items: Vec<Instance>,
    batches: Vec<Batch>,
    frame: Option<u64>,
}

impl Inset {
    pub fn new(
        ctx: &Context,
        l: &Layouts,
        sampler: &wgpu::Sampler,
        compare: &wgpu::Sampler,
    ) -> Self {
        let d = &ctx.device;
        let color = canvas(d, "live color", (SIZE, SIZE), HDR);
        let depth = canvas(d, "live depth", (SIZE, SIZE), DEPTH);
        let shadow = canvas(d, "live unshadowed", (1, 1), DEPTH);
        let globals = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("live scene"),
            size: size_of::<Globals>() as u64,
            usage: Use::UNIFORM | Use::COPY_DST,
            mapped_at_creation: false,
        });
        let common = bind(
            d,
            &l.common,
            &[
                globals.as_entire_binding(),
                wgpu::BindingResource::Sampler(sampler),
            ],
        );
        let lighting = bind(
            d,
            &l.shadow,
            &[Image(&shadow), wgpu::BindingResource::Sampler(compare)],
        );
        let image = bind(d, &l.two, &[Image(&color), Image(&color)]);
        Self {
            timing: timing::Timing::live(ctx),
            slot: None,
            color,
            depth,
            shadow,
            globals,
            common,
            lighting,
            image,
            instances: instance_buffer(d, 64),
            items: Vec::new(),
            batches: Vec::new(),
            frame: None,
        }
    }

    pub fn invalidate(&mut self) {
        self.frame = None;
    }

    pub fn bytes(&self) -> u64 {
        u64::from(SIZE).pow(2) * 12
            + 4
            + self.globals.size()
            + self.instances.size()
            + self.timing.bytes()
    }

    pub(super) fn refresh(
        &mut self,
        ctx: &Context,
        encoder: &mut wgpu::CommandEncoder,
        live: Option<&Live<'_>>,
    ) -> bool {
        self.timing.collect(ctx);
        self.slot = self.timing.free();
        let Some(live) = live else {
            self.invalidate();
            return false;
        };
        if self.frame == Some(live.frame) {
            // 更新しない回も計測を上書きし、前の描画時間を持ち越さない。
            drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("live cached"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.color,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: self.timing.writes(self.slot, 0),
                occlusion_query_set: None,
                multiview_mask: None,
            }));
            return false;
        }
        self.frame = Some(live.frame);
        true
    }

    pub(super) fn begin<'a>(&self, encoder: &'a mut wgpu::CommandEncoder) -> wgpu::RenderPass<'a> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("live camera"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.color,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: self.timing.writes(self.slot, 0),
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        ctx: &Context,
        encoder: &mut wgpu::CommandEncoder,
        live: Option<&Live<'_>>,
        time: f32,
        pipes: &Pipelines,
        vertices: &Buffer,
        indices: &Buffer,
        parts: &[Part],
        stats: &mut Stats,
    ) {
        if !self.refresh(ctx, encoder, live) {
            return;
        }
        let live = live.expect("refresh requires a live camera");
        live.stage.gather(&mut self.items, &mut self.batches);
        if (self.items.len() * size_of::<Instance>()) as u64 > self.instances.size() {
            self.instances = instance_buffer(&ctx.device, self.items.len().next_power_of_two());
        }
        ctx.queue
            .write_buffer(&self.instances, 0, bytemuck::cast_slice(&self.items));
        // 小窓の車は原点にある。本コースの影を読まないよう、影の投影を画面外へ置く。
        let globals = Globals {
            vp: live.camera.view,
            inv: live.camera.view.inverse(),
            shade: glam::Mat4::from_translation(glam::Vec3::new(10000., 0., 0.)),
            eye: live.camera.eye.extend(time),
            sun: view::sun().extend(0.),
            size: glam::Vec4::new(SIZE as f32, SIZE as f32, 1. / SIZE as f32, 1. / SIZE as f32),
            film: glam::Vec4::new(EXPOSURE, 0., 0., 0.),
        };
        ctx.queue
            .write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("live unshadowed clear"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.shadow,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        }));
        let mut pass = self.begin(encoder);
        pass.set_bind_group(0, &self.common, &[]);
        pass.set_bind_group(1, &self.lighting, &[]);
        pass.set_pipeline(&pipes.plain);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_vertex_buffer(1, self.instances.slice(..));
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        for batch in &self.batches {
            if batch.transparent {
                continue;
            }
            let part = &parts[batch.model.0];
            pass.draw_indexed(part.indices.clone(), 0, batch.instances.clone());
            stats.draws += 1;
            stats.triangles += (part.indices.len() * batch.instances.len() / 3) as u32;
        }
        pass.set_pipeline(&pipes.sky);
        pass.draw(0..3, 0..1);
        stats.draws += 1;
        stats.triangles += 1;
    }

    pub fn composite(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: &View,
        size: (u32, u32),
        common: &BindGroup,
        pipes: &Pipelines,
        stats: &mut Stats,
    ) {
        let [x, y, edge] = rectangle(size);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("live inset"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: self.timing.writes(self.slot, 1),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&pipes.live);
        pass.set_bind_group(0, common, &[]);
        pass.set_bind_group(1, &self.image, &[]);
        pass.set_viewport(x, y, edge, edge, 0., 1.);
        pass.draw(0..3, 0..1);
        stats.draws += 1;
        stats.triangles += 1;
    }

    pub fn resolve(&self, encoder: &mut wgpu::CommandEncoder, visible: bool) {
        if visible {
            self.timing.resolve(encoder, self.slot);
        }
    }
    pub fn submitted(&self, visible: bool) {
        if visible {
            self.timing.read(self.slot);
        }
    }
    pub fn elapsed(&self, visible: bool) -> Option<f64> {
        visible
            .then(|| self.timing.latest().map(|v| v.iter().sum()))
            .flatten()
    }
}

fn rectangle((w, h): (u32, u32)) -> [f32; 3] {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    crate::scene::live_rect(w, h)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inset_is_square_and_inside_landscape_portrait_and_tiny_screens() {
        for size in [(1280, 720), (360, 800), (1, 1), (16, 4096), (4096, 16)] {
            let [x, y, s] = rectangle(size);
            assert!(s > 0. && x >= 0. && y >= 0.);
            assert!(x + s <= size.0 as f32 && y + s <= size.1 as f32);
        }
        for (a, b) in rectangle((1280, 720))
            .into_iter()
            .zip([1096.4, 529.2, 158.4])
        {
            assert!((a - b).abs() < 0.001);
        }
    }
}
