use super::{LevelReady, MatchConfig};
use crate::{
    GameState,
    assets::{GameDefinition, SOURCE_UNIT_METERS, WorldAssets, WorldGraphics},
    environment::{EnvironmentDefinition, brushes::InitialBrushState, weather::Weather},
    input::settings,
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
    gltf::GltfMaterialName,
    mesh::MeshVertexBufferLayoutRef,
    prelude::*,
    render::render_resource::{
        AsBindGroup, BlendState, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    },
    shader::{ShaderDefVal, ShaderRef},
};
use bevy_pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
    MaterialPlugin, MeshMaterial3d, StandardMaterial,
};
use serde::Deserialize;
use std::path::Path;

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
    task: bevy::tasks::Task<Result<WorldGraphics, String>>,
    environment: EnvironmentDefinition,
    props: Vec<Placement>,
}

#[test]
fn graphical_defaults_preserve_the_saved_mouse_controls() {
    use crate::input::ControlSettings;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let saved = ControlSettings {
        sensitivity: 1.37,
        invert_mouse_y: true,
        ..default()
    };
    settings::write(&path, &saved).unwrap();
    let mut app = App::new();
    settings::install(&mut app, Some(path));
    app.init_resource::<ControlSettings>();
    assert!(app.world().resource::<settings::SettingsStore>().loaded);
    assert_eq!(app.world().resource::<ControlSettings>(), &saved);
}

fn prepare(app: &mut App) {
    settings::install(app, settings::local_path());
    app.init_resource::<crate::cinematics::LoadingPlayback>()
        .init_resource::<SessionClock>()
        .init_resource::<SessionId>()
        .add_plugins(WorldRenderingPlugin);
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
    prepare(app);
    app.insert_resource(Scene {
        task,
        environment,
        props,
    })
    .add_systems(
        Update,
        (
            spawn.run_if(resource_exists::<Scene>),
            crate::assets::asset_failures.run_if(not(resource_exists::<LevelReady>)),
            reveal.run_if(not(resource_exists::<LevelReady>)),
        )
            .chain(),
    );
}

pub(super) fn survival(app: &mut App, root: &Path, game: &GameDefinition) -> Result<(), String> {
    if game.map == crate::maps::MapId::DeadAir {
        let lighting = crate::assets::platform_lighting(root, game)?;
        prepare(app);
        let server = app.world().resource::<AssetServer>().clone();
        lighting.install(&mut app.world_mut().commands(), &server);
        app.world_mut().flush();
        // No native world or static models are pending. The procedural set
        // finishes in Startup before either peer submits controls.
        app.insert_resource(LevelReady);
        return Ok(());
    }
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
    let mut environment: EnvironmentDefinition =
        crate::origins::try_read(&root.join("environment.json"))?;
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
    let mut props: Vec<Placement> = crate::origins::try_read(&root.join("props.json"))?;
    props.retain(|prop| {
        prop.modes.is_empty() || prop.modes.iter().any(|mode| mode == config.mode.id())
    });
    let vision = native_vision::multiplayer(app.world().resource::<AssetServer>(), &root, zone)?;
    bevy::asset::embedded_asset!(app, "equipment_vertex.wesl");
    super::gear_light::install(app);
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
    commands.remove_resource::<Scene>();
    let graphics = match graphics {
        Ok(graphics) => graphics,
        Err(reason) => return commands.queue(crate::assets::LoadFailure(reason)),
    };
    if let Err(reason) = assets.spawn(&mut commands, graphics, &scene.environment) {
        return commands.queue(crate::assets::LoadFailure(reason));
    }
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
#[bind_group_data(GearSurface)]
pub(crate) struct NativePass {
    pub(super) surface: GearSurface,
    #[uniform(100)]
    reticle: [Vec4; 3],
    #[uniform(100)]
    pub(super) channels: UVec4,
    #[uniform(100)]
    pub(super) detail_and_emission: Vec4,
    #[texture(101)]
    #[sampler(102)]
    reticle_noise: Option<Handle<Image>>,
    #[texture(103)]
    #[sampler(104)]
    pub(super) weapon_normal: Option<Handle<Image>>,
    #[texture(105)]
    #[sampler(106)]
    pub(super) weapon_specular: Option<Handle<Image>>,
    #[texture(107)]
    pub(super) weapon_occlusion: Option<Handle<Image>>,
    #[texture(108)]
    pub(super) weapon_detail: Option<Handle<Image>>,
    #[storage(110, read_only, buffer)]
    lights: bevy::render::render_resource::Buffer,
    #[texture(111, dimension = "cube")]
    #[sampler(112)]
    reflection: Option<Handle<Image>>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum GearSurface {
    Solid,
    Masked,
    Glass,
    WorldGlass,
    Lens,
    ScreenGlow,
    AdditiveGlow,
    Reticle,
    Scanner,
}

impl GearSurface {
    pub(super) fn select(name: &str, alpha: AlphaMode) -> Self {
        // The scanner's exported noise map is opaque. Its native pass adds
        // light over the scene. The rangefinder uses a true alpha mask.
        if name.ends_with("_optic_mms_display") {
            Self::Scanner
        } else if matches!(alpha, AlphaMode::Mask(_)) {
            Self::Masked
        } else if alpha != AlphaMode::Blend {
            Self::Solid
        } else if name.contains("_reticle") && !name.ends_with("_rangefinder_reticle") {
            Self::Reticle
        } else if name.contains("_attach_optic_") && name.ends_with("_lens") {
            Self::Lens
        } else {
            Self::Glass
        }
    }
}

fn reticle_controls(root: &Path, name: &str) -> [Vec4; 3] {
    use crate::rendering::{material::MaterialDefinition, native_model::NativeReticleProgram};

    for directory in [
        "multiplayer/arsenal",
        "",
        "levels/tranzit",
        "levels/dierise",
        "levels/buried",
    ] {
        // Older shared exports use the same red dot for the RMR and reflex.
        let source = match name {
            "mc/mtl_t6_attach_optic_rmr_reticle" if directory != "multiplayer/arsenal" => {
                "mc/mtl_t6_attach_optic_reflex_reticle"
            }
            _ => name,
        };
        let path = root
            .join(directory)
            .join(format!("materials/{source}.json"));
        let Ok((program, constants)) =
            MaterialDefinition::read(&path).and_then(|material| material.reticle_constants())
        else {
            continue;
        };
        let [glow, mut projection, tint, ..] = constants.source;
        if program == NativeReticleProgram::Static {
            projection.y = 0.;
        }
        return [glow, projection, tint];
    }

    // An MP-only installation can lack the shared material definitions.
    // Keep the static scanner on mesh UVs and size each dynamic aperture
    // independently, even without a companion material.
    let (scale, falloff, background) = match name.rsplit_once("_optic_").map(|v| v.1) {
        Some("acog_reticle") => (47., 1.5, 0.),
        Some("holo_reticle") => (12.8, 1.21, 0.),
        Some("combo_reticle_up") => (39.99, 1.21, 1.),
        Some("combo_reticle_down") => (25., 2.65, 1.),
        Some("m32_reticle") => (7., 1.27, 0.),
        Some("mms_reticle") => (0., 0.7, 0.5),
        _ => (30., 2.7, 0.),
    };
    [
        Vec4::new(1., 0., 0., 9.),
        Vec4::new(5., scale, falloff, 0.1),
        Vec4::new(background, 1., 0.4, 0.2),
    ]
}

impl From<&NativePass> for GearSurface {
    fn from(pass: &NativePass) -> Self {
        pass.surface
    }
}

pub(crate) type Gear = ExtendedMaterial<StandardMaterial, NativePass>;

pub(crate) fn equipment_vertex_shader() -> ShaderRef {
    concat!(
        "embedded://",
        env!("CARGO_PKG_NAME"),
        "/multiplayer/equipment_vertex.wesl"
    )
    .into()
}

impl MaterialExtension for NativePass {
    fn alpha_mode() -> Option<AlphaMode> {
        Some(AlphaMode::Blend)
    }

    fn vertex_shader() -> ShaderRef {
        equipment_vertex_shader()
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
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        specialize_gear(descriptor, key.bind_group_data);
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

// Camouflage and solid hardware share the same forward depth pass.
pub(crate) fn specialize_equipment(descriptor: &mut RenderPipelineDescriptor) {
    specialize_gear(descriptor, GearSurface::Solid);
}

fn specialize_gear(descriptor: &mut RenderPipelineDescriptor, surface: GearSurface) {
    // The native renderer projects positions in inches. Express that same
    // depth row in terms of Bevy's clip W (metres) and a constant term.
    let mut rows = [Vec4::ZERO; 4];
    rows[3] = Vec4::X;
    let depth = crate::rendering::native_weapon_view::viewmodel_projection(rows)[2];
    descriptor.vertex.shader_defs.extend([
        ShaderDefVal::UInt("WEAPON_DEPTH_SCALE".into(), depth.x.to_bits()),
        ShaderDefVal::UInt(
            "WEAPON_DEPTH_BIAS".into(),
            (depth.w * SOURCE_UNIT_METERS).to_bits(),
        ),
    ]);
    native_targets(
        descriptor,
        matches!(surface, GearSurface::Solid | GearSurface::Masked),
    );
    let Some(fragment) = &mut descriptor.fragment else {
        return;
    };
    let Some(Some(color)) = fragment.targets.first_mut() else {
        return;
    };
    match surface {
        GearSurface::Solid => {}
        // Scheduling equipment in the forward blend pass suppresses Bevy's
        // mask flag. Restore its cutoff for cutouts and empty emblem plates.
        GearSurface::Masked => fragment.shader_defs.push("MAY_DISCARD".into()),
        GearSurface::Glass | GearSurface::Lens => {
            color.blend = Some(BlendState::ALPHA_BLENDING);
            if surface == GearSurface::Lens {
                fragment.shader_defs.push("OPTIC_LENS".into());
            }
        }
        GearSurface::WorldGlass => {
            color.blend = Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING);
            fragment.shader_defs.push("WORLD_GLASS".into());
        }
        GearSurface::ScreenGlow | GearSurface::AdditiveGlow => {
            use bevy::render::render_resource::{BlendComponent, BlendFactor, BlendOperation};
            let src_factor = if surface == GearSurface::AdditiveGlow {
                fragment.shader_defs.push("ADDITIVE_SIGHT".into());
                BlendFactor::One
            } else {
                BlendFactor::OneMinusDst
            };
            color.blend = Some(BlendState {
                color: BlendComponent {
                    src_factor,
                    dst_factor: BlendFactor::One,
                    operation: BlendOperation::Add,
                },
                alpha: BlendComponent {
                    src_factor: BlendFactor::Zero,
                    dst_factor: BlendFactor::One,
                    operation: BlendOperation::Add,
                },
            });
            if let Some(depth) = &mut descriptor.depth_stencil {
                // Match the native offset1 state on reversed depth.
                depth.bias.constant = 256;
                depth.bias.slope_scale = 1.;
            }
        }
        GearSurface::Reticle | GearSurface::Scanner => {
            color.blend = Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING);
            let mask = if surface == GearSurface::Reticle {
                "OPTIC_RETICLE"
            } else {
                "OPTIC_SCANNER"
            };
            fragment.shader_defs.push(mask.into());
        }
    }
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

pub(super) fn mirrored_mesh(
    transforms: &bevy::transform::helper::TransformHelper,
    entity: Entity,
) -> bool {
    // A left-hand model can already have rewound triangles. Use the actual
    // hierarchy at bind time, before deferred transform propagation.
    transforms
        .compute_global_transform(entity)
        .is_ok_and(|pose| pose.affine().matrix3.determinant() < 0.)
}

pub(super) fn equipment_culling(
    base: &mut StandardMaterial,
    name: &str,
    native_back: bool,
    mirrored: bool,
) {
    use bevy::render::render_resource::Face;

    // Preserve the glTF loader's inversion for single-sided materials. For
    // double-sided exports use the lit pass, including the optic housing
    // caps crossing the ACOG sight line in MP-only installs.
    let cull = match GearSurface::select(name, base.alpha_mode) {
        GearSurface::Solid => native_back || name.contains("_attach_optic_"),
        GearSurface::Lens | GearSurface::Glass => native_back,
        _ => false,
    };
    if cull && base.cull_mode.is_none() {
        base.double_sided = false;
        base.cull_mode = Some(if mirrored { Face::Front } else { Face::Back });
    }
}

type GearCache = std::collections::HashMap<(AssetId<StandardMaterial>, bool), Handle<Gear>>;

fn bind_equipment(
    mut commands: Commands,
    lighting: Res<super::gear_light::Lighting>,
    root: Res<super::AssetRoot>,
    server: Res<AssetServer>,
    names: Query<&GltfMaterialName>,
    base: Res<Assets<StandardMaterial>>,
    mut gear: ResMut<Assets<Gear>>,
    mut maps: ResMut<super::arsenal::MapCache>,
    mut cache: Local<GearCache>,
    transforms: bevy::transform::helper::TransformHelper,
    incoming: Query<(Entity, &MeshMaterial3d<StandardMaterial>)>,
    pending: Query<(Entity, &BaseGear), Without<MeshMaterial3d<Gear>>>,
) {
    if lighting.is_changed() {
        for (_, material) in gear.iter_mut() {
            material
                .extension
                .reflection
                .clone_from(&lighting.reflection);
        }
    }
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
        let mirrored = material.cull_mode.is_none() && mirrored_mesh(&transforms, entity);
        let handle = cache.entry((source.id(), mirrored)).or_insert_with(|| {
            let name = names.get(entity).map_or("", |n| n.0.as_str());
            let mut surface = GearSurface::select(name, material.alpha_mode);
            let mut base = material.clone();
            let (reticle, reticle_noise) = if surface == GearSurface::Reticle {
                use super::arsenal::texture;
                use bevy::image::ImageAddressMode;
                if let Some(path) = base.base_color_texture.as_ref().and_then(Handle::path) {
                    base.base_color_texture = Some(texture(
                        &server,
                        path.path().to_owned(),
                        ImageAddressMode::ClampToEdge,
                    ));
                }
                let noise = "multiplayer/arsenal/images/mtl_t6_attach_optic_reticle_noise.dds";
                let noise = root
                    .0
                    .join(noise)
                    .is_file()
                    .then(|| texture(&server, noise.into(), ImageAddressMode::Repeat));
                (reticle_controls(&root.0, name), noise)
            } else {
                ([Vec4::ZERO; 3], None)
            };
            let weapon = if !matches!(surface, GearSurface::Reticle | GearSurface::Scanner) {
                maps.weapon(&server, &root.0, name, &mut base)
            } else {
                default()
            };
            surface = weapon.pass.unwrap_or(match surface {
                GearSurface::Lens => GearSurface::Glass,
                other => other,
            });
            if matches!(surface, GearSurface::ScreenGlow | GearSurface::AdditiveGlow) {
                // Gear shares Transparent3d. Sort the painted glow after
                // its solid receiver, which would otherwise overdraw it
                // because the glow deliberately leaves depth untouched.
                base.depth_bias = 2.;
            }
            equipment_culling(&mut base, name, weapon.cull_back, mirrored);
            gear.add(ExtendedMaterial {
                base,
                extension: NativePass {
                    surface,
                    reticle,
                    reticle_noise,
                    channels: weapon.channels(),
                    detail_and_emission: weapon.detail_and_emission(),
                    weapon_normal: weapon.normal,
                    weapon_specular: weapon.specular,
                    weapon_occlusion: weapon.occlusion,
                    weapon_detail: weapon.detail,
                    lights: lighting.buffer.clone(),
                    reflection: lighting.reflection.clone(),
                },
            })
        });
        commands
            .entity(entity)
            .insert(MeshMaterial3d(handle.clone()));
    }
}

#[test]
fn solid_wall_occludes_world_equipment_but_not_the_first_person_rig() {
    let mut pipeline = RenderPipelineDescriptor::default();
    specialize_equipment(&mut pipeline);
    let coefficient = |name: &str| {
        pipeline
            .vertex
            .shader_defs
            .iter()
            .find_map(|def| match def {
                ShaderDefVal::UInt(key, bits) if key == name => Some(f32::from_bits(*bits)),
                _ => None,
            })
            .unwrap()
    };
    let scale = coefficient("WEAPON_DEPTH_SCALE");
    let bias = coefficient("WEAPON_DEPTH_BIAS");
    let weapon = |metres: f32| (scale * metres + bias) / metres;
    let world = |metres: f32| 4. * SOURCE_UNIT_METERS / metres;

    // Reverse Z: greater values pass. A 30 cm wall conceals a dropped rifle
    // at 85 cm, but the player's muzzle and hands still occlude one another.
    let wall = world(0.30);
    assert!(world(0.85) < wall);
    assert!(wall < weapon(0.85) && weapon(0.85) < weapon(0.20));
    assert!(weapon(0.85) > 63. / 64.);
    assert!(world(0.03) > 1. && weapon(0.03) < 1.);
    assert!((weapon(0.1 * SOURCE_UNIT_METERS) - 1.).abs() < 1e-6);
    assert!(weapon(0.001) > 1.);
}

#[test]
fn only_opaque_hardware_and_confirmed_native_passes_restore_culling() {
    use bevy::render::render_resource::Face;
    let source = StandardMaterial {
        cull_mode: None,
        double_sided: true,
        ..default()
    };
    for (name, alpha, native, expected) in [
        (
            "mc/mtl_t6_attach_optic_acog_camo1",
            AlphaMode::Opaque,
            false,
            true,
        ),
        (
            "mc/mtl_t6_attach_optic_combo",
            AlphaMode::Opaque,
            false,
            true,
        ),
        ("mc/mtl_t6_wpn_ar_an94_camo1", AlphaMode::Opaque, true, true),
        (
            "mc/mtl_t6_wpn_ar_an94_camo1",
            AlphaMode::Opaque,
            false,
            false,
        ),
        ("mc/mtl_c_usa_viewhands", AlphaMode::Opaque, false, false),
        ("mc/mtl_clan_tag", AlphaMode::Mask(0.5), true, false),
        (
            "mc/mtl_t6_attach_optic_acog_lens",
            AlphaMode::Blend,
            true,
            true,
        ),
        (
            "mc/mtl_t6_attach_optic_holo_lens",
            AlphaMode::Blend,
            false,
            false,
        ),
        (
            "mc/mtl_t6_attach_optic_reflex_reticle",
            AlphaMode::Blend,
            true,
            false,
        ),
        (
            "mc/mtl_t6_attach_optic_mms_display",
            AlphaMode::Opaque,
            true,
            false,
        ),
    ] {
        for (mirrored, face) in [(false, Face::Back), (true, Face::Front)] {
            let mut material = source.clone();
            material.alpha_mode = alpha;
            equipment_culling(&mut material, name, native, mirrored);
            assert_eq!(material.cull_mode, expected.then_some(face), "{name}");
            assert_eq!(material.double_sided, !expected, "{name}");
        }
    }
    for face in [Face::Front, Face::Back] {
        let mut material = StandardMaterial {
            cull_mode: Some(face),
            ..default()
        };
        equipment_culling(&mut material, "mc/mtl_t6_wpn_pistol", true, true);
        assert_eq!(material.cull_mode, Some(face));
    }
}

#[test]
fn winding_tracks_odd_reflections_even_before_first_transform_update() {
    use bevy::{ecs::system::RunSystemOnce, transform::helper::TransformHelper};
    let mut world = World::new();
    let mirror = Transform::from_scale(Vec3::new(-1., 1., 1.));
    let root = world.spawn(mirror).id();
    let left = world.spawn((Transform::default(), ChildOf(root))).id();
    let twice = world.spawn((mirror, ChildOf(root))).id();
    world
        .run_system_once(move |poses: TransformHelper| {
            assert!(mirrored_mesh(&poses, left));
            assert!(!mirrored_mesh(&poses, twice));
        })
        .unwrap();
}

#[test]
fn optic_projection_preserves_distinct_apertures_without_shared_assets() {
    let directory = tempfile::tempdir().unwrap();
    let controls =
        |name: &str| reticle_controls(directory.path(), &format!("mc/mtl_t6_attach_optic_{name}"));
    let reflex = controls("reflex_reticle");
    assert_eq!(reflex, controls("rmr_reticle"));
    assert_eq!(reflex[1].y, 30.);
    assert!(controls("holo_reticle")[1].y < reflex[1].y);
    assert!(controls("acog_reticle")[1].y > reflex[1].y);
    assert_eq!(controls("mms_reticle")[1].y, 0.);
    assert_eq!(reflex[2].x, 0.);
    assert_eq!(controls("combo_reticle_up")[2].x, 1.);
    assert_ne!(
        controls("combo_reticle_down")[1].y,
        controls("combo_reticle_up")[1].y
    );
}

#[test]
fn optic_glass_and_rgb_reticles_specialize_independently_of_solid_housings() {
    use GearSurface::*;
    for name in ["mc/mtl_clan_tag", "mc/mtl_player_icon"] {
        assert_eq!(GearSurface::select(name, AlphaMode::Mask(0.5)), Masked);
    }
    assert_eq!(
        GearSurface::select("mc/mtl_t6_wpn_sniper_ballista_lens", AlphaMode::Blend),
        Glass
    );
    for (name, alpha, expected) in [
        ("reflex", AlphaMode::Opaque, Solid),
        ("scope_inside", AlphaMode::Opaque, Solid),
        ("reflex_lens", AlphaMode::Blend, Lens),
        ("acog_shade", AlphaMode::Blend, Glass),
        ("acog_crosshair", AlphaMode::Blend, Glass),
        ("rangefinder_reticle", AlphaMode::Blend, Glass),
        ("reflex_reticle", AlphaMode::Blend, Reticle),
        ("combo_reticle_down", AlphaMode::Blend, Reticle),
        ("mms_display", AlphaMode::Opaque, Scanner),
    ] {
        assert_eq!(
            GearSurface::select(&format!("mc/mtl_t6_attach_optic_{name}"), alpha),
            expected,
            "{name}"
        );
    }
}

#[test]
fn forward_equipment_writes_native_depth_and_particles_keep_their_blend() {
    use GearSurface::*;
    use bevy::render::render_resource::{
        BlendComponent, BlendFactor, BlendOperation, ColorTargetState, ColorWrites,
        CompareFunction, DepthStencilState, FragmentState, TextureFormat,
    };

    let blend = BlendState::PREMULTIPLIED_ALPHA_BLENDING;
    let screen = BlendState {
        color: BlendComponent {
            src_factor: BlendFactor::OneMinusDst,
            dst_factor: BlendFactor::One,
            operation: BlendOperation::Add,
        },
        alpha: BlendComponent {
            src_factor: BlendFactor::Zero,
            dst_factor: BlendFactor::One,
            operation: BlendOperation::Add,
        },
    };
    let mut additive = screen;
    additive.color.src_factor = BlendFactor::One;
    for (surface, expected, mask) in [
        (None, Some(blend), None),
        (Some(Solid), None, None),
        (Some(Masked), None, Some("MAY_DISCARD")),
        (Some(Glass), Some(BlendState::ALPHA_BLENDING), None),
        (Some(WorldGlass), Some(blend), Some("WORLD_GLASS")),
        (Some(ScreenGlow), Some(screen), None),
        (Some(AdditiveGlow), Some(additive), Some("ADDITIVE_SIGHT")),
        (
            Some(Lens),
            Some(BlendState::ALPHA_BLENDING),
            Some("OPTIC_LENS"),
        ),
        (Some(Reticle), Some(blend), Some("OPTIC_RETICLE")),
        (Some(Scanner), Some(blend), Some("OPTIC_SCANNER")),
    ] {
        let solid = matches!(surface, Some(Solid | Masked));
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
        if let Some(surface) = surface {
            specialize_gear(&mut pipeline, surface);
            let mut solid = RenderPipelineDescriptor::default();
            specialize_equipment(&mut solid);
            assert_eq!(pipeline.vertex.shader_defs, solid.vertex.shader_defs);
        } else {
            native_targets(&mut pipeline, false);
        }
        let fragment = pipeline.fragment.unwrap();
        assert!(
            fragment
                .shader_defs
                .into_iter()
                .eq(mask.map(ShaderDefVal::from))
        );
        let color = fragment.targets[0].as_ref().unwrap();
        let depth = pipeline.depth_stencil.unwrap();
        assert_eq!(color.format, crate::rendering::frame::NATIVE_COLOR_FORMAT);
        assert_eq!(color.blend, expected);
        assert_eq!(depth.format, crate::rendering::frame::NATIVE_DEPTH_FORMAT);
        assert_eq!(depth.depth_write_enabled, Some(solid));
        assert_eq!(depth.depth_compare, Some(CompareFunction::GreaterEqual));
        if matches!(surface, Some(ScreenGlow | AdditiveGlow)) {
            assert_eq!(depth.bias.constant, 256);
            assert_eq!(depth.bias.slope_scale, 1.);
        }
    }
}
