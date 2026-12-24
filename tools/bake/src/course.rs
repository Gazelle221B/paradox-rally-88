//! 景色を置くための骨格。形は本体と同じ Track から作る。
use rally::{
    track::{Era, Track},
    tuning::Tuning,
};
use serde_json::{Value, json};
use std::{fs::OpenOptions, io::Write, path::Path};

/// 既存のファイルは上書きしない。
pub(crate) fn write(path: &Path) -> Result<(), String> {
    let bytes = build(&Track::new(&Tuning::load()?)?)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    file.write_all(&bytes)
        .map_err(|e| format!("{}: {e}", path.display()))
}

#[derive(Default)]
struct Glb {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    meshes: Vec<Value>,
    nodes: Vec<Value>,
}
impl Glb {
    fn mesh(
        &mut self,
        name: &str,
        positions: &[[f32; 3]],
        indices: &[u32],
        mode: u32,
        material: usize,
        extras: Value,
    ) {
        let offset = self.bin.len();
        for p in positions {
            for v in p {
                self.bin.extend(v.to_le_bytes());
            }
        }
        let view = self.views.len();
        self.views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":self.bin.len()-offset,"target":34962}));
        let pos = self.accessors.len();
        let min: Vec<_> = (0..3)
            .map(|i| positions.iter().map(|p| p[i]).fold(f32::INFINITY, f32::min))
            .collect();
        let max: Vec<_> = (0..3)
            .map(|i| {
                positions
                    .iter()
                    .map(|p| p[i])
                    .fold(f32::NEG_INFINITY, f32::max)
            })
            .collect();
        self.accessors.push(json!({"bufferView":view,"componentType":5126,"count":positions.len(),"type":"VEC3","min":min,"max":max}));
        let offset = self.bin.len();
        for i in indices {
            self.bin.extend(i.to_le_bytes());
        }
        let view = self.views.len();
        self.views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":self.bin.len()-offset,"target":34963}));
        let index = self.accessors.len();
        self.accessors.push(
            json!({"bufferView":view,"componentType":5125,"count":indices.len(),"type":"SCALAR"}),
        );
        let mesh = self.meshes.len();
        self.meshes.push(json!({"name":name,"primitives":[{"attributes":{"POSITION":pos},"indices":index,"mode":mode,"material":material}]}));
        self.nodes
            .push(json!({"name":name,"mesh":mesh,"extras":extras}));
    }
    fn finish(mut self, length: f64) -> Result<Vec<u8>, String> {
        let materials: Vec<_> = [("road",[0.32,0.34,0.38,1.]),("edge",[0.65,0.53,0.3,1.]),("guide",[0.1,0.8,0.7,1.])]
            .into_iter().map(|(name,color)|json!({"name":name,"doubleSided":true,"pbrMetallicRoughness":{"baseColorFactor":color,"metallicFactor":0,"roughnessFactor":1}})).collect();
        let mut doc = serde_json::to_vec(&json!({
            "asset":{"version":"2.0","generator":"PARADOX RALLY 88 bake course"},
            "scene":0,"scenes":[{"nodes":(0..self.nodes.len()).collect::<Vec<_>>(),"extras":{"lengthMetres":length,"era":"y1980","units":"metres","distance":"horizontal centreline","up":"+Y"}}],
            "nodes":self.nodes,"meshes":self.meshes,"materials":materials,
            "buffers":[{"byteLength":self.bin.len()}],"bufferViews":self.views,"accessors":self.accessors
        })).map_err(|e|e.to_string())?;
        while !doc.len().is_multiple_of(4) {
            doc.push(b' ');
        }
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        let len = u32::try_from(28 + doc.len() + self.bin.len()).map_err(|e| e.to_string())?;
        let mut out = Vec::with_capacity(len as usize);
        for word in [0x46546c67, 2, len, doc.len() as u32, 0x4e4f534a] {
            out.extend(word.to_le_bytes());
        }
        out.extend(doc);
        for word in [self.bin.len() as u32, 0x004e4942] {
            out.extend(word.to_le_bytes());
        }
        out.extend(self.bin);
        Ok(out)
    }
}
fn point(p: [f64; 3]) -> [f32; 3] {
    p.map(|v| v as f32)
}

fn build(track: &Track) -> Result<Vec<u8>, String> {
    let mut glb = Glb::default();
    // Exact section boundaries join the same 1.5m samples used by the renderer.
    let outline = track.outline(Era::Y1980);
    for section in track.sections() {
        let end = section.start + section.length;
        let samples: Vec<_> = std::iter::once(track.cross_section(Era::Y1980, section.start))
            .chain(
                outline
                    .iter()
                    .filter(|r| r.s > section.start && r.s < end)
                    .cloned(),
            )
            .chain(std::iter::once(track.cross_section(Era::Y1980, end)))
            .collect();
        for strip in 0..samples[0].strips.len() {
            let width = samples[0].strips[strip].points.len();
            let positions: Vec<_> = samples
                .iter()
                .flat_map(|s| s.strips[strip].points.iter().map(|p| point(p.position)))
                .collect();
            let mut indices = Vec::new();
            for row in 0..samples.len() - 1 {
                for col in 0..width - 1 {
                    let a = (row * width + col) as u32;
                    let b = a + width as u32;
                    indices.extend([a, b + 1, b, a, a + 1, b + 1]);
                }
            }
            let surface = format!("{:?}", samples[0].strips[strip].surface);
            glb.mesh(&format!("section-{}-{surface}-{strip}",section.id),&positions,&indices,4,usize::from(surface!="Road"),
                json!({"section":section.id,"startMetres":section.start,"lengthMetres":section.length,"surface":surface}));
        }
    }
    let mut marker = |s: f64, name: String, kind: &str| {
        let road = track.road(Era::Y1980, s);
        let positions = [
            point(track.place(s, road.half_width).position),
            point(track.place(s, -road.half_width).position),
        ];
        glb.mesh(
            &name,
            &positions,
            &[0, 1],
            1,
            2,
            json!({"distanceMetres":s,"kind":kind}),
        );
    };
    marker(0., "gate".into(), "gate");
    for i in 0..=(track.length() / 50.).floor() as u32 {
        marker(
            f64::from(i) * 50.,
            format!("metres-{:04}", i * 50),
            "distance",
        );
    }
    glb.finish(track.length())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(bytes: &[u8]) -> (Value, &[u8]) {
        let word = |i| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
        assert_eq!(word(0), 0x46546c67);
        assert_eq!(word(4), 2);
        assert_eq!(word(8), bytes.len());
        let n = word(12);
        assert_eq!(word(16), 0x4e4f534a);
        assert_eq!(word(24 + n), 0x004e4942);
        let doc = serde_json::from_slice(&bytes[20..20 + n]).unwrap();
        (doc, &bytes[28 + n..])
    }
    fn positions(doc: &Value, bin: &[u8], node: &Value) -> Vec<[f32; 3]> {
        let mesh = &doc["meshes"][node["mesh"].as_u64().unwrap() as usize];
        let accessor = &doc["accessors"][mesh["primitives"][0]["attributes"]["POSITION"]
            .as_u64()
            .unwrap() as usize];
        let view = &doc["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
        let start = view["byteOffset"].as_u64().unwrap() as usize;
        (0..accessor["count"].as_u64().unwrap() as usize)
            .map(|i| {
                std::array::from_fn(|j| {
                    f32::from_le_bytes(
                        bin[start + i * 12 + j * 4..start + i * 12 + j * 4 + 4]
                            .try_into()
                            .unwrap(),
                    )
                })
            })
            .collect()
    }
    #[test]
    fn p7_export_keeps_sections_gate_and_distance_markers() {
        let track = Track::new(&Tuning::load().unwrap()).unwrap();
        let bytes = build(&track).unwrap();
        assert_eq!(bytes, build(&track).unwrap());
        let (doc, bin) = parse(&bytes);
        let nodes = doc["nodes"].as_array().unwrap();
        assert_eq!(doc["scenes"][0]["extras"]["lengthMetres"], track.length());
        let source: Value =
            serde_json::from_str(include_str!("../../balance/track_out.json")).unwrap();
        assert!((track.length() - source["total"].as_f64().unwrap()).abs() < 1e-6);
        for row in source["rows"].as_array().unwrap() {
            let id = row["id"].as_str().unwrap();
            let node = nodes
                .iter()
                .find(|n| n["name"] == format!("section-{id}-Road-1"))
                .unwrap();
            assert_eq!(node["extras"]["startMetres"].as_f64(), row["s0"].as_f64());
            assert_eq!(node["extras"]["lengthMetres"].as_f64(), row["L"].as_f64());
            let pts = positions(&doc, bin, node);
            let s = row["s0"].as_f64().unwrap();
            let length = row["L"].as_f64().unwrap();
            for (actual, expected) in [
                (&pts[..9], track.cross_section(Era::Y1980, s)),
                (
                    &pts[pts.len() - 9..],
                    track.cross_section(Era::Y1980, s + length),
                ),
            ] {
                for (a, b) in actual.iter().zip(&expected.strips[1].points) {
                    assert_eq!(*a, point(b.position));
                }
            }
        }
        let gate = nodes.iter().find(|n| n["name"] == "gate").unwrap();
        let p = positions(&doc, bin, gate);
        let half = track.road(Era::Y1980, 0.).half_width;
        assert_eq!(
            p,
            [
                point(track.place(0., half).position),
                point(track.place(0., -half).position)
            ]
        );
        assert_eq!(
            track.cross_section(Era::Y1980, 0.).strips,
            track.cross_section(Era::Y1980, track.length()).strips
        );
        let ticks: Vec<_> = nodes
            .iter()
            .filter(|n| n["extras"]["kind"] == "distance")
            .collect();
        assert_eq!(ticks.len(), (track.length() / 50.).floor() as usize + 1);
        for (i, n) in ticks.iter().enumerate() {
            assert_eq!(n["extras"]["distanceMetres"], i as f64 * 50.);
        }
        for accessor in doc["accessors"].as_array().unwrap() {
            let v = &doc["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
            assert!(
                v["byteOffset"].as_u64().unwrap() + v["byteLength"].as_u64().unwrap()
                    <= bin.len() as u64
            );
        }
    }
}
