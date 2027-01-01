//! Feed this the model GLB, a JSON pose recording and the destination report.
//! A nonzero exit means one or more surfaces need review or the input is invalid.
use dead_air_contact::Tree;
use glam::{Mat4, Vec3};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io::BufWriter, path::Path};

#[derive(Deserialize)]
struct Hand {
    positions: Vec<Vec3>,
    joints: Vec<[usize; 4]>,
    weights: Vec<[f32; 4]>,
    indices: Vec<usize>,
}
#[derive(Deserialize)]
struct Sample {
    action: String,
    frame: u32,
    seconds: f32,
    groups: BTreeMap<String, Mat4>,
    palette: Vec<Mat4>,
}
#[derive(Deserialize)]
struct Recording {
    weapon: String,
    bone_names: Vec<String>,
    meshes: Vec<Hand>,
    frames: Vec<Sample>,
}

fn weapon(path: &Path, upgraded: bool) -> BTreeMap<String, Tree> {
    let asset = gltf::Gltf::open(path).unwrap();
    let bin = asset.blob.as_deref().unwrap();
    let mut parts = BTreeMap::new();
    for node in asset.nodes() {
        let mut fields = node.name().unwrap().split(['_', '.']);
        let part = fields.next().unwrap();
        if matches!(
            (fields.next(), upgraded),
            (Some("Base"), true) | (Some("PaP"), false)
        ) {
            continue;
        }
        let world = Mat4::from_cols_array_2d(&node.transform().matrix());
        let faces = parts.entry(part.to_owned()).or_insert_with(Vec::new);
        for prim in node.mesh().unwrap().primitives() {
            let read = prim.reader(|_| Some(bin));
            let v: Vec<_> = read
                .read_positions()
                .unwrap()
                .map(|p| world.transform_point3(p.into()) * 1000.)
                .collect();
            let i: Vec<_> = read.read_indices().unwrap().into_u32().collect();
            assert_eq!(i.len() % 3, 0);
            faces.extend(
                i.chunks_exact(3)
                    .map(|ix| [v[ix[0] as usize], v[ix[1] as usize], v[ix[2] as usize]]),
            );
        }
    }
    assert!(parts.contains_key("Body") && parts.contains_key("Trigger"));
    parts
        .into_iter()
        .map(|(n, mut ts)| (n, Tree::build(&mut ts)))
        .collect()
}
#[derive(Serialize)]
struct Patch {
    skin_triangles: usize,
    min_mm: Vec3,
    max_mm: Vec3,
}
#[derive(Serialize)]
struct Frame<'a> {
    action: &'a str,
    frame: u32,
    seconds: f32,
    contacts: BTreeMap<String, Patch>,
}
impl Recording {
    fn inspect<'a>(&'a self, s: &'a Sample, parts: &BTreeMap<String, Tree>) -> Frame<'a> {
        let mut report = Frame {
            action: &s.action,
            frame: s.frame,
            seconds: s.seconds,
            contacts: BTreeMap::new(),
        };
        assert_eq!(s.palette.len(), self.bone_names.len());
        for hand in &self.meshes {
            let skinned: Vec<_> = hand
                .positions
                .iter()
                .enumerate()
                .map(|(i, &p)| {
                    let mut x = Vec3::ZERO;
                    for (bone, w) in hand.joints[i].into_iter().zip(hand.weights[i]) {
                        if w > 0. {
                            x += s.palette[bone].transform_point3(p) * w
                        }
                    }
                    assert!(x.is_finite());
                    x
                })
                .collect();
            let mut local = Vec::with_capacity(skinned.len());
            for (part, tree) in parts {
                let to_world = s.groups[part];
                let to_part = to_world.inverse();
                assert!(to_part.is_finite());
                local.clear();
                local.extend(skinned.iter().map(|&p| to_part.transform_point3(p)));
                for t in hand.indices.chunks_exact(3) {
                    let tri = [local[t[0]], local[t[1]], local[t[2]]];
                    let mut lo = Vec3::splat(f32::INFINITY);
                    let mut hi = -lo;
                    tree.crossings(tri, &mut |p| {
                        let q = to_world.transform_point3(p);
                        lo = lo.min(q);
                        hi = hi.max(q)
                    });
                    if !lo.is_finite() {
                        continue;
                    }
                    let (joint, _) = t
                        .iter()
                        .flat_map(|&i| hand.joints[i].into_iter().zip(hand.weights[i]))
                        .max_by(|a, b| a.1.total_cmp(&b.1))
                        .unwrap();
                    let key = format!("{part}/{}", self.bone_names[joint]);
                    let patch = report.contacts.entry(key).or_insert(Patch {
                        skin_triangles: 0,
                        min_mm: lo,
                        max_mm: hi,
                    });
                    patch.skin_triangles += 1;
                    patch.min_mm = patch.min_mm.min(lo);
                    patch.max_mm = patch.max_mm.max(hi);
                }
            }
        }
        report
    }
}

fn main() {
    let a: Vec<_> = std::env::args_os().skip(1).collect();
    assert_eq!(
        a.len(),
        3,
        "Expected <model.glb> <poses.json> <report.json>"
    );
    let capture: Recording = serde_json::from_slice(&fs::read(&a[1]).unwrap()).unwrap();
    assert!(!capture.frames.is_empty() && !capture.meshes.is_empty());
    assert!(
        capture
            .meshes
            .iter()
            .all(|m| !m.indices.is_empty() && m.indices.len() % 3 == 0)
    );
    let parts = weapon(a[0].as_ref(), capture.weapon.contains("_upgraded_"));
    let frames: Vec<_> = capture
        .frames
        .par_iter()
        .map(|s| capture.inspect(s, &parts))
        .collect();
    let mut summary = BTreeMap::new();
    for frame in &frames {
        let (count, hit, peak) = summary.entry(frame.action).or_insert((0, 0, 0));
        *count += 1;
        *hit += usize::from(!frame.contacts.is_empty());
        *peak = (*peak).max(
            frame
                .contacts
                .values()
                .map(|p| p.skin_triangles)
                .sum::<usize>(),
        );
    }
    println!(
        "{}: {} frames, {} actions. Intersecting frames / total, peak crossing skin triangles:",
        capture.weapon,
        frames.len(),
        summary.len()
    );
    for (action, (count, hit, peak)) in summary {
        println!("{action}: {hit}/{count}, {peak}")
    }
    serde_json::to_writer(BufWriter::new(fs::File::create(&a[2]).unwrap()), &frames).unwrap();
    if frames.iter().any(|s| !s.contacts.is_empty()) {
        std::process::exit(2)
    }
}
