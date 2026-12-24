use super::*;

fn sample() -> Buddy {
    let identity = std::array::from_fn(|i| std::array::from_fn(|j| f32::from(i == j)));
    let mut rig = Rig {
        nodes: vec![
            Node {
                parent: None,
                local: identity,
            },
            Node {
                parent: Some(0),
                local: identity,
            },
        ],
        orientation: identity,
        credit: CREDIT.to_string(),
        ..Default::default()
    };
    rig.joints.push(Joint {
        node: 0,
        inverse_bind: identity,
    });
    rig.humanoid.insert("hips".into(), 0);
    rig.humanoid.insert("head".into(), 1);
    rig.expressions.insert(
        "aa".into(),
        vec![Delta {
            vertex: 1,
            position: [0.0053, 0.003, -0.02],
        }],
    );
    rig.colliders.push(Collider {
        node: 0,
        offset: [0.; 3],
        radius: 0.1,
    });
    rig.springs.push(Spring {
        node: 1,
        stiffness: 0.9,
        drag: 0.7,
        gravity: [0., -1., 0.],
        radius: 0.01,
        colliders: vec![0],
    });
    Buddy {
        rig,
        positions: vec![[0.; 3], [1., 0., 0.], [0., 1., 0.]],
        vertices: vec![
            Vertex {
                weights: [65535, 0, 0, 0],
                normal: [0, 0, 127, 0],
                ..Vertex::zeroed()
            };
            3
        ],
        indices: vec![0, 1, 2],
        blend_start: 3,
        materials: vec![Material {
            color: [1.; 4],
            ..Material::zeroed()
        }],
        layers: 1,
        tex: vec![55; MIP_BYTES],
    }
}

#[test]
fn keeps_topology_and_face_under_one_tenth_mm() {
    assert_eq!(size_of::<Vertex>() + size_of::<[f32; 3]>(), 44);
    let original = sample();
    let hi = vec![13; TOP_BYTES];
    let (base, more) = original.write(&hi).unwrap();
    let mut actual = Buddy::read(&base).unwrap();
    assert_eq!(actual.indices, original.indices);
    assert_eq!(actual.positions, original.positions);
    assert_eq!(actual.vertices, original.vertices);
    assert_eq!(actual.rig.humanoid, original.rig.humanoid);
    assert_eq!(actual.rig.springs[0].colliders, [0]);
    assert_eq!(actual.rig.credit, CREDIT);
    for (a, b) in actual.rig.expressions["aa"][0]
        .position
        .iter()
        .zip(original.rig.expressions["aa"][0].position)
    {
        assert!((a - b).abs() < 0.0001);
    }
    assert_eq!(actual.detail(&more).unwrap(), hi);
    actual.tex[0] ^= 1;
    assert!(actual.detail(&more).is_err());
    assert!(Buddy::read(&more).is_err());
    assert!(Buddy::read(&base[..base.len() - 1]).is_err());
}

#[test]
fn reject_inconsistent_bone_and_draw_ranges() {
    let mut b = sample();
    b.indices[0] = 3;
    assert!(b.validate().is_err());
    let mut b = sample();
    b.rig.nodes[0].parent = Some(1);
    assert!(b.validate().is_err());
    let mut b = sample();
    b.rig.joints[0].node = 2;
    assert!(b.validate().is_err());
    let mut b = sample();
    b.vertices[0].weights = [0; 4];
    assert!(b.validate().is_err());
    let mut b = sample();
    b.rig.expressions.get_mut("aa").unwrap()[0].vertex = u32::MAX;
    assert!(b.validate().is_err());
    let mut b = sample();
    b.rig.springs[0].colliders[0] = 1;
    assert!(b.validate().is_err());
    let mut b = sample();
    b.rig.nodes[0].local[1][0] = f32::NAN;
    assert!(b.validate().is_err());
    let mut b = sample();
    b.rig.credit.clear();
    assert!(b.validate().is_err());
    let mut b = sample();
    b.tex.pop();
    assert!(b.validate().is_err());
}

#[test]
fn rig_requires_exactly_its_declared_data() {
    let d = sample().rig.encode().unwrap();
    for n in 0..d.len() {
        assert!(Rig::decode(&d[..n]).is_err())
    }
    let mut d = d;
    d.push(0);
    assert!(Rig::decode(&d).is_err());
    d[0..4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Rig::decode(&d).is_err());
}
