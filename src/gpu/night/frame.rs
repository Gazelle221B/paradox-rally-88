//! カメラ、3段の影、路面の鏡、近い灯り。走行の計算には値を書き戻さない。
use super::*;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use rally::track::Era;
use serde_json::Value;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Lamp {
    position: Vec4,
    color: Vec4,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Light {
    shadow: [Mat4; 3],
    reflection: Mat4,
    previous: Mat4,
    moon: Vec4,
    mist: Vec4,
    ambient: Vec4,
    plane: Vec4,
    car: Vec4,
    forward: Vec4,
    options: Vec4,
    lamps: [Lamp; 8],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Uniform {
    pub globals: Globals,
    light: Light,
}
const _: () = assert!(size_of::<Globals>() == 256);

/// 時代の光。値は `data/eras/<時代>/look.json`。
pub(super) struct Mood {
    pub sun: Vec3,
    pub exposure: f32,
    pub bloom: f32,
    moon: Vec4,
    mist: Vec4,
    ambient: Vec4,
    wet: f32,
}
pub(super) struct Look {
    /// 1980年代、近未来、超未来、現代。
    moods: [Mood; 4],
    chassis: Mat4,
    pivots: [Vec3; 5],
}
fn vec(v: &Value) -> Result<Vec3, String> {
    let xyz: [f32; 3] = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
    Ok(Vec3::from_array(xyz))
}
fn scalar(v: &Value) -> Result<f32, String> {
    v.as_f64()
        .map(|x| x as f32)
        .ok_or_else(|| format!("invalid number {v}"))
}
fn parse(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}
impl Mood {
    fn read(text: &str) -> Result<Self, String> {
        let look = parse(text)?;
        Ok(Self {
            sun: vec(&look["moon"])?.normalize(),
            moon: vec(&look["moon_color"])?.extend(scalar(&look["environment"])?),
            mist: vec(&look["fog"])?.extend(scalar(&look["density"])?),
            ambient: vec(&look["ambient"])?.extend(0.),
            wet: scalar(&look["wetness"])?,
            exposure: scalar(&look["exposure"])?,
            bloom: scalar(&look["bloom"])?,
        })
    }
}
impl Look {
    pub fn read() -> Result<Self, String> {
        let car = parse(include_str!("../../../data/cars/car-2.json"))?;
        let mut pivots = [Vec3::ZERO; 5];
        for (i, p) in pivots[..4].iter_mut().enumerate() {
            *p = vec(&car["wheel_pivots"][i])?;
        }
        pivots[4] = vec(&car["steering_pivot"])?;
        Ok(Self {
            moods: [
                Mood::read(include_str!("../../../data/eras/1980/look.json"))?,
                Mood::read(include_str!("../../../data/eras/nearfut/look.json"))?,
                Mood::read(include_str!("../../../data/eras/farfut/look.json"))?,
                Mood::read(include_str!("../../../data/eras/modern/look.json"))?,
            ],
            chassis: Mat4::from_translation(vec(&car["translation"])?)
                * Mat4::from_rotation_y(scalar(&car["yaw_degrees"])?.to_radians()),
            pivots,
        })
    }
    pub fn mood(&self, era: Era) -> &Mood {
        &self.moods[match era {
            Era::NearFuture => 1,
            Era::FarFuture => 2,
            Era::Modern => 3,
            _ => 0,
        }]
    }
    /// 車輪の中心とハンドルの中心は変えない。元のメッシュをそのまま回す。
    pub fn place(&self, frame: &Frame<'_>, out: &mut Vec<Instance>) {
        out.clear();
        for role in 0..8 {
            let rotation = match role {
                1..=4 => {
                    Mat4::from_rotation_y(if role < 3 { frame.steer * 0.49 } else { 0. })
                        * Mat4::from_rotation_x(frame.spin)
                }
                5 => Mat4::from_rotation_z(frame.steer * 1.85),
                _ => Mat4::IDENTITY,
            };
            let origin = if (1..=5).contains(&role) {
                self.pivots[role - 1]
            } else {
                Vec3::ZERO
            };
            let pose = frame.car
                * self.chassis
                * Mat4::from_translation(origin)
                * rotation
                * Mat4::from_translation(-origin);
            out.push(Instance {
                pose,
                props: Vec4::new(1., 1., 0., 0.),
            });
        }
        if let Some(street) = frame.street {
            out.extend(street.blocks.iter().map(|&pose| Instance {
                pose,
                props: Vec4::X,
            }));
        }
    }
}

fn reflection(plane: Vec4) -> Mat4 {
    let n = plane.truncate().extend(0.);
    Mat4::IDENTITY - Mat4::from_cols(n * plane.x, n * plane.y, n * plane.z, n * plane.w) * 2.
}

fn cascade(g: &Globals, reach: f32, size: u32) -> Mat4 {
    let eye = g.eye.truncate();
    let far = g.inv.project_point3(Vec3::new(0., 0., 0.5));
    let center = eye + (far - eye).normalize() * reach * 0.39;
    let view = Mat4::look_at_rh(center + g.sun.truncate() * 340., center, Vec3::Y);
    let projection = Mat4::orthographic_rh(-reach, reach, -reach, reach, 1., 720.);
    // 影の絵の画素の中で、細い電線の位置が毎回ぶれないようにする。
    let m = projection * view;
    let unit = 2. / size as f32;
    let origin = m.w_axis.truncate() / unit;
    Mat4::from_translation(((origin.round() - origin) * unit).with_z(0.)) * m
}

impl Uniform {
    pub fn new(
        globals: Globals,
        look: &Look,
        frame: &Frame<'_>,
        settings: Settings,
        mirror_active: bool,
        prev: Option<Mat4>,
    ) -> Self {
        let location = frame.car.w_axis.truncate();
        let mut lamps = [Lamp::zeroed(); 8];
        let headlights = [-0.68, 0.68].map(|x| Lamp {
            position: frame
                .car
                .transform_point3(Vec3::new(x, 0.59, -2.12))
                .extend(29.),
            color: Vec4::new(38., 31., 22., 1.),
        });
        let street = frame.lights.iter().map(|&(p, c, r)| Lamp {
            position: p.extend(r),
            color: c.extend(0.),
        });
        let mut n = 0;
        let limit = if settings.light { 4 } else { lamps.len() };
        let distance = |l: &Lamp| {
            globals
                .eye
                .truncate()
                .distance_squared(l.position.truncate())
        };
        // 近い順に最大8灯だけ残す。走行中に配列の確保や全灯の並べ替えをしない。
        for lamp in headlights
            .into_iter()
            .take(if frame.lights.is_empty() { 0 } else { 2 })
            .chain(street)
        {
            let d = distance(&lamp);
            let at = lamps[..n].partition_point(|l| distance(l) <= d);
            if at == limit {
                continue;
            }
            n = (n + 1).min(limit);
            lamps.copy_within(at..n - 1, at + 1);
            lamps[at] = lamp;
        }
        let mirror = reflection(frame.plane);
        let reaches = if settings.light {
            [15., 60., 60.]
        } else {
            [15., 60., 250.]
        };
        let mood = look.mood(frame.era);
        // `shaders/pbr.wgsl` の daylight / caldera / skyway / orbit と同じ番号。
        let setting = match frame.era {
            _ if frame.warp => 1.,
            Era::Modern => 1.,
            Era::NearFuture => 3.,
            Era::FarFuture => 4.,
            _ if frame.volcanic => 2.,
            _ => f32::from(frame.street.is_none()),
        };
        let light = Light {
            shadow: reaches.map(|r| cascade(&globals, r, settings.map_size())),
            reflection: globals.vp * mirror,
            previous: prev.unwrap_or(globals.vp),
            moon: mood.moon,
            mist: mood.mist,
            ambient: mood.ambient.with_w(setting),
            plane: frame.plane,
            car: location.extend(if frame.era == Era::FarFuture {
                frame.rainbow
            } else {
                mood.wet
            }),
            forward: (-frame.car.z_axis.truncate()).extend(frame.sky),
            options: Vec4::new(
                n as f32,
                settings.cascades() as f32,
                if mirror_active {
                    frame.mirror_weight
                } else {
                    0.
                },
                0.,
            ),
            lamps,
        };
        Self { globals, light }
    }
    pub fn for_live(mut self, camera: &crate::view::Camera) -> Self {
        let s = live::SIZE as f32;
        self.globals.vp = camera.view;
        self.globals.inv = camera.view.inverse();
        self.globals.eye = camera.eye.extend(self.globals.eye.w);
        self.globals.size = Vec4::new(s, s, 1. / s, 1. / s);
        self.light.options.z = 0.;
        self
    }
    pub fn for_view(mut self, view: Pass) -> Self {
        match view {
            Pass::Shadow(i) => self.globals.vp = self.light.shadow[i as usize],
            Pass::Mirror => {
                self.globals.vp = self.light.reflection;
                self.globals.inv = self.globals.vp.inverse();
                self.globals.eye = reflection(self.light.plane)
                    .transform_point3(self.globals.eye.truncate())
                    .extend(self.globals.eye.w);
                self.light.options.w = 1.;
                self.light.options.z = 0.;
            }
            Pass::Live => unreachable!("live uses its own camera"),
            Pass::Main => {}
        }
        self
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plane_mirror_is_its_own_inverse() {
        let n = Vec3::new(0.05, 1., 0.02).normalize();
        let plane = n.extend(-8.);
        let m = reflection(plane);
        let pos = Vec3::new(13., 23., -18.);
        let q = m.transform_point3(pos);
        assert!((pos - m.transform_point3(q)).length() < 0.0001);
        assert!((plane.dot(pos.extend(1.)) + plane.dot(q.extend(1.))).abs() < 0.0001);
        let look = Look::read().unwrap();
        assert!(look.chassis.transform_vector3(Vec3::Z).dot(Vec3::NEG_Z) > 0.9999);
    }
}
