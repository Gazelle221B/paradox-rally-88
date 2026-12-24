//! 走行中の画面表示。渡された値だけから絵を作り、できあがった画面の上に1回で重ねる。
//! 配置の正は `docs/features/camera-hud/design.md` の「画面表示」。
use crate::ink::{Color, Ink, Point};
use wgpu::{Buffer, BufferUsages, Device, TextureFormat, TextureView};

mod companion;
mod icons;
mod letters;
mod meters;
mod notices;
mod traffic;
mod warp;
pub use traffic::Traffic;

const SHADER: &str = include_str!("../shaders/hud.wgsl");

/// 色と、時代の名前を決める。配置は変えない。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// 1970〜80年代。赤橙、暖かい白、墨。
    #[default]
    Y1980,
    /// 古代。青緑、金の砂、墨。
    Ancient,
    /// 現代。新緑、朝の山吹、深緑。
    Modern,
    /// 近未来。橙、青緑の光、夜の藍。
    Near,
    /// 超未来。紫、氷の白、宇宙の黒。
    Far,
}
impl From<rally::track::Era> for Look {
    fn from(era: rally::track::Era) -> Self {
        use rally::track::Era::*;
        match era {
            Ancient | Medieval | EarlyModern => Self::Ancient,
            Y1980 => Self::Y1980,
            Modern => Self::Modern,
            NearFuture => Self::Near,
            FarFuture => Self::Far,
        }
    }
}

/// 画面を暗くした訳。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fall {
    Crash,
    /// コースの外へ落ちた。
    Drop,
    /// 復帰のキーを押した。
    Return,
}

/// ゲートを通った結果。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gate {
    pub success: bool,
    /// 終わった周と、そのタイム(千分の1秒。未達の罰は入れない)。
    pub lap: u16,
    pub lap_millis: u32,
    /// ゲートの面での速さ。小数を切り捨てた値。
    pub mph: u32,
    /// 未達で足した時間(千分の1秒)。成功なら使わない。
    pub penalty_millis: u32,
    /// 終わった周の時代と、次の時代。最後の周なら、次は `None`。
    pub from: Look,
    pub next: Option<Look>,
}

/// いまの場面。`dark` は暗さで、0 なら走りの絵のまま、1 なら絵を全部隠す。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Scene {
    /// 開始待ち。題名と、始めるボタンだけ。
    #[default]
    Ready,
    /// 3、2、1。`guide` を立てると、下の端に操作の記号を出す(速度とニトロは隠す)。
    Count {
        number: u8,
        guide: bool,
    },
    Drive,
    Fall {
        why: Fall,
        dark: f32,
    },
    Gate {
        gate: Gate,
        dark: f32,
    },
    /// 最終結果。`warped` は、88 に届いた周の印。1周目が、いちばん下の桁。
    Finish {
        warped: u32,
    },
}

/// 新記録で上書きする前の自己ベストか、走りの設計にある目安との差。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Comparison {
    Best(i64),
    Target(i64),
}
impl Comparison {
    pub(crate) fn lap(era: rally::track::Era, ms: u32, best: Option<u32>) -> Self {
        use rally::track::Era::*;
        if let Some(previous) = best {
            return Self::Best(i64::from(ms) - i64::from(previous));
        }
        // docs/features/driving/design.md「目安タイム」。表示のみに使用。
        let target = match era {
            Ancient => 68_250,
            Medieval => 65_560,
            EarlyModern => 63_200,
            Y1980 => 60_240,
            Modern => 55_550,
            NearFuture => 57_680,
            FarFuture => 52_130,
        };
        Self::Target(i64::from(ms) - target)
    }
}

/// 1フレームの画面表示に要る値の全部。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hud {
    pub traffic: Traffic,
    pub(crate) overlay_menu: bool,
    /// Use transparent captions over the rendered transition tube.
    pub transition: bool,
    pub(crate) comparison: Option<Comparison>,
    pub live: bool,
    pub scatter: f32,
    pub gentle: bool,
    pub audio_sync_ms: i16,
    pub assist_mode: u8,
    pub can_assist: bool,
    pub new_best: bool,
    pub best_lap: Option<u32>,
    pub look: Look,
    pub scene: Scene,
    /// 速さ。小数を切り捨てた値。
    pub mph: u32,
    /// ワープに要る速さ。目盛りに印を付ける。0 なら付けない。
    pub target_mph: u32,
    /// ニトロの残り(本)。0〜3。
    pub nitro: f32,
    pub tanks: u8,
    /// 効いているニトロの、残り時間の割合。0 なら、効いていない。
    pub burn: f32,
    /// いまの周。1 から。
    pub lap: u16,
    pub laps: u16,
    /// ここまでの合計タイム(千分の1秒)。
    pub total_millis: u32,
    /// 「R で復帰」の案内を出す。
    pub return_hint: bool,
    /// ポーズの表示を、いまの場面に重ねる。
    pub paused: bool,
}

/// 時代ごとの色。
struct Palette {
    ink: Color,
    paper: Color,
    /// 帯と印の色。
    accent: Color,
    /// 80 mph からの数字と、効いているニトロの色。
    hot: Color,
}
impl Look {
    fn palette(self) -> &'static Palette {
        match self {
            Look::Y1980 => &Palette {
                ink: [24, 21, 25, 255],
                paper: [255, 245, 226, 255],
                accent: [226, 58, 28, 255],
                hot: [255, 104, 44, 255],
            },
            Look::Ancient => &Palette {
                ink: [16, 26, 29, 255],
                paper: [250, 236, 200, 255],
                accent: [226, 172, 84, 255],
                hot: [58, 214, 186, 255],
            },
            Look::Modern => &Palette {
                ink: [16, 28, 26, 255],
                paper: [248, 252, 246, 255],
                accent: [46, 184, 114, 255],
                hot: [255, 198, 42, 255],
            },
            Look::Near => &Palette {
                ink: [10, 18, 30, 255],
                paper: [230, 244, 244, 255],
                accent: [255, 138, 44, 255],
                hot: [50, 226, 214, 255],
            },
            Look::Far => &Palette {
                ink: [12, 10, 30, 255],
                paper: [238, 240, 255, 255],
                accent: [132, 96, 255, 255],
                hot: [116, 214, 255, 255],
            },
        }
    }
}

fn compose(ink: &mut Ink, hud: &Hud) {
    let colors = hud.look.palette();
    if hud.overlay_menu {
        return;
    }
    if hud.paused {
        // 真ん中の案内と屋根の印を隠し、止めたときの時計は残す。
        meters::clock(ink, colors, hud);
        notices::pause(ink, colors, hud);
        return;
    }
    match hud.scene {
        Scene::Ready => {
            notices::ready(ink, colors);
            notices::settings(ink, colors, hud, ink.size().y - 234.);
        }
        Scene::Count { number, guide } => {
            meters::clock(ink, colors, hud);
            if guide {
                notices::guide(ink, colors);
            } else {
                meters::dash(ink, colors, hud);
            }
            if hud.transition && guide {
                warp::launch(ink, colors, hud, number);
            } else {
                notices::count(ink, colors, number);
            }
        }
        Scene::Drive => {
            traffic::draw(ink, colors, &hud.traffic);
            meters::clock(ink, colors, hud);
            meters::dash(ink, colors, hud);
            if hud.live {
                companion::frame(ink, colors);
            }
            if hud.return_hint {
                notices::return_hint(ink, colors);
            }
        }
        Scene::Fall { why, dark } => {
            let dark = share(dark);
            ink.alpha = 1. - dark;
            meters::dash(ink, colors, hud);
            ink.alpha = 1.;
            notices::fall(ink, colors, why, dark, hud.scatter, hud.gentle);
            // 暗い間も時計は進むので、隠さない。
            meters::clock(ink, colors, hud);
        }
        Scene::Gate { gate, dark } => {
            let dark = share(dark);
            ink.alpha = 1. - dark;
            meters::dash(ink, colors, hud);
            ink.alpha = 1.;
            if hud.transition {
                warp::gate(ink, colors, hud, &gate);
            } else {
                notices::gate(ink, colors, &gate, dark, hud.traffic.band);
            }
            meters::clock(ink, colors, hud);
        }
        Scene::Finish { warped } => notices::finish(ink, colors, hud, warped),
    }
    if matches!(
        hud.scene,
        Scene::Drive | Scene::Gate { .. } | Scene::Fall { .. }
    ) {
        traffic::beat(ink, colors, &hud.traffic);
    }
}

/// 0〜1 に収める。数でない値は 0。
fn share(x: f32) -> f32 {
    if x.is_nan() { 0. } else { x.clamp(0., 1.) }
}

/// 画面表示を描く物。
pub struct Overlay {
    device: Device,
    pipeline: wgpu::RenderPipeline,
    points: Buffer,
    ink: Ink,
}
impl Overlay {
    /// `format` は、描く先(仕上げの絵と同じ)の形式。
    pub fn new(device: &Device, format: TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hud"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hud"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hud"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("hud_vs"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Point>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0=>Float32x2,1=>Unorm8x4],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(if format.has_srgb_suffix() {
                    "hud_srgb_fs"
                } else {
                    "hud_fs"
                }),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            points: point_buffer(device, 16 * 1024),
            device: device.clone(),
            pipeline,
            ink: Ink::default(),
        }
    }

    /// `output` に描いてある絵の上へ重ね、描いた三角形の数を返す。`size` は `output` の大きさ。
    /// 頂点は1つのバッファで送るので、1回の `submit` につき、呼ぶのは1度だけ。
    pub(crate) fn allocated_bytes(&self) -> u64 {
        self.points.size()
    }

    pub fn draw(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        output: &TextureView,
        size: (u32, u32),
        hud: &Hud,
    ) -> u32 {
        self.ink.begin(size);
        compose(&mut self.ink, hud);
        let count = self.ink.points().len();
        if count == 0 {
            return 0;
        }
        let bytes: &[u8] = bytemuck::cast_slice(self.ink.points());
        if bytes.len() as u64 > self.points.size() {
            self.points = point_buffer(&self.device, count.next_power_of_two());
        }
        queue.write_buffer(&self.points, 0, bytes);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("hud"),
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
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.points.slice(..bytes.len() as u64));
        pass.draw(0..count as u32, 0..1);
        count as u32 / 3
    }
}
fn point_buffer(device: &Device, count: usize) -> Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hud"),
        size: (count * size_of::<Point>()) as u64,
        usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

#[cfg(test)]
mod tests;
