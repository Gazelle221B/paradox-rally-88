//! 影と鏡には、それぞれに必要な形だけを送る。通常の走行以外では測定の印を付けない。
use super::*;
use crate::view::Camera;
use rally::track::Era;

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
    fn terrain(&self) -> Option<&Expedition> {
        if self.frame.era == Era::Ancient && !self.frame.warp {
            self.night.expedition.as_ref()
        } else {
            None
        }
    }

    fn light(&self, r: &mut wgpu::RenderPass<'_>) {
        let t = &self.night.targets;
        let group = match self.pass {
            Pass::Shadow(_) => return,
            Pass::Mirror => &t.mirror_lighting,
            _ => self.terrain().map_or(&t.lighting, |e| &e.sky),
        };
        r.set_bind_group(1, group, &[]);
    }

    // The visible list is ordered by role and LOD. Give the GPU one range per group,
    // using the first eight transforms exclusively for the car.
    fn volcanic(
        &self,
        r: &mut wgpu::RenderPass<'_>,
        stats: &mut Stats,
        asset: &material::Uploaded,
        glass: bool,
    ) {
        if matches!(self.pass, Pass::Live | Pass::Mirror | Pass::Shadow(1..)) {
            return;
        }
        if let Some(color) = self.color() {
            r.set_pipeline(if glass { &color.glass } else { &color.mesh });
            r.set_bind_group(2, &asset.sets[0], &[]);
        } else {
            r.set_pipeline(&self.night.pipes.depth);
        }
        r.set_vertex_buffer(0, asset.vertices.slice(..));
        r.set_vertex_buffer(1, self.night.instances.slice(..));
        r.set_index_buffer(asset.indices.slice(..), wgpu::IndexFormat::Uint32);
        let mut start = 8;
        for batch in self
            .frame
            .props
            .chunk_by(|a, b| a.role == b.role && a.lod == b.lod)
        {
            let first = batch[0];
            let end = start + batch.len() as u32;
            let shadow = matches!(self.pass, Pass::Shadow(_));
            if !shadow || first.lod == 0 {
                let level = if shadow { 2 } else { first.lod };
                for g in &asset.groups {
                    if (g.alpha == 2) == glass
                        && g.role == first.role
                        && g.lod_mask & (1 << level) != 0
                    {
                        if self.pass == Pass::Main {
                            stats.prop_triangles += g.count / 3 * (end - start);
                        }
                        submit(r, g.first..g.first + g.count, start..end, stats);
                    }
                }
            }
            start = end;
        }
    }
    /// 軽量では相棒の影を省き、全体を50万三角形以内に収める。車の影は残る。
    fn shows_avatar(&self) -> bool {
        match self.pass {
            Pass::Shadow(0) => !self.night.settings.light,
            Pass::Shadow(_) => false,
            Pass::Main | Pass::Mirror | Pass::Live => true,
        }
    }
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
            Pass::Mirror => {
                let reach = if self.frame.era == Era::Modern {
                    260.
                } else {
                    116.
                };
                d < reach && self.camera.sees(center, radius + 9.)
            }
            Pass::Live => false,
            // 霧の無い宇宙と、霧の薄い近未来では、道が途中で消えないようにする。
            Pass::Main => d < self.reach() && self.camera.sees(center, radius),
        }
    }
    fn reach(&self) -> f32 {
        match self.frame.era {
            Era::Modern => 520.,
            Era::NearFuture => 480.,
            Era::FarFuture => 1600.,
            _ => 260.,
        }
    }
    fn street(&self, r: &mut wgpu::RenderPass<'_>, stats: &mut Stats) {
        let models = self.gpu;
        r.set_vertex_buffer(0, models.vertices.slice(..));
        r.set_vertex_buffer(1, models.instances.slice(..));
        r.set_index_buffer(models.indices.slice(..), wgpu::IndexFormat::Uint32);
        if let Some(color) = self.color() {
            r.set_pipeline(&color.street);
            let terrain = self.terrain().map_or(&self.night.era, |e| &e.terrain);
            r.set_bind_group(2, &terrain.sets[1], &[]);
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
            if self.pass == Pass::Mirror
                && !(matches!(kind, 1 | 2)
                    || (self.frame.era == Era::Modern && matches!(kind, 3 | 4)))
            {
                continue;
            }
            if matches!(kind, 2 | 3) && !self.near(part.center, part.radius) {
                continue;
            }
            submit(r, part.indices.clone(), batch.instances.clone(), stats);
        }
    }
    fn asset(&self, r: &mut wgpu::RenderPass<'_>, stats: &mut Stats, car: bool, glass: bool) {
        if !car && let Some(e) = self.terrain() {
            return self.volcanic(r, stats, &e.terrain, glass);
        }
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
                if self.night.settings.light && matches!(self.pass, Pass::Shadow(_)) {
                    2 // 軽量の街の影は輪郭だけでよい。
                } else {
                    (level + u32::from(lower)).min(2)
                }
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
        let camera = &self.night.cameras[self.pass.index()].group;
        r.set_bind_group(0, camera, &[]);
        self.light(r);
        self.asset(r, stats, true, false);
        self.street(r, stats);
        if self.pass != Pass::Live {
            self.asset(r, stats, false, false);
        }
        if let Some(e) = &self.night.expedition
            && self.shows_avatar()
        {
            let before = stats.triangles;
            let samples = if self.pass == Pass::Main {
                self.night.settings.samples
            } else {
                1
            };
            e.avatar.draw(r, samples, self.color().is_none(), stats);
            if self.pass == Pass::Main {
                stats.avatar_triangles = stats.triangles - before;
            }
            self.light(r);
        }
        if let Some(color) = self.color() {
            if self.frame.warp && self.pass == Pass::Main {
                self.gpu.tunnel.draw(r, self.night.settings.samples);
                r.set_bind_group(0, camera, &[]);
                self.light(r);
            } else {
                r.set_pipeline(&color.sky);
                r.draw(0..3, 0..1);
            }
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
