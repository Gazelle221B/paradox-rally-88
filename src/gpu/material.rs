//! 圧縮済みの材質を GPU に載せる。基本の mip だけを見せ、詳細の到着後に表示範囲を広げる。
use super::Context;
use pak::art::{self, Array, Art, Group, Material};
use wgpu::util::DeviceExt;

const TABLE_BYTES: u64 = 8192;
pub(super) fn layout(d: &wgpu::Device) -> wgpu::BindGroupLayout {
    let mut entries = vec![wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }];
    for binding in 1..=3 {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2Array,
                multisampled: false,
            },
            count: None,
        });
    }
    entries.push(wgpu::BindGroupLayoutEntry {
        binding: 4,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: wgpu::BufferSize::new(TABLE_BYTES),
        },
        count: None,
    });
    d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("material arrays"),
        entries: &entries,
    })
}
fn format(a: Array, srgb: bool) -> wgpu::TextureFormat {
    match (a.format, srgb) {
        (art::BC1, true) => wgpu::TextureFormat::Bc1RgbaUnormSrgb,
        (art::BC1, false) => wgpu::TextureFormat::Bc1RgbaUnorm,
        (art::BC5, _) => wgpu::TextureFormat::Bc5RgUnorm,
        (art::BC6H, _) => wgpu::TextureFormat::Bc6hRgbUfloat,
        (art::BC7, true) => wgpu::TextureFormat::Bc7RgbaUnormSrgb,
        (art::BC7, false) => wgpu::TextureFormat::Bc7RgbaUnorm,
        _ => unreachable!("validated BC array"),
    }
}
struct Image {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    first: u32,
}
fn allocated(a: Array, light: bool) -> u64 {
    let start = if light { a.mips(false).start } else { 0 };
    (start..=a.size.ilog2())
        .map(|i| a.level_bytes(i) as u64)
        .sum()
}
fn write(q: &wgpu::Queue, t: &wgpu::Texture, a: Array, bytes: &[u8], high: bool, offset: u32) {
    let mut from = 0;
    for mip in a.mips(high) {
        let side = a.size >> mip;
        let physical = side.next_multiple_of(4);
        let row = physical / 4 * if a.format == art::BC1 { 8 } else { 16 };
        let len = a.level_bytes(mip);
        q.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: t,
                mip_level: mip - offset,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes[from..from + len],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(physical / 4),
            },
            wgpu::Extent3d {
                width: physical,
                height: physical,
                depth_or_array_layers: a.layers,
            },
        );
        from += len;
    }
    debug_assert_eq!(from, bytes.len());
}
fn view(t: &wgpu::Texture, first: u32, cube: bool) -> wgpu::TextureView {
    t.create_view(&wgpu::TextureViewDescriptor {
        label: Some("available material mips"),
        dimension: Some(if cube {
            wgpu::TextureViewDimension::Cube
        } else {
            wgpu::TextureViewDimension::D2Array
        }),
        base_mip_level: first,
        mip_level_count: Some(t.mip_level_count() - first),
        ..Default::default()
    })
}
fn upload(ctx: &Context, a: Array, bytes: &[u8], srgb: bool, light: bool, cube: bool) -> Image {
    let split = a.mips(false).start;
    let offset = if light { split } else { 0 };
    let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("BC material array"),
        size: wgpu::Extent3d {
            width: a.size >> offset,
            height: a.size >> offset,
            depth_or_array_layers: a.layers,
        },
        mip_level_count: a.size.ilog2() + 1 - offset,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: format(a, srgb),
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    write(&ctx.queue, &texture, a, bytes, false, offset);
    let first = split - offset;
    let view = view(&texture, first, cube);
    Image {
        texture,
        view,
        first,
    }
}
fn table(d: &wgpu::Device, materials: &[Material]) -> wgpu::Buffer {
    let mut data = vec![0u8; TABLE_BYTES as usize];
    let bytes = bytemuck::cast_slice(materials);
    data[..bytes.len()].copy_from_slice(bytes);
    d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("material table 256"),
        contents: &data,
        usage: wgpu::BufferUsages::UNIFORM,
    })
}
fn groups(
    d: &wgpu::Device,
    l: &wgpu::BindGroupLayout,
    s: &wgpu::Sampler,
    images: &[Image],
    tables: &[wgpu::Buffer],
) -> Vec<wgpu::BindGroup> {
    tables
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let image = &images[i * 3..i * 3 + 3];
            d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("material set"),
                layout: l,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Sampler(s),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&image[0].view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&image[1].view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&image[2].view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: t.as_entire_binding(),
                    },
                ],
            })
        })
        .collect()
}
pub(super) struct Uploaded {
    pub vertices: wgpu::Buffer,
    pub indices: wgpu::Buffer,
    pub groups: Vec<Group>,
    pub sets: Vec<wgpu::BindGroup>,
    pub cube: Option<wgpu::TextureView>,
    pub texture_bytes: u64,
    pub geometry_bytes: u64,
    arrays: Vec<Array>,
    images: Vec<Image>,
    tables: Vec<wgpu::Buffer>,
    sampler: wgpu::Sampler,
    light: bool,
}
impl Uploaded {
    pub fn new(ctx: &Context, l: &wgpu::BindGroupLayout, art: Art, light: bool) -> Self {
        let sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("material repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 4,
            ..Default::default()
        });
        let vertices = ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("authored vertices"),
                contents: bytemuck::cast_slice(&art.geometry.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
        let indices = ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("authored indices"),
                contents: bytemuck::cast_slice(&art.geometry.indices),
                usage: wgpu::BufferUsages::INDEX,
            });
        let geometry_bytes = vertices.size() + indices.size();
        let images: Vec<_> = art
            .arrays
            .iter()
            .zip(&art.images)
            .enumerate()
            .map(|(i, (&a, data))| upload(ctx, a, data, i % 3 == 0 && i != 6, light, i == 6))
            .collect();
        let tables: Vec<_> = art.tables.iter().map(|t| table(&ctx.device, t)).collect();
        let sets = groups(&ctx.device, l, &sampler, &images, &tables);
        let cube = images.get(6).map(|i| i.view.clone());
        let texture_bytes = art.arrays.iter().map(|&a| allocated(a, light)).sum();
        Self {
            vertices,
            indices,
            groups: art.geometry.groups,
            sets,
            cube,
            texture_bytes,
            geometry_bytes,
            arrays: art.arrays,
            images,
            tables,
            sampler,
            light,
        }
    }
    pub fn details(&self, bytes: &[u8]) -> Result<Vec<Vec<u8>>, String> {
        art::details(bytes, &self.arrays)
    }
    pub fn upgrade(&mut self, ctx: &Context, l: &wgpu::BindGroupLayout, details: Vec<Vec<u8>>) {
        if self.light || details.len() != self.arrays.len() {
            return;
        }
        if !details
            .iter()
            .zip(&self.arrays)
            .all(|(b, a)| b.len() == a.bytes(true) && pak::sum(b) == a.hi_crc)
        {
            return;
        }
        for ((img, &a), bytes) in self.images.iter_mut().zip(&self.arrays).zip(details) {
            if img.first == 0 {
                continue;
            }
            write(&ctx.queue, &img.texture, a, &bytes, true, 0);
            img.first = 0;
            img.view = view(&img.texture, 0, false);
        }
        self.sets = groups(&ctx.device, l, &self.sampler, &self.images, &self.tables);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats_and_memory_match_all_mips() {
        let make = |format, layers| Array {
            format,
            size: 1024,
            layers,
            base_crc: 0,
            hi_crc: 0,
        };
        assert_eq!(
            format(make(art::BC1, 2), true),
            wgpu::TextureFormat::Bc1RgbaUnormSrgb
        );
        assert_eq!(
            format(make(art::BC7, 2), false),
            wgpu::TextureFormat::Bc7RgbaUnorm
        );
        assert_eq!(
            format(make(art::BC5, 2), false),
            wgpu::TextureFormat::Bc5RgUnorm
        );
        assert_eq!(
            format(make(art::BC6H, 6), false),
            wgpu::TextureFormat::Bc6hRgbUfloat
        );
        let a = make(art::BC1, 2);
        assert_eq!(
            allocated(a, false),
            a.bytes(true) as u64 + a.bytes(false) as u64
        );
        assert_eq!(allocated(a, true), a.bytes(false) as u64);
        assert_eq!(a.mips(false).start, 1);
        assert_eq!(a.level_bytes(10), 16);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod device_tests {
    use super::*;
    use std::{
        future::Future,
        sync::Arc,
        task::{Context as Task, Poll, Wake, Waker},
        thread,
    };
    struct Ready(thread::Thread);
    impl Wake for Ready {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    fn wait<F: Future>(f: F) -> F::Output {
        let mut f = std::pin::pin!(f);
        let w = Waker::from(Arc::new(Ready(thread::current())));
        let mut task = Task::from_waker(&w);
        loop {
            match f.as_mut().poll(&mut task) {
                Poll::Ready(v) => return v,
                Poll::Pending => thread::park(),
            }
        }
    }
    fn context() -> Context {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter =
            wait(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).unwrap();
        assert!(
            adapter
                .features()
                .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
        );
        let (device, queue) = wait(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: wgpu::Features::TEXTURE_COMPRESSION_BC,
            ..Default::default()
        }))
        .unwrap();
        Context {
            device,
            queue,
            adapter,
        }
    }
    #[test]
    #[ignore = "BC 対応の実 GPU が必要"]
    fn material_arrays_upload_and_upgrade_without_reallocating() {
        let ctx = context();
        let descriptors = [art::BC1, art::BC5, art::BC7].map(|format| {
            let mut a = Array {
                format,
                size: 1024,
                layers: 2,
                base_crc: 0,
                hi_crc: 0,
            };
            a.base_crc = pak::sum(&vec![0; a.bytes(false)]);
            a.hi_crc = pak::sum(&vec![0; a.bytes(true)]);
            a
        });
        let art = || Art {
            kind: art::CAR,
            geometry: art::Geometry {
                vertices: vec![bytemuck::Zeroable::zeroed(); 3],
                indices: vec![0, 1, 2],
                groups: vec![Group {
                    first: 0,
                    count: 3,
                    lod_mask: 1,
                    role: 0,
                    alpha: 0,
                    min: [0.; 3],
                    max: [0.; 3],
                }],
            },
            tables: vec![vec![bytemuck::Zeroable::zeroed()]],
            arrays: descriptors.to_vec(),
            images: descriptors
                .iter()
                .map(|a| vec![0; a.bytes(false)])
                .collect(),
        };
        let l = layout(&ctx.device);
        let mut standard = Uploaded::new(&ctx, &l, art(), false);
        let mut light = Uploaded::new(&ctx, &l, art(), true);
        assert_eq!(standard.sets.len(), 1);
        assert_eq!(standard.groups.len(), 1);
        assert!(standard.cube.is_none());
        assert_eq!(standard.vertices.size(), 96);
        assert_eq!(standard.indices.size(), 12);
        assert_eq!(standard.geometry_bytes, 108);
        assert!(standard.texture_bytes > light.texture_bytes);
        assert!(
            standard
                .images
                .iter()
                .all(|i| i.first == 1 && i.texture.width() == 1024)
        );
        assert!(
            light
                .images
                .iter()
                .all(|i| i.first == 0 && i.texture.width() == 512)
        );
        let original_bytes = standard.texture_bytes;
        let mut files = vec![(art::DETAIL.to_string(), art::header(art::CAR, &descriptors))];
        for (i, a) in descriptors.iter().enumerate() {
            files.push((art::image_name(i), vec![0; a.bytes(true)]));
        }
        let refs: Vec<_> = files
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        let packed = pak::build(&refs, 88).unwrap();
        assert!(standard.details(b"bad").is_err());
        let details = standard.details(&packed).unwrap();
        light.upgrade(&ctx, &l, details.clone());
        standard.upgrade(&ctx, &l, details);
        assert_eq!(standard.texture_bytes, original_bytes);
        assert!(
            standard
                .images
                .iter()
                .all(|i| i.first == 0 && i.texture.width() == 1024)
        );
        assert!(light.images.iter().all(|i| i.texture.width() == 512));
        ctx.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
    }
    #[test]
    #[ignore = "BC 対応の実 GPU と PR88_BC6_PROBE が必要"]
    fn bc6h_is_uploaded_as_half_float_rgba_and_decodes_rgb() {
        let ctx = context();
        let block = std::fs::read(
            std::env::var_os("PR88_BC6_PROBE").expect("16-byte synthetic [1,2,4] BC6H block"),
        )
        .unwrap();
        assert_eq!(block.len(), 16);
        let bytes = block.repeat(3);
        let a = Array {
            format: art::BC6H,
            size: 4,
            layers: 1,
            base_crc: pak::sum(&bytes),
            hi_crc: pak::sum(&[]),
        };
        let img = upload(&ctx, a, &bytes, false, false, false);
        let shader=ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("BC6H readback"),source:wgpu::ShaderSource::Wgsl(
            "@group(0) @binding(0) var image:texture_2d_array<f32>; @group(0) @binding(1) var<storage,read_write> value:vec4<f32>; @compute @workgroup_size(1) fn main(){value=textureLoad(image,vec2<i32>(0),0,0);}".into())});
        let pipe = ctx
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("BC6H probe"),
                layout: None,
                module: &shader,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
        let output = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 16,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipe.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&img.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
            ],
        });
        let mut cmd = ctx.device.create_command_encoder(&Default::default());
        {
            let mut p = cmd.begin_compute_pass(&Default::default());
            p.set_pipeline(&pipe);
            p.set_bind_group(0, &group, &[]);
            p.dispatch_workgroups(1, 1, 1);
        }
        cmd.copy_buffer_to_buffer(&output, 0, &read, 0, 16);
        ctx.queue.submit([cmd.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            tx.send(r).unwrap();
        });
        ctx.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        rx.recv().unwrap().unwrap();
        let data = read.slice(..).get_mapped_range().unwrap();
        let rgba: Vec<f32> = data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        println!("BC6H decoded on {}: {rgba:?}", ctx.describe());
        for (actual, expected) in rgba.iter().zip([1., 2., 4., 1.]) {
            assert!((actual - expected).abs() < 0.08);
        }
    }
}
