//! Referenced geometry packing. Car topology is preserved at every authored LOD.
use glam::Vec3;
use pak::art::{Geometry, Group, Vertex};
use pr88_import::{AlphaMode, Model};
use serde_json::Value;
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, String>;
fn role(s: &str) -> Result<u32> {
    match s {
        "body" => Ok(0),
        "fl" => Ok(1),
        "fr" => Ok(2),
        "rl" => Ok(3),
        "rr" => Ok(4),
        "steering" => Ok(5),
        "window" => Ok(6),
        "lights" => Ok(7),
        _ => Err(format!("unknown geometry role {s}")),
    }
}
fn mask(node: &str, mapping: &Value) -> Result<u32> {
    let n = mapping["lod"][node]
        .as_u64()
        .ok_or_else(|| format!("missing LOD for {node}"))?;
    let mut mask = if n == 255 {
        15
    } else if n < 4 {
        1 << n
    } else {
        return Err("LOD must be 0..3 or 255".into());
    };
    if let Some(shared) = mapping["metadata"]["lod_shared_nodes"].as_object() {
        for (level, names) in shared {
            let l: u32 = level.parse().map_err(|_| "invalid shared LOD")?;
            if l >= 4 {
                return Err("invalid shared LOD".into());
            }
            if names
                .as_array()
                .ok_or("invalid shared nodes")?
                .iter()
                .any(|n| n.as_str() == Some(node))
            {
                mask |= 1 << l;
            }
        }
    }
    Ok(mask)
}
pub fn convert(model: &Model, mapping: Option<&Value>) -> Result<Geometry> {
    convert_roles(model, mapping, None)
}
pub fn palette(model: &Model, roles: &Value) -> Result<Geometry> {
    let roles = roles.as_object().ok_or("palette roles must be an object")?;
    if roles.is_empty() || roles.values().any(|v| !v.as_u64().is_some_and(|n| n <= 8)) {
        return Err("palette roles must be 0..8".into());
    }
    convert_roles(model, None, Some(roles))
}
fn convert_roles(
    model: &Model,
    mapping: Option<&Value>,
    roles: Option<&serde_json::Map<String, Value>>,
) -> Result<Geometry> {
    if model.materials.len() > 255 {
        return Err("too many materials for geometry".into());
    }
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut dedup: BTreeMap<[u8; 32], u32> = BTreeMap::new();
    let mut buckets: BTreeMap<(u32, u32, u32), Vec<u32>> = BTreeMap::new();
    for p in &model.parts {
        if p.vertices.start > p.vertices.end
            || p.vertices.end > model.vertices.len()
            || p.indices.start > p.indices.end
            || p.indices.end > model.indices.len()
            || !p.indices.len().is_multiple_of(3)
        {
            return Err("invalid source part range".into());
        }
        let (lod, r) = if let Some(m) = mapping {
            let r = m["roles"][&p.node]
                .as_str()
                .ok_or_else(|| format!("missing role for {}", p.node))?;
            if r == "skip" {
                continue;
            }
            (mask(&p.node, m)?, role(r)?)
        } else if let Some(roles) = roles {
            let found: Vec<_> = roles
                .iter()
                .filter(|(prefix, _)| p.node.starts_with(prefix.as_str()))
                .collect();
            if found.len() != 1 {
                return Err(format!("palette role missing or ambiguous for {}", p.node));
            }
            (1, found[0].1.as_u64().unwrap() as u32)
        } else {
            (1, 0)
        };
        let mat = match p.material {
            Some(i) => Some(model.materials.get(i).ok_or("invalid material reference")?),
            None => None,
        };
        let glass = match (mapping, mat) {
            (Some(m), Some(material)) => m["materials"][&material.name].as_str() == Some("glass"),
            _ => false,
        };
        let alpha = if glass {
            2
        } else {
            match mat.map(|m| m.alpha_mode).unwrap_or(AlphaMode::Opaque) {
                AlphaMode::Opaque => 0,
                AlphaMode::Mask => 1,
                AlphaMode::Blend => 2,
            }
        };
        let indices = buckets.entry((lod, r, alpha)).or_default();
        for &i in &model.indices[p.indices.clone()] {
            if !p.vertices.contains(&(i as usize)) {
                return Err("source index outside part".into());
            }
            let mut v = model.vertices[i as usize];
            if !v.position.iter().chain(v.uv.iter()).all(|v| v.is_finite()) {
                return Err("nonfinite source vertex".into());
            }
            if v.color[3] == 255 {
                v.color[3] = model.materials.len() as u8;
            }
            let key: [u8; 32] = bytemuck::cast(v);
            let next = u32::try_from(vertices.len()).map_err(|_| "vertex count overflow")?;
            let index = *dedup.entry(key).or_insert_with(|| {
                vertices.push(bytemuck::cast(v));
                next
            });
            indices.push(index);
        }
    }
    if vertices.is_empty() {
        return Err("geometry has no referenced vertices".into());
    }
    let adapter = meshopt::VertexDataAdapter::new(
        bytemuck::cast_slice(&vertices),
        std::mem::size_of::<Vertex>(),
        0,
    )
    .map_err(|e| e.to_string())?;
    // Permissive collapses geometry seams while UV, normal and color error remain weighted.
    // Material boundaries get a much larger penalty; mixed-material triangles are rejected.
    let attributes: Vec<f32> = if mapping.is_none() {
        vertices
            .iter()
            .flat_map(|v| {
                [
                    v.normal[0] as f32 / 127.,
                    v.normal[1] as f32 / 127.,
                    v.normal[2] as f32 / 127.,
                    v.uv[0],
                    v.uv[1],
                    v.color[0] as f32 / 255.,
                    v.color[1] as f32 / 255.,
                    v.color[2] as f32 / 255.,
                    v.color[3] as f32,
                ]
            })
            .collect()
    } else {
        Vec::new()
    };
    let locks = vec![false; vertices.len()];
    let mut indices = Vec::new();
    let mut groups = Vec::new();
    for ((lod, r, alpha), source) in buckets {
        if source.is_empty() {
            continue;
        }
        if mapping.is_some() {
            append(&vertices, &mut indices, &mut groups, lod, r, alpha, &source)?;
        } else {
            for (level, ratio, error) in [(0, 1., 0.), (1, 0.5, 0.003), (2, 0.25, 0.003)] {
                let mut reduced = if level == 0 {
                    source.clone()
                } else {
                    meshopt::simplify_with_attributes_and_locks(
                        &source,
                        &adapter,
                        &attributes,
                        &[0.2, 0.2, 0.2, 0.2, 0.2, 0.2, 0.2, 0.2, 10.],
                        36,
                        &locks,
                        ((source.len() as f64 * ratio) as usize / 3 * 3).max(3),
                        error,
                        meshopt::SimplifyOptions::Permissive,
                        None,
                    )
                };
                if roles.is_some() && level != 0 {
                    let target = ((source.len() as f64 * ratio) as usize / 3 * 3).max(3);
                    for error in [0.01, 0.03, 0.1, 1.] {
                        if reduced.len() <= target + 3 {
                            break;
                        }
                        reduced = meshopt::simplify_with_attributes_and_locks(
                            &source,
                            &adapter,
                            &attributes,
                            &[0.2, 0.2, 0.2, 0.2, 0.2, 0.2, 0.2, 0.2, 10.],
                            36,
                            &locks,
                            target,
                            error,
                            meshopt::SimplifyOptions::Permissive,
                            None,
                        );
                    }
                }
                let valid = !reduced.is_empty()
                    && reduced.len().is_multiple_of(3)
                    && reduced.len() <= source.len()
                    && reduced.iter().all(|&i| (i as usize) < vertices.len())
                    && reduced.as_chunks::<3>().0.iter().all(|t| {
                        t.iter().all(|&i| {
                            vertices[i as usize].color[3] == vertices[t[0] as usize].color[3]
                        })
                    });
                let chosen = if valid {
                    reduced.as_slice()
                } else {
                    source.as_slice()
                };
                let ordered = meshopt::optimize_vertex_cache(chosen, vertices.len());
                append(
                    &vertices,
                    &mut indices,
                    &mut groups,
                    1 << level,
                    r,
                    alpha,
                    &ordered,
                )?;
            }
        }
    }
    Ok(Geometry {
        vertices,
        indices,
        groups,
    })
}
fn append(
    vertices: &[Vertex],
    indices: &mut Vec<u32>,
    groups: &mut Vec<Group>,
    lod: u32,
    role: u32,
    alpha: u32,
    src: &[u32],
) -> Result<()> {
    let first = u32::try_from(indices.len()).map_err(|_| "index count overflow")?;
    let count = u32::try_from(src.len()).map_err(|_| "index count overflow")?;
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for &i in src {
        let p = Vec3::from_array(vertices[i as usize].position);
        min = min.min(p);
        max = max.max(p);
    }
    indices.extend_from_slice(src);
    groups.push(Group {
        first,
        count,
        lod_mask: lod,
        role,
        alpha,
        min: min.to_array(),
        max: max.to_array(),
    });
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use pr88_import::{Part, Vertex as V};
    use serde_json::json;
    fn model() -> Model {
        let mut vertices: Vec<V> = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]
            .map(|position| V {
                position,
                normal: [0, 0, 127, 0],
                tangent: [127, 0, 0, 127],
                uv: [0.; 2],
                color: [255; 4],
            })
            .to_vec();
        vertices.extend(vertices.clone());
        Model {
            vertices,
            indices: vec![0, 1, 2, 3, 4, 5],
            parts: vec![
                Part {
                    node: "body".into(),
                    mesh: "".into(),
                    parents: vec![],
                    material: None,
                    vertices: 0..3,
                    indices: 0..3,
                },
                Part {
                    node: "wheel".into(),
                    mesh: "".into(),
                    parents: vec![],
                    material: None,
                    vertices: 3..6,
                    indices: 3..6,
                },
            ],
            materials: vec![],
            images: vec![],
        }
    }
    #[test]
    fn scenery_palette_keeps_each_role_and_its_three_lods() {
        let src = model();
        let out = palette(&src, &json!({"body":0,"wheel":8})).unwrap();
        for role in [0, 8] {
            for level in [1, 2, 4] {
                assert_eq!(
                    out.groups
                        .iter()
                        .filter(|g| g.role == role && g.lod_mask == level)
                        .map(|g| g.count)
                        .sum::<u32>(),
                    3
                );
            }
        }
        assert!(palette(&src, &json!({"body":0})).is_err());
        assert!(palette(&src, &json!({"body":0,"b":1,"wheel":8})).is_err());
        assert!(palette(&src, &json!({"body":0,"wheel":9})).is_err());
        assert!(palette(&src, &json!({"body":0,"wheel":-1})).is_err());
    }
    #[test]
    #[ignore = "authorized local prehistoric scenery palette is required"]
    fn authorized_ancient_palette_roles_and_lods() {
        let path = std::env::var("PR88_TEST_ANCIENT").unwrap();
        let src = pr88_import::read_glb(&std::fs::read(path).unwrap()).unwrap();
        let map: Value =
            serde_json::from_str(include_str!("../../../data/eras/ancient/palette.json")).unwrap();
        let out = palette(&src, &map["roles"]).unwrap();
        for role in 0..9 {
            let counts: [u32; 3] = std::array::from_fn(|i| {
                out.groups
                    .iter()
                    .filter(|g| g.role == role && g.lod_mask == 1 << i)
                    .map(|g| g.count / 3)
                    .sum()
            });
            assert!(counts[0] > 0);
            assert!(counts[1] <= counts[0].div_ceil(2) + 1);
            assert!(counts[2] <= counts[0].div_ceil(4) + 1);
            println!("role {role} triangles {counts:?}");
        }
    }
    fn mapping() -> Value {
        json!({"roles":{"body":"body","wheel":"fl"},"lod":{"body":0,"wheel":0},"metadata":{"lod_shared_nodes":{"1":["wheel"],"3":["wheel"]}}})
    }
    #[test]
    fn car_deduplicates_without_moving_or_losing_drawn_positions() {
        let src = model();
        let out = convert(&src, Some(&mapping())).unwrap();
        assert_eq!(out.vertices.len(), 3);
        assert_eq!(out.indices, [0, 1, 2, 0, 1, 2]);
        assert_eq!(out.groups.len(), 2);
        assert_eq!(out.groups[1].lod_mask, 11);
        assert_eq!(out.groups[1].role, 1);
        for (a, b) in out.indices.iter().zip(&src.indices) {
            assert_eq!(
                out.vertices[*a as usize].position,
                src.vertices[*b as usize].position
            );
        }
        assert_eq!(out.vertices[0].color[3], 0);
    }
    #[test]
    fn city_lods_leave_original_geometry_in_base() {
        let src = model();
        let out = convert(&src, None).unwrap();
        assert_eq!(out.groups.len(), 3);
        let base = out.groups.iter().find(|g| g.lod_mask == 1).unwrap();
        assert_eq!(base.count, 6);
        for g in &out.groups {
            assert!(g.count <= 6 && g.count > 0);
            assert!(g.min.iter().chain(&g.max).all(|v| v.is_finite()));
        }
    }
    #[test]
    fn invalid_ranges_and_unmapped_nodes_fail() {
        let mut src = model();
        src.indices[0] = 100;
        assert!(convert(&src, None).is_err());
        assert!(convert(&model(), Some(&json!({}))).is_err());
        let mut bad = mapping();
        bad["lod"]["body"] = 999.into();
        assert!(convert(&model(), Some(&bad)).is_err());
    }
    fn triangles(vertices: &[Vertex], indices: &[u32]) -> BTreeMap<[[u32; 3]; 3], usize> {
        let mut out = BTreeMap::new();
        for t in indices.as_chunks::<3>().0 {
            let key = t.map(|i| vertices[i as usize].position.map(f32::to_bits));
            *out.entry(key).or_default() += 1;
        }
        out
    }
    // Compare each moving part independently. Using the baker's mask here would
    // hide a missing shared wheel on both sides of the comparison.
    fn car_counts(src: &Model, mapping: &Value, out: &Geometry) -> Result<[usize; 4]> {
        // Slots consumed by the game, independent of the writer's role() mapping.
        const SLOTS: [&str; 8] = [
            "body", "fl", "fr", "rl", "rr", "steering", "window", "lights",
        ];
        let original: Vec<Vertex> = src.vertices.iter().map(|v| bytemuck::cast(*v)).collect();
        let mut counts = [0; 4];
        for (level, count) in counts.iter_mut().enumerate() {
            let shared = &mapping["metadata"]["lod_shared_nodes"][level.to_string()];
            let mut before = BTreeMap::<&str, Vec<u32>>::new();
            let mut after = BTreeMap::<&str, Vec<u32>>::new();
            for p in &src.parts {
                let name = mapping["roles"][&p.node].as_str().ok_or("missing role")?;
                if name == "skip" {
                    continue;
                }
                let lod = mapping["lod"][&p.node].as_u64().ok_or("missing LOD")?;
                if lod == level as u64
                    || lod == 255
                    || shared
                        .as_array()
                        .is_some_and(|a| a.iter().any(|n| n == &p.node))
                {
                    before
                        .entry(name)
                        .or_default()
                        .extend_from_slice(&src.indices[p.indices.clone()]);
                }
            }
            for g in &out.groups {
                if g.lod_mask & (1 << level) != 0 {
                    let &name = SLOTS
                        .get(g.role as usize)
                        .ok_or("unknown packed car part")?;
                    after.entry(name).or_default().extend_from_slice(
                        &out.indices[g.first as usize..(g.first + g.count) as usize],
                    );
                }
            }
            if !before.keys().eq(after.keys()) {
                return Err(format!("LOD{level}: different parts"));
            }
            for (part, indices) in before {
                if triangles(&original, &indices) != triangles(&out.vertices, &after[&part]) {
                    return Err(format!("LOD{level}: different triangles for part {part}"));
                }
                *count += indices.len() / 3;
            }
        }
        Ok(counts)
    }

    #[test]
    fn same_triangle_count_cannot_hide_a_wrong_part_or_lod() {
        let mut src = model();
        src.vertices[3].position[2] = 1.;
        let map = mapping();
        let packed = convert(&src, Some(&map)).unwrap();
        assert_eq!(car_counts(&src, &map, &packed).unwrap(), [2, 1, 0, 1]);
        let mut swapped = packed.clone();
        swapped.groups[0].role = 1;
        swapped.groups[1].role = 0;
        assert!(
            car_counts(&src, &map, &swapped)
                .unwrap_err()
                .contains("LOD0")
        );
        let mut wrong_lod = packed.clone();
        wrong_lod.groups[1].lod_mask ^= 0b0110;
        assert!(
            car_counts(&src, &map, &wrong_lod)
                .unwrap_err()
                .contains("LOD1")
        );
        let mut moved = packed;
        moved.vertices[0].position[0] += 0.01;
        assert!(car_counts(&src, &map, &moved).is_err());
    }

    fn local_car() -> Model {
        let bytes =
            std::fs::read(std::env::var("PR88_TEST_CAR_GLB").expect("PR88_TEST_CAR_GLB")).unwrap();
        pr88_import::read_glb(&bytes).unwrap()
    }

    #[test]
    #[ignore = "requires authorized local car GLB"]
    fn p5_local_car_triangle_multiset_matches_every_authored_lod() {
        let src = local_car();
        let mapping: Value = serde_json::from_slice(
            &std::fs::read(std::env::var("PR88_TEST_CAR_MAP").expect("PR88_TEST_CAR_MAP")).unwrap(),
        )
        .unwrap();
        let out = convert(&src, Some(&mapping)).unwrap();
        let counts = car_counts(&src, &mapping, &out).unwrap();
        println!("identical triangles by LOD: {counts:?}");
        println!(
            "referenced packed vertices {}, bytes {}",
            out.vertices.len(),
            out.vertices.len() * 32 + out.indices.len() * 4 + out.groups.len() * 44
        );
    }

    #[test]
    #[ignore = "requires PR88_TEST_CAR_GLB and PR88_ART_DIR with the assembled car-2.pak"]
    fn p5_installed_car_matches_source_for_each_part() {
        let folder = std::env::var_os("PR88_ART_DIR").expect("PR88_ART_DIR");
        let path = std::path::Path::new(&folder).join("car-2.pak");
        let car = pak::art::Art::read(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(car.kind, pak::art::CAR);
        let map = serde_json::from_str(include_str!("../../../data/cars/car-2.json")).unwrap();
        let counts = car_counts(&local_car(), &map, &car.geometry).unwrap();
        assert_eq!(counts, [107_872, 52_728, 36_269, 21_624]);
        println!("installed car matches GLB per part and LOD: {counts:?}");
    }
    #[test]
    fn city_grid_reduces_interior_while_preserving_lod0() {
        let mut src = model();
        src.vertices.clear();
        src.indices.clear();
        src.parts.truncate(1);
        for y in 0..9 {
            for x in 0..9 {
                src.vertices.push(V {
                    position: [x as f32, 0., y as f32],
                    normal: [0, 127, 0, 0],
                    tangent: [127, 0, 0, 127],
                    uv: [x as f32, y as f32],
                    color: [255; 4],
                });
            }
        }
        for y in 0..8 {
            for x in 0..8 {
                let a = y * 9 + x;
                src.indices.extend([a, a + 9, a + 1, a + 1, a + 9, a + 10]);
            }
        }
        src.parts[0].vertices = 0..src.vertices.len();
        src.parts[0].indices = 0..src.indices.len();
        let out = convert(&src, None).unwrap();
        let base = out.groups.iter().find(|g| g.lod_mask == 1).unwrap();
        assert_eq!(base.count as usize, src.indices.len());
        assert!(
            out.groups
                .iter()
                .filter(|g| g.lod_mask != 1)
                .all(|g| g.count < base.count)
        );
        assert_eq!(
            triangles(&out.vertices, &out.indices[..base.count as usize]),
            triangles(
                &src.vertices
                    .iter()
                    .map(|v| bytemuck::cast(*v))
                    .collect::<Vec<Vertex>>(),
                &src.indices
            )
        );
    }
    #[test]
    #[ignore = "requires authorized city GLB"]
    fn city_lod_ratios() {
        let bytes = std::fs::read(std::env::var("PR88_TEST_CITY_GLB").expect("PR88_TEST_CITY_GLB"))
            .unwrap();
        let model = pr88_import::read_glb(&bytes).unwrap();
        let geo = convert(&model, None).unwrap();
        let mut counts = [0; 3];
        let mut base = Vec::new();
        for g in &geo.groups {
            let ids = &geo.indices[g.first as usize..(g.first + g.count) as usize];
            for (level, count) in counts.iter_mut().enumerate() {
                if g.lod_mask == 1 << level {
                    *count += ids.len() / 3;
                }
            }
            if g.lod_mask == 1 {
                base.extend_from_slice(ids);
            }
            assert!(
                ids.as_chunks::<3>()
                    .0
                    .iter()
                    .all(|t| t.iter().all(|&i| geo.vertices[i as usize].color[3]
                        == geo.vertices[t[0] as usize].color[3])),
                "material seam crossed"
            );
        }
        let source_vertices = model
            .vertices
            .iter()
            .map(|v| bytemuck::cast(*v))
            .collect::<Vec<Vertex>>();
        assert_eq!(
            triangles(&source_vertices, &model.indices),
            triangles(&geo.vertices, &base)
        );
        assert!(counts[1] as f32 / (counts[0] as f32) < 0.52);
        assert!(counts[2] as f32 / (counts[0] as f32) < 0.27);
        println!("authored/base, medium, distant triangles {counts:?}");
    }
}
