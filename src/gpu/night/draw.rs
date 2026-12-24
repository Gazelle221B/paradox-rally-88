//! 影と鏡には、それぞれに必要な形だけを送る。通常の走行以外では測定の印を付けない。
use super::*;
use crate::view::Camera;

pub(super) struct Draw<'a> {
    pub gpu: &'a Renderer,
    pub frame: &'a Frame<'a>,
    pub camera: &'a Camera,
    pub night: &'a Night,
    pub pass: Pass,
}
fn submit(
    r: &mut wgpu::RenderPass<'_>,
    indices: std::ops::Range<u32>,
    instances: std::ops::Range<u32>,
    stats: &mut Stats,
) {
    stats.draws += 1;
    stats.triangles += (indices.len() / 3 * instances.len()) as u32;
    r.draw_indexed(indices, 0, instances);
}

impl Draw<'_> {
    fn color(&self) -> Option<&pipeline::Color> {
        match self.pass {
            Pass::Shadow(_) => None,
            Pass::Mirror | Pass::Live => Some(
                self.night
                    .pipes
                    .mirror
                    .as_ref()
                    .unwrap_or(&self.night.pipes.main),
            ),
            Pass::Main => Some(&self.night.pipes.main),
        }
    }
    fn near(&self, center: Vec3, radius: f32) -> bool {
        let d = self.camera.eye.distance(center) - radius;
        match self.pass {
            Pass::Shadow(index) => d < [19., 74., 260.][index as usize],
            Pass::Mirror => d < 116. && self.camera.sees(center, radius + 9.),
            Pass::Live => false,
            Pass::Main => d < 260. && self.camera.sees(center, radius),
        }
    }
    fn street(&self, r: &mut wgpu::RenderPass<'_>, stats: &mut Stats) {
        let models = self.gpu;
        r.set_vertex_buffer(0, models.vertices.slice(..));
        r.set_vertex_buffer(1, models.instances.slice(..));
        r.set_index_buffer(models.indices.slice(..), wgpu::IndexFormat::Uint32);
        if let Some(color) = self.color() {
            r.set_pipeline(&color.street);
            r.set_bind_group(2, &self.night.era.sets[1], &[]);
        } else {
            r.set_pipeline(&self.night.pipes.depth);
        }
        for batch in models.batches.iter().filter(|b| !b.transparent) {
            let part = &models.parts[batch.model.0];
            let kind = models.items[batch.instances.start as usize].props.y as u32;
            if matches!(self.pass, Pass::Shadow(_)) && !part.shadow {
                continue;
            }
            if self.pass == Pass::Live && kind != 1 {
                continue;
            }
            if self.pass == Pass::Mirror && !matches!(kind, 1 | 2) {
                continue;
            }
            if matches!(kind, 2 | 3) && !self.near(part.center, part.radius) {
                continue;
            }
            submit(r, part.indices.clone(), batch.instances.clone(), stats);
        }
    }
    fn asset(&self, r: &mut wgpu::RenderPass<'_>, stats: &mut Stats, car: bool, glass: bool) {
        let asset = if car {
            &self.night.car
        } else {
            &self.night.era
        };
        if let Some(color) = self.color() {
            r.set_pipeline(if glass { &color.glass } else { &color.mesh });
            r.set_bind_group(2, &asset.sets[0], &[]);
        } else {
            r.set_pipeline(&self.night.pipes.depth);
        }
        r.set_vertex_buffer(0, asset.vertices.slice(..));
        r.set_vertex_buffer(1, self.night.instances.slice(..));
        r.set_index_buffer(asset.indices.slice(..), wgpu::IndexFormat::Uint32);
        let first = if car { 0 } else { 8 };
        let count = if car {
            1
        } else {
            let Some(street) = self.frame.street else {
                return;
            };
            street.blocks.len()
        };
        for i in first..first + count {
            let lod = if car {
                match self.pass {
                    Pass::Main | Pass::Live if !self.night.settings.light => 0,
                    Pass::Shadow(1 | 2) => continue,
                    Pass::Main | Pass::Live | Pass::Mirror | Pass::Shadow(_) => 2,
                }
            } else {
                let at = self.night.items[i]
                    .pose
                    .transform_point3(Vec3::new(-6., 10., -15.));
                if !self.near(at, 20.) {
                    continue;
                }
                let d = self.camera.eye.distance(at);
                let level = u32::from(d > 53.) + u32::from(d > 108.);
                let lower = self.night.settings.light || self.pass != Pass::Main;
                (level + u32::from(lower)).min(2)
            };
            for g in &asset.groups {
                if (g.alpha == 2) != glass
                    || g.lod_mask & (1u32 << lod) == 0
                    || (car && g.role == 6 && self.frame.open)
                {
                    continue;
                }
                let index = i as u32 + g.role;
                if car && self.pass == Pass::Main {
                    stats.car_triangles += g.count / 3;
                }
                submit(r, g.first..g.first + g.count, index..index + 1, stats);
            }
        }
    }
    fn ghost(&self, r: &mut wgpu::RenderPass<'_>, stats: &mut Stats) {
        let gpu = self.gpu;
        r.set_bind_group(0, &gpu.common, &[]);
        r.set_bind_group(1, &gpu.lighting, &[]);
        r.set_vertex_buffer(0, gpu.vertices.slice(..));
        r.set_vertex_buffer(1, gpu.instances.slice(..));
        r.set_index_buffer(gpu.indices.slice(..), wgpu::IndexFormat::Uint32);
        for batch in gpu.batches.iter().filter(|b| b.transparent) {
            let part = &gpu.parts[batch.model.0];
            if batch.depth {
                r.set_pipeline(&self.night.pipes.echo_depth);
                submit(r, part.indices.clone(), batch.instances.clone(), stats);
            }
            r.set_pipeline(&self.night.pipes.echo);
            submit(r, part.indices.clone(), batch.instances.clone(), stats);
        }
    }
    pub fn render(&self, r: &mut wgpu::RenderPass<'_>, stats: &mut Stats) {
        let views = &self.night.targets;
        r.set_bind_group(0, &self.night.cameras[self.pass.index()].group, &[]);
        match self.pass {
            Pass::Mirror => r.set_bind_group(1, &views.mirror_lighting, &[]),
            Pass::Live | Pass::Main => r.set_bind_group(1, &views.lighting, &[]),
            Pass::Shadow(_) => {}
        }
        self.asset(r, stats, true, false);
        self.street(r, stats);
        if self.pass != Pass::Live {
            self.asset(r, stats, false, false);
        }
        if let Some(color) = self.color() {
            r.set_pipeline(&color.sky);
            r.draw(0..3, 0..1);
            stats.draws += 1;
            stats.triangles += 1;
            if self.pass != Pass::Live {
                self.asset(r, stats, false, true);
            }
            self.asset(r, stats, true, true);
            if self.pass == Pass::Main {
                self.ghost(r, stats);
            }
        }
    }
}
