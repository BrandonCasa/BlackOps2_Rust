//! Editor-only registrations for the Origins distribution.
use bevy::prelude::*;
use renzora_editor_api::{AppEditorExt, ComponentIconEntry, SceneStarter, SceneStarterRegistry};
use renzora_origins::{LevelPreview, MapGroup, PlayerStart, SourceMesh, is_origins};
use renzora_project_api::{CameraViewRequest, CurrentProject};
use renzora_scene_api::{DefaultCamera, SceneCamera};
use std::any::TypeId;

#[derive(Default)]
pub struct OriginsEditorPlugin;

impl Plugin for OriginsEditorPlugin {
    fn build(&self, app: &mut App) {
        for (type_id, name, icon, color) in [
            (
                TypeId::of::<LevelPreview>(),
                "Zombies Map",
                "map-trifold",
                [138, 201, 255],
            ),
            (
                TypeId::of::<MapGroup>(),
                "Map Group",
                "folder",
                [234, 190, 114],
            ),
            (
                TypeId::of::<SourceMesh>(),
                "Map Mesh",
                "cube",
                [114, 200, 218],
            ),
            (
                TypeId::of::<PlayerStart>(),
                "Player Start",
                "flag",
                [118, 217, 137],
            ),
        ] {
            app.register_component_icon(ComponentIconEntry {
                type_id,
                name,
                icon,
                color,
                priority: 30,
                dynamic_icon_fn: None,
            });
        }
        // The project can load after the editor plugin bundle.
        app.init_resource::<SceneStarterRegistry>()
            .add_systems(Update, register_starter);
    }
}

fn register_starter(
    project: Option<Res<CurrentProject>>,
    mut registry: ResMut<SceneStarterRegistry>,
) {
    let Some(project) = project else { return };
    if project.is_added() && is_origins(&project.config) {
        registry.register(SceneStarter {
            id: "origins_zombies",
            title: "Origins Zombies",
            description: "Start a map variant with the exported level and player start",
            icon: "map-trifold",
            produces: &[],
            spawn_fn: start_map,
        });
    }
}

fn start_map(world: &mut World) {
    world.spawn((
        Name::new("origins_level"),
        LevelPreview,
        Transform::IDENTITY,
        Visibility::Inherited,
    ));
    let eye = Vec3::new(69.9008, -7.72087, -140.8016);
    world.spawn((
        Name::new("origins_camera"),
        SceneCamera,
        DefaultCamera,
        Camera3d::default(),
        Camera {
            is_active: false,
            ..default()
        },
        Transform::from_translation(eye).looking_to(Vec3::Z, Vec3::Y),
    ));
    world.insert_resource(CameraViewRequest::LookAt {
        eye: eye + Vec3::Z,
        target: eye + 4.0 * Vec3::Z,
    });
}
