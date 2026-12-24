use super::*;
use pak::buddy::{Delta, Joint, Node};
use std::collections::BTreeMap;
fn fixture() -> Buddy {
    let mut b = Buddy {
        positions: vec![[0., 0., 0.]],
        ..Buddy::default()
    };
    b.rig.orientation = Mat4::IDENTITY.to_cols_array_2d();
    b.rig.nodes = vec![
        Node {
            parent: None,
            local: Mat4::from_translation(Vec3::Y).to_cols_array_2d(),
        },
        Node {
            parent: Some(0),
            local: Mat4::from_translation(Vec3::Y * 0.7).to_cols_array_2d(),
        },
        Node {
            parent: Some(1),
            local: Mat4::from_translation(Vec3::X * 0.1).to_cols_array_2d(),
        },
    ];
    b.rig.humanoid = BTreeMap::from([("hips".into(), 0), ("head".into(), 1)]);
    b.rig.joints = vec![Joint {
        node: 1,
        inverse_bind: Mat4::from_translation(-Vec3::Y * 1.7).to_cols_array_2d(),
    }];
    b.rig.expressions.insert(
        "aa".into(),
        vec![Delta {
            vertex: 0,
            position: [0.01, 0.02, 0.03],
        }],
    );
    b
}
#[test]
fn palette_keeps_distinct_inverse_bind_matrices() {
    let mut b = fixture();
    b.rig.joints.push(Joint {
        node: 1,
        inverse_bind: Mat4::IDENTITY.to_cols_array_2d(),
    });
    let a = Animator::new(&b).unwrap();
    assert_ne!(a.matrices()[0], a.matrices()[1]);
    for (j, m) in b.rig.joints.iter().zip(a.matrices()) {
        let expected = a.world[j.node] * Mat4::from_cols_array_2d(&j.inverse_bind);
        let p = Vec3::new(0.3, 0.5, -0.2).extend(1.);
        let actual = Vec3::new(
            glam::Vec4::from_array(m[0]).dot(p),
            glam::Vec4::from_array(m[1]).dot(p),
            glam::Vec4::from_array(m[2]).dot(p),
        );
        assert!(actual.distance(expected.transform_point3(p.truncate())) < 0.0001)
    }
}
#[test]
fn morph_is_source_delta_and_stops_on_silence() {
    let b = fixture();
    let mut a = Animator::new(&b).unwrap();
    let mut pose = Pose {
        mouth: 1.,
        ..Pose::default()
    };
    a.update(&b, pose, 0.04, Vec3::ZERO, false);
    assert_eq!(a.positions()[0], [0.01, 0.02, 0.03]);
    pose.mouth = 0.;
    a.update(&b, pose, 0.04, Vec3::ZERO, false);
    assert_eq!(a.positions()[0], [0.; 3]);
}
#[test]
fn ancient_mud_half_closes_the_eyes_only_while_leaning_out() {
    let mut b = fixture();
    b.rig.expressions.insert(
        "blink".into(),
        vec![Delta {
            vertex: 0,
            position: [0., -1., 0.],
        }],
    );
    let mut a = Animator::new(&b).unwrap();
    let mut lids = |ancient, lean, startled, blink| {
        let pose = Pose {
            ancient,
            lean,
            startled,
            blink,
            ..Pose::default()
        };
        a.update(&b, pose, 0.02, Vec3::ZERO, true);
        -a.positions()[0][1]
    };
    assert_eq!(lids(false, 1., false, false), 0.);
    assert_eq!(lids(true, 0., false, false), 0.);
    assert!((lids(true, 1., false, false) - 0.38).abs() < 0.001);
    assert_eq!(lids(true, 1., true, false), 0.);
    assert_eq!(lids(true, 1., false, true), 1.);
}
#[test]
fn hips_are_at_the_seat_and_a_crash_returns_inside() {
    let b = fixture();
    let mut a = Animator::new(&b).unwrap();
    assert!(
        a.world[b.rig.humanoid["hips"]]
            .transform_point3(Vec3::ZERO)
            .distance(Vec3::new(0.38, 0.34, 0.1))
            < 0.0001
    );
    a.update(
        &b,
        Pose {
            lean: 1.,
            ..Pose::default()
        },
        0.02,
        Vec3::ZERO,
        false,
    );
    assert!(a.head().x > 0.60);
    a.update(
        &b,
        Pose {
            startled: true,
            ..Pose::default()
        },
        0.02,
        Vec3::ZERO,
        false,
    );
    assert!((a.head().x - 0.38).abs() < 0.0001);
}
/// 危険の予告だけでは、相棒の頭は1フレームで跳ばない。跳ぶと、車内でちらついて見える。
#[test]
fn danger_never_makes_the_head_jump() {
    let b = fixture();
    let mut a = Animator::new(&b).unwrap();
    let mut lean = 0.6_f32;
    let mut pose = Pose {
        lean,
        links: 3,
        ..Pose::default()
    };
    a.update(&b, pose, STEP, Vec3::ZERO, true);
    let mut last = a.head();
    for i in 0..240 {
        // 引っ込む途中で、驚きの印と連結数が何度も切り替わる。
        lean = if i % 60 < 30 {
            lean - STEP / 0.3
        } else {
            lean + STEP / 0.6
        }
        .clamp(0., 1.);
        pose.lean = lean;
        pose.startled = i % 60 < 14;
        pose.links = (i / 7 % 5) as u8;
        pose.beat = i as f32 / 27. % 1.;
        a.update(&b, pose, STEP, Vec3::ZERO, false);
        let moved = a.head().distance(last);
        assert!(moved < 0.05, "{i}: {moved}");
        last = a.head();
    }
}
#[test]
fn spring_length_is_fixed_after_random_inputs_and_reset() {
    let mut b = fixture();
    b.rig.springs.push(pak::buddy::Spring {
        node: 1,
        stiffness: 1.,
        drag: 0.2,
        gravity: [0., -1., 0.],
        radius: 0.01,
        colliders: vec![],
    });
    let mut a = Animator::new(&b).unwrap();
    for i in 0..10000 {
        a.update(
            &b,
            Pose {
                lean: (i as f32 * 0.1).sin().abs(),
                ..Pose::default()
            },
            STEP,
            Vec3::new((i as f32).sin() * 20., 0., 8.),
            i % 97 == 0,
        );
        for s in &a.springs {
            assert!(s.tail.is_finite());
            assert!(
                (s.tail
                    .distance(a.world[s.node].transform_point3(Vec3::ZERO))
                    - s.length)
                    .abs()
                    < 0.0001
            )
        }
    }
}
#[test]
fn invalid_parent_and_nonfinite_bind_fail() {
    let mut b = fixture();
    b.rig.nodes[0].parent = Some(1);
    assert!(Animator::new(&b).is_err());
    let mut b = fixture();
    b.rig.nodes[1].local[0][0] = f32::NAN;
    assert!(Animator::new(&b).is_err())
}

#[test]
fn rotated_rest_axes_keep_anatomical_direction() {
    let mut b = fixture();
    b.rig.nodes[1].local =
        (Mat4::from_translation(Vec3::Y * 0.7) * Mat4::from_rotation_z(0.61)).to_cols_array_2d();
    let mut a = Animator::new(&b).unwrap();
    a.local.copy_from_slice(&a.rest);
    worlds(&a.order, &b.rig, &a.local, &mut a.world, a.root);
    let before = a.world[1];
    let origin = before.transform_point3(Vec3::ZERO);
    let vector = before.transform_vector3(Vec3::Y);
    let q = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    a.turn(&b, "head", q);
    assert!(a.world[1].transform_point3(Vec3::ZERO).distance(origin) < 0.0001);
    assert!(a.world[1].transform_vector3(Vec3::Y).distance(q * vector) < 0.0001);
}
#[test]
fn sway_does_not_depend_on_display_refresh() {
    let mut b = fixture();
    b.rig.springs.push(pak::buddy::Spring {
        node: 1,
        stiffness: 1.,
        drag: 0.2,
        gravity: [0., -1., 0.],
        radius: 0.01,
        colliders: vec![],
    });
    let mut low = Animator::new(&b).unwrap();
    let mut high = Animator::new(&b).unwrap();
    for _ in 0..60 {
        low.update(&b, Pose::default(), STEP, Vec3::X, false)
    }
    for _ in 0..120 {
        high.update(&b, Pose::default(), STEP / 2., Vec3::X, false)
    }
    assert!(low.springs[0].tail.distance(high.springs[0].tail) < 0.0001);
    high.update(&b, Pose::default(), 0., Vec3::ZERO, true);
    let s = &high.springs[0];
    assert_eq!(s.tail, s.previous);
    assert!(
        s.tail
            .distance(high.world[s.child].transform_point3(Vec3::ZERO))
            < 0.0001
    );
}

#[test]
#[ignore = "requires PR88_ART_DIR containing the authorized buddy-default.pak"]
fn local_companion_has_finite_poses_and_morphs() {
    let folder = std::env::var_os("PR88_ART_DIR").expect("PR88_ART_DIR");
    let bytes = std::fs::read(std::path::Path::new(&folder).join("buddy-default.pak")).unwrap();
    let b = Buddy::read(&bytes).unwrap();
    let mut a = Animator::new(&b).unwrap();
    let seat = Vec3::new(0.38, 0.34, 0.1);
    assert!(
        a.world[b.rig.humanoid["hips"]]
            .transform_point3(Vec3::ZERO)
            .distance(seat)
            < 0.0001
    );
    let seated_head = a.head();
    a.update(
        &b,
        Pose {
            lean: 1.,
            ..Pose::default()
        },
        0.,
        Vec3::ZERO,
        true,
    );
    let leaning_head = a.head();
    assert!(leaning_head.x > seated_head.x + 0.25);
    assert!(leaning_head.y > seated_head.y + 0.15);
    println!("seat {seat:?}; seated head {seated_head:?}; leaning head {leaning_head:?}");
    for i in 0..600 {
        let p = Pose {
            lean: (i as f32 * 0.01).sin().max(0.),
            beat: i as f32 / 30.,
            links: 3,
            mouth: (i as f32 * 0.13).sin().max(0.),
            viseme: (i % 20) as u8,
            turn: 0.7,
            startled: i % 97 == 0,
            blink: i % 67 == 0,
            ..Pose::default()
        };
        a.update(&b, p, STEP, Vec3::X * 2., i % 97 == 0);
        assert!(
            a.matrices()
                .iter()
                .flatten()
                .flatten()
                .all(|x| x.is_finite())
        );
        assert!(a.positions().iter().flatten().all(|x| x.is_finite()));
        assert!(a.head().is_finite());
        assert!(
            a.head().length() < 3.,
            "head outside car-local bounds {:?}",
            a.head()
        );
    }
    println!(
        "companion {} vertices {} joints, head {:?}",
        a.positions().len(),
        a.matrices().len(),
        a.head()
    );
}
mod fit;
