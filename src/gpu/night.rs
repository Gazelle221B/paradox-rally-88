//! 80年代の夜。素材がそろっているときだけ確保する描画用の状態。
mod buddy;
mod draw;
mod frame;
mod pipeline;
mod targets;
use super::*;
use crate::{scene::night::Frame, start::Visual};
use glam::{Mat4, Vec3};
use pak::art::{self, Art};
use rally::track::Era;
use targets::pass;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    Main,
    Mirror,
    Live,
    Shadow(u32),
}
impl Pass {
    fn index(self) -> usize {
        match self {
            Self::Main => 0,
            Self::Mirror => 1,
            Self::Live => 2,
            Self::Shadow(i) => 3 + i as usize,
        }
    }
}
#[derive(Clone, Copy)]
struct Settings {
    light: bool,
    mirror: bool,
    samples: u32,
    blur: bool,
}
impl Settings {
    fn new(v: Visual) -> Self {
        Self {
            light: v.light,
            mirror: v.mirror(),
            samples: if v.msaa() { 4 } else { 1 },
            blur: v.blur(),
        }
    }
    fn map_size(self) -> u32 {
        if self.light { 1024 } else { 2048 }
    }
    fn cascades(self) -> u32 {
        if self.light { 2 } else { 3 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum World {
    City,
    Ancient,
    Touge,
    Skyway,
    Orbit,
    Tunnel,
}

struct Expedition {
    terrain: material::Uploaded,
    sky: BindGroup,
    avatar: buddy::Avatar,
    source: std::sync::Arc<pak::buddy::Buddy>,
    hi: bool,
}

pub(super) struct Night {
    settings: Settings,
    pub hi: bool,
    look: frame::Look,
    pipes: pipeline::Pipes,
    targets: targets::Targets,
    car: material::Uploaded,
    era: material::Uploaded,
    cameras: Vec<targets::CameraBuffer>,
    instances: Buffer,
    items: Vec<Instance>,
    previous: Option<(Mat4, World)>,
    expedition: Option<Expedition>,
    shadows: timing::Timing,
    color: timing::Timing,
}

impl Night {
    pub fn new(
        gpu: &Renderer,
        ctx: &Context,
        v: Visual,
        car: &[u8],
        era: &[u8],
    ) -> Result<Self, String> {
        if !ctx
            .device
            .features()
            .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
        {
            return Err("この端末には対応していません".into());
        }
        let settings = Settings::new(v);
        let look = frame::Look::read()?;
        let d = &ctx.device;
        let (car, era) = (Art::read(car)?, Art::read(era)?);
        if car.kind != art::CAR
            || era.kind != art::ERA
            || era.geometry.groups.iter().any(|g| g.role != 0)
        {
            return Err("車と街の組み合わせが正しくありません".into());
        }
        let pipes = pipeline::Pipes::new(d, &gpu.layouts, settings);
        let upload = |a| material::Uploaded::new(ctx, &pipes.layouts.materials, a, settings.light);
        let (car, era) = (upload(car), upload(era));
        let targets = targets::Targets::new(
            d,
            &gpu.targets,
            &pipes,
            era.cube.as_ref().unwrap(),
            settings,
        );
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let cameras = (0..settings.cascades() + 3)
            .map(|_| targets::CameraBuffer::new(d, &pipes.layouts.frame, &sampler))
            .collect();
        Ok(Self {
            settings,
            look,
            hi: false,
            pipes,
            targets,
            car,
            era,
            cameras,
            instances: instance_buffer(d, 64),
            items: Vec::with_capacity(32),
            previous: None,
            expedition: None,
            shadows: timing::Timing::with_count(
                ctx,
                2 * (settings.cascades() + u32::from(settings.mirror)),
            ),
            color: timing::Timing::with_count(ctx, 2 * (5 + u32::from(settings.blur))),
        })
    }
    pub fn upgrade(&mut self, ctx: &Context, car: &[u8], era: &[u8]) -> Result<(), String> {
        if self.settings.light || self.hi {
            return Ok(());
        }
        let car = self.car.details(car)?;
        let era = self.era.details(era)?;
        self.car.upgrade(ctx, &self.pipes.layouts.materials, car);
        self.era.upgrade(ctx, &self.pipes.layouts.materials, era);
        self.hi = true;
        Ok(())
    }
    pub(super) fn expedition(
        &mut self,
        ctx: &Context,
        play: &mut crate::play::Play,
        ancient: &[u8],
        model: &[u8],
    ) -> Result<(), String> {
        let a = Art::read(ancient)?;
        if a.kind != art::ERA
            || a.geometry.groups.iter().any(|g| g.role > 8)
            || (0..9).any(|role| {
                (0..3).any(|lod| {
                    !a.geometry
                        .groups
                        .iter()
                        .any(|g| g.role == role && g.lod_mask & (1 << lod) != 0)
                })
            })
        {
            return Err("古代の景色の組み合わせが正しくありません".into());
        }
        let source = std::sync::Arc::new(pak::buddy::Buddy::read(model)?);
        play.board(source.clone())?;
        let terrain =
            material::Uploaded::new(ctx, &self.pipes.layouts.materials, a, self.settings.light);
        let d = &ctx.device;
        let sky = self.targets.environment(
            d,
            &self.pipes,
            terrain.cube.as_ref().ok_or("古代の空がありません")?,
        );
        let avatar = buddy::Avatar::new(d, &ctx.queue, &self.pipes.layouts.frame, &source);
        self.expedition = Some(Expedition {
            terrain,
            sky,
            avatar,
            source,
            hi: false,
        });
        self.reset();
        Ok(())
    }
    pub(super) fn details(
        &mut self,
        ctx: &Context,
        ancient: &[u8],
        model: &[u8],
    ) -> Result<(), String> {
        let e = self
            .expedition
            .as_mut()
            .ok_or("相棒と古代の基本データがありません")?;
        if self.settings.light || e.hi {
            return Ok(());
        }
        let details = e.terrain.details(ancient)?;
        e.avatar.detail(&ctx.device, &ctx.queue, &e.source, model)?;
        e.terrain
            .upgrade(ctx, &self.pipes.layouts.materials, details);
        e.hi = true;
        Ok(())
    }
    fn extra_bytes(&self) -> (u64, u64) {
        self.expedition.as_ref().map_or((0, 0), |e| {
            let (textures, geometry) = e.avatar.bytes();
            (
                textures + e.terrain.texture_bytes,
                geometry + e.terrain.geometry_bytes,
            )
        })
    }
    pub fn resize(&mut self, d: &Device, main: &Targets) {
        self.targets = targets::Targets::new(
            d,
            main,
            &self.pipes,
            self.era.cube.as_ref().unwrap(),
            self.settings,
        );
        if let Some(e) = &mut self.expedition {
            e.sky = self
                .targets
                .environment(d, &self.pipes, e.terrain.cube.as_ref().unwrap());
        }
        self.previous = None;
    }
    pub(super) fn first_shadow(&self) -> View {
        self.targets.shadows[0].clone()
    }
    pub(super) fn has_multisample_depth(&self) -> bool {
        self.targets.depth.is_some()
    }
    pub fn wants_hi(&self) -> bool {
        !self.settings.light && !self.hi
    }
    pub fn reset(&mut self) {
        self.previous = None;
    }
    pub fn target_bytes(&self) -> u64 {
        self.targets.bytes
    }
    pub fn allocated(&self) -> u64 {
        let extra = self.extra_bytes();
        self.targets.bytes
            + extra.0
            + extra.1
            + self.instances.size()
            + self.cameras.iter().map(|c| c.data.size()).sum::<u64>()
            + self.shadows.bytes()
            + self.color.bytes()
            + self.car.geometry_bytes
            + self.era.geometry_bytes
            + self.car.texture_bytes
            + self.era.texture_bytes
            + 3 * 8192
    }
    fn times(&self, stats: &mut Stats, reflect: bool) {
        let (Some(light), Some(c)) = (self.shadows.latest(), self.color.latest()) else {
            return;
        };
        let n = self.settings.cascades() as usize;
        let shade = light[..n].iter().sum::<f64>();
        let mirror = if reflect { light[n] } else { 0. };
        let start = if self.settings.blur { 2 } else { 1 };
        let post = c[1..].iter().sum();
        stats.gpu_stages_ms = Some([shade, mirror, c[0], post]);
        stats.gpu_pass_ms = Some([
            shade + mirror,
            c[0] + if self.settings.blur { c[1] } else { 0. },
            c[start],
            c[start + 1],
            c[start + 2],
            c[start + 3],
        ]);
    }
    pub fn render(
        &mut self,
        gpu: &mut Renderer,
        ctx: &Context,
        output: &View,
        picture: &Picture<'_>,
        mut globals: Globals,
    ) -> Stats {
        let frame = picture.night.as_ref().unwrap();
        let t = &gpu.targets;
        let mirror_visible = frame
            .mirror_bounds
            .is_none_or(|(center, radius)| picture.camera.sees(center, radius));
        let mirror = frame.mirror_weight > 0. && self.settings.mirror && mirror_visible;
        let blur = self.settings.blur;
        let (tex, geo) = self.extra_bytes();
        let mut stats = Stats {
            avatar: self.expedition.is_some() && picture.rider.is_some(),
            ancient: self.expedition.is_some() && frame.era == Era::Ancient && !frame.warp,
            warp: frame.warp,
            extras_hi: self.expedition.as_ref().is_some_and(|e| e.hi),
            night: frame.straight,
            hi: self.hi,
            reflection: mirror,
            texture_bytes: tex + self.car.texture_bytes + self.era.texture_bytes,
            geometry_bytes: geo
                + self.car.geometry_bytes
                + self.era.geometry_bytes
                + gpu.vertices.size()
                + gpu.indices.size(),
            target_bytes: self.targets.bytes + gpu.target_bytes(),
            gpu_bytes: gpu.allocated_bytes() + self.allocated(),
            ..Default::default()
        };
        self.shadows.collect(ctx);
        self.color.collect(ctx);
        let shade_slot = self.shadows.free();
        let color_slot = self.color.free();
        let world = if frame.warp {
            World::Tunnel
        } else if frame.street.is_some() {
            World::City
        } else {
            match frame.era {
                Era::Modern => World::Touge,
                Era::NearFuture => World::Skyway,
                Era::FarFuture => World::Orbit,
                _ => World::Ancient,
            }
        };
        if matches!(
            world,
            World::City | World::Touge | World::Skyway | World::Orbit
        ) {
            let mood = self.look.mood(frame.era);
            globals.sun = mood.sun.extend(mood.bloom);
            globals.film.x = mood.exposure;
        }
        // ワープ前の絵や小窓を、次の時代の最初の1枚に重ねない。
        if self.previous.is_some_and(|(_, prev)| prev != world) {
            self.reset();
            gpu.live.invalidate();
        }
        ctx.queue
            .write_buffer(&gpu.globals, 0, bytemuck::bytes_of(&globals));
        let uniform = frame::Uniform::new(
            globals,
            &self.look,
            frame,
            self.settings,
            mirror,
            self.previous.filter(|_| !picture.photo).map(|(vp, _)| vp),
        );
        self.previous = Some((globals.vp, world));
        self.look.place(frame, &mut self.items);
        if let Some(e) = &self.expedition
            && let Some(animation) = picture.rider
        {
            e.avatar.upload(&ctx.queue, frame.car, animation);
            self.items.extend(frame.props.iter().map(|p| Instance {
                pose: p.pose,
                props: glam::Vec4::X,
            }));
        }
        if self.items.len() as u64 * size_of::<Instance>() as u64 > self.instances.size() {
            self.instances = instance_buffer(&ctx.device, self.items.len().next_power_of_two());
        }
        ctx.queue
            .write_buffer(&self.instances, 0, bytemuck::cast_slice(&self.items));
        let upload = |pass: Pass| {
            ctx.queue.write_buffer(
                &self.cameras[pass.index()].data,
                0,
                bytemuck::bytes_of(&uniform.for_view(pass)),
            )
        };
        let mut encoder = ctx.device.create_command_encoder(&Default::default());
        let draw = |kind| draw::Draw {
            gpu,
            frame,
            camera: &picture.camera,
            night: self,
            pass: kind,
        };
        for (i, shadow) in self.targets.shadows.iter().enumerate() {
            let kind = Pass::Shadow(i as u32);
            upload(kind);
            let mut r = pass(
                &mut encoder,
                "moon shadow",
                None,
                Some(shadow),
                None,
                self.shadows.writes(shade_slot, i as u32),
            );
            draw(kind).render(&mut r, &mut stats);
        }
        if mirror {
            upload(Pass::Mirror);
            let mut r = pass(
                &mut encoder,
                "mirror",
                Some(&self.targets.mirror),
                Some(&self.targets.mirror_depth),
                None,
                self.shadows.writes(shade_slot, self.settings.cascades()),
            );
            draw(Pass::Mirror).render(&mut r, &mut stats);
        }
        if gpu.live.refresh(ctx, &mut encoder, picture.live.as_ref())
            && let Some(live) = &picture.live
        {
            let camera = &live.camera;
            let inset = uniform.for_live(camera);
            ctx.queue.write_buffer(
                &self.cameras[Pass::Live.index()].data,
                0,
                bytemuck::bytes_of(&inset),
            );
            let mut r = gpu.live.begin(&mut encoder);
            draw::Draw {
                gpu,
                frame,
                camera,
                night: self,
                pass: Pass::Live,
            }
            .render(&mut r, &mut stats);
        }
        upload(Pass::Main);
        let target = self.targets.sharp.as_ref().unwrap_or(&t.color);
        {
            let color = self.targets.color.as_ref().unwrap_or(target);
            let depth = self.targets.depth.as_ref().or(t.depth.as_ref()).unwrap();
            let resolve = (self.settings.samples > 1).then_some(target);
            let mut r = pass(
                &mut encoder,
                "night",
                Some(color),
                Some(depth),
                resolve,
                self.color.writes(color_slot, 0),
            );
            let before = stats.draws;
            draw::Draw {
                gpu,
                frame,
                camera: &picture.camera,
                night: self,
                pass: Pass::Main,
            }
            .render(&mut r, &mut stats);
            stats.main_draws = stats.draws - before;
        }
        if let Some(pipe) = &self.pipes.motion {
            let mut r = pass(
                &mut encoder,
                "camera blur",
                Some(&t.color),
                None,
                None,
                self.color.writes(color_slot, 1),
            );
            r.set_pipeline(pipe);
            r.set_bind_group(0, &self.cameras[0].group, &[]);
            r.set_bind_group(1, self.targets.motion.as_ref().unwrap(), &[]);
            r.draw(0..3, 0..1);
            stats.draws += 1;
            stats.triangles += 1;
        }
        for (i, (label, to, input, pipe)) in [
            ("bright", &t.glow, &t.from_color, &gpu.pipes.bright),
            ("blur x", &t.scratch, &t.from_glow, &gpu.pipes.blur_x),
            ("blur y", &t.glow, &t.from_scratch, &gpu.pipes.blur_y),
            ("film", output, &t.combined, &gpu.pipes.film),
        ]
        .into_iter()
        .enumerate()
        {
            let mut r = pass(
                &mut encoder,
                label,
                Some(to),
                None,
                None,
                self.color
                    .writes(color_slot, i as u32 + 1 + u32::from(blur)),
            );
            r.set_pipeline(pipe);
            r.set_bind_group(0, &gpu.common, &[]);
            r.set_bind_group(1, input, &[]);
            r.draw(0..3, 0..1);
            stats.draws += 1;
            stats.triangles += 1;
        }
        if picture.live.is_some() {
            gpu.live.composite(
                &mut encoder,
                output,
                t.size,
                &gpu.common,
                &gpu.pipes,
                &mut stats,
            );
        }
        if !picture.photo {
            let n = gpu
                .overlay
                .draw(&ctx.queue, &mut encoder, output, t.size, &picture.hud);
            stats.draws += u32::from(n != 0);
            stats.triangles += n;
        }
        gpu.live.resolve(&mut encoder, picture.live.is_some());
        self.shadows.resolve(&mut encoder, shade_slot);
        self.color.resolve(&mut encoder, color_slot);
        ctx.queue.submit([encoder.finish()]);
        gpu.live.submitted(picture.live.is_some());
        self.shadows.read(shade_slot);
        self.color.read(color_slot);
        stats.live_gpu_ms = gpu.live.elapsed(picture.live.is_some());
        self.times(&mut stats, mirror);
        stats
    }
}
