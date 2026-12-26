//! Runtime half of the Origins distribution. The editor and other projects
//! share this binary, so only an Origins game session installs the game.
use bevy::{app::PluginGroupBuilder, prelude::*, render::settings::WgpuSettings};
use renzora_project_api::{CurrentProject, EditorSession, ProjectConfig};
use renzora_scene_api::{EditorLocked, MeshInstanceData};

mod physics;

pub fn is_origins(config: &ProjectConfig) -> bool {
    config.name == "Origins" && config.main_scene == "scenes/origins.bsn"
}

/// Both Vulkan extension negotiation and the glTF attribute registry close
/// during DefaultPlugins, before the engine installs Runtime plugins.
pub fn configure_renderer(
    app: &mut App,
    settings: &mut WgpuSettings,
    plugins: PluginGroupBuilder,
) -> PluginGroupBuilder {
    settings.features |= bevy::render::settings::WgpuFeatures::DEPTH32FLOAT_STENCIL8;
    crate::configure_dlss(app);
    app.add_plugins(origins_dlss::DlssInitPlugin);
    plugins.set(
        bevy::gltf::GltfPlugin::default()
            .add_custom_vertex_attribute("SURFACE", crate::assets::ATTRIBUTE_SURFACE),
    )
}

#[derive(Default)]
pub struct OriginsPlugin;

/// Editable scene references that have a separate in-game renderer.
#[derive(Component, Clone, Debug, Reflect, serde::Serialize, serde::Deserialize)]
#[reflect(Component, Serialize, Deserialize)]
#[type_path = "origins"]
struct LevelPreview;

/// The editor can display the exported mesh without starting a game. The
/// runtime draws that geometry with our material passes and visibility data.
/// Remove the tagged previews before alpha8 rehydrates models in Update.
fn configure_level_preview(
    mut commands: Commands,
    session: Res<EditorSession>,
    project: Option<Res<CurrentProject>>,
    added: Query<Entity, Added<LevelPreview>>,
) {
    if !project.is_some_and(|p| is_origins(&p.config)) {
        return;
    }
    for entity in &added {
        if session.is_editor() {
            // Collision and gameplay positions use the exported origin.
            commands.entity(entity).insert(EditorLocked);
        } else {
            commands
                .entity(entity)
                .remove::<(MeshInstanceData, DirectionalLight)>();
        }
    }
}

impl Plugin for OriginsPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<LevelPreview>();
        if app.world().resource::<EditorSession>().is_editor() {
            app.add_plugins(physics::OriginsPhysicsPlugin)
                .add_systems(Update, configure_level_preview);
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
        if !is_origins(&project.config) {
            return;
        }
        assert_eq!(
            project.config.physics.backend_3d.as_deref(),
            Some("avian3d"),
            "Origins requires the avian3d backend for its ragdoll solver. Select it in Project Settings > Physics."
        );
        let asset_root = project.path.clone();
        info!("Origins runtime loading {}", asset_root.display());
        app.add_plugins(physics::OriginsPhysicsPlugin)
            .add_systems(PostStartup, configure_level_preview)
            .insert_resource(crate::cinematics::Cinematics::load(&asset_root))
            .insert_resource(crate::assets::LaunchOptions { asset_root })
            .add_plugins(origins_dlss::DlssPlugin);
        crate::install_game(app);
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
        assert!(is_origins(&project.config));
        assert_eq!(
            project.config.physics.backend_3d.as_deref(),
            Some("avian3d")
        );
        let source = std::fs::read_to_string(project.main_scene_path()).unwrap();
        let mut app = App::new();
        app.register_type::<Transform>()
            .register_type::<Name>()
            .register_type::<Visibility>()
            .register_type::<LevelPreview>()
            .register_type::<DirectionalLight>()
            .register_type::<MeshInstanceData>()
            .register_type::<SceneCamera>()
            .register_type::<DefaultCamera>();
        let world = app.world_mut();
        let registry = world.resource::<AppTypeRegistry>().clone();
        // Strict mode fails even on components the interactive loader would skip.
        let scene = BsnSerializer
            .deserialize(&source, &registry.read())
            .unwrap();
        scene
            .write_to_world(world, &mut Default::default())
            .unwrap();
        let mut cameras =
            world.query_filtered::<&Transform, (With<SceneCamera>, With<DefaultCamera>)>();
        assert!(cameras.single(world).is_ok());
        let preview = world
            .query_filtered::<&MeshInstanceData, With<InheritedVisibility>>()
            .single(world)
            .unwrap();
        assert_eq!(preview.model_path.as_deref(), Some("world.glb"));
        assert!(
            world
                .query_filtered::<&DirectionalLight, With<LevelPreview>>()
                .single(world)
                .is_ok()
        );
        world.spawn(MeshInstanceData {
            model_path: Some("prop.glb".into()),
        });
        app.insert_resource(project)
            .insert_resource(EditorSession(false))
            .add_systems(PostStartup, configure_level_preview);
        app.update();
        let world = app.world_mut();
        let prop = world.query::<&MeshInstanceData>().single(world).unwrap();
        assert_eq!(prop.model_path.as_deref(), Some("prop.glb"));
        assert_eq!(world.query::<&DirectionalLight>().iter(world).count(), 0);
    }

    #[test]
    fn unrelated_projects_and_headless_sessions_do_not_boot_the_game() {
        let mut other = project();
        other.config.name = "Another project".into();
        assert!(!is_origins(&other.config));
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
