use super::{LevelReady, MatchConfig};
use crate::{
    GameState,
    assets::{GameDefinition, SOURCE_UNIT_METERS, WorldAssets, WorldGraphics},
    environment::{EnvironmentDefinition, brushes::InitialBrushState, weather::Weather},
    presentation::camo::PackMaterials,
    rendering::{
        WorldRenderingPlugin,
        animated_models::{AnimatedModelInstance, AnimatedModelPlugin, NativePlacement},
        models::NativeModelsRoot,
        native_vision,
        world::NativeWorldRoot,
    },
    session::{SessionClock, SessionId},
};
use bevy::prelude::*;
use serde::Deserialize;
use std::{fs, path::Path};

#[derive(Deserialize)]
struct Placement {
    model: String,
    position: Vec3,
    rotation: Quat,
    scale: f32,
    modes: Vec<String>,
}

#[derive(Resource)]
struct Scene {
    task: bevy::tasks::Task<WorldGraphics>,
    environment: EnvironmentDefinition,
    props: Vec<Placement>,
}

fn load(
    app: &mut App,
    root: &Path,
    file: &str,
    zone: &str,
    environment: EnvironmentDefinition,
    props: Vec<Placement>,
) {
    let root = root.to_owned();
    let file = file.to_owned();
    let zone = zone.to_owned();
    let task = bevy::tasks::IoTaskPool::get()
        .spawn(async move { WorldGraphics::load(&root, &file, &zone) });
    app.insert_resource(Scene {
        task,
        environment,
        props,
    })
    .init_resource::<SessionClock>()
    .init_resource::<SessionId>()
    .init_resource::<PackMaterials>()
    .add_plugins(WorldRenderingPlugin)
    .add_systems(
        Update,
        (
            spawn.run_if(resource_exists::<Scene>),
            reveal.run_if(not(resource_exists::<LevelReady>)),
        )
            .chain(),
    );
}

pub(super) fn survival(app: &mut App, root: &Path, game: &GameDefinition) -> Result<(), String> {
    if game.map == crate::maps::MapId::Origins {
        app.init_resource::<Weather>();
    }
    load(
        app,
        root,
        &game.world_metadata,
        game.map.zone(),
        game.environment.clone(),
        vec![],
    );
    Ok(())
}

pub(super) fn install(app: &mut App, config: &MatchConfig) -> Result<(), String> {
    let root = config.level_root();
    let zone = &config.map;
    let read =
        |file: &str| fs::read(root.join(file)).map_err(|err| format!("Read {zone}/{file}: {err}"));
    let mut environment: EnvironmentDefinition = serde_json::from_slice(&read("environment.json")?)
        .map_err(|err| format!("Invalid brush export for {zone}: {err}"))?;
    for brush in &mut environment.brush_entities {
        if let Some(modes) = brush.source.get("script_gameobjectname")
            && !modes.split_whitespace().any(|id| id == config.mode.id())
        {
            brush.initial_state = Some(InitialBrushState {
                visible: false,
                solid: false,
                removed: true,
            });
        }
    }
    let mut props: Vec<Placement> = serde_json::from_slice(&read("props.json")?)
        .map_err(|err| format!("Invalid props for {zone}: {err}"))?;
    props.retain(|prop| {
        prop.modes.is_empty() || prop.modes.iter().any(|mode| mode == config.mode.id())
    });
    let source = fs::read_to_string(root.join("vision").join(format!("{zone}.vision")))
        .map_err(|err| format!("Read {zone} vision: {err}"))?;
    let vision = native_vision::multiplayer(
        app.world().resource::<AssetServer>(),
        &source,
        format!("images/{zone}_lut_win.ktx2"),
    )?;
    app.add_plugins((bevy_light::LightPlugin, bevy_pbr::PbrPlugin::default()))
        .insert_resource(vision).insert_state(GameState::Playing);
    load(app, &root, "world.json", zone, environment, props);
    app.add_plugins(AnimatedModelPlugin);
    Ok(())
}

fn spawn(mut commands: Commands, mut scene: ResMut<Scene>, mut assets: WorldAssets) {
    let Some(graphics) = bevy::tasks::futures::check_ready(&mut scene.task) else {
        return;
    };
    assets.spawn(&mut commands, graphics, &scene.environment);
    for prop in scene.props.drain(..) {
        commands.spawn((
            Name::new(prop.model.clone()),
            NativePlacement,
            Transform::from_translation(prop.position)
                .with_rotation(prop.rotation)
                .with_scale(Vec3::splat(prop.scale * SOURCE_UNIT_METERS)),
            Visibility::Inherited,
            AnimatedModelInstance {
                model: assets
                    .server
                    .load(format!("model_export/{}.native_model", prop.model)),
                lod: Some(0),
            },
        ));
    }
    commands.remove_resource::<Scene>();
}

fn reveal(
    mut commands: Commands,
    server: Res<AssetServer>,
    worlds: Query<(Entity, &NativeWorldRoot)>,
    models: Query<(Entity, &NativeModelsRoot)>,
    props: Query<&AnimatedModelInstance, With<NativePlacement>>,
) {
    if worlds.is_empty()
        || models.is_empty()
        || worlds.iter().any(|(_, root)| !root.images_ready(&server))
        || models.iter().any(|(_, root)| !root.images_ready(&server))
        || props
            .iter()
            .any(|prop| !server.is_loaded_with_dependencies(prop.model.id()))
    {
        return;
    }
    for (entity, _) in &worlds {
        commands.entity(entity).insert(Visibility::Inherited);
    }
    for (entity, _) in &models {
        commands.entity(entity).insert(Visibility::Inherited);
    }
    commands.insert_resource(LevelReady);
}
