//! Editor-only registrations for the Origins distribution.
mod navigation;
mod placements;
mod player_start;
mod preview;

use bevy::prelude::*;
use renzora_editor_api::{
    AppEditorExt, ComponentIconEntry, EditorSelection, HierarchyFooterButton, SceneStarter,
    SceneStarterRegistry,
};
use renzora_origins::{
    LevelPreview, MapGroup, PlayerStart, SourceMesh, assets::GameDefinition, is_origins,
};
use renzora_project_api::{CameraViewRequest, CurrentProject};
use renzora_scene_api::{DefaultCamera, SceneCamera};
use std::any::TypeId;

#[derive(Default)]
pub struct OriginsEditorPlugin;

impl Plugin for OriginsEditorPlugin {
    fn build(&self, app: &mut App) {
        navigation::install(app);
        placements::install(app);
        player_start::install(app);
        preview::install(app);
        app.world_mut()
            .get_resource_or_insert_with(renzora_engine::scene_io::SceneSaveFilters::default)
            .0
            .push(renzora_origins::retain_authored);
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
        app.register_hierarchy_footer_button(
            HierarchyFooterButton::new("origins.player_start", "flag", "Find player start")
                .order(50)
                .visible_if(|world| world.contains_resource::<GameDefinition>())
                .on_activate(find_start),
        );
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

/// Give the author a clear view of the feet and the forward direction.
/// Selection and navigation are editor state and never move the player.
fn find_start(world: &mut World) {
    let Ok((entity, start)) = world
        .query_filtered::<(Entity, &GlobalTransform), With<PlayerStart>>()
        .single(world)
    else {
        return;
    };
    let target = start.translation();
    let yaw = start.rotation().to_euler(EulerRot::YXZ).0;
    let offset = Quat::from_rotation_y(yaw) * Vec3::new(0., 1.5, 2.);
    world.resource::<EditorSelection>().set(Some(entity));
    world.insert_resource(CameraViewRequest::LookAt {
        eye: target + offset,
        target,
    });
}

fn start_map(world: &mut World) {
    let level = world
        .spawn((
            Name::new("origins_level"),
            LevelPreview,
            Transform::IDENTITY,
            Visibility::Inherited,
        ))
        .id();
    let eye = Vec3::new(69.9008, -7.72087, -140.8016);
    let camera = world
        .spawn((
            Name::new("origins_camera"),
            SceneCamera,
            DefaultCamera,
            Camera3d::default(),
            Camera {
                is_active: false,
                ..default()
            },
            Transform::from_translation(eye).looking_to(Vec3::Z, Vec3::Y),
        ))
        .id();
    renzora_undo::record_spawned(world, &[level, camera], "Create Origins map");
    world.insert_resource(CameraViewRequest::LookAt {
        eye: eye + Vec3::Z,
        target: eye + 4.0 * Vec3::Z,
    });
}

#[cfg(test)]
mod tests {
    mod history;

    use super::*;

    #[test]
    fn starter_builds_a_map_and_flag_navigates_without_moving_the_player() {
        let mut app = App::new();
        app.init_resource::<EditorSelection>()
            .add_plugins(OriginsEditorPlugin);
        app.update();
        let starter = |app: &App| {
            app.world()
                .resource::<SceneStarterRegistry>()
                .get("origins_zombies")
                .map(|s| s.spawn_fn)
        };
        assert!(starter(&app).is_none());
        let manifest =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../project/project.toml");
        app.insert_resource(renzora_project_api::open_project(&manifest).unwrap());
        app.update();
        let spawn = starter(&app).unwrap();
        let world = app.world_mut();
        spawn(world);
        assert!(world.query::<&LevelPreview>().single(world).is_ok());
        let camera = world
            .query_filtered::<&Camera, (With<DefaultCamera>, With<SceneCamera>)>()
            .single(world)
            .unwrap();
        assert!(!camera.is_active);
        let position = Vec3::new(10., 2., 6.);
        let player = world
            .spawn((PlayerStart, GlobalTransform::from_translation(position)))
            .id();
        find_start(world);
        assert_eq!(world.resource::<EditorSelection>().get(), Some(player));
        assert!(
            matches!(world.resource::<CameraViewRequest>(), CameraViewRequest::LookAt {target, ..} if *target == position)
        );
        assert_eq!(
            world.get::<GlobalTransform>(player).unwrap().translation(),
            position
        );
    }
}
