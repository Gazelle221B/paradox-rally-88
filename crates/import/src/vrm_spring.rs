use super::vrm::{arr3, idx, num};
use crate::avatar::{Collider, Spring};
use serde_json::Value;
pub fn read(
    json: &Value,
    n: usize,
    v0: bool,
    collider_limit: usize,
) -> Result<(Vec<Spring>, Vec<Collider>), String> {
    let mut colliders = Vec::new();
    let mut groups = Vec::new();
    let mut springs = Vec::new();
    let ext = if v0 {
        &json["extensions"]["VRM"]["secondaryAnimation"]
    } else {
        &json["extensions"]["VRMC_springBone"]
    };
    if v0 {
        for g in ext["colliderGroups"].as_array().into_iter().flatten() {
            let node = idx(&g["node"], n)?;
            let mut ids = Vec::new();
            for c in g["colliders"].as_array().into_iter().flatten() {
                ids.push(colliders.len());
                colliders.push(Collider {
                    node,
                    offset: vector(&c["offset"])?,
                    radius: num(&c["radius"], 0.)?.clamp(0., 1.),
                });
            }
            groups.push(ids);
        }
    } else {
        for c in ext["colliders"].as_array().into_iter().flatten() {
            let shape = &c["shape"];
            if !shape["capsule"].is_null() {
                return Err("capsule spring collider unsupported".into());
            }
            let s = &shape["sphere"];
            colliders.push(Collider {
                node: idx(&c["node"], n)?,
                offset: arr3(&s["offset"])?,
                radius: num(&s["radius"], 0.)?.clamp(0., 1.),
            });
        }
        for g in ext["colliderGroups"].as_array().into_iter().flatten() {
            let mut ids = Vec::new();
            for id in g["colliders"].as_array().into_iter().flatten() {
                ids.push(idx(id, colliders.len())?);
            }
            groups.push(ids);
        }
    }
    if colliders.len() > collider_limit {
        return Err("spring collider limit".into());
    }
    for g in ext[if v0 { "boneGroups" } else { "springs" }]
        .as_array()
        .into_iter()
        .flatten()
    {
        let mut ids = Vec::new();
        for id in g["colliderGroups"].as_array().into_iter().flatten() {
            ids.extend_from_slice(&groups[idx(id, groups.len())?]);
        }
        if v0 {
            let power = num(&g["gravityPower"], 0.)?;
            let mut pending = Vec::new();
            for b in g["bones"].as_array().into_iter().flatten() {
                pending.push(idx(b, n)?);
            }
            let mut seen = std::collections::BTreeSet::new();
            while let Some(node) = pending.pop() {
                if !seen.insert(node) {
                    continue;
                }
                for child in json["nodes"][node]["children"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    pending.push(idx(child, n)?);
                }
                springs.push(Spring {
                    node,
                    stiffness: num(&g["stiffiness"], 1.)?.clamp(0., 4.),
                    drag: num(&g["dragForce"], 0.4)?.clamp(0., 1.),
                    gravity: vector(&g["gravityDir"])?.map(|x| x * power),
                    radius: num(&g["hitRadius"], 0.)?.clamp(0., 1.),
                    colliders: ids.clone(),
                });
            }
        } else {
            for j in g["joints"].as_array().into_iter().flatten() {
                let direction = if j["gravityDir"].is_null() {
                    [0., -1., 0.]
                } else {
                    arr3(&j["gravityDir"])?
                };
                let power = num(&j["gravityPower"], 0.)?;
                springs.push(Spring {
                    node: idx(&j["node"], n)?,
                    stiffness: num(&j["stiffness"], 1.)?.clamp(0., 4.),
                    drag: num(&j["dragForce"], 0.4)?.clamp(0., 1.),
                    gravity: direction.map(|x| x * power),
                    radius: num(&j["hitRadius"], 0.)?.clamp(0., 1.),
                    colliders: ids.clone(),
                });
            }
        }
    }
    if springs.len() > 256 {
        return Err("spring bone limit".into());
    }
    Ok((springs, colliders))
}
fn vector(v: &Value) -> Result<[f32; 3], String> {
    let mut out = [0.; 3];
    for (i, k) in ["x", "y", "z"].iter().enumerate() {
        out[i] = num(&v[k], 0.)?;
    }
    Ok(out)
}
