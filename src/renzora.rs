//! Runtime half of the Origins distribution. The editor and other projects
//! share this binary, so only an Origins game session installs the game.
use bevy::prelude::*;
use renzora_project_api::{CurrentProject, EditorSession, ProjectConfig};
use renzora_scene_api::{HideInHierarchy, Persistent};

mod map;
pub use map::{MapGroup, PlayerStart, SourceMesh, retain_authored};
mod physics;
pub(crate) use physics::HeightfieldChild;
pub mod preview;
pub mod spawn;
mod viewport;

fn uses_avian(config: &ProjectConfig) -> bool {
    config.physics.backend_3d.as_deref() == Some("avian3d")
}

fn is_project_at(config: &ProjectConfig, path: &std::path::Path) -> bool {
    uses_avian(config) && (config.name == "Origins" || has_export(path))
}

/// Alpha8 chooses rendering features before it creates CurrentProject.
pub fn is_origins(config: &ProjectConfig) -> bool {
    let args = std::env::args().collect::<Vec<_>>();
    is_project_at(
        config,
        preview::project_root(&args).unwrap_or(std::path::Path::new(".")),
    )
}

/// The open project may differ from the one on the command line. Use its
/// own export, even if the author changed the project's display name.
pub fn is_origins_project(project: &CurrentProject) -> bool {
    is_project_at(&project.config, &project.path)
}

pub fn has_export(root: &std::path::Path) -> bool {
    [
        "game.json",
        "world.json",
        "native_models.json",
        "collision-bevy.glb",
    ]
    .iter()
    .all(|name| root.join(name).is_file())
}

#[derive(Default)]
pub struct OriginsPlugin;

// Renzora's BSN reader skips components with CloneBehavior::Ignore, even
// on file load. A custom no-op leaves identity on the original when a
// user duplicates a folder, while still restoring it from BSN and Undo.
pub(crate) fn no_component_copy(
    _: &bevy::ecs::entity::SourceComponent,
    _: &mut bevy::ecs::entity::ComponentCloneCtx,
) {
}

/// The level's presence and visibility in the editor scene.
#[derive(Component, Clone, Debug, Reflect, serde::Serialize, serde::Deserialize)]
#[reflect(Component, Serialize, Deserialize)]
#[type_path = "origins"]
#[component(clone_behavior = Custom(no_component_copy))]
pub struct LevelPreview;

// Alpha8's Last schedule removes unnamed scene entities after two frames.
// A glTF can spawn well after the session starts. Keep its authored names
// (including bones used by animation), label gameplay roots, and keep
// transient mesh parts and helper transforms out of the scene hierarchy.
fn track_game_entities(
    mut commands: Commands,
    spawned: Query<
        (
            Entity,
            Option<&WorldAssetRoot>,
            Has<ChildOf>,
            Has<crate::player::Player>,
            Has<crate::enemies::Zombie>,
            Has<crate::gameplay::SessionEntity>,
        ),
        (
            With<Transform>,
            Without<Name>,
            Without<HideInHierarchy>,
            Without<Persistent>,
            Without<Node>,
            Without<Gamepad>,
        ),
    >,
) {
    for (entity, scene, child, player, zombie, session) in &spawned {
        let name = if player {
            Name::new("Player")
        } else if zombie {
            Name::new(format!("Zombie {entity}"))
        } else if let Some(path) = scene.and_then(|s| s.0.path()) {
            Name::new(path.to_string())
        } else if session && !child {
            Name::new(format!("Origins session object {entity}"))
        } else {
            commands.entity(entity).try_insert(HideInHierarchy);
            continue;
        };
        commands.entity(entity).try_insert_if_new(name);
    }
}

// Renzora resolves --scene into the project's main scene before building
// runtime plugins. Only a scene containing the level marker is a Zombies
// session. This also lets ordinary scene prototypes use Play Current Scene.
fn has_level(source: &str) -> bool {
    use renzora_bsn::bsn::{BsnSerializer, SceneSerializer};
    let mut registry = bevy::reflect::TypeRegistry::empty();
    registry.register::<LevelPreview>();
    BsnSerializer
        .deserialize_lossy(source, &registry)
        .is_ok_and(|(scene, _)| {
            scene.entities.iter().any(|entity| {
                entity
                    .components
                    .iter()
                    .any(|c| c.represents::<LevelPreview>())
            })
        })
}

fn is_game_scene(project: &CurrentProject) -> bool {
    is_origins_project(project)
        && std::fs::read_to_string(project.main_scene_path()).is_ok_and(|source| has_level(&source))
}

impl Plugin for OriginsPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<LevelPreview>();
        map::register(app);
        crate::navigation::authoring::register(app);
        if app.world().resource::<EditorSession>().is_editor() {
            app.add_plugins(physics::OriginsPhysicsPlugin::Scene);
            if app.is_plugin_added::<origins_dlss::DlssInitPlugin>() {
                preview::install(app);
                viewport::install(app);
            }
            return;
        }
        if app
            .world()
            .contains_resource::<renzora_project_api::DedicatedServer>()
            || app.get_sub_app(bevy::render::RenderApp).is_none()
        {
            return;
        }
        let Some(project) = app.world().get_resource::<CurrentProject>() else {
            return;
        };
        if !uses_avian(&project.config) {
            return;
        }
        if !is_game_scene(project) {
            info!(
                "No Origins level in {}, using the standard Renzora scene",
                project.main_scene_path().display()
            );
            app.add_plugins(physics::OriginsPhysicsPlugin::Scene);
            return;
        }
        let asset_root = project.path.clone();
        let inputs = crate::maps::MapId::try_at(&asset_root).and_then(|id| {
            crate::cinematics::Cinematics::load(&asset_root).map(|movies| (id, movies))
        });
        let (map, cinematics) = match inputs {
            Ok(data) => data,
            Err(reason) => {
                error!("Cannot load Origins project: {reason}");
                app.add_plugins(physics::OriginsPhysicsPlugin::Scene);
                return;
            }
        };
        app.add_plugins(physics::OriginsPhysicsPlugin::Gameplay);
        info!("Origins runtime loading {}", asset_root.display());
        app.insert_resource(map)
            .insert_resource(cinematics)
            .insert_resource(crate::assets::LaunchOptions { asset_root })
            .add_plugins(origins_dlss::DlssPlugin);
        preview::install(app);
        crate::install_game(app);
        map::install_game(app);
        crate::navigation::authoring::install_game(app);
        // Alpha8 sets --scene for Play Current Scene, but not Play Game.
        if std::env::args_os().any(|arg| arg == "--scene") {
            crate::cinematics::skip_scene_intro(app);
        }
        app.add_systems(PostUpdate, track_game_entities);
        // The Renzora diagnostics log distinguishes a loaded scene from a
        // playable session (assets, player rig and first frame all ready).
        app.add_systems(OnEnter(crate::GameState::Playing), || {
            info!("Origins entered gameplay");
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use renzora_bsn::bsn::{BsnSerializer, SceneSerializer};
    use renzora_scene_api::{DefaultCamera, SceneCamera};
    use std::path::Path;

    fn project() -> CurrentProject {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("project/project.toml");
        renzora_project_api::open_project(&manifest).expect("open Origins in alpha8")
    }

    #[test]
    fn project_scene_spawns_the_camera_expected_by_the_renderer() {
        let project = project();
        assert!(is_origins_project(&project));
        assert!(is_game_scene(&project));
        assert_eq!(
            project.config.physics.backend_3d.as_deref(),
            Some("avian3d")
        );
        let source = std::fs::read_to_string(project.main_scene_path()).unwrap();
        assert!(has_level(&source));
        assert!(!has_level("// origins::LevelPreview: (),\nentity 1 {}"));
        let mut app = App::new();
        app.register_type::<Transform>()
            .register_type::<Name>()
            .register_type::<Visibility>()
            .register_type::<LevelPreview>()
            .register_type::<SceneCamera>()
            .register_type::<renzora_scene_api::SceneCameraOrbit>()
            .register_type::<DefaultCamera>();
        map::register(&mut app);
        crate::navigation::authoring::register(&mut app);
        let world = app.world_mut();
        let registry = world.resource::<AppTypeRegistry>().clone();
        // A saved project also contains inspector and renderer components
        // outside this minimal registry. The shipped template must load strictly.
        let saved = source.contains("renzora::core::components::SceneEntityId:");
        let scene = if saved {
            let (scene, skipped) = BsnSerializer
                .deserialize_lossy(&source, &registry.read())
                .unwrap();
            assert!(
                !skipped.iter().any(|s| s.contains("origins::")),
                "{skipped:?}"
            );
            scene
        } else {
            BsnSerializer
                .deserialize(&source, &registry.read())
                .unwrap()
        };
        scene
            .write_to_world(world, &mut Default::default())
            .unwrap();
        let mut cameras =
            world.query_filtered::<&Transform, (With<SceneCamera>, With<DefaultCamera>)>();
        assert!(cameras.single(world).is_ok());
        if saved {
            assert!(world.query::<&LevelPreview>().single(world).is_ok());
            return;
        }
        let orbit = world
            .query_filtered::<&renzora_scene_api::SceneCameraOrbit, With<DefaultCamera>>()
            .single(world)
            .unwrap();
        let eye = orbit.focus + Quat::from_rotation_y(orbit.yaw) * Vec3::Z * orbit.distance;
        let floor = -9.3472185;
        let tuning = crate::assets::Tuning::default();
        let eye_y = floor + tuning.physics.skin_width + tuning.eye_height;
        assert!(eye.abs_diff_eq(Vec3::new(69.9008, eye_y, -139.8016), 0.001));
        let (pose, visibility) = world
            .query_filtered::<(&Transform, &Visibility), With<LevelPreview>>()
            .single(world)
            .unwrap();
        assert_eq!(*pose, Transform::IDENTITY);
        assert_eq!(*visibility, Visibility::Inherited);
        assert_eq!(
            world
                .query::<&renzora_scene_api::MeshInstanceData>()
                .iter(world)
                .count(),
            0
        );
        assert_eq!(world.query::<&DirectionalLight>().iter(world).count(), 0);
    }

    #[test]
    fn late_scene_nodes_survive_the_alpha8_naming_rules() {
        let mut app = App::new();
        app.add_systems(PostUpdate, track_game_entities);
        app.update();
        let world = app.world_mut();
        let root = world
            .spawn((crate::gameplay::SessionEntity, Transform::default()))
            .id();
        let bone = world
            .spawn((ChildOf(root), Transform::default(), Name::new("wrist")))
            .id();
        let part = world.spawn((ChildOf(bone), Transform::default())).id();
        let ui = world.spawn((Node::default(), Transform::default())).id();
        app.update();
        app.update();
        let world = app.world();
        assert!(world.get::<Name>(root).is_some());
        assert_eq!(world.get::<Name>(bone).unwrap().as_str(), "wrist");
        assert!(world.get::<HideInHierarchy>(part).is_some());
        assert!(world.get::<HideInHierarchy>(ui).is_none());
        assert!(world.get::<Name>(ui).is_none());
    }

    #[test]
    fn renamed_export_distinguishes_an_ordinary_scene_from_a_zombies_map() {
        let mut project = project();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_owned();
        project.path = root.clone();
        project.config.name = "My map collection".into();
        project.config.main_scene = "current.bsn".into();
        for file in [
            "game.json",
            "native_models.json",
            "world.json",
            "collision-bevy.glb",
        ] {
            std::fs::write(root.join(file), []).unwrap();
        }
        assert!(is_origins_project(&project));
        let scene = project.main_scene_path();
        std::fs::write(&scene, "entity 1 {\n    origins::LevelPreview: (),\n}\n").unwrap();
        assert!(is_game_scene(&project));
        std::fs::write(&scene, "// origins::LevelPreview: (),\nentity 1 {}\n").unwrap();
        assert!(!is_game_scene(&project));
        project.config.physics.backend_3d = None;
        assert!(!is_origins_project(&project));
    }

    #[test]
    fn unrelated_projects_and_headless_sessions_do_not_boot_the_game() {
        let mut other = project();
        other.config.name = "Another project".into();
        assert!(!is_origins_project(&other));
        let mut app = App::new();
        app.insert_resource(EditorSession(false))
            .insert_resource(project())
            .add_plugins(OriginsPlugin);
        assert!(
            !app.world()
                .contains_resource::<crate::assets::LaunchOptions>()
        );
        assert!(!app.world().contains_resource::<State<crate::GameState>>());
    }
}
