use super::*;
use crate::{
    animation::{BlendGraphHandle, ClipAssets, ClipBlend, SceneClips},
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
    #[serde(default)]
    parts: Vec<Surface>,
}

impl Geometry {
    fn load(path: &Path) -> Result<Self, String> {
        let mesh: Self = crate::origins::try_read(path)?;
        if mesh.triangles.is_empty()
            || !mesh.vertices.iter().flatten().all(|v| v.is_finite())
            || mesh
                .triangles
                .iter()
                .flatten()
                .any(|&i| i as usize >= mesh.vertices.len())
            || mesh
                .parts
                .iter()
                .any(|p| p.start >= p.end || p.end > mesh.triangles.len())
        {
            return Err(format!(
                "Invalid model collision geometry in {}",
                path.display()
            ));
        }
        Ok(mesh)
    }
}

#[derive(Clone, Default)]
pub(crate) struct MoverShapes(BTreeMap<String, Geometry>);

impl MoverShapes {
    pub(crate) fn tank(root: &Path) -> Result<Collider, String> {
        let data = Geometry::load(&root.join("model_export/veh_t6_dlc_mkiv_tank.collision.json"))?;
        // The tank's local frame rotates model +X onto body -Z.
        let vertices = data
            .vertices
            .into_iter()
            .map(|[x, y, z]| Vec3::new(-y, z, -x) * INCH)
            .collect();
        Collider::try_trimesh(vertices, data.triangles)
            .map_err(|e| format!("Tank collision: {e:?}"))
    }

    pub(crate) fn load(root: &Path) -> Result<Self, String> {
        let mut shapes = BTreeMap::new();
        let directory = root.join("model_export");
        let error = |e| format!("Read {}: {e}", directory.display());
        for file in std::fs::read_dir(&directory).map_err(error)? {
            let path = file.map_err(error)?.path();
            let Some(name) = path
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_suffix(".collision.json"))
            else {
                continue;
            };
            let geo = Geometry::load(&path)?;
            if geo.parts.is_empty() {
                return Err(format!("Missing collision parts for {name}"));
            }
            shapes.insert(name.to_owned(), geo);
        }
        Ok(Self(shapes))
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

#[test]
fn exported_model_collisions_validate_faces_and_keep_the_tank_in_body_space() {
    let dir = tempfile::tempdir().unwrap();
    let models = dir.path().join("model_export");
    std::fs::create_dir(&models).unwrap();
    let name = "veh_t6_dlc_mkiv_tank";
    let file = models.join(format!("{name}.collision.json"));
    let mut mesh = serde_json::json!({
        "vertices": [[1,2,3],[4,5,6],[7,2,3],[100,0,0]],
        "triangles": [[0,1,2],[0,1,3]],
        "parts": [{"bone":"body","start":0,"end":1},{"bone":"hatch","start":1,"end":2}]
    });
    let write = |mesh: &serde_json::Value| std::fs::write(&file, mesh.to_string()).unwrap();
    write(&mesh);
    let tank = MoverShapes::tank(dir.path()).unwrap();
    assert_eq!(
        tank.shape().as_trimesh().unwrap().vertices()[0],
        Vec3::new(-2., 3., -1.) * INCH
    );
    let shapes = MoverShapes::load(dir.path()).unwrap();
    let body = shapes.collider(name, |bone| bone != "hatch").unwrap();
    let vertices = body.shape().as_trimesh().unwrap().vertices();
    assert_eq!(vertices.len(), 3);
    assert_eq!(vertices[0], Vec3::new(1., 3., -2.) * INCH);
    mesh["triangles"][1][2] = 4.into();
    write(&mesh);
    assert!(MoverShapes::tank(dir.path()).is_err());
    mesh["triangles"][1][2] = 3.into();
    mesh["parts"][1]["end"] = 3.into();
    write(&mesh);
    assert!(MoverShapes::load(dir.path()).is_err());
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
            .and_then(|path| game.scene_clip(path, &script.name))
        else {
            continue;
        };
        // A bind-only track (such as a raised maze lever) must retire the
        // previous animation. Only a missing track leaves playback unchanged.
        clips.sample_transition(
            path,
            script.elapsed,
            script.looping,
            ClipBlend::CUT,
            1.,
            0.,
            &mut player,
            &mut graph,
            &mut assets,
        );
    }
}

#[test]
fn raising_a_maze_lever_retires_its_down_clip_but_a_missing_track_does_not() {
    use crate::origins::actors::SceneModel;
    use bevy::{animation::AnimationPlugin, ecs::system::RunSystemOnce};

    const DOWN: &str = "o_zombie_maze_switch_down";
    const UP: &str = "o_zombie_maze_switch_up";
    const CLIP: &str = "down.glb#Animation0";
    let mut game = crate::test_support::GAME.clone();
    game.scene_models.insert(
        "lever.glb".into(),
        SceneModel {
            model: "p6_zm_bu_maze_switch_blue".into(),
            clips: [(DOWN.into(), Some(CLIP.into())), (UP.into(), None)].into(),
        },
    );
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin))
        .init_asset::<WorldAsset>()
        .insert_resource(game);
    let world = app.world_mut();
    let server = world.resource::<AssetServer>();
    let scene = WorldAssetRoot(server.load("lever.glb#Scene0"));
    let clip = server.load::<AnimationClip>(CLIP);
    world
        .resource_mut::<Assets<AnimationClip>>()
        .insert(clip.id(), AnimationClip::default())
        .unwrap();
    let lever = world
        .spawn((scene, ScriptAnimation::default(), SceneClips::bound()))
        .id();
    let mut play = |name: &str| {
        world
            .get_mut::<ScriptAnimation>(lever)
            .unwrap()
            .play(name, false);
        world.run_system_once(animate).unwrap();
        let mut active = world
            .get::<AnimationPlayer>(lever)
            .unwrap()
            .playing_animations();
        let node = *active.next().unwrap().0;
        assert!(active.next().is_none());
        node
    };
    let down = play(DOWN);
    assert_eq!(play("missing"), down);
    let up = play(UP);
    assert_ne!(up, down);
    assert_ne!(play(DOWN), up);
}
