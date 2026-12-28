use super::{LevelReady, MatchConfig};
use crate::{
    GameState,
    assets::{GameDefinition, SOURCE_UNIT_METERS, WorldAssets, WorldGraphics},
    environment::{EnvironmentDefinition, brushes::InitialBrushState, weather::Weather},
    input::settings,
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
use bevy::{
    mesh::MeshVertexBufferLayoutRef,
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    },
};
use bevy_pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
    MaterialPlugin, MeshMaterial3d, StandardMaterial,
};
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

fn install_controls(app: &mut App, path: Option<std::path::PathBuf>) {
    let (controls, store) = settings::SettingsStore::load(path);
    if let Some(error) = &store.error {
        warn!("{error}");
    }
    app.insert_resource(controls).insert_resource(store);
}

#[test]
fn graphical_defaults_preserve_the_saved_mouse_controls() {
    use crate::input::ControlSettings;

    let path = std::env::temp_dir().join(format!("origins-match-{}.json", std::process::id()));
    let saved = ControlSettings {
        sensitivity: 1.37,
        invert_mouse_y: true,
        ..default()
    };
    settings::write(&path, &saved).unwrap();
    let mut app = App::new();
    install_controls(&mut app, Some(path.clone()));
    std::fs::remove_file(path).unwrap();
    app.init_resource::<ControlSettings>();
    assert!(app.world().resource::<settings::SettingsStore>().loaded);
    assert_eq!(app.world().resource::<ControlSettings>(), &saved);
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
    install_controls(app, settings::local_path());
    app.insert_resource(Scene {
        task,
        environment,
        props,
    })
    .init_resource::<crate::cinematics::LoadingPlayback>()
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
    bevy::asset::embedded_asset!(app, "gear.wesl");
    bevy::asset::embedded_asset!(app, "effect.wesl");
    app.add_plugins((
        bevy_light::LightPlugin,
        bevy_pbr::PbrPlugin {
            use_gpu_instance_buffer_builder: false,
            prepass_enabled: false,
            ..default()
        },
        MaterialPlugin::<Gear>::default(),
        MaterialPlugin::<Effect>::default(),
    ))
    .add_systems(PostUpdate, bind_equipment)
    .add_systems(
        PostUpdate,
        crate::rendering::world::bind_resolved_scene
            .after(crate::rendering::frame::maintain_float_z),
    )
    .insert_resource(vision)
    .insert_state(GameState::Playing);
    app.sub_app_mut(bevy::render::RenderApp)
        .init_resource::<crate::rendering::native_weapon_view::NativeWeaponOwners>();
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
    mut playback: ResMut<crate::cinematics::LoadingPlayback>,
    mut warming_since: Local<Option<std::time::Instant>>,
    multiplayer: Option<Res<super::Level>>,
) {
    if let Some(start) = *warming_since {
        if playback
            .first_frame
            .as_ref()
            .is_some_and(|ready| ready.load(std::sync::atomic::Ordering::Acquire))
            || start.elapsed().as_secs() >= 15
        {
            playback.first_frame = None;
            commands.insert_resource(LevelReady);
        }
        return;
    }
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
    if multiplayer.is_some() {
        // The native display pass signals after the map's opaque pipelines are ready.
        playback.first_frame = Some(default());
        *warming_since = Some(std::time::Instant::now());
    } else {
        commands.insert_resource(LevelReady);
    }
}

#[derive(Component)]
pub(crate) struct BaseGear(pub Handle<StandardMaterial>);

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub(crate) struct NativePass {}

pub(crate) type Gear = ExtendedMaterial<StandardMaterial, NativePass>;

impl MaterialExtension for NativePass {
    fn alpha_mode() -> Option<AlphaMode> {
        Some(AlphaMode::Blend)
    }

    fn fragment_shader() -> bevy::shader::ShaderRef {
        concat!(
            "embedded://",
            env!("CARGO_PKG_NAME"),
            "/multiplayer/gear.wesl"
        )
        .into()
    }

    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        specialize_equipment(descriptor);
        Ok(())
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub(crate) struct EffectPass {}

pub(crate) type Effect = ExtendedMaterial<StandardMaterial, EffectPass>;

impl MaterialExtension for EffectPass {
    fn fragment_shader() -> bevy::shader::ShaderRef {
        concat!(
            "embedded://",
            env!("CARGO_PKG_NAME"),
            "/multiplayer/effect.wesl"
        )
        .into()
    }

    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        native_targets(descriptor, false);
        Ok(())
    }
}

// Queue equipment in the forward pass after native world shading. The meshes
// still write depth and occlude one another, unlike smoke and tracers.
pub(crate) fn specialize_equipment(descriptor: &mut RenderPipelineDescriptor) {
    native_targets(descriptor, true);
}

fn native_targets(descriptor: &mut RenderPipelineDescriptor, solid: bool) {
    let Some(fragment) = &mut descriptor.fragment else {
        return;
    };
    let Some(Some(color)) = fragment.targets.first_mut() else {
        return;
    };
    color.format = crate::rendering::frame::NATIVE_COLOR_FORMAT;
    if solid {
        color.blend = None;
    }
    if let Some(depth) = &mut descriptor.depth_stencil {
        depth.format = crate::rendering::frame::NATIVE_DEPTH_FORMAT;
        depth.depth_write_enabled = Some(solid);
    }
}

fn bind_equipment(
    mut commands: Commands,
    base: Res<Assets<StandardMaterial>>,
    mut gear: ResMut<Assets<Gear>>,
    mut cache: Local<std::collections::HashMap<AssetId<StandardMaterial>, Handle<Gear>>>,
    incoming: Query<(Entity, &MeshMaterial3d<StandardMaterial>)>,
    pending: Query<(Entity, &BaseGear), Without<MeshMaterial3d<Gear>>>,
) {
    for (entity, source) in &incoming {
        commands
            .entity(entity)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert(BaseGear(source.0.clone()));
    }
    for (entity, source) in incoming
        .iter()
        .map(|(e, m)| (e, &m.0))
        .chain(pending.iter().map(|(e, m)| (e, &m.0)))
    {
        let Some(material) = base.get(source) else {
            continue;
        };
        let handle = cache.entry(source.id()).or_insert_with(|| {
            gear.add(ExtendedMaterial {
                base: material.clone(),
                extension: NativePass {},
            })
        });
        commands
            .entity(entity)
            .insert(MeshMaterial3d(handle.clone()));
    }
}

#[test]
fn forward_equipment_writes_native_depth_and_particles_keep_their_blend() {
    use bevy::render::render_resource::{
        BlendState, ColorTargetState, ColorWrites, CompareFunction, DepthStencilState,
        FragmentState, TextureFormat,
    };

    for solid in [true, false] {
        let blend = BlendState::PREMULTIPLIED_ALPHA_BLENDING;
        let mut pipeline = RenderPipelineDescriptor {
            fragment: Some(FragmentState {
                targets: vec![Some(ColorTargetState {
                    format: TextureFormat::Rgba16Float,
                    blend: Some(blend),
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: Some(!solid),
                depth_compare: Some(CompareFunction::GreaterEqual),
                stencil: default(),
                bias: default(),
            }),
            ..default()
        };
        native_targets(&mut pipeline, solid);
        let fragment = pipeline.fragment.unwrap();
        let color = fragment.targets[0].as_ref().unwrap();
        let depth = pipeline.depth_stencil.unwrap();
        assert_eq!(color.format, crate::rendering::frame::NATIVE_COLOR_FORMAT);
        assert_eq!(color.blend, (!solid).then_some(blend));
        assert_eq!(depth.format, crate::rendering::frame::NATIVE_DEPTH_FORMAT);
        assert_eq!(depth.depth_write_enabled, Some(solid));
        assert_eq!(depth.depth_compare, Some(CompareFunction::GreaterEqual));
    }
}
