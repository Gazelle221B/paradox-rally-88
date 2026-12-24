use super::super::*;
use glam::Vec4;
use pak::art::Art;
fn descendant(b: &Buddy, mut node: usize, ancestor: usize) -> bool {
    loop {
        if node == ancestor {
            return true;
        }
        match b.rig.nodes[node].parent {
            Some(p) => node = p,
            None => return false,
        }
    }
}
fn skinned(a: &Animator, b: &Buddy, i: usize) -> Vec3 {
    let v = &b.vertices[i];
    let p = Vec3::from_array(a.positions()[i]).extend(1.);
    let mut out = Vec3::ZERO;
    for n in 0..4 {
        let m = a.matrices()[usize::from(v.joints[n])];
        out += Vec3::new(
            Vec4::from_array(m[0]).dot(p),
            Vec4::from_array(m[1]).dot(p),
            Vec4::from_array(m[2]).dot(p),
        ) * f32::from(v.weights[n])
            / 65535.;
    }
    out
}
fn hit(origin: Vec3, target: Vec3, t: &[Vec3; 3]) -> bool {
    let d = target - origin;
    let e1 = t[1] - t[0];
    let e2 = t[2] - t[0];
    let h = d.cross(e2);
    let determinant = e1.dot(h);
    if determinant.abs() < 1e-8 {
        return false;
    }
    let s = origin - t[0];
    let u = s.dot(h) / determinant;
    if !(0. ..=1.).contains(&u) {
        return false;
    }
    let q = s.cross(e1);
    let v = d.dot(q) / determinant;
    if v < 0. || u + v > 1. {
        return false;
    }
    let fraction = e2.dot(q) / determinant;
    (0.0001..0.999).contains(&fraction)
}
#[test]
#[ignore = "requires authorized buddy-default.pak and car-2.pak in PR88_ART_DIR"]
fn actual_head_visibility_and_car_intersection() {
    let root = std::path::PathBuf::from(std::env::var_os("PR88_ART_DIR").unwrap());
    let b = Buddy::read(&std::fs::read(root.join("buddy-default.pak")).unwrap()).unwrap();
    let car = Art::read(&std::fs::read(root.join("car-2.pak")).unwrap()).unwrap();
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../../../../data/cars/car-2.json")).unwrap();
    let t = Vec3::from_array(std::array::from_fn(|i| {
        config["translation"][i].as_f64().unwrap() as f32
    }));
    let car_matrix = Mat4::from_translation(t)
        * Mat4::from_rotation_y(
            config["yaw_degrees"].as_f64().unwrap() as f32 * std::f32::consts::PI / 180.,
        );
    let mut solid = Vec::new();
    for g in &car.geometry.groups {
        if g.lod_mask & 1 == 0 || g.alpha == 2 || g.role == 6 {
            continue;
        }
        let (triangles, _) =
            car.geometry.indices[g.first as usize..(g.first + g.count) as usize].as_chunks::<3>();
        for triangle in triangles {
            solid.push(std::array::from_fn(|j| {
                car_matrix.transform_point3(Vec3::from_array(
                    car.geometry.vertices[triangle[j] as usize].position,
                ))
            }));
        }
    }
    let head = *b.rig.humanoid.get("head").unwrap();
    let head_vertices: Vec<_> = b
        .vertices
        .iter()
        .enumerate()
        .filter_map(|(i, v)| {
            let w: f32 = (0..4)
                .filter(|&j| descendant(&b, b.rig.joints[usize::from(v.joints[j])].node, head))
                .map(|j| f32::from(v.weights[j]) / 65535.)
                .sum();
            (w > 0.5).then_some(i)
        })
        .collect();
    assert!(head_vertices.len() > 100);
    for (label, lean, startled, turn) in [
        ("seated", 0., false, 0.),
        ("reaching", 0.5, false, 0.),
        ("outside", 1., false, 0.),
        ("live_glance", 1., false, 1.),
        ("retreat", 1., true, 0.),
    ] {
        let mut a = Animator::new(&b).unwrap();
        let p = Pose {
            lean,
            turn,
            startled,
            links: 3,
            mouth: 0.7,
            ..Pose::default()
        };
        a.update(&b, p, 0.04, Vec3::ZERO, true);
        let center = a.head();
        let eye = center + p.live_eye();
        let aim = center + Vec3::new(0., 0.005, -0.035);
        let vp = Mat4::perspective_rh(35f32.to_radians(), 1., 0.1, 4000.)
            * Mat4::look_at_rh(eye, aim, Vec3::Y);
        let mut in_view = 0;
        let mut low = Vec3::splat(f32::INFINITY);
        let mut high = Vec3::splat(f32::NEG_INFINITY);
        for &i in &head_vertices {
            let x = skinned(&a, &b, i);
            low = low.min(x);
            high = high.max(x);
            let q = vp * x.extend(1.);
            if q.w > 0. && q.x.abs() < q.w && q.y.abs() < q.w && q.z > 0. {
                in_view += 1
            }
        }
        let step = (head_vertices.len() / 150).max(1);
        let samples: Vec<_> = head_vertices
            .iter()
            .step_by(step)
            .map(|&i| skinned(&a, &b, i))
            .collect();
        let blocked = samples
            .iter()
            .filter(|&&x| solid.iter().any(|t| hit(eye, x, t)))
            .count();
        let forward = a.world[head].transform_vector3(Vec3::Z).normalize();
        let knee = b
            .rig
            .humanoid
            .get("leftLowerLeg")
            .map(|&j| a.world[j].transform_point3(Vec3::ZERO));
        let foot = b
            .rig
            .humanoid
            .get("leftFoot")
            .map(|&j| a.world[j].transform_point3(Vec3::ZERO));
        println!(
            "{label}: head={center:?}, headBounds={low:?}..{high:?}, head_in_live={in_view}/{}, rays_blocked_by_opaque_car={blocked}/{}, faceForward={forward:?}, knee={knee:?}, foot={foot:?}",
            head_vertices.len(),
            samples.len()
        );
        assert!(center.is_finite());
        assert!(in_view > head_vertices.len() / 2);
        assert!(blocked * 4 < samples.len(), "{label}: {blocked}");
        let eyes: Vec<_> = ["leftEye", "rightEye"]
            .iter()
            .filter_map(|name| {
                b.rig
                    .humanoid
                    .get(*name)
                    .map(|&j| a.world[j].transform_point3(Vec3::ZERO))
            })
            .collect();
        let eyes_mean = eyes.iter().copied().sum::<Vec3>() / eyes.len().max(1) as f32;
        println!("eyes offset from head {:?}", eyes_mean - center);
        for name in ["aa", "blink"] {
            if let Some(deltas) = b.rig.expressions.get(name) {
                let mut mean = Vec3::ZERO;
                let mut normal = Vec3::ZERO;
                let mut count = 0;
                for d in deltas {
                    if Vec3::from_array(d.position).length_squared() < 1e-9 {
                        continue;
                    }
                    let i = d.vertex as usize;
                    let v = &b.vertices[i];
                    let n = Vec3::new(v.normal[0] as f32, v.normal[1] as f32, v.normal[2] as f32)
                        .extend(0.);
                    mean += skinned(&a, &b, i);
                    for j in 0..4 {
                        let m = a.matrices()[usize::from(v.joints[j])];
                        normal += Vec3::new(
                            Vec4::from_array(m[0]).dot(n),
                            Vec4::from_array(m[1]).dot(n),
                            Vec4::from_array(m[2]).dot(n),
                        ) * f32::from(v.weights[j])
                            / 65535.;
                    }
                    count += 1;
                }
                if name == "aa" {
                    assert!(normal.normalize_or_zero().dot(Vec3::NEG_Z) > 0.4);
                    if turn > 0.5 {
                        assert!(normal.normalize_or_zero().x > 0.4);
                    }
                }
                println!(
                    "{name} mean offset {:?}, mean normal {:?}, count {count}",
                    mean / count.max(1) as f32 - center,
                    normal.normalize_or_zero()
                );
            }
        }
        let foot_nodes: Vec<_> = ["leftFoot", "rightFoot"]
            .iter()
            .filter_map(|name| b.rig.humanoid.get(*name).copied())
            .collect();
        let mut sole = f32::INFINITY;
        let mut foot_count = 0;
        for (i, v) in b.vertices.iter().enumerate() {
            let weight: f32 = (0..4)
                .filter(|&j| {
                    foot_nodes
                        .iter()
                        .any(|&f| descendant(&b, b.rig.joints[usize::from(v.joints[j])].node, f))
                })
                .map(|j| f32::from(v.weights[j]) / 65535.)
                .sum();
            if weight > 0.5 {
                sole = sole.min(skinned(&a, &b, i).y);
                foot_count += 1;
            }
        }
        println!("lowest sole={sole} from {foot_count} foot/toe vertices");
        assert!(foot.unwrap().y >= -0.02);
    }
}
