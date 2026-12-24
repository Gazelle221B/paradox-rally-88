//! 夜の景色にだけ必要なパイプライン。灰色の車と共通の仕上げは作り直さない。
use super::*;
use layout::Job;
use wgpu::{
    BindGroupLayout as Layout, BindingType as Kind, RenderPipeline as Pipe,
    SamplerBindingType as Sampler, ShaderStages as Stages, TextureSampleType as Sample,
    TextureViewDimension as Dim, VertexBufferLayout as Vb, VertexStepMode as Step,
};

pub(super) struct Layouts {
    pub frame: Layout,
    pub light: Layout,
    pub materials: Layout,
    pub motion: Layout,
}
fn bindings(d: &Device, label: &str, types: &[Kind]) -> Layout {
    let entries: Vec<_> = types
        .iter()
        .enumerate()
        .map(|(i, &ty)| wgpu::BindGroupLayoutEntry {
            binding: i as u32,
            visibility: if matches!(ty, Kind::Buffer { .. }) {
                Stages::VERTEX_FRAGMENT
            } else {
                Stages::FRAGMENT
            },
            ty,
            count: None,
        })
        .collect();
    d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    })
}
impl Layouts {
    fn new(d: &Device, s: Settings) -> Self {
        let sampler = Kind::Sampler(Sampler::Filtering);
        let uniform = |bytes: usize| Kind::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: wgpu::BufferSize::new(bytes as u64),
        };
        let texture = |sample_type, view_dimension, multisampled| Kind::Texture {
            sample_type,
            view_dimension,
            multisampled,
        };
        let color = Sample::Float { filterable: true };
        let screen = texture(color, Dim::D2, false);
        Self {
            frame: bindings(
                d,
                "night camera",
                &[
                    uniform(size_of::<Globals>()),
                    sampler,
                    uniform(size_of::<frame::Light>()),
                ],
            ),
            light: bindings(
                d,
                "night lighting",
                &[
                    texture(Sample::Depth, Dim::D2Array, false),
                    Kind::Sampler(Sampler::Comparison),
                    texture(color, Dim::Cube, false),
                    screen,
                ],
            ),
            materials: material::layout(d),
            motion: bindings(
                d,
                "frame and depth",
                &[screen, texture(Sample::Depth, Dim::D2, s.samples > 1)],
            ),
        }
    }
}
const SHAPE: [wgpu::VertexAttribute; 5] =
    wgpu::vertex_attr_array![0=>Float32x3,1=>Snorm8x4,2=>Snorm8x4,3=>Float32x2,4=>Uint8x4];
const PLACEMENT: [wgpu::VertexAttribute; 5] =
    wgpu::vertex_attr_array![5=>Float32x4,6=>Float32x4,7=>Float32x4,8=>Float32x4,9=>Float32x4];

pub(super) struct Color {
    pub mesh: Pipe,
    pub glass: Pipe,
    pub street: Pipe,
    pub sky: Pipe,
}
pub(super) struct Pipes {
    pub layouts: Layouts,
    pub main: Color,
    pub mirror: Option<Color>,
    pub depth: Pipe,
    pub motion: Option<Pipe>,
    pub echo: Pipe,
    pub echo_depth: Pipe,
}
impl Pipes {
    pub fn new(d: &Device, original: &super::super::Layouts, s: Settings) -> Self {
        let layouts = Layouts::new(d, s);
        let module = |name: &str, source: String| {
            d.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(name),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            })
        };
        let pbr = module("night", layout::PBR.join("\n"));
        let instance = |attributes| Vb {
            array_stride: size_of::<Instance>() as u64,
            step_mode: Step::Instance,
            attributes,
        };
        let vertex = |attributes| Vb {
            array_stride: 32,
            step_mode: Step::Vertex,
            attributes,
        };
        let authored = &[vertex(&SHAPE), instance(&PLACEMENT)];
        let road = &[vertex(&layout::VERTEX), instance(&PLACEMENT)];
        let model = Job {
            glass: 0,
            vertex: "mesh_vs",
            fragment: Some("mesh_fs"),
            target: HDR,
            depth: Some(true),
            buffers: authored,
            groups: &[&layouts.frame, &layouts.light, &layouts.materials],
        };
        let color = |count| Color {
            mesh: model.samples(d, &pbr, count),
            glass: Job {
                glass: 3,
                depth: Some(false),
                ..model
            }
            .samples(d, &pbr, count),
            street: Job {
                vertex: "street_vs",
                fragment: Some("street_fs"),
                buffers: road,
                ..model
            }
            .samples(d, &pbr, count),
            sky: Job {
                vertex: "triangle",
                fragment: Some("night_sky"),
                buffers: &[],
                groups: &[&layouts.frame, &layouts.light],
                depth: Some(false),
                ..model
            }
            .samples(d, &pbr, count),
        };
        let depth = Job {
            vertex: "depth_vs",
            fragment: None,
            groups: &[&layouts.frame],
            ..model
        }
        .samples(d, &pbr, 1);
        let motion = s.blur.then(|| {
            let mut text = layout::MOTION.join("\n");
            if s.samples == 1 {
                text = text.replace("texture_depth_multisampled_2d", "texture_depth_2d");
            }
            Job {
                vertex: "triangle",
                fragment: Some("motion_fs"),
                groups: &[&layouts.frame, &layouts.motion],
                depth: None,
                buffers: &[],
                ..model
            }
            .samples(d, &module("motion blur", text), 1)
        });
        let ghost = module("night replay", layout::PLAIN.join("\n"));
        let echo = Job {
            vertex: "object_vs",
            fragment: Some("holo_fs"),
            buffers: &[vertex(&layout::VERTEX), instance(&layout::INSTANCE)],
            groups: &[&original.common, &original.shadow],
            ..model
        };
        Self {
            main: color(s.samples),
            mirror: (s.mirror && s.samples > 1).then(|| color(1)),
            depth,
            motion,
            echo: Job {
                glass: 3,
                depth: Some(false),
                ..echo
            }
            .samples(d, &ghost, s.samples),
            echo_depth: Job { glass: 1, ..echo }.samples(d, &ghost, s.samples),
            layouts,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn g2_night_uniform_and_material_offsets() {
        let shader = naga::front::wgsl::parse_str(&layout::PBR.join("\n")).unwrap();
        let row = |name: &str| {
            let ty = &shader
                .types
                .iter()
                .find(|(_, t)| t.name.as_deref() == Some(name))
                .unwrap()
                .1
                .inner;
            let naga::TypeInner::Struct { members, span } = ty else {
                panic!()
            };
            (
                members.iter().map(|f| f.offset).collect::<Vec<_>>(),
                *span as usize,
            )
        };
        assert_eq!(
            row("Night"),
            (
                vec![0, 192, 256, 320, 336, 352, 368, 384, 400, 416, 432],
                size_of::<frame::Light>()
            )
        );
        assert_eq!(
            row("Finish"),
            (vec![0, 16], size_of::<pak::art::Material>())
        );
        assert_eq!(SHAPE.map(|a| a.offset), [0, 12, 16, 20, 28]);
        assert_eq!(PLACEMENT.map(|a| a.offset), [0, 16, 32, 48, 64]);
        let single = layout::MOTION
            .join("\n")
            .replace("texture_depth_multisampled_2d", "texture_depth_2d");
        let m = naga::front::wgsl::parse_str(&single).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&m)
        .unwrap();
    }
}
