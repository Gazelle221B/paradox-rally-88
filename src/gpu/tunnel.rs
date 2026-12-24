//! Full-screen cylindrical transition behind the real car.
use super::{Device, layout::Job};
use wgpu::util::DeviceExt;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Warp {
    pub seconds: f32,
    pub remaining: f32,
    pub angle: f32,
    pub beat: f32,
    /// 色の組。1980年代、古代、現代、近未来、超未来の順に 0〜4。
    pub tone: u8,
    pub success: bool,
    pub launch: bool,
    pub gentle: bool,
}
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    timing: [f32; 4],
    flags: [f32; 4],
    viewport: [f32; 4],
}
impl Uniform {
    fn new(w: Warp, size: (u32, u32)) -> Self {
        let clean = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };
        Self {
            timing: [
                clean(w.seconds, 0.).max(0.),
                clean(w.remaining, 0.).max(0.),
                clean(w.angle, 0.),
                clean(w.beat, 0.).rem_euclid(1.),
            ],
            flags: [
                f32::from(w.tone),
                f32::from(w.success),
                f32::from(w.launch),
                f32::from(w.gentle),
            ],
            viewport: [size.0.max(1) as f32, size.1.max(1) as f32, 0., 0.],
        }
    }
}
pub(super) struct Tunnel {
    data: wgpu::Buffer,
    group: wgpu::BindGroup,
    single: wgpu::RenderPipeline,
    multi: wgpu::RenderPipeline,
}
impl Tunnel {
    pub fn new(d: &Device) -> Self {
        let data = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("warp timing"),
            contents: bytemuck::bytes_of(&Uniform::new(Warp::default(), (1, 1))),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("warp"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(size_of::<Uniform>() as u64),
                },
                count: None,
            }],
        });
        let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("warp"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: data.as_entire_binding(),
            }],
        });
        let shader = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("warp cylinder"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../../shaders/tunnel.wgsl").into()),
        });
        let job = Job {
            glass: 0,
            vertex: "triangle",
            fragment: Some("tunnel"),
            target: super::HDR,
            depth: Some(false),
            buffers: &[],
            groups: &[&layout],
        };
        Self {
            data,
            group,
            single: job.samples(d, &shader, 1),
            multi: job.samples(d, &shader, 4),
        }
    }
    pub fn upload(&self, q: &wgpu::Queue, warp: Warp, size: (u32, u32)) {
        q.write_buffer(&self.data, 0, bytemuck::bytes_of(&Uniform::new(warp, size)));
    }
    pub fn draw(&self, r: &mut wgpu::RenderPass<'_>, samples: u32) {
        r.set_pipeline(if samples == 4 {
            &self.multi
        } else {
            &self.single
        });
        r.set_bind_group(0, &self.group, &[]);
        r.draw(0..3, 0..1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tunnel_shader_and_uniform_are_valid() {
        let source = include_str!("../../shaders/tunnel.wgsl");
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap();
        assert_eq!(size_of::<Uniform>(), 48);
        let u = Uniform::new(
            Warp {
                seconds: f32::NAN,
                remaining: f32::INFINITY,
                angle: f32::NEG_INFINITY,
                beat: -0.25,
                ..Default::default()
            },
            (0, 0),
        );
        assert!(
            bytemuck::cast_slice::<_, f32>(&[u])
                .iter()
                .all(|n| n.is_finite())
        );
        assert_eq!(u.timing, [0., 0., 0., 0.75]);
    }
}
