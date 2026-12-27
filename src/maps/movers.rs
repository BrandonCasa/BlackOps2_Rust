use super::*;
use crate::{
    animation::{BlendGraphHandle, ClipAssets, SceneClips},
    movement::{
        Mobility,
        platforms::{MovingPlatform, PlatformSupport},
    },
    player::Player,
};
use avian3d::prelude::{Collider, CustomPositionIntegration, RigidBody};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Component)]
pub(crate) struct Climb {
    pub(super) platform: Option<Entity>,
    pub(super) duration: f32,
    pub(super) elapsed: f32,
    pub(super) start: Vec3,
    pub(super) rim: Vec3,
    pub(super) end: Vec3,
}

pub(super) fn climb(
    mut commands: Commands,
    platforms: Query<&Transform, Without<Player>>,
    time: Res<Time<Fixed>>,
    mut players: Query<(
        Entity,
        &mut Player,
        &mut Transform,
        &mut Climb,
        &mut Mobility,
        &mut PlatformSupport,
    )>,
) {
    let Ok((id, mut player, mut pose, mut climb, mut mobility, mut support)) = players.single_mut()
    else {
        return;
    };
    climb.elapsed += time.delta_secs();
    let t = (climb.elapsed / climb.duration).min(1.);
    let height = t / 0.75;
    let travel = (t - 0.75) / 0.25;
    let point = if t < 0.75 {
        climb
            .start
            .lerp(climb.rim, height * height * (3. - 2. * height))
    } else {
        climb
            .rim
            .lerp(climb.end, travel * travel * (3. - 2. * travel))
    };
    support.entity = None;
    mobility.airborne = false;
    pose.translation = if let Some(platform) = climb.platform {
        let Ok(pose) = platforms.get(platform) else {
            commands.entity(id).remove::<Climb>();
            return;
        };
        pose.transform_point(point)
    } else {
        point
    };
    player.velocity = Vec3::ZERO;
    player.grounded = false;
    if t >= 1. {
        commands.entity(id).remove::<Climb>();
    }
}

#[derive(Deserialize, Clone)]
struct Surface {
    bone: String,
    start: usize,
    end: usize,
}

#[derive(Deserialize, Clone)]
struct Geometry {
    vertices: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
    parts: Vec<Surface>,
}

#[derive(Clone, Default)]
pub(crate) struct MoverShapes(BTreeMap<String, Geometry>);

impl MoverShapes {
    pub(crate) fn load(root: &Path) -> Self {
        let mut shapes = BTreeMap::new();
        for file in std::fs::read_dir(root.join("model_export")).expect("native model directory") {
            let path = file.expect("model entry").path();
            let Some(name) = path
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_suffix(".collision.json"))
            else {
                continue;
            };
            let geo: Geometry = crate::origins::read(&path);
            assert!(
                geo.parts
                    .iter()
                    .all(|s| s.start < s.end && s.end <= geo.triangles.len()),
                "bad collision range for {name}"
            );
            shapes.insert(name.to_owned(), geo);
        }
        Self(shapes)
    }

    pub fn collider(&self, name: &str, include: impl Fn(&str) -> bool) -> Option<Collider> {
        let geo = self.0.get(name)?;
        let mut vertices = Vec::new();
        let mut triangles = Vec::new();
        // Collision planes already describe the rest pose in model space.
        // Vertices on removed doors must not inflate the platform's AABB.
        for part in geo.parts.iter().filter(|s| include(&s.bone)) {
            for face in &geo.triangles[part.start..part.end] {
                let start = vertices.len() as u32;
                for i in face {
                    let [x, y, z] = geo.vertices[*i as usize];
                    vertices.push(Vec3::new(x, z, -y) * INCH);
                }
                triangles.push([start, start + 1, start + 2]);
            }
        }
        (!triangles.is_empty()).then(|| Collider::trimesh(vertices, triangles))
    }
}

pub(crate) fn platform(collider: Collider) -> impl Bundle {
    (
        MovingPlatform,
        RigidBody::Kinematic,
        CustomPositionIntegration,
        collider,
    )
}

#[derive(Component, Default)]
#[require(SceneClips)]
pub(super) struct ScriptAnimation {
    name: String,
    elapsed: f32,
    looping: bool,
}

impl ScriptAnimation {
    pub fn play(&mut self, clip: impl AsRef<str>, looping: bool) {
        let clip = clip.as_ref();
        if self.name != clip {
            self.name = clip.into();
            self.looping = looping;
            self.elapsed = 0.;
        }
    }
}

pub(super) fn animate(
    time: Res<Time>,
    game: Res<GameDefinition>,
    mut assets: ClipAssets,
    mut models: Query<(
        &mut ScriptAnimation,
        &WorldAssetRoot,
        &mut SceneClips,
        &mut AnimationPlayer,
        &mut BlendGraphHandle,
    )>,
) {
    for (mut script, scene, mut clips, mut player, mut graph) in &mut models {
        if script.name.is_empty() {
            continue;
        }
        script.elapsed += time.delta_secs();
        if !clips.ready {
            continue;
        }
        let Some(path) = scene
            .0
            .path()
            .and_then(|p| p.path().to_str())
            .and_then(|path| game.scene_animations.get(path))
            .and_then(|tracks| tracks.get(&script.name))
            .and_then(|p| p.as_deref())
        else {
            continue;
        };
        clips.sample(
            path,
            script.elapsed,
            script.looping,
            &mut player,
            &mut graph,
            &mut assets,
        );
    }
}
