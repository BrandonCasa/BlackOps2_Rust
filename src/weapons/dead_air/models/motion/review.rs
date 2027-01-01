//! Opt-in, repeatable hand clearance review. Save the actual loaded mesh,
//! inverse bind palette and idle registration before applying arm IK. Replaying
//! uses a private World so inspecting a pose never changes the live hierarchy.
use super::*;
use bevy::{
    ecs::system::SystemState,
    mesh::{
        VertexAttributeValues as Attribute,
        skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
    },
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
};

#[derive(Resource)]
struct Destination(PathBuf);

pub(super) fn install(app: &mut App) {
    if let Some(path) = std::env::var_os("DEAD_AIR_HAND_DUMP").filter(|s| !s.is_empty()) {
        app.insert_resource(Destination(path.into())).add_systems(
            PostUpdate,
            collect.in_set(AnimationPoseModifiers).before(animate),
        );
    }
}

#[derive(Serialize, Deserialize)]
struct Surface {
    name: String,
    positions: Vec<[f32; 3]>,
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Surface {
    fn read(name: &str, mesh: &Mesh) -> Option<Self> {
        let Attribute::Float32x3(p) = mesh.try_attribute(Mesh::ATTRIBUTE_POSITION).ok()? else {
            return None;
        };
        let Attribute::Uint16x4(j) = mesh.try_attribute(Mesh::ATTRIBUTE_JOINT_INDEX).ok()? else {
            return None;
        };
        let Attribute::Float32x4(w) = mesh.try_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT).ok()? else {
            return None;
        };
        // GLB primitives can share a large vertex buffer. Retain referenced
        // vertices only so unused sleeve vertices cannot give false contacts.
        let mut surface = Self {
            name: name.to_owned(),
            positions: vec![],
            joints: vec![],
            weights: vec![],
            indices: vec![],
        };
        let mut lookup = vec![None; p.len()];
        for i in mesh.try_indices().ok()?.iter() {
            let index = *lookup[i].get_or_insert_with(|| {
                surface.positions.push(p[i]);
                surface.joints.push(j[i]);
                surface.weights.push(w[i]);
                surface.positions.len() as u32 - 1
            });
            surface.indices.push(index);
        }
        Some(surface)
    }
}

#[derive(Serialize, Deserialize)]
struct Sample {
    action: String,
    frame: u32,
    phase: f32,
    seconds: f32,
    input: Frame,
}

#[derive(Serialize, Deserialize)]
struct Joint {
    name: String,
    parent: Option<usize>,
    translation: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
    inverse: [f32; 16],
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    weapon: String,
    joints: Vec<Joint>,
    meshes: Vec<Surface>,
    samples: Vec<Sample>,
}

fn collect(
    output: Res<Destination>,
    game: Option<Res<GameDefinition>>,
    rigs: Query<(Entity, &Rig), With<hands::Arms>>,
    hierarchy: Query<&Children>,
    skins: Query<(&SkinnedMesh, &Mesh3d, Option<&Name>)>,
    bones: Query<(&Name, &ChildOf, &Transform)>,
    meshes: Res<Assets<Mesh>>,
    inverse: Res<Assets<SkinnedMeshInverseBindposes>>,
    mut ready: Local<HashMap<Entity, u32>>,
    mut completed: Local<HashSet<String>>,
) {
    let Some(game) = game else { return };
    for (entity, rig) in &rigs {
        if completed.contains(&rig.weapon.0) || !rig.ready || rig.camera_socket(rig.owner).is_none()
        {
            continue;
        }
        // Allow the ordinary animation graph to evaluate its grip first.
        let frames = ready.entry(entity).or_default();
        *frames += 1;
        if *frames < 3 {
            continue;
        }
        let Some(kind) = Mechanism::of(&rig.weapon) else {
            continue;
        };
        let Some(def) = game.content.weapon(&rig.weapon) else {
            continue;
        };
        let read = || {
            let mut surfaces = Vec::new();
            let mut palette: Option<&SkinnedMesh> = None;
            for (skin, handle, name) in hierarchy
                .iter_descendants(entity)
                .filter_map(|e| skins.get(e).ok())
            {
                if let Some(first) = palette {
                    if first.joints != skin.joints {
                        continue;
                    }
                } else {
                    palette = Some(skin);
                }
                let mesh = meshes.get(&handle.0)?;
                surfaces.push(Surface::read(name.map_or("hand", Name::as_str), mesh)?);
            }
            let skin = palette?;
            let bind = inverse.get(&skin.inverse_bindposes)?;
            let joints = skin
                .joints
                .iter()
                .enumerate()
                .map(|(i, &bone)| {
                    let (name, parent, local) = bones.get(bone).ok()?;
                    Some(Joint {
                        name: name.to_string(),
                        parent: skin.joints.iter().position(|&p| p == parent.parent()),
                        translation: local.translation.to_array(),
                        rotation: local.rotation.to_array(),
                        scale: local.scale.to_array(),
                        inverse: bind[i].to_cols_array(),
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            Some(Snapshot {
                weapon: rig.weapon.0.clone(),
                joints,
                meshes: surfaces,
                samples: timeline(kind, def),
            })
        };
        let Some(snapshot) = read() else {
            if *frames == 8 {
                warn!(
                    "Hand review is waiting on mesh or skin data for {}",
                    rig.weapon.0
                );
            }
            continue;
        };
        completed.insert(snapshot.weapon.clone());
        if let Err(err) = snapshot.save(&output.0) {
            error!("Hand review on {} failed: {err}", snapshot.weapon);
        }
    }
}

// Include each fixed tick plus the exact clip endpoint where it lies between
// ticks. Keep the input clock alongside the result for repeatable diagnostics.
fn timeline(kind: Mechanism, def: &WeaponDefinition) -> Vec<Sample> {
    let m = &def.mechanics;
    let mut samples = vec![];
    let mut record = |action: &str, duration: f32, set: &dyn Fn(&mut Frame, f32, f32)| {
        if duration <= 0. {
            return;
        }
        for frame in 0..=(duration * 60.).ceil() as u32 {
            let seconds = (frame as f32 / 60.).min(duration);
            let phase = seconds / duration;
            let mut input = Frame {
                clock: seconds,
                shot: 10.,
                packed: def.id.0.ends_with("_upgraded_zm"),
                ..default()
            };
            set(&mut input, phase, seconds);
            samples.push(Sample {
                action: action.to_owned(),
                frame,
                phase,
                seconds,
                input,
            });
        }
    };
    record("idle", 3.94, &|_, _, _| {});
    record("walk", 0.718, &|p, _, _| p.speed = 1.);
    record("sprint", 0.601, &|p, _, _| {
        p.speed = 1.;
        p.sprint = 1.;
    });
    record("equip", m.equip_seconds, &|p, t, _| p.lowered = 1. - t);
    record("first_equip", m.first_equip_seconds, &|p, t, _| {
        p.lowered = 1. - t
    });
    record("stow", m.unequip_seconds, &|p, t, _| p.lowered = t);
    record("ads_in", m.ads_seconds[0], &|p, t, _| p.ads = t);
    record("ads_out", m.ads_seconds[1], &|p, t, _| p.ads = 1. - t);
    record("ads_idle", 3.94, &|p, _, _| p.ads = 1.);
    record(
        "melee",
        m.melee_seconds[0].max(m.melee_seconds[1]),
        &|p, t, _| p.strike = t,
    );
    record("dry", 0.18, &|p, t, _| p.dry = 1. - t);
    for (action, ads) in [("fire", 0.), ("ads_fire", 1.)] {
        let duration = match kind {
            Cutlass => 0.49,
            Harpoon => 0.75,
            Undertow => 0.91,
            _ => kind.recovery(),
        };
        record(action, duration, &|p, _, s| {
            p.ads = ads;
            p.shot = s;
            p.spent = 1;
        });
    }
    if let Some(rechamber) = m.rechamber {
        record("cycle", rechamber.seconds, &|p, t, _| p.cycle = Some(t));
    }
    if m.shell_reload {
        for (action, phase, duration) in [
            ("open", ShellPhase::Start, m.reload_start_seconds),
            ("insert", ShellPhase::Loop, def.reload_seconds),
            ("close", ShellPhase::End, m.reload_end_seconds),
        ] {
            record(action, duration, &|p, _, s| {
                let mut inv = WeaponInventory::default();
                inv.action = WeaponAction::ShellReload {
                    phase,
                    remaining: duration - s,
                    inserted: false,
                };
                p.load = Loading::sample(&inv, def);
            });
        }
    } else {
        for (action, empty) in [("reload", false), ("empty_reload", true)] {
            let duration = def.reload_duration(empty);
            record(action, duration, &|p, _, s| {
                let mut inv = WeaponInventory::default();
                inv.action = WeaponAction::Reloading {
                    remaining: duration - s,
                    empty,
                    transferred: false,
                };
                p.load = Loading::sample(&inv, def);
            });
        }
    }
    samples
}

#[derive(Serialize)]
struct Review<'a> {
    weapon: &'a str,
    bone_names: Vec<&'a str>,
    meshes: &'a [Surface],
    frames: Vec<ReviewFrame<'a>>,
}

#[derive(Serialize)]
struct ReviewFrame<'a> {
    action: &'a str,
    frame: u32,
    seconds: f32,
    phase: f32,
    groups: BTreeMap<String, [f32; 16]>,
    palette: Vec<[f32; 16]>,
}

impl Snapshot {
    fn save(&self, directory: &Path) -> io::Result<()> {
        fs::create_dir_all(directory)?;
        let file = directory.join(format!("{}.rig", self.weapon));
        let mut writer = BufWriter::new(File::create(file)?);
        serde_json::to_writer(&mut writer, self)?;
        writer.flush()?;
        self.export(directory)
    }

    fn export(&self, directory: &Path) -> io::Result<()> {
        let id = WeaponId(self.weapon.clone());
        let kind = Mechanism::of(&id).ok_or_else(|| io::Error::other("Unknown mechanism"))?;
        let origin = trigger(&id);
        let mut scratch = World::new();
        let baseline: Vec<_> = self
            .joints
            .iter()
            .map(|bone| Transform {
                translation: Vec3::from_array(bone.translation),
                rotation: Quat::from_array(bone.rotation),
                scale: Vec3::from_array(bone.scale),
            })
            .collect();
        let entities: Vec<_> = baseline
            .iter()
            .map(|&t| scratch.spawn((t, RestPose(t))).id())
            .collect();
        let mut state = SystemState::<Query<&mut Transform, With<RestPose>>>::new(&mut scratch);
        let mut locals = state
            .get_mut(&mut scratch)
            .map_err(|_| io::Error::other("Failed scratch query"))?;
        let names: Vec<_> = self.joints.iter().map(|j| j.name.as_str()).collect();
        let index = |name: &str| names.iter().position(|&n| n == name);
        let arms = hands::Arms::resolve(|name| index(name).map(|i| entities[i]))
            .ok_or_else(|| io::Error::other("Incomplete hand hierarchy"))?;
        let weapon = index("tag_weapon").unwrap();
        let mut frames = Vec::with_capacity(self.samples.len());
        let to_mm = Mat4::from_scale_rotation_translation(
            Vec3::splat(25.4),
            Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
            origin,
        );
        let mut world = vec![Mat4::IDENTITY; self.joints.len()];
        for sample in &self.samples {
            for (&e, &t) in entities.iter().zip(&baseline) {
                *locals.get_mut(e).expect("scratch joint") = t;
            }
            let pose = Motion::sample(kind, sample.input);
            arms.pose(&mut locals, &pose, origin, kind);
            // Accumulate the actual parent chain. Some palettes include
            // helpers in non-topological order, such as twist and sleeve bones.
            for (i, matrix) in world.iter_mut().enumerate() {
                *matrix = Mat4::IDENTITY;
                let mut ancestor = Some(i);
                while let Some(at) = ancestor {
                    *matrix =
                        locals.get(entities[at]).expect("scratch joint").to_matrix() * *matrix;
                    ancestor = self.joints[at].parent;
                }
            }
            // Joint palette and the mechanism share a fixed tag_flash frame.
            // The arm solve already includes root movement. Apply it only
            // to the independent mechanical groups on this side.
            let frame = to_mm * world[weapon].inverse();
            let palette = world
                .iter()
                .zip(&self.joints)
                .map(|(&m, b)| (frame * m * Mat4::from_cols_array(&b.inverse)).to_cols_array())
                .collect();
            use Group::*;
            let groups = [
                Body, Trigger, Bolt, Magazine, Pump, Cylinder, Rotor, Catch, Lever, Barrel, Hammer,
                Cell, Sight,
            ]
            .into_iter()
            .map(|g| {
                (
                    format!("{g:?}"),
                    (pose.root.to_matrix() * pose.part(g).to_matrix()).to_cols_array(),
                )
            })
            .collect();
            frames.push(ReviewFrame {
                action: &sample.action,
                frame: sample.frame,
                seconds: sample.seconds,
                phase: sample.phase,
                groups,
                palette,
            });
        }
        let review = Review {
            weapon: &self.weapon,
            bone_names: names,
            meshes: &self.meshes,
            frames,
        };
        let file = directory.join(format!("{}.json", self.weapon));
        let mut writer = BufWriter::new(File::create(&file)?);
        serde_json::to_writer(&mut writer, &review)?;
        writer.flush()?;
        info!(
            "Hand review {} samples written to {}",
            review.frames.len(),
            file.display()
        );
        Ok(())
    }
}

/// Repeat on previously captured grips after tuning the curves or solver.
/// The game is unnecessary unless the mesh or idle registration changes.
#[test]
#[ignore = "Requires a DEAD_AIR_HAND_DUMP directory of captured .rig files"]
fn replay_station_grips() {
    let directory = PathBuf::from(std::env::var_os("DEAD_AIR_HAND_DUMP").unwrap());
    let mut count = 0;
    for file in fs::read_dir(&directory).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|e| e == "rig") {
            let snapshot: Snapshot = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            snapshot.export(&directory).unwrap();
            count += 1;
        }
    }
    assert!(
        count > 0,
        "No hand registrations in {}",
        directory.display()
    );
}
