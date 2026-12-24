//! Common VRM representation. Positions remain in mesh local space.
use std::collections::BTreeMap;
#[derive(Debug)]
pub struct Avatar {
    pub model: crate::Model,
    pub toon: Vec<ToonMaterial>,
    pub vertices: Vec<SkinVertex>,
    pub parts: Vec<AvatarPart>,
    pub nodes: Vec<Node>,
    pub joints: Vec<Joint>,
    pub humanoid: BTreeMap<String, usize>,
    pub expressions: BTreeMap<String, Vec<MorphBind>>,
    pub springs: Vec<Spring>,
    pub colliders: Vec<Collider>,
    pub title: String,
    pub author: String,
    /// Premultiply root world matrices by this to make VRM0 face +Z.
    pub orientation: [[f32; 4]; 4],
}
#[derive(Clone, Debug)]
pub struct SkinVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}
#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    pub parent: Option<usize>,
    pub local: [[f32; 4]; 4],
}
#[derive(Clone, Debug)]
pub struct Joint {
    pub node: usize,
    pub inverse_bind: [[f32; 4]; 4],
}
#[derive(Debug)]
pub struct AvatarPart {
    pub node: usize,
    pub vertices: std::ops::Range<usize>,
    pub indices: Vec<u32>,
    pub material: Option<usize>,
    pub morphs: Vec<Vec<MorphDelta>>,
}
#[derive(Clone, Debug)]
pub struct MorphDelta {
    pub vertex: u32,
    pub position: [f32; 3],
    pub normal: [f32; 3],
}
#[derive(Clone, Debug)]
pub struct MorphBind {
    pub part: usize,
    pub target: usize,
    pub weight: f32,
}
#[derive(Clone, Debug)]
pub struct Spring {
    pub node: usize,
    pub stiffness: f32,
    pub drag: f32,
    pub gravity: [f32; 3],
    pub radius: f32,
    pub colliders: Vec<usize>,
}
#[derive(Clone, Debug)]
pub struct Collider {
    pub node: usize,
    pub offset: [f32; 3],
    pub radius: f32,
}

#[derive(Clone, Debug)]
pub struct ToonMaterial {
    pub shade: [f32; 3],
    pub rim: [f32; 3],
    pub shading_shift: f32,
    pub shading_toony: f32,
    pub rim_power: f32,
    pub outline_width: f32,
}
