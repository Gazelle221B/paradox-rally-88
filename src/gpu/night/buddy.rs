//! Optional local avatar, sharing the night camera and render targets.
use super::super::{DEPTH, HDR, Stats};
use crate::buddy::rig::Animator;
use glam::Mat4;
use pak::buddy::Buddy;
use wgpu::{BufferUsages as Use, util::DeviceExt};
pub(super) struct Avatar {
    position: wgpu::Buffer,
    attrs: wgpu::Buffer,
    indices: wgpu::Buffer,
    skin: wgpu::Buffer,
    materials: wgpu::Buffer,
    texture: wgpu::Texture,
    sampler: wgpu::Sampler,
    layout: wgpu::BindGroupLayout,
    bind: wgpu::BindGroup,
    main: [wgpu::RenderPipeline; 2],
    blend: [wgpu::RenderPipeline; 2],
    shadow: wgpu::RenderPipeline,
    count: u32,
    blend_start: u32,
    tex_bytes: u64,
    geometry_bytes: u64,
}
fn array_view(t: &wgpu::Texture, first: u32) -> wgpu::TextureView {
    t.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        base_mip_level: first,
        mip_level_count: Some(11 - first),
        ..Default::default()
    })
}
fn bind(
    d: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    skin: &wgpu::Buffer,
    materials: &wgpu::Buffer,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    super::super::layout::bind(
        d,
        layout,
        &[
            skin.as_entire_binding(),
            materials.as_entire_binding(),
            wgpu::BindingResource::TextureView(view),
            wgpu::BindingResource::Sampler(sampler),
        ],
    )
}
fn mip(q: &wgpu::Queue, t: &wgpu::Texture, level: u32, layer: u32, bytes: &[u8]) {
    let size = (1024u32 >> level).max(4);
    q.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: t,
            mip_level: level,
            origin: wgpu::Origin3d {
                x: 0,
                y: 0,
                z: layer,
            },
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size / 4 * 16),
            rows_per_image: Some(size / 4),
        },
        wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
    );
}
impl Avatar {
    pub(super) fn new(
        d: &wgpu::Device,
        q: &wgpu::Queue,
        camera_layout: &wgpu::BindGroupLayout,
        b: &Buddy,
    ) -> Self {
        let buffer = |label, bytes: &[u8], usage| {
            d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytes,
                usage,
            })
        };
        let position = buffer(
            "buddy positions",
            bytemuck::cast_slice(&b.positions),
            Use::VERTEX | Use::COPY_DST,
        );
        let attrs = buffer(
            "buddy skin attributes",
            bytemuck::cast_slice(&b.vertices),
            Use::VERTEX,
        );
        let indices = buffer(
            "buddy triangles",
            bytemuck::cast_slice(&b.indices),
            Use::INDEX,
        );
        let skin = buffer(
            "buddy palette",
            &vec![0; 64 + 256 * 48],
            Use::UNIFORM | Use::COPY_DST,
        );
        let mut mats = vec![0; 128 * 64];
        let src = bytemuck::cast_slice(&b.materials);
        mats[..src.len()].copy_from_slice(src);
        let materials = buffer("buddy materials", &mats, Use::UNIFORM);
        let texture = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("buddy colors"),
            size: wgpu::Extent3d {
                width: 1024,
                height: 1024,
                depth_or_array_layers: b.layers,
            },
            mip_level_count: 11,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bc7RgbaUnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2Array),
        });
        let mut offset = 0;
        for layer in 0..b.layers {
            for level in 1..11 {
                let side = (1024usize >> level).max(4);
                let count = side * side;
                mip(q, &texture, level, layer, &b.tex[offset..offset + count]);
                offset += count
            }
        }
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("buddy color sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let types = [
            wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(64 + 256 * 48),
            },
            wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(128 * 64),
            },
            wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2Array,
                multisampled: false,
            },
            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        ];
        let entries: Vec<_> = types
            .into_iter()
            .enumerate()
            .map(|(i, ty)| wgpu::BindGroupLayoutEntry {
                binding: i as u32,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty,
                count: None,
            })
            .collect();
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("buddy"),
            entries: &entries,
        });
        let bind = bind(
            d,
            &layout,
            &skin,
            &materials,
            &array_view(&texture, 1),
            &sampler,
        );
        let shader = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("buddy toon"),
            source: wgpu::ShaderSource::Wgsl(
                [
                    include_str!("../../../shaders/common.wgsl"),
                    include_str!("../../../shaders/night.wgsl"),
                    include_str!("../../../shaders/buddy.wgsl"),
                ]
                .join("\n")
                .into(),
            ),
        });
        let pos = wgpu::vertex_attr_array![0=>Float32x3];
        let attr =
            wgpu::vertex_attr_array![1=>Float32x2,2=>Uint8x4,3=>Unorm16x4,4=>Snorm8x4,5=>Uint32];
        let buffers = [
            wgpu::VertexBufferLayout {
                array_stride: 12,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &pos,
            },
            wgpu::VertexBufferLayout {
                array_stride: 32,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &attr,
            },
        ];
        let job = super::super::layout::Job {
            glass: 0,
            vertex: "buddy_vs",
            fragment: Some("buddy_fs"),
            target: HDR,
            depth: Some(true),
            buffers: &buffers,
            groups: &[camera_layout, &layout],
        };
        let main = [job.samples(d, &shader, 1), job.samples(d, &shader, 4)];
        let blend_job = super::super::layout::Job {
            glass: 3,
            depth: Some(false),
            ..job
        };
        let blend = [
            blend_job.samples(d, &shader, 1),
            blend_job.samples(d, &shader, 4),
        ];
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("buddy shadows"),
            bind_group_layouts: &[Some(camera_layout), Some(&layout)],
            immediate_size: 0,
        });
        let vbs: Vec<_> = buffers.into_iter().map(Some).collect();
        let shadow = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("buddy shadows"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("buddy_vs"),
                buffers: &vbs,
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("buddy_depth"),
                targets: &[],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.,
                    clamp: 0.,
                },
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let geometry_bytes =
            position.size() + attrs.size() + indices.size() + skin.size() + materials.size();
        let tex_bytes = (0..11)
            .map(|l| (1024u64 >> l).max(4).pow(2) * u64::from(b.layers))
            .sum();
        Self {
            position,
            attrs,
            indices,
            skin,
            materials,
            texture,
            sampler,
            layout,
            bind,
            main,
            blend,
            shadow,
            count: b.indices.len() as u32,
            blend_start: b.blend_start,
            tex_bytes,
            geometry_bytes,
        }
    }
    pub(super) fn detail(
        &mut self,
        d: &wgpu::Device,
        q: &wgpu::Queue,
        b: &Buddy,
        hi: &[u8],
    ) -> Result<(), String> {
        let data = b.detail(hi)?;
        for layer in 0..b.layers {
            mip(
                q,
                &self.texture,
                0,
                layer,
                &data[layer as usize * 1048576..(layer as usize + 1) * 1048576],
            )
        }
        self.bind = bind(
            d,
            &self.layout,
            &self.skin,
            &self.materials,
            &array_view(&self.texture, 0),
            &self.sampler,
        );
        Ok(())
    }
    pub(super) fn upload(&self, q: &wgpu::Queue, car: Mat4, pose: &Animator) {
        q.write_buffer(&self.position, 0, bytemuck::cast_slice(pose.positions()));
        q.write_buffer(&self.skin, 0, bytemuck::cast_slice(&car.to_cols_array()));
        q.write_buffer(&self.skin, 64, bytemuck::cast_slice(pose.matrices()));
    }
    pub(super) fn draw(
        &self,
        r: &mut wgpu::RenderPass<'_>,
        samples: u32,
        depth: bool,
        stats: &mut Stats,
    ) {
        r.set_bind_group(1, &self.bind, &[]);
        r.set_vertex_buffer(0, self.position.slice(..));
        r.set_vertex_buffer(1, self.attrs.slice(..));
        r.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        r.set_pipeline(if depth {
            &self.shadow
        } else {
            &self.main[usize::from(samples == 4)]
        });
        if self.blend_start > 0 {
            r.draw_indexed(0..self.blend_start, 0, 0..1);
            stats.draws += 1;
            stats.triangles += self.blend_start / 3
        }
        if self.blend_start < self.count {
            if !depth {
                r.set_pipeline(&self.blend[usize::from(samples == 4)])
            }
            r.draw_indexed(self.blend_start..self.count, 0, 0..1);
            stats.draws += 1;
            stats.triangles += (self.count - self.blend_start) / 3
        }
    }
    pub(super) fn bytes(&self) -> (u64, u64) {
        (self.tex_bytes, self.geometry_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn toon_shader_and_vertex_layout_validate() {
        let text = [
            include_str!("../../../shaders/common.wgsl"),
            include_str!("../../../shaders/night.wgsl"),
            include_str!("../../../shaders/buddy.wgsl"),
        ]
        .join("\n");
        let module = naga::front::wgsl::parse_str(&text)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&text)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
        assert_eq!(size_of::<pak::buddy::Vertex>(), 32);
        assert_eq!(size_of::<pak::buddy::Material>(), 64);
    }
    fn wait<F: std::future::Future>(f: F) -> F::Output {
        struct Ready(std::thread::Thread);
        impl std::task::Wake for Ready {
            fn wake(self: std::sync::Arc<Self>) {
                self.0.unpark()
            }
        }
        let w = std::task::Waker::from(std::sync::Arc::new(Ready(std::thread::current())));
        let mut cx = std::task::Context::from_waker(&w);
        let mut f = std::pin::pin!(f);
        loop {
            match f.as_mut().poll(&mut cx) {
                std::task::Poll::Ready(v) => return v,
                std::task::Poll::Pending => std::thread::park(),
            }
        }
    }
    #[test]
    #[ignore = "requires BC GPU and PR88_ART_DIR with the authorized avatar"]
    fn local_buddy_gpu_upload_detail_and_pipelines() {
        let dir = std::path::PathBuf::from(std::env::var_os("PR88_ART_DIR").unwrap());
        let b = Buddy::read(&std::fs::read(dir.join("buddy-default.pak")).unwrap()).unwrap();
        let ctx = wait(crate::gpu::Context::request(&crate::gpu::instance(), None)).unwrap();
        let d = &ctx.device;
        let q = &ctx.queue;
        let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
        let types = [
            wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(size_of::<crate::scene::Globals>() as u64),
            },
            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(
                    size_of::<super::super::frame::Light>() as u64
                ),
            },
        ];
        let entries: Vec<_> = types
            .into_iter()
            .enumerate()
            .map(|(i, ty)| wgpu::BindGroupLayoutEntry {
                binding: i as u32,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty,
                count: None,
            })
            .collect();
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &entries,
        });
        let mut avatar = Avatar::new(d, q, &layout, &b);
        let pose = Animator::new(&b).unwrap();
        avatar.upload(q, Mat4::IDENTITY, &pose);
        avatar
            .detail(
                d,
                q,
                &b,
                &std::fs::read(dir.join("buddy-default-hi.pak")).unwrap(),
            )
            .unwrap();
        q.submit([]);
        assert!(wait(scope.pop()).is_none());
        println!(
            "buddy GPU uploaded {} vertices {} joints; bytes {:?}",
            b.vertices.len(),
            b.rig.joints.len(),
            avatar.bytes()
        );
    }
    /// 相棒だけを描いて PPM に書き出す。購入素材は1つも読まない。
    #[test]
    #[ignore = "requires BC GPU, PR88_ART_DIR and PR88_PORTRAITS output folder"]
    fn portraits_without_any_other_asset() {
        use crate::buddy::Pose;
        use glam::Vec3;
        let dir = std::path::PathBuf::from(std::env::var_os("PR88_ART_DIR").unwrap());
        let out = std::path::PathBuf::from(std::env::var_os("PR88_PORTRAITS").unwrap());
        let b = Buddy::read(&std::fs::read(dir.join("buddy-default.pak")).unwrap()).unwrap();
        let ctx = wait(crate::gpu::Context::request(&crate::gpu::instance(), None)).unwrap();
        let (d, q) = (&ctx.device, &ctx.queue);
        let uniform = |size| wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: wgpu::BufferSize::new(size),
        };
        let light_size = size_of::<super::super::frame::Light>() as u64;
        let types = [
            uniform(size_of::<crate::scene::Globals>() as u64),
            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            uniform(light_size),
        ];
        let entries: Vec<_> = types
            .into_iter()
            .enumerate()
            .map(|(i, ty)| wgpu::BindGroupLayoutEntry {
                binding: i as u32,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty,
                count: None,
            })
            .collect();
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &entries,
        });
        let mut avatar = Avatar::new(d, q, &layout, &b);
        let hi = std::fs::read(dir.join("buddy-default-hi.pak")).unwrap();
        avatar.detail(d, q, &b, &hi).unwrap();
        const N: u32 = 768;
        let target = |format, usage| {
            d.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: N,
                    height: N,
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
        };
        let attach = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let color = target(HDR, attach | wgpu::TextureUsages::COPY_SRC);
        let depth = target(DEPTH, attach);
        let sampler = d.create_sampler(&Default::default());
        let mut pose = Animator::new(&b).unwrap();
        let mut p = Pose {
            links: 3,
            ..Pose::default()
        };
        let mut shoot = |name: &str, a: &Animator, eye: Vec3, aim: Vec3, fov: f32| {
            let mut g: crate::scene::Globals = bytemuck::Zeroable::zeroed();
            g.vp = Mat4::perspective_rh(fov.to_radians(), 1., 0.05, 100.)
                * Mat4::look_at_rh(eye, aim, Vec3::Y);
            g.eye = eye.extend(0.);
            g.sun = Vec3::new(-0.4, 0.7, -0.6).normalize().extend(0.);
            let mut light = vec![0f32; light_size as usize / 4];
            light[352 / 4 + 3] = 1.;
            // 走行中と同じ強さの前照灯と看板。これが無いと、白飛びを見逃す。
            light[416 / 4] = 3.;
            for (i, (at, reach, color)) in [
                (Vec3::new(-0.68, 0.59, -2.12), 29., [38., 31., 22., 1.]),
                (Vec3::new(0.68, 0.59, -2.12), 29., [38., 31., 22., 1.]),
                (Vec3::new(2.5, 2., -1.), 15., [11., 0.6, 5., 0.]),
            ]
            .into_iter()
            .enumerate()
            {
                let lamp = &mut light[432 / 4 + i * 8..][..8];
                lamp[..4].copy_from_slice(&at.extend(reach).to_array());
                lamp[4..].copy_from_slice(&color);
            }
            let make = |bytes: &[u8]| {
                d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: None,
                    contents: bytes,
                    usage: Use::UNIFORM,
                })
            };
            let (g, light) = (
                make(bytemuck::bytes_of(&g)),
                make(bytemuck::cast_slice(&light)),
            );
            let group = super::super::super::layout::bind(
                d,
                &layout,
                &[
                    g.as_entire_binding(),
                    wgpu::BindingResource::Sampler(&sampler),
                    light.as_entire_binding(),
                ],
            );
            avatar.upload(q, Mat4::IDENTITY, a);
            let read = d.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: u64::from(N * N * 8),
                usage: Use::COPY_DST | Use::MAP_READ,
                mapped_at_creation: false,
            });
            let mut e = d.create_command_encoder(&Default::default());
            {
                let (c, z) = (
                    color.create_view(&Default::default()),
                    depth.create_view(&Default::default()),
                );
                let mut r = e.begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &c,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.12,
                                g: 0.2,
                                b: 0.14,
                                a: 1.,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &z,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                r.set_bind_group(0, &group, &[]);
                avatar.draw(&mut r, 1, false, &mut Stats::default());
            }
            e.copy_texture_to_buffer(
                color.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &read,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(N * 8),
                        rows_per_image: None,
                    },
                },
                color.size(),
            );
            q.submit([e.finish()]);
            read.slice(..)
                .map_async(wgpu::MapMode::Read, |r| r.unwrap());
            d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            let bytes = read.slice(..).get_mapped_range().unwrap();
            let halves: &[u16] = bytemuck::cast_slice(&bytes);
            let mut ppm = format!("P6 {N} {N} 255\n").into_bytes();
            let mut burnt = 0;
            for px in halves.as_chunks::<4>().0 {
                assert!(
                    px.iter().all(|h| h >> 10 & 31 != 31),
                    "{name}: 数でない画素がある"
                );
                burnt += usize::from(px[..3].iter().all(|h| *h > 0x3e00));
                for h in &px[..3] {
                    let exponent = i32::from(h >> 10 & 31);
                    let v = f32::from(h & 1023) / 1024. + if exponent > 0 { 1. } else { 0. };
                    let v = v * 2f32.powi(exponent.max(1) - 15);
                    ppm.push((v.min(1.).powf(1. / 2.2) * 255.) as u8);
                }
            }
            assert!(burnt < 600, "{name}: {burnt} 画素が白く飛んだ");
            std::fs::write(out.join(format!("{name}.ppm")), ppm).unwrap();
        };
        let around =
            |shoot: &mut dyn FnMut(&str, &Animator, Vec3, Vec3, f32), n: &str, a: &Animator| {
                let h = a.head();
                let mid = h - Vec3::Y * 0.35;
                shoot(
                    &format!("{n}-front"),
                    a,
                    mid + Vec3::new(0.3, 0.2, -2.),
                    mid,
                    45.,
                );
                shoot(
                    &format!("{n}-side"),
                    a,
                    mid + Vec3::new(2., 0.2, 0.),
                    mid,
                    45.,
                );
                shoot(
                    &format!("{n}-chase"),
                    a,
                    mid + Vec3::new(0.2, 0.9, 2.),
                    mid,
                    45.,
                );
                let eye = h + a.last().live_eye();
                shoot(
                    &format!("{n}-live"),
                    a,
                    eye,
                    h + Vec3::new(0., 0.005, -0.035),
                    35.,
                );
            };
        around(&mut shoot, "seated", &pose);
        for i in 0..240 {
            p.lean = (i as f32 / 24.).min(1.);
            p.beat = i as f32 / 30. % 1.;
            pose.update(
                &b,
                p,
                1. / 60.,
                Vec3::new((i as f32 * 0.1).sin() * 6., 0., 2.),
                false,
            );
            if i == 30 {
                around(&mut shoot, "leaning", &pose);
            }
        }
        around(&mut shoot, "outside", &pose);
    }
}
