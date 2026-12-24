use super::*;
use serde_json::json;
pub(super) fn fixture() -> Vec<u8> {
    let pos = [[0_f32, 0., 0.], [1., 0., 0.], [0., 1., 0.]];
    let mut bin = Vec::new();
    for p in pos {
        for x in p {
            bin.extend(x.to_le_bytes());
        }
    }
    for x in [0_u16, 1, 2] {
        bin.extend(x.to_le_bytes());
    }
    let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":42}],
          "bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":6}],
          "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},
          {"bufferView":1,"componentType":5123,"count":3,"type":"SCALAR"}],
          "meshes":[{"name":"Body_LOD0","primitives":[{"attributes":{"POSITION":0},"indices":1}]}],
          "nodes":[{"name":"Root","translation":[2,0,0],"children":[1]},{"name":"Body","translation":[0,3,0],"mesh":0}],
          "scenes":[{"nodes":[0]}],"scene":0});
    encode(doc, bin)
}
pub(super) fn encode(doc: serde_json::Value, mut bin: Vec<u8>) -> Vec<u8> {
    let mut js = serde_json::to_vec(&doc).unwrap();
    while !js.len().is_multiple_of(4) {
        js.push(b' ');
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let size = 12 + 8 + js.len() + 8 + bin.len();
    let mut out = b"glTF".to_vec();
    out.extend(2_u32.to_le_bytes());
    out.extend((size as u32).to_le_bytes());
    out.extend((js.len() as u32).to_le_bytes());
    out.extend(0x4e4f534a_u32.to_le_bytes());
    out.extend(js);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(0x004e4942_u32.to_le_bytes());
    out.extend(bin);
    out
}
#[test]
fn p5_authored_positions_and_triangle_order_survive_packing() {
    assert_eq!(std::mem::size_of::<Vertex>(), 32);
    let raw = fixture();
    let m = read_glb(&raw).unwrap();
    assert_eq!(m.indices, [0, 1, 2]);
    assert_eq!(m.vertices.len(), 3);
    assert_eq!(
        m.vertices.iter().map(|v| v.position).collect::<Vec<_>>(),
        [[2., 3., 0.], [3., 3., 0.], [2., 4., 0.]]
    );
    assert_eq!(m.parts[0].parents, ["Root"]);
    assert_eq!(m.parts[0].node, "Body");
    assert_eq!(m.parts[0].mesh, "Body_LOD0");
    let bytes = bytemuck::cast_slice::<_, u8>(&m.vertices);
    let copied: Vec<Vertex> = bytes
        .as_chunks::<32>()
        .0
        .iter()
        .map(|b| bytemuck::pod_read_unaligned(b))
        .collect();
    assert_eq!(copied, m.vertices);
    assert_eq!(inspect(&raw).unwrap().triangles, 1);
    assert_eq!(m.vertices[0].normal, [0, 0, 127, 0]);
    assert_eq!(m.vertices[0].color, [255; 4]);
}
#[test]
fn malformed_and_external_inputs_are_rejected() {
    for raw in [Vec::new(), b"not glb".to_vec(), fixture()[..24].to_vec()] {
        assert!(read_glb(&raw).is_err());
    }
    let doc = json!({"asset":{"version":"2.0"},"buffers":[{"uri":"secret.bin","byteLength":4}]});
    assert!(
        read_glb(&encode(doc, vec![0; 4]))
            .unwrap_err()
            .contains("embedded")
    );
}
#[test]
fn cycles_fail_without_recursive_overflow() {
    let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":4}],
          "nodes":[{"children":[0]}],"scenes":[{"nodes":[0]}],"scene":0});
    assert!(read_glb(&encode(doc, vec![0; 4])).is_err());
}
#[test]
#[ignore = "requires authorized local car asset"]
fn local_car_retains_authored_geometry() {
    let path = std::env::var("PR88_TEST_CAR_GLB").expect("set PR88_TEST_CAR_GLB");
    let bytes = std::fs::read(path).unwrap();
    let g = parse(&bytes).unwrap();
    let blob = g.blob.as_ref().unwrap();
    let mut worlds = vec![Mat4::IDENTITY; g.nodes().len()];
    fn worlds_at(n: gltf::Node<'_>, p: Mat4, w: &mut [Mat4]) {
        let m = p * Mat4::from_cols_array_2d(&n.transform().matrix());
        w[n.index()] = m;
        for c in n.children() {
            worlds_at(c, m, w);
        }
    }
    for n in g
        .default_scene()
        .or_else(|| g.scenes().next())
        .unwrap()
        .nodes()
    {
        worlds_at(n, Mat4::IDENTITY, &mut worlds);
    }
    let mut accessor_uses = std::collections::BTreeMap::new();
    let mut expected = Vec::new();
    fn expected_at(n: gltf::Node<'_>, w: &[Mat4], blob: &[u8], dest: &mut Vec<[f32; 3]>) {
        if let Some(mesh) = n.mesh() {
            for p in mesh.primitives() {
                let r = p.reader(|_| Some(blob));
                let positions: Vec<_> = r.read_positions().unwrap().collect();
                let ids: Vec<u32> = r
                    .read_indices()
                    .map(|v| v.into_u32().collect())
                    .unwrap_or_else(|| (0..positions.len() as u32).collect());
                for i in ids {
                    dest.push(
                        w[n.index()]
                            .transform_point3(Vec3::from_array(positions[i as usize]))
                            .to_array(),
                    );
                }
            }
        }
        for c in n.children() {
            expected_at(c, w, blob, dest);
        }
    }
    for n in g
        .default_scene()
        .or_else(|| g.scenes().next())
        .unwrap()
        .nodes()
    {
        expected_at(n, &worlds, blob, &mut expected);
    }
    for mesh in g.meshes() {
        for p in mesh.primitives() {
            *accessor_uses
                .entry(p.get(&gltf::Semantic::Positions).unwrap().index())
                .or_insert(0) += 1;
        }
    }
    println!(
        "position accessors {}, maximum sharing {}",
        accessor_uses.len(),
        accessor_uses.values().max().unwrap()
    );
    let mut bind_error = 0_f32;
    for n in g.nodes() {
        if let Some(s) = n.skin() {
            let matrices: Vec<_> = s
                .reader(|_| Some(blob))
                .read_inverse_bind_matrices()
                .unwrap()
                .collect();
            for (j, ibm) in s.joints().zip(matrices) {
                let delta = worlds[j.index()] * Mat4::from_cols_array_2d(&ibm) - worlds[n.index()];
                for v in delta.to_cols_array() {
                    bind_error = bind_error.max(v.abs());
                }
            }
        }
    }
    println!("skin rest transform max difference {bind_error}");
    let stats = inspect(&bytes).unwrap();
    let model = read_glb(&bytes).unwrap();
    assert_eq!(
        model
            .indices
            .iter()
            .map(|&i| model.vertices[i as usize].position)
            .collect::<Vec<_>>(),
        expected
    );
    assert!(!model.vertices.is_empty());
    assert!(!model.images.is_empty());
    for p in &model.parts {
        assert!(p.indices.len().is_multiple_of(3));
        assert!(
            model.indices[p.indices.clone()]
                .iter()
                .all(|&i| p.vertices.contains(&(i as usize)))
        );
    }
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    let mut used = std::collections::BTreeSet::new();
    for &i in &model.indices {
        let p = Vec3::from_array(model.vertices[i as usize].position);
        lo = lo.min(p);
        hi = hi.max(p);
        used.insert(i);
    }
    println!(
        "drawn vertices {}, bounds {:?} to {:?}",
        used.len(),
        lo.to_array(),
        hi.to_array()
    );
    assert_eq!(model.indices.len() / 3, stats.triangles);
    println!(
        "source {stats:?}, scene vertices {}, triangles {}, parts {}, images {}",
        model.vertices.len(),
        model.indices.len() / 3,
        model.parts.len(),
        model.images.len()
    );
}
