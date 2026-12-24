//! 束ね方、頂点の並び、シェーダーの組み立て。
use super::*;
use crate::scene::Vertex;
use wgpu::{
    BindingType as Kind, SamplerBindingType as Sampler, ShaderStages as Stages,
    TextureSampleType as Sample, VertexAttribute,
};

pub(super) struct Layouts {
    pub common: wgpu::BindGroupLayout,
    pub shadow: wgpu::BindGroupLayout,
    pub two: wgpu::BindGroupLayout,
}
impl Layouts {
    pub fn new(d: &Device) -> Self {
        let create = |label: &str, types: &[(Stages, Kind)]| {
            let entries: Vec<_> = types
                .iter()
                .enumerate()
                .map(|(i, &(visibility, ty))| wgpu::BindGroupLayoutEntry {
                    binding: i as u32,
                    visibility,
                    ty,
                    count: None,
                })
                .collect();
            d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: &entries,
            })
        };
        let texture = |sample_type| {
            (
                Stages::FRAGMENT,
                Kind::Texture {
                    sample_type,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            )
        };
        let sampler = |kind| (Stages::FRAGMENT, Kind::Sampler(kind));
        let scene = (
            Stages::VERTEX_FRAGMENT,
            Kind::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: std::num::NonZeroU64::new(size_of::<Globals>() as u64),
            },
        );
        let color = texture(Sample::Float { filterable: true });
        Self {
            common: create("common", &[scene, sampler(Sampler::Filtering)]),
            shadow: create(
                "shadow",
                &[texture(Sample::Depth), sampler(Sampler::Comparison)],
            ),
            two: create("two images", &[color, color]),
        }
    }
}
pub(super) fn bind(
    d: &Device,
    layout: &wgpu::BindGroupLayout,
    values: &[wgpu::BindingResource<'_>],
) -> BindGroup {
    let entries: Vec<_> = values
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, resource)| wgpu::BindGroupEntry {
            binding: i as u32,
            resource,
        })
        .collect();
    d.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &entries,
    })
}

/// 頂点([`Vertex`])の並び。
pub(super) const VERTEX: [VertexAttribute; 4] =
    wgpu::vertex_attr_array![0=>Float32x3,1=>Snorm8x4,2=>Uint8x4,3=>Float32x3];
/// 物の位置([`Instance`])の並び。
pub(super) const INSTANCE: [VertexAttribute; 5] = wgpu::vertex_attr_array![
    4=>Float32x4,5=>Float32x4,6=>Float32x4,7=>Float32x4,8=>Float32x4];

/// つないで1つのシェーダーにする、ファイルの組。
type Source = &'static [&'static str];
const NIGHT: &str = include_str!("../../shaders/night.wgsl");
pub(super) const PBR: Source = &[
    COMMON,
    DAY_SKY,
    NIGHT,
    include_str!("../../shaders/pbr.wgsl"),
];
pub(super) const MOTION: Source = &[COMMON, NIGHT, include_str!("../../shaders/motion.wgsl")];
const COMMON: &str = include_str!("../../shaders/common.wgsl");
pub(super) const PLAIN: Source = &[
    COMMON,
    include_str!("../../shaders/sun.wgsl"),
    include_str!("../../shaders/plain.wgsl"),
];
const DAY_SKY: &str = include_str!("../../shaders/sky.wgsl");
const SKY: Source = &[COMMON, DAY_SKY];
const FILM: Source = &[COMMON, include_str!("../../shaders/film.wgsl")];
const LIVE: Source = &[COMMON, include_str!("../../shaders/live.wgsl")];

pub(super) struct Job<'a> {
    pub glass: u8,
    pub vertex: &'a str,
    pub fragment: Option<&'a str>,
    pub target: Format,
    /// 深度を使うか。使うなら、書くか。
    pub depth: Option<bool>,
    pub buffers: &'a [wgpu::VertexBufferLayout<'a>],
    pub groups: &'a [&'a wgpu::BindGroupLayout],
}
impl Job<'_> {
    fn pipeline(&self, d: &Device, shader: &wgpu::ShaderModule) -> wgpu::RenderPipeline {
        self.samples(d, shader, 1)
    }
    pub(super) fn samples(
        &self,
        d: &Device,
        shader: &wgpu::ShaderModule,
        count: u32,
    ) -> wgpu::RenderPipeline {
        let buffers: Vec<_> = self.buffers.iter().cloned().map(Some).collect();
        let label = Some(self.fragment.unwrap_or(self.vertex));
        let groups: Vec<_> = self.groups.iter().map(|l| Some(*l)).collect();
        let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label,
            bind_group_layouts: &groups,
            immediate_size: 0,
        });
        let targets = [Some(wgpu::ColorTargetState {
            format: self.target,
            blend: (self.glass >= 2).then_some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: if self.glass == 1 {
                wgpu::ColorWrites::empty()
            } else if self.glass == 3 {
                wgpu::ColorWrites::COLOR
            } else {
                wgpu::ColorWrites::ALL
            },
        })];
        d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label,
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(self.vertex),
                buffers: &buffers,
                compilation_options: Default::default(),
            },
            fragment: self.fragment.map(|entry| wgpu::FragmentState {
                module: shader,
                entry_point: Some(entry),
                targets: &targets,
                compilation_options: Default::default(),
            }),
            // 裏の面も描く。
            primitive: Default::default(),
            depth_stencil: self.depth.map(|write| wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(write),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                // 色を描かない段(影)だけ、少し奥へずらして、面が自分に影を落とすのを防ぐ。
                bias: if self.fragment.is_none() {
                    wgpu::DepthBiasState {
                        constant: 2,
                        slope_scale: 2.1,
                        clamp: 0.,
                    }
                } else {
                    Default::default()
                },
            }),
            multisample: wgpu::MultisampleState {
                count,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
    }
}
pub(super) struct Pipelines {
    pub live: wgpu::RenderPipeline,
    pub shadow: wgpu::RenderPipeline,
    pub plain: wgpu::RenderPipeline,
    pub ghost_depth: wgpu::RenderPipeline,
    pub ghost: wgpu::RenderPipeline,
    pub sky: wgpu::RenderPipeline,
    pub bright: wgpu::RenderPipeline,
    pub blur_x: wgpu::RenderPipeline,
    pub blur_y: wgpu::RenderPipeline,
    pub film: wgpu::RenderPipeline,
}
impl Pipelines {
    pub fn new(d: &Device, l: &Layouts, output: Format) -> Self {
        let shader = |label: &str, source: Source| {
            d.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source.join("\n").into()),
            })
        };
        let plain = shader("plain", PLAIN);
        let film = shader("film", FILM);
        let models = &[
            wgpu::VertexBufferLayout {
                array_stride: size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &VERTEX,
            },
            wgpu::VertexBufferLayout {
                array_stride: size_of::<Instance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &INSTANCE,
            },
        ];
        let model = Job {
            glass: 0,
            vertex: "object_vs",
            fragment: Some("object_fs"),
            target: HDR,
            depth: Some(true),
            buffers: models,
            groups: &[&l.common, &l.shadow],
        };
        let full = |fragment, target| {
            Job {
                glass: 0,
                vertex: "triangle",
                fragment: Some(fragment),
                target,
                depth: None,
                buffers: &[],
                groups: &[&l.common, &l.two],
            }
            .pipeline(d, &film)
        };
        Self {
            live: Job {
                glass: 0,
                vertex: "triangle",
                fragment: Some("live_fs"),
                target: output,
                depth: None,
                buffers: &[],
                groups: &[&l.common, &l.two],
            }
            .pipeline(d, &shader("live", LIVE)),
            shadow: Job {
                vertex: "shade_vs",
                fragment: None,
                groups: &[&l.common],
                ..model
            }
            .pipeline(d, &plain),
            sky: Job {
                vertex: "triangle",
                fragment: Some("sky_fs"),
                depth: Some(false),
                buffers: &[],
                ..model
            }
            .pipeline(d, &shader("sky", SKY)),
            plain: model.pipeline(d, &plain),
            ghost_depth: Job {
                glass: 1,
                fragment: Some("holo_fs"),
                ..model
            }
            .pipeline(d, &plain),
            ghost: Job {
                glass: 2,
                depth: Some(false),
                fragment: Some("holo_fs"),
                ..model
            }
            .pipeline(d, &plain),
            bright: full("downsample", HDR),
            blur_x: full("blur_x", HDR),
            blur_y: full("blur_y", HDR),
            film: full("film_fs", output),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use naga::{Binding, ScalarKind, TypeInner, VectorSize, valid};
    use std::mem::offset_of;
    use wgpu::VertexFormat as Shape;

    const AVATAR: Source = &[COMMON, NIGHT, include_str!("../../shaders/buddy.wgsl")];
    const PROGRAMS: [Source; 7] = [PLAIN, SKY, FILM, LIVE, PBR, MOTION, AVATAR];

    fn module(source: Source) -> naga::Module {
        let text = source.join("\n");
        let module = naga::front::wgsl::parse_str(&text)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&text)));
        // 追加の機能は、何も許さない。どの WebGPU でも通る形だけにする。
        valid::Validator::new(valid::ValidationFlags::all(), valid::Capabilities::empty())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&text)));
        module
    }

    struct Member {
        name: String,
        offset: u32,
        inner: TypeInner,
        location: Option<u32>,
    }
    /// 構造体の中身の並びと、全体の大きさ。
    fn members(module: &naga::Module, name: &str) -> (Vec<Member>, u32) {
        let found = module
            .types
            .iter()
            .find(|(_, t)| t.name.as_deref() == Some(name));
        let TypeInner::Struct { members, span } = &found.unwrap().1.inner else {
            panic!("{name} は構造体でない")
        };
        let list = members.iter().map(|m| Member {
            name: m.name.clone().unwrap(),
            offset: m.offset,
            inner: module.types[m.ty].inner.clone(),
            location: match m.binding {
                Some(Binding::Location { location, .. }) => Some(location),
                _ => None,
            },
        });
        (list.collect(), *span)
    }

    #[test]
    fn g1_全部の_wgsl_が検査を通る() {
        for program in PROGRAMS {
            module(program);
        }
        // 置いてあるのに、どの組にも入っていないファイルを見つける。
        // HUD は3D用の Scene を持たず、1本だけで動く。
        let mut checked = PROGRAMS.concat();
        let standalone: [Source; 2] = [
            &[include_str!("../../shaders/hud.wgsl")],
            &[include_str!("../../shaders/tunnel.wgsl")],
        ];
        for extra in standalone {
            module(extra);
            checked.extend_from_slice(extra);
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
        for file in std::fs::read_dir(folder).unwrap() {
            let path = file.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(checked.contains(&text.as_str()), "未検査: {path:?}");
        }
    }

    #[test]
    fn g2_共通の値の並びが_シェーダーと同じ() {
        macro_rules! host {
            ($($f:ident),*) => {
                vec![$((stringify!($f).to_string(), offset_of!(Globals, $f) as u32)),*]
            };
        }
        let host = host!(vp, inv, shade, eye, sun, size, film);
        for program in PROGRAMS {
            let (list, span) = members(&module(program), "Scene");
            let shader: Vec<_> = list.into_iter().map(|m| (m.name, m.offset)).collect();
            assert_eq!(shader, host);
            assert_eq!(span as usize, size_of::<Globals>());
        }
    }

    #[test]
    fn g2_頂点と位置の並びが_シェーダーと同じ() {
        assert_eq!((size_of::<Vertex>(), size_of::<Instance>()), (32, 80));
        let offsets = |list: &[VertexAttribute]| -> Vec<usize> {
            list.iter().map(|a| a.offset as usize).collect()
        };
        let vertex = [
            offset_of!(Vertex, pos),
            offset_of!(Vertex, normal),
            offset_of!(Vertex, rgba),
            offset_of!(Vertex, attr),
        ];
        assert_eq!(offsets(&VERTEX), vertex);
        let pose = offset_of!(Instance, pose);
        let props = offset_of!(Instance, props);
        let instance = [pose, pose + 16, pose + 32, pose + 48, props];
        assert_eq!(offsets(&INSTANCE), instance);

        let host = VERTEX.iter().chain(&INSTANCE);
        let (shader, _) = members(&module(PLAIN), "ModelVertex");
        assert_eq!(shader.len(), host.clone().count());
        for (attribute, member) in host.zip(shader) {
            let name = member.name;
            assert_eq!(Some(attribute.shader_location), member.location, "{name}");
            let expected = match attribute.format {
                Shape::Float32x3 => (VectorSize::Tri, ScalarKind::Float),
                Shape::Float32x4 | Shape::Snorm8x4 => (VectorSize::Quad, ScalarKind::Float),
                Shape::Uint8x4 => (VectorSize::Quad, ScalarKind::Uint),
                other => panic!("{other:?} の決まりが無い"),
            };
            let TypeInner::Vector { size, scalar } = member.inner else {
                panic!("{name} はベクトルでない")
            };
            assert_eq!((size, scalar.kind), expected, "{name}");
            assert_eq!(scalar.width, 4, "{name}");
        }
    }
}
