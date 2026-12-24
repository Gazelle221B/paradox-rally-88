use super::*;
use serde_json::json;
fn sample(v0: bool) -> (Value, Vec<u8>) {
    let raw = crate::tests::fixture();
    let g = gltf::Gltf::from_slice(&raw).unwrap();
    let n = u32::from_le_bytes(raw[12..16].try_into().unwrap()) as usize;
    let mut j: Value = serde_json::from_slice(&raw[20..20 + n]).unwrap();
    let bones = [
        "hips",
        "spine",
        "head",
        "leftUpperArm",
        "leftLowerArm",
        "leftHand",
        "rightUpperArm",
        "rightLowerArm",
        "rightHand",
        "leftUpperLeg",
        "leftLowerLeg",
        "leftFoot",
        "rightUpperLeg",
        "rightLowerLeg",
        "rightFoot",
    ];
    let nodes = j["nodes"].as_array_mut().unwrap();
    for k in &bones {
        nodes.push(json!({"name":k}));
    }
    let mut humans = serde_json::Map::new();
    let mut old = Vec::new();
    for (i, k) in bones.iter().enumerate() {
        humans.insert(k.to_string(), json!({"node":i+2}));
        old.push(json!({"bone":k,"node":i+2}));
    }
    j["extensions"] = if v0 {
        json!({"VRM":{"humanoid":{"humanBones":old},"meta":{"title":"Test","author":"Author"}}})
    } else {
        json!({"VRMC_vrm":{"humanoid":{"humanBones":humans},"meta":{"name":"Test","authors":["Author"]}}})
    };
    (j, g.blob.unwrap())
}
#[test]
fn c1_versions_and_c3_limits() {
    for v0 in [true, false] {
        let (j, b) = sample(v0);
        let a = read_vrm(&crate::tests::encode(j.clone(), b.clone())).unwrap();
        assert_eq!(a.vertices.len(), 3);
        assert_eq!(a.vertices[0].position, [0.; 3]);
        assert_eq!(a.parts[0].indices, [0, 1, 2]);
        assert_eq!(a.title, "Test");
        assert_eq!(a.humanoid.len(), 15);
        let f = Mat4::from_cols_array_2d(&a.orientation).transform_vector3(if v0 {
            glam::Vec3::NEG_Z
        } else {
            glam::Vec3::Z
        });
        assert!((f - glam::Vec3::Z).length() < 0.0001);
        let mut bad = j.clone();
        bad["images"] = json!(vec![json!({}); 129]);
        assert!(
            read_vrm(&crate::tests::encode(bad, b.clone()))
                .unwrap_err()
                .contains("images limit")
        );
        let mut bad = j;
        bad["nodes"][0]["children"] = json!([0]);
        assert!(read_vrm(&crate::tests::encode(bad, b)).is_err());
    }
}
#[test]
fn c2_truncation_has_no_panic() {
    let (j, b) = sample(true);
    let raw = crate::tests::encode(j, b);
    for end in 0..raw.len() {
        assert!(read_vrm(&raw[..end]).is_err());
    }
}
#[test]
fn c3_both_versions_are_rejected() {
    let (mut j, b) = sample(true);
    j["extensions"]["VRMC_vrm"] = json!({});
    assert!(
        read_vrm(&crate::tests::encode(j, b))
            .unwrap_err()
            .contains("one VRM")
    );
}

#[test]
fn c2_ten_thousand_changed_inputs_return_or_fail_without_panicking() {
    let (j, b) = sample(true);
    let raw = crate::tests::encode(j, b);
    let mut state = 88u64;
    for _ in 0..10_000 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let mut changed = raw.clone();
        let pos = state as usize % changed.len();
        changed[pos] ^= 1 << ((state >> 32) % 8);
        let _ = read_vrm(&changed);
    }
}
#[test]
#[ignore = "requires authorized local VRM"]
fn c4_local_merged_palette_matches_each_skin_with_morphs() {
    let raw = std::fs::read(std::env::var("PR88_TEST_AVATAR").unwrap()).unwrap();
    let a = super::read_default_vrm(&raw).unwrap();
    let g = crate::parse(&raw).unwrap();
    let blob = g.blob.as_ref().unwrap();
    let worlds: Vec<_> = (0..a.nodes.len())
        .map(|i| {
            Mat4::from_translation(glam::Vec3::new(i as f32 * 0.002, 0.3, -0.2))
                * Mat4::from_rotation_y(i as f32 * 0.013)
        })
        .collect();
    let mut tested = 0;
    for part in &a.parts {
        let node = g.nodes().nth(part.node).unwrap();
        let mesh = node.mesh().unwrap();
        // Multiple primitives on one node retain their order.
        let same_before = a
            .parts
            .iter()
            .take_while(|p| !std::ptr::eq(*p, part))
            .filter(|p| p.node == part.node)
            .count();
        let prim = mesh.primitives().nth(same_before).unwrap();
        let Some(skin) = node.skin() else { continue };
        let reader = prim.reader(|_| Some(blob.as_slice()));
        let source_joints: Vec<_> = reader.read_joints(0).unwrap().into_u16().collect();
        let source_weights: Vec<_> = reader.read_weights(0).unwrap().into_f32().collect();
        let bones: Vec<_> = skin.joints().collect();
        let binds: Vec<_> = skin
            .reader(|_| Some(blob.as_slice()))
            .read_inverse_bind_matrices()
            .unwrap()
            .collect();
        for (local, index) in part.vertices.clone().enumerate().step_by(37) {
            let v = &a.vertices[index];
            let mut point = glam::Vec3::from_array(v.position);
            let mut normal = glam::Vec3::from_array(v.normal);
            if let Some(morph) = part.morphs.first()
                && let Some(delta) = morph.iter().find(|d| d.vertex as usize == index)
            {
                point += glam::Vec3::from_array(delta.position) * 0.7;
                normal += glam::Vec3::from_array(delta.normal) * 0.7;
            }
            let mut expected = glam::Vec3::ZERO;
            let mut actual = glam::Vec3::ZERO;
            let mut en = glam::Vec3::ZERO;
            let mut an = glam::Vec3::ZERO;
            let sum: f32 = source_weights[local].iter().sum();
            for k in 0..4 {
                let j = source_joints[local][k] as usize;
                let w = source_weights[local][k] / sum;
                let original = worlds[bones[j].index()] * Mat4::from_cols_array_2d(&binds[j]);
                let merged = &a.joints[v.joints[k] as usize];
                let packed = worlds[merged.node] * Mat4::from_cols_array_2d(&merged.inverse_bind);
                expected += original.transform_point3(point) * w;
                actual += packed.transform_point3(point) * v.weights[k];
                en += original.transform_vector3(normal) * w;
                an += packed.transform_vector3(normal) * v.weights[k];
            }
            assert!((expected - actual).length() < 0.0001);
            assert!((en - an).length() < 0.0001);
            tested += 1;
        }
    }
    assert!(tested > 1000);
    println!("merged skin and morph samples verified {tested}");
}

#[test]
fn custom_visemes_do_not_replace_preset_vowels() {
    assert_eq!(super::name("a"), "aa");
    assert_eq!(super::custom_name("aa"), "viseme_AA");
    assert_eq!(super::custom_name("nn"), "viseme_NN");
    assert_eq!(super::custom_name("vrc.v_PP"), "viseme_PP");
    assert_eq!(super::custom_name("jito"), "jito");
}
