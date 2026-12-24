//! 深度はその場で読み、MSAA の解決先だけを持つ。鏡に鏡を映さない。
use super::*;
use wgpu::BindingResource::Sampler;
type Size = (u32, u32);
const IMAGE: Usage = Usage::RENDER_ATTACHMENT.union(Usage::TEXTURE_BINDING);

fn texture(
    d: &Device,
    name: &str,
    (width, height): Size,
    format: Format,
    layers: u32,
    samples: u32,
) -> wgpu::Texture {
    d.create_texture(&wgpu::TextureDescriptor {
        label: Some(name),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: IMAGE,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}
pub(super) struct Targets {
    pub shadows: Vec<View>,
    pub mirror: View,
    pub mirror_depth: View,
    pub lighting: BindGroup,
    array: View,
    compare: wgpu::Sampler,
    pub mirror_lighting: BindGroup,
    pub color: Option<View>,
    pub depth: Option<View>,
    pub sharp: Option<View>,
    pub motion: Option<BindGroup>,
    pub bytes: u64,
}
impl Targets {
    pub(super) fn environment(
        &self,
        d: &Device,
        pipes: &pipeline::Pipes,
        cube: &View,
    ) -> BindGroup {
        bind(
            d,
            &pipes.layouts.light,
            &[
                Image(&self.array),
                Sampler(&self.compare),
                Image(cube),
                Image(&self.mirror),
            ],
        )
    }
    pub fn new(
        d: &Device,
        main: &super::super::Targets,
        pipes: &pipeline::Pipes,
        cube: &View,
        s: Settings,
    ) -> Self {
        let side = s.map_size();
        let layers = s.cascades();
        let shadow = texture(d, "cascades", (side, side), DEPTH, layers, 1);
        let shadows = (0..layers)
            .map(|i| {
                shadow.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: i,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let array = shadow.create_view(&Default::default());
        let compare = d.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let (w, h) = main.size;
        let half = if s.mirror {
            (w.div_ceil(2), h.div_ceil(2))
        } else {
            (1, 1)
        };
        let mirror = canvas(d, "reflected shops", half, HDR);
        let mirror_depth = canvas(d, "reflected depth", half, DEPTH);
        let blank = canvas(d, "no reflection", (1, 1), HDR);
        let lighting = |view| {
            bind(
                d,
                &pipes.layouts.light,
                &[Image(&array), Sampler(&compare), Image(cube), Image(view)],
            )
        };
        let create = |name, format| {
            texture(d, name, main.size, format, 1, s.samples).create_view(&Default::default())
        };
        let color = (s.samples > 1).then(|| create("4x street", HDR));
        let depth = (s.samples > 1).then(|| create("4x depth", DEPTH));
        let sharp = s.blur.then(|| canvas(d, "sharp street", main.size, HDR));
        let motion = sharp.as_ref().map(|image| {
            bind(
                d,
                &pipes.layouts.motion,
                &[
                    Image(image),
                    Image(depth.as_ref().or(main.depth.as_ref()).unwrap()),
                ],
            )
        });
        let ms = if s.samples > 1 { s.samples * 12 } else { 0 };
        let bytes = u64::from(side * side * layers * 4)
            + u64::from(half.0 * half.1) * 12
            + 8
            + u64::from(w * h) * u64::from(ms + if s.blur { 8 } else { 0 });
        Self {
            shadows,
            lighting: lighting(&mirror),
            mirror_lighting: lighting(&blank),
            array,
            compare,
            mirror,
            mirror_depth,
            color,
            depth,
            sharp,
            motion,
            bytes,
        }
    }
}

pub(super) struct CameraBuffer {
    pub data: Buffer,
    pub group: BindGroup,
}
impl CameraBuffer {
    pub fn new(d: &Device, layout: &wgpu::BindGroupLayout, linear: &wgpu::Sampler) -> Self {
        let data = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("night camera"),
            size: size_of::<frame::Uniform>() as u64,
            usage: Use::UNIFORM | Use::COPY_DST,
            mapped_at_creation: false,
        });
        let region = |offset, size| {
            wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &data,
                offset,
                size: wgpu::BufferSize::new(size),
            })
        };
        let group = bind(
            d,
            layout,
            &[
                region(0, 256),
                Sampler(linear),
                region(256, size_of::<frame::Light>() as u64),
            ],
        );
        Self { data, group }
    }
}

pub(super) fn pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    label: &str,
    color: Option<&View>,
    depth: Option<&View>,
    resolve: Option<&View>,
    timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
) -> wgpu::RenderPass<'a> {
    let colors = [color.map(|view| wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: resolve,
        ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            store: if resolve.is_some() {
                wgpu::StoreOp::Discard
            } else {
                wgpu::StoreOp::Store
            },
        },
    })];
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: if color.is_some() { &colors } else { &[] },
        depth_stencil_attachment: depth.map(|view| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.),
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        timestamp_writes: timestamps,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}
