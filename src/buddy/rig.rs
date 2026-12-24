//! Car-local seated animation. The skin palette preserves each skin's inverse bind.
use super::Pose;
use glam::{Mat4, Quat, Vec3};
use pak::buddy::{Buddy, Rig};
const STEP: f32 = 1. / 60.;
const MOUTHS: [&str; 20] = [
    "aa",
    "ih",
    "ou",
    "ee",
    "oh",
    "viseme_sil",
    "viseme_PP",
    "viseme_FF",
    "viseme_TH",
    "viseme_DD",
    "viseme_KK",
    "viseme_CH",
    "viseme_SS",
    "viseme_NN",
    "viseme_RR",
    "viseme_AA",
    "viseme_E",
    "viseme_I",
    "viseme_O",
    "viseme_U",
];

pub(crate) struct Animator {
    order: Vec<usize>,
    rest: Vec<Mat4>,
    local: Vec<Mat4>,
    world: Vec<Mat4>,
    palette: Vec<[[f32; 4]; 3]>,
    positions: Vec<[f32; 3]>,
    springs: Vec<Sway>,
    placement: Mat4,
    root: Mat4,
    head_node: usize,
    clock: f32,
    remainder: f32,
    mouth: f32,
    last: Pose,
}
struct Sway {
    node: usize,
    child: usize,
    tail: Vec3,
    previous: Vec3,
    length: f32,
}

fn worlds(order: &[usize], rig: &Rig, local: &[Mat4], out: &mut [Mat4], root: Mat4) {
    for &i in order {
        out[i] = rig.nodes[i].parent.map_or(root, |p| out[p]) * local[i];
    }
}
fn rows(m: Mat4) -> [[f32; 4]; 3] {
    let t = m.transpose().to_cols_array_2d();
    [t[0], t[1], t[2]]
}
impl Animator {
    pub(crate) fn new(b: &Buddy) -> Result<Self, String> {
        let rig = &b.rig;
        if rig.nodes.is_empty() || rig.nodes.len() > 2048 || rig.joints.len() > 256 {
            return Err("invalid companion rig size".into());
        }
        let hips = *rig.humanoid.get("hips").ok_or("missing hips")?;
        let head = *rig.humanoid.get("head").ok_or("missing head")?;
        if hips >= rig.nodes.len()
            || head >= rig.nodes.len()
            || rig.humanoid.values().any(|i| *i >= rig.nodes.len())
        {
            return Err("invalid humanoid".into());
        }
        let mut order = Vec::with_capacity(rig.nodes.len());
        let mut marks = vec![false; rig.nodes.len()];
        for _ in 0..rig.nodes.len() {
            for (i, n) in rig.nodes.iter().enumerate() {
                if !marks[i] && n.parent.is_none_or(|p| p < marks.len() && marks[p]) {
                    marks[i] = true;
                    order.push(i)
                }
            }
            if order.len() == marks.len() {
                break;
            }
        }
        if order.len() != marks.len() {
            return Err("cyclic rig".into());
        }
        let rest: Vec<_> = rig
            .nodes
            .iter()
            .map(|n| Mat4::from_cols_array_2d(&n.local))
            .collect();
        if rest
            .iter()
            .any(|m| !m.is_finite() || m.determinant().abs() < 1e-10)
            || rig.joints.iter().any(|j| {
                j.node >= rest.len() || !Mat4::from_cols_array_2d(&j.inverse_bind).is_finite()
            })
        {
            return Err("invalid rig matrices".into());
        }
        let orient = Mat4::from_rotation_y(std::f32::consts::PI)
            * Mat4::from_cols_array_2d(&rig.orientation);
        if !orient.is_finite() || orient.determinant().abs() < 1e-10 {
            return Err("invalid rig orientation".into());
        }
        let mut world = vec![Mat4::IDENTITY; rest.len()];
        worlds(&order, rig, &rest, &mut world, orient);
        let hip = world[hips].transform_point3(Vec3::ZERO);
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../data/cars/car-2.json"))
                .map_err(|e| e.to_string())?;
        let seat = Vec3::from_array(std::array::from_fn(|i| {
            config["seat"][i].as_f64().unwrap_or(0.) as f32
        }));
        let placement = Mat4::from_translation(seat - hip) * orient;
        worlds(&order, rig, &rest, &mut world, placement);
        let mut springs = Vec::new();
        for s in rig.springs.iter().take(64) {
            if s.node >= world.len() {
                return Err("invalid spring node".into());
            }
            if let Some(child) = rig.nodes.iter().position(|n| n.parent == Some(s.node)) {
                let tail = world[child].transform_point3(Vec3::ZERO);
                springs.push(Sway {
                    node: s.node,
                    child,
                    tail,
                    previous: tail,
                    length: tail.distance(world[s.node].transform_point3(Vec3::ZERO)),
                });
            }
        }
        let mut out = Self {
            order,
            local: rest.clone(),
            rest,
            world,
            palette: vec![[[0.; 4]; 3]; rig.joints.len()],
            positions: b.positions.clone(),
            springs,
            placement,
            root: placement,
            head_node: head,
            clock: 0.,
            remainder: 0.,
            mouth: 0.,
            last: Pose::default(),
        };
        out.update(b, Pose::default(), 0., Vec3::ZERO, true);
        Ok(out)
    }
    /// Apply an anatomical rotation through the rest parent basis. This also
    /// handles VRM1 rigs whose local rest axes are not aligned with the world.
    fn turn(&mut self, b: &Buddy, name: &str, rotation: Quat) {
        let Some(&i) = b.rig.humanoid.get(name) else {
            return;
        };
        let rest_rotation = self.rest[i].to_scale_rotation_translation().1;
        let parent = b.rig.nodes[i].parent.map_or(self.root, |p| self.world[p]);
        let basis = parent.to_scale_rotation_translation().1 * rest_rotation;
        let q = basis.inverse() * rotation * basis;
        self.local[i] = self.rest[i] * Mat4::from_quat(q);
        worlds(&self.order, &b.rig, &self.local, &mut self.world, self.root);
    }
    pub(crate) fn update(&mut self, b: &Buddy, p: Pose, dt: f32, acceleration: Vec3, reset: bool) {
        let dt = if dt.is_finite() {
            dt.clamp(0., 0.25)
        } else {
            0.
        };
        self.clock += dt;
        let lean = if p.startled { 0. } else { p.lean.clamp(0., 1.) };
        self.root =
            Mat4::from_translation(Vec3::new(lean * 0.26, lean * 0.22, 0.)) * self.placement;
        self.local.copy_from_slice(&self.rest);
        worlds(&self.order, &b.rig, &self.local, &mut self.world, self.root);
        self.turn(b, "leftUpperLeg", Quat::from_rotation_x(2.2));
        self.turn(b, "rightUpperLeg", Quat::from_rotation_x(2.2));
        self.turn(b, "leftLowerLeg", Quat::from_rotation_x(-1.38));
        self.turn(b, "rightLowerLeg", Quat::from_rotation_x(-1.38));
        self.turn(b, "leftFoot", Quat::from_rotation_x(-0.82));
        self.turn(b, "rightFoot", Quat::from_rotation_x(-0.82));
        let bob = (p.beat * std::f32::consts::TAU).sin() * 0.025 * f32::from(p.links.min(4));
        self.turn(
            b,
            "spine",
            Quat::from_rotation_z(-lean * 0.40 + bob) * Quat::from_rotation_x(0.10),
        );
        self.turn(
            b,
            "leftUpperArm",
            Quat::from_rotation_z(-1.16 + lean * 0.65),
        );
        self.turn(
            b,
            "rightUpperArm",
            Quat::from_rotation_z(1.16 - lean * 0.65),
        );
        self.turn(b, "leftLowerArm", Quat::from_rotation_y(-0.55));
        self.turn(b, "rightLowerArm", Quat::from_rotation_y(0.55));
        self.turn(
            b,
            "head",
            Quat::from_rotation_y(-p.turn.clamp(-1., 1.) * 0.8)
                * Quat::from_rotation_x(if p.startled { -0.15 } else { 0.06 }),
        );
        let reset =
            reset || (p.lean - self.last.lean).abs() > 0.55 || p.startled != self.last.startled;
        self.remainder = if reset { 0. } else { self.remainder + dt };
        if reset {
            for s in &mut self.springs {
                s.tail = self.world[s.child].transform_point3(Vec3::ZERO);
                s.previous = s.tail
            }
        }
        while self.remainder >= STEP {
            self.remainder -= STEP;
            self.sway(
                b,
                if acceleration.is_finite() {
                    acceleration.clamp(Vec3::splat(-30.), Vec3::splat(30.))
                } else {
                    Vec3::ZERO
                },
                lean,
            );
        }
        self.apply_sway(b);
        for (i, j) in b.rig.joints.iter().enumerate() {
            self.palette[i] = rows(self.world[j.node] * Mat4::from_cols_array_2d(&j.inverse_bind))
        }
        self.positions.copy_from_slice(&b.positions);
        self.mouth += (p.mouth.clamp(0., 1.) - self.mouth) * (dt / 0.04).min(1.);
        let vowel = MOUTHS[usize::from(p.viseme).min(19)];
        self.expression(b, vowel, self.mouth);
        // 古代で乗り出している間は、泥をかぶってジト目になる。
        let lids = if p.blink {
            1.
        } else if p.ancient && !p.startled {
            0.38 * lean
        } else {
            0.
        };
        self.expression(b, "blink", lids);
        self.expression(b, "surprised", if p.startled { 1. } else { 0. });
        self.last = p;
    }
    fn expression(&mut self, b: &Buddy, name: &str, weight: f32) {
        if weight <= 0. {
            return;
        }
        let entries = b.rig.expressions.get(name).or_else(|| {
            (name != "aa")
                .then(|| b.rig.expressions.get("aa"))
                .flatten()
                .filter(|_| MOUTHS.contains(&name))
        });
        if let Some(entries) = entries {
            for d in entries {
                if let Some(p) = self.positions.get_mut(d.vertex as usize) {
                    *p = (Vec3::from_array(*p) + Vec3::from_array(d.position) * weight).to_array()
                }
            }
        }
    }
    fn sway(&mut self, b: &Buddy, acceleration: Vec3, lean: f32) {
        for (index, s) in self.springs.iter_mut().enumerate() {
            let Some(spec) = b.rig.springs.iter().find(|x| x.node == s.node) else {
                continue;
            };
            let origin = self.world[s.node].transform_point3(Vec3::ZERO);
            let rest_tail = self.world[s.child].transform_point3(Vec3::ZERO);
            let axis = (rest_tail - origin).normalize_or_zero();
            let gravity = self.root.transform_vector3(Vec3::from_array(spec.gravity));
            let wind = Vec3::new(
                (self.clock * 2.1 + index as f32).sin() * 0.13,
                0.,
                lean * 0.8,
            );
            let mut tail = s.tail
                + (s.tail - s.previous) * (1. - spec.drag.clamp(0., 1.))
                + (axis * spec.stiffness.clamp(0., 4.) + gravity - acceleration * 0.018 + wind)
                    * STEP
                    * STEP;
            tail = origin + (tail - origin).try_normalize().unwrap_or(axis) * s.length;
            for &c in spec.colliders.iter().take(32) {
                if let Some(c) = b.rig.colliders.get(c).filter(|c| c.node < self.world.len()) {
                    let center = self.world[c.node].transform_point3(Vec3::from_array(c.offset));
                    let delta = tail - center;
                    let radius = (c.radius + spec.radius).max(0.);
                    if delta.length_squared() < radius * radius {
                        tail = center + delta.try_normalize().unwrap_or(Vec3::Y) * radius;
                        tail = origin + (tail - origin).try_normalize().unwrap_or(axis) * s.length
                    }
                }
            }
            s.previous = s.tail;
            s.tail = tail;
        }
    }
    fn apply_sway(&mut self, b: &Buddy) {
        for s in &self.springs {
            let origin = self.world[s.node].transform_point3(Vec3::ZERO);
            let axis =
                (self.world[s.child].transform_point3(Vec3::ZERO) - origin).normalize_or_zero();
            if axis.length_squared() < 0.5 {
                continue;
            }
            let rotation =
                Quat::from_rotation_arc(axis, (s.tail - origin).try_normalize().unwrap_or(axis));
            let basis = self.world[s.node].to_scale_rotation_translation().1;
            self.local[s.node] *= Mat4::from_quat(basis.inverse() * rotation * basis);
            worlds(&self.order, &b.rig, &self.local, &mut self.world, self.root);
        }
    }
    pub(crate) fn matrices(&self) -> &[[[f32; 4]; 3]] {
        &self.palette
    }
    pub(crate) fn positions(&self) -> &[[f32; 3]] {
        &self.positions
    }
    pub(crate) fn head(&self) -> Vec3 {
        self.world[self.head_node].transform_point3(Vec3::ZERO)
    }
}
#[cfg(test)]
mod tests;
