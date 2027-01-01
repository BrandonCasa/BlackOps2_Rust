use crate::{GameState, assets::GameDefinition, player::Player};
use bevy::prelude::*;
#[cfg(feature = "renzora")]
use renzora_scene_api::{DefaultCamera, SceneCamera, UiViewCamera};

// Bevy resolves embedded assets relative to the calling module. Register and
// load each entry in one place, retaining the handle for the pipeline's lifetime.
macro_rules! shader_entry {
    ($app:expr,$path:literal) => {{
        bevy::asset::embedded_asset!($app, $path);
        bevy::asset::load_embedded_asset!($app, $path)
    }};
}

// These passes have no imports or shader definitions. During a BRP render
// comparison we can iterate just their source without relinking the game.
// Keep embedded shaders as the default, including in dev-tools builds.
fn qa_shader_source(file: &str) -> Option<String> {
    #[cfg(feature = "dev-tools")]
    if std::env::var_os("ORIGINS_QA_SHADER_SOURCE").as_deref() == Some(std::ffi::OsStr::new("1"))
        && (std::env::var_os("ORIGINS_VALIDATOR_REPORT").is_some()
            || std::env::var_os("ORIGINS_MP_BRP_PORT").is_some())
    {
        let path = format!("src/rendering/{file}");
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("Failed to open the requested QA shader {path}: {e}"));
        info!("Using working-tree QA shader {path}");
        return Some(source);
    }
    let _ = file;
    None
}

macro_rules! standalone_pass {
    ($app:expr, $file:literal) => {{
        if let Some(source) = crate::rendering::qa_shader_source($file) {
            $app.world_mut()
                .resource_mut::<Assets<Shader>>()
                .add(Shader::from_wesl(source, concat!("rendering/", $file)))
        } else {
            shader_entry!($app, $file)
        }
    }};
}

// A broken export must reach the caller even from an IO task.
macro_rules! require_export {
    ($valid:expr, $($message:tt)+) => {
        if !$valid {
            return Err(format!($($message)+));
        }
    };
}

mod contact;
mod test_switch;
pub(crate) use test_switch::RenderFeature;

// All views share the player's graphics preferences. Publish once at the
// extraction boundary so a menu change cannot split a pipelined render frame.
static LIVE_GRAPHICS: std::sync::LazyLock<std::sync::RwLock<crate::input::GraphicsSettings>> =
    std::sync::LazyLock::new(Default::default);

fn extract_graphics(settings: bevy::render::Extract<Option<Res<crate::input::ControlSettings>>>) {
    if let Some(settings) = settings.as_ref()
        && settings.is_changed()
    {
        *LIVE_GRAPHICS.write().unwrap() = settings.graphics;
    }
}

fn live_graphics() -> crate::input::GraphicsSettings {
    *LIVE_GRAPHICS.read().unwrap()
}

fn bloom_strength() -> f32 {
    live_graphics().bloom_strength as f32 * 0.01
}

pub(crate) mod culling;
pub(crate) mod display;
mod dlss;
pub(crate) mod geometry;
pub(crate) use dlss::{GraphicsSupport, reset_history};
pub(crate) mod fog;
pub(crate) mod frame;
mod gel;
#[cfg(feature = "renzora")]
mod history;
pub(crate) mod hybrid;
pub(crate) mod light_grid;
pub(crate) mod lighting;
pub(crate) mod material;
mod material_group;
pub(crate) mod model_lighting;
pub(crate) mod models;
pub mod native;
pub(crate) mod native_effect;
mod native_film;
pub(crate) mod native_light;
mod native_map;
pub(crate) mod native_model;
pub(crate) mod native_rangefinder_ui;
pub(crate) mod native_sky;
pub(crate) mod native_sonar;
pub(crate) mod native_vision;
pub(crate) mod native_water;
pub(crate) mod native_weapon_view;
#[cfg(feature = "renzora")]
pub(crate) mod picking;
mod projectors;
pub(crate) mod reflection;
pub(crate) mod shadow;
pub(crate) mod skinning;
mod uniform_group;
mod vertex;
pub(crate) mod world;
pub(crate) const BASE_FOV_DEGREES: f32 = 55.;
#[derive(Component, Clone, Copy, Default)]
#[require(crate::presentation::cues::CueParameters)]
pub(crate) struct AmplifierCharge(pub f32);

fn apply_amplifier_charge(
    mut crystals: Query<
        (
            &AmplifierCharge,
            &mut crate::presentation::cues::CueParameters,
        ),
        Changed<AmplifierCharge>,
    >,
) {
    for (charge, mut inputs) in &mut crystals {
        inputs.vectors[0] = Vec4::new(charge.0.clamp(0., 1.), 0., 0., 0.);
    }
}

#[derive(Component)]
pub struct GameCamera;
pub(crate) mod animated_models;

// wgpu 30 and 31 expose this check under different names.
fn is_srgb(format: wgpu::TextureFormat) -> bool {
    format != format.remove_srgb_suffix()
}

#[cfg(feature = "renzora")]
pub(crate) fn release_preview(commands: &mut Commands) {
    commands.remove_resource::<projectors::Masks>();
    commands.remove_resource::<native_sky::NativeSky>();
    commands.remove_resource::<native_vision::NativeVision>();
}

// KTX2 infers D1 for single-row lookup strips, but native materials sample them as 2D.
fn prepare_single_row_textures(
    mut events: MessageReader<AssetEvent<Image>>,
    mut images: ResMut<Assets<Image>>,
) {
    use bevy::render::render_resource::TextureDimension;
    for event in events.read() {
        if let AssetEvent::Added { id } | AssetEvent::Modified { id } = event
            && let Some(image) = images.get_mut_untracked(*id)
            && image.texture_descriptor.dimension == TextureDimension::D1
        {
            image.texture_descriptor.dimension = TextureDimension::D2;
        }
    }
}

pub struct GameRenderingPlugin;
impl Plugin for GameRenderingPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            WorldRenderingPlugin,
            native_weapon_view::NativeWeaponViewPlugin,
            native_rangefinder_ui::NativeRangefinderUiPlugin,
            native_sonar::NativeSonarPlugin,
            animated_models::AnimatedModelPlugin,
        ))
        .add_systems(PostUpdate, apply_amplifier_charge)
        .add_systems(
            Update,
            (
                camera_follow.before(crate::presentation::PresentationAnimation),
                dlss::toggle_neural_rendering,
            ),
        );
    }
}

/// Shared by the interactive editor viewport and the game.
pub(crate) struct WorldRenderingPlugin;
impl Plugin for WorldRenderingPlugin {
    fn build(&self, app: &mut App) {
        projectors::install(app);
        #[cfg(feature = "renzora")]
        if app
            .world()
            .resource::<renzora_project_api::EditorSession>()
            .is_editor()
        {
            history::install(app);
            app.init_resource::<picking::PickingGeometry>()
                .add_systems(PostUpdate, picking::retain_geometry);
        }
        // The runtime deserializes the project's camera during Startup.
        #[cfg(feature = "renzora")]
        app.add_systems(PostStartup, setup).add_systems(
            PostUpdate,
            world::apply_scaled_parents
                .after(bevy::transform::TransformSystems::Propagate)
                .before(models::select_lods)
                .before(bevy::camera::visibility::VisibilitySystems::CheckVisibility)
                .run_if(any_with_component::<world::ScaledParent>),
        );
        #[cfg(not(feature = "renzora"))]
        app.add_systems(Startup, setup);
        if let Some(render) = app.get_sub_app_mut(bevy::render::RenderApp) {
            render.add_systems(bevy::render::ExtractSchedule, extract_graphics);
        }
        app.add_plugins((
            dlss::NativeDlssPlugin,
            frame::NativeFramePlugin,
            native::NativeWorldPlugin,
            native_effect::NativeEffectPlugin,
            model_lighting::ModelLightingPlugin,
            native_model::NativeModelPlugin,
            native_sky::NativeSkyPlugin,
            skinning::NativeSkinningPlugin,
            native_water::NativeWaterPlugin,
        ))
        .add_plugins((
            hybrid::HybridPlugin,
            native_film::NativeFilmPlugin,
            native_vision::NativeVisionPlugin,
            display::NativeDisplayPlugin,
        ))
        .init_resource::<culling::SourceVisibility>()
        .add_systems(Last, prepare_single_row_textures)
        .add_systems(
            PostUpdate,
            culling::update_visibility
                .after(bevy::camera::visibility::VisibilitySystems::UpdateFrusta)
                .after(bevy::transform::TransformSystems::Propagate)
                .before(models::select_lods)
                .before(bevy::camera::visibility::VisibilitySystems::CheckVisibility),
        )
        .add_systems(
            PostUpdate,
            culling::filter_visibility
                .after(bevy::camera::visibility::VisibilitySystems::CheckVisibility),
        )
        .add_systems(
            PostUpdate,
            (source_camera_constants, world::object_constants)
                .chain()
                .after(culling::filter_visibility)
                .after(bevy::camera::CameraUpdateSystems)
                .after(bevy::camera::visibility::VisibilitySystems::UpdateFrusta)
                .after(frame::maintain_float_z)
                .after(bevy::transform::TransformSystems::Propagate),
        )
        .add_systems(
            PostUpdate,
            models::select_lods
                .after(bevy::camera::CameraUpdateSystems)
                .after(bevy::transform::TransformSystems::Propagate)
                .before(bevy::camera::visibility::VisibilitySystems::CheckVisibility),
        );
    }
}
#[cfg(feature = "renzora")]
type SceneCameras<'w, 's> = Query<
    'w,
    's,
    (Entity, Has<DefaultCamera>, Has<Camera2d>),
    (With<SceneCamera>, Without<UiViewCamera>),
>;

/// Match alpha8's active camera selection without attaching Camera3d to a
/// sprite camera. A SceneCamera without either marker is rehydrated as 3D.
/// Resolve missing or duplicate defaults only in the running game.
#[cfg(feature = "renzora")]
fn runtime_camera(cameras: SceneCameras, mut commands: Commands) -> Entity {
    let selected = cameras
        .iter()
        .filter(|(_, _, sprite)| !*sprite)
        .min_by_key(|(entity, primary, _)| (!*primary, *entity));
    let camera = match selected {
        Some((entity, true, _)) => entity,
        Some((entity, false, _)) => {
            warn!("No default 3D camera. Using scene camera {entity} for Origins.");
            entity
        }
        None => {
            warn!("No 3D scene camera. Creating one for this Origins session.");
            commands.spawn(SceneCamera).id()
        }
    };
    for (other, primary, _) in &cameras {
        if other != camera && primary {
            warn!("Ignoring conflicting default camera {other} for this Origins session.");
            commands.entity(other).remove::<DefaultCamera>();
        }
    }
    // camera_follow supplies a world pose. The native film and game views
    // must share the primary window and its full physical extent.
    commands.entity(camera).remove::<ChildOf>().insert((
        DefaultCamera,
        Camera::default(),
        bevy::camera::RenderTarget::default(),
        // Alpha8 routes this camera's AA before any scene-wide default. Its
        // seeded TAA and Origins DLSS both jitter the view and swap the same
        // HDR targets in EarlyPostProcess. Let the native renderer own AA:
        // it uses SR or RR, or a single-sample color buffer without DLSS.
        // Only this Play instance changes. Keep the authored camera intact.
        renzora_antialiasing::AntiAliasing {
            enabled: false,
            ..default()
        },
    ));
    camera
}

pub(crate) fn setup(
    #[cfg(feature = "renzora")] session: Res<renzora_project_api::EditorSession>,
    #[cfg(feature = "renzora")] scene_cameras: SceneCameras,
    mut commands: Commands,
    map: Option<Res<crate::maps::MapId>>,
    settings: Res<crate::input::ControlSettings>,
    device: Res<bevy::render::renderer::RenderDevice>,
    gpu: Res<bevy::render::renderer::RenderAdapter>,
    dlss_supported: Option<Res<crate::upscale::DlssSuperResolutionSupported>>,
    reconstruction_supported: Option<Res<crate::upscale::DlssRayReconstructionSupported>>,
    adapter: Option<Res<bevy::render::renderer::RenderAdapterInfo>>,
    neural_rendering: Option<Res<crate::upscale::neural_rendering::DlssNeuralRenderingStatus>>,
) {
    #[cfg(feature = "renzora")]
    let mut camera = if session.is_editor() {
        commands.spawn_empty()
    } else {
        let entity = runtime_camera(scene_cameras, commands.reborrow());
        commands.entity(entity)
    };
    #[cfg(not(feature = "renzora"))]
    let mut camera = commands.spawn_empty();
    camera.insert((
        Camera3d {
            depth_load_op: bevy::camera::Camera3dDepthLoadOp::Clear(0.),
            ..default()
        },
        fog::CameraFog::default(),
        frame::NativeRenderView,
        bevy::core_pipeline::tonemapping::Tonemapping::None,
        bevy::core_pipeline::tonemapping::DebandDither::Disabled,
        GameCamera,
        Msaa::Off,
        bevy::core_pipeline::prepass::NoBackgroundMotionVectors,
        bevy::camera::visibility::RenderLayers::from_layers(&[0, 1]),
        Projection::Perspective(PerspectiveProjection {
            fov: BASE_FOV_DEGREES.to_radians(),
            near: 4. * crate::assets::SOURCE_UNIT_METERS,
            far: culling::cull_distance(map.as_deref().copied().unwrap_or_default())
                * crate::assets::SOURCE_UNIT_METERS,
            ..default()
        }),
        Transform::from_xyz(0., 2., 0.),
        bevy::audio::SpatialListener::new(0.2),
        Name::new("Origins camera"),
    ));
    let graphics = settings.graphics;
    let support = dlss::configure(
        &mut camera,
        graphics,
        dlss_supported.is_some(),
        reconstruction_supported.is_some()
            && gpu
                .get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::FRAGMENT_WRITABLE_STORAGE),
        adapter.as_deref(),
        &device,
    );
    use crate::upscale::neural_rendering::{DlssNeuralRendering, DlssNeuralRenderingStatus};
    if matches!(
        neural_rendering.as_deref(),
        Some(DlssNeuralRenderingStatus::Ready)
    ) {
        camera.insert(DlssNeuralRendering {
            style: graphics.neural_style.min(2),
            preset: graphics.neural_preset.min(3),
            intensity: graphics.neural_intensity.clamp(0., 1.),
            ..default()
        });
        info!("DLSS Neural Rendering available (F11 toggles)");
    }
    commands.insert_resource(support);
}

#[derive(Default)]
struct FogBank {
    powered: bool,
    override_active: bool,
    selected: u16,
}

impl FogBank {
    // The last script callback controls the bank. Leaving the bus or
    // Vulture Aid cloud explicitly selects bank 1 even after power came on.
    fn update(&mut self, powered: bool, active: bool, power_bank: u16, active_bank: u16) -> u16 {
        if active != self.override_active {
            self.selected = if active { active_bank } else { 1 };
        } else if self.selected == 0 || powered != self.powered {
            self.selected = if powered { power_bank } else { 1 };
        }
        self.powered = powered;
        self.override_active = active;
        self.selected
    }
}

fn source_camera_constants(
    mut commands: Commands,
    world: Option<Res<fog::WorldFogDefinition>>,
    map: Option<Res<crate::maps::MapId>>,
    weather: Option<Res<crate::environment::weather::Weather>>,
    power: Option<Res<crate::maps::Power>>,
    on_bus: Option<Res<crate::maps::OnBus>>,
    buried: Option<Res<crate::maps::BuriedVision>>,
    mut triggered_bank: Local<FogBank>,
    clock: Option<Res<crate::session::SessionClock>>,
    water_lights: Option<Res<world::WorldWaterLighting>>,
    time: Res<Time<Virtual>>,
    omni_lights: Query<(&GlobalTransform, &native_light::FxOmniLight)>,
    mut cameras: Query<
        (
            Entity,
            &Camera,
            &GlobalTransform,
            &bevy::camera::primitives::Frustum,
            &mut fog::CameraFog,
            Option<&frame::NativeSceneImage>,
            Option<&mut native_water::NativeWaterView>,
        ),
        With<GameCamera>,
    >,
) {
    let (Some(world), Some(clock)) = (world, clock) else {
        return;
    };
    // Native eye-relative inches to Bevy Y-up metres.
    let basis = world::source_frame();
    let mut sun = world.initial_sun_light();
    let powered = power.is_some_and(|power| power.on);
    if world.is_added() {
        *triggered_bank = FogBank::default();
    }
    let bank = match map.as_deref() {
        Some(crate::maps::MapId::DeadAir) => {
            use crate::maps::dead_air::stage::SKY_FILL;
            // Native rigs have a single primary light and no station mesh
            // in their ray scene. Use the unoccluded sky, not the low sun
            // that would otherwise shine through the mast and the hangars.
            let direction = SKY_FILL.normalize();
            sun.dir = Vec3::new(direction.x, -direction.z, direction.y);
            let peak = sun.diffuse_color.truncate().max_element();
            sun.diffuse_color = (Vec3::new(0.56, 0.74, 0.93) * peak).extend(1.);
            2
        }
        Some(crate::maps::MapId::Origins) => {
            let weather = weather.expect("Origins weather");
            sun.diffuse_color = weather.sun_diffuse();
            match weather.vision {
                crate::environment::weather::WeatherKind::Clear => 1,
                crate::environment::weather::WeatherKind::Rain => 2,
                crate::environment::weather::WeatherKind::Snow => 4,
            }
        }
        Some(crate::maps::MapId::TranZit) => {
            triggered_bank.update(powered, on_bus.is_some_and(|bus| bus.0), 8, 5)
        }
        Some(crate::maps::MapId::Buried) => {
            let stink = buried.is_some_and(|vision| vision.stink > 0.);
            triggered_bank.update(powered, stink, 2, 2)
        }
        _ if powered => 2,
        _ => 1,
    };
    for (entity, camera, transform, frustum, mut fog, resolved_scene, water) in &mut cameras {
        if !camera.is_active {
            continue;
        }
        let (_, rotation, eye) = transform.to_scale_rotation_translation();
        let eye_native = Vec3::new(eye.x, -eye.z, eye.y) / crate::assets::SOURCE_UNIT_METERS;
        let mut submissions = native_light::OmniSubmissions::default();
        for (transform, light) in &omni_lights {
            let position = transform.translation();
            if light.radius > 0.
                && frustum.intersects_sphere(
                    &bevy::camera::primitives::Sphere {
                        center: position.into(),
                        radius: light.radius * crate::assets::SOURCE_UNIT_METERS,
                    },
                    !light.ignore_far_plane,
                )
            {
                submissions.submit(
                    Vec3::new(position.x, -position.z, position.y)
                        / crate::assets::SOURCE_UNIT_METERS,
                    light,
                );
            }
        }
        if let (Some(lights), Some(image)) = (&water_lights, resolved_scene) {
            let seconds = clock.milliseconds(&time) as f32 * 0.001;
            if let Some(mut water) = water {
                water.game_time_seconds = seconds;
                water.eye_position = eye_native;
                if !std::sync::Arc::ptr_eq(&water.lights, &lights.0) {
                    water.lights = lights.0.clone();
                }
            } else {
                commands
                    .entity(entity)
                    .insert(native_water::NativeWaterView {
                        resolved_post_sun: image.0.clone(),
                        game_time_seconds: seconds,
                        eye_position: eye_native,
                        lights: lights.0.clone(),
                    });
            }
        }
        let projection = camera.clip_from_view() * Mat4::from_quat(rotation.inverse()) * basis;
        // Reverse Z preserves NDC. Feathered particles also need clip W in inches.
        let rows = std::array::from_fn(|i| projection.row(i) / crate::assets::SOURCE_UNIT_METERS);
        let mut scene = native::NativeWorldScene {
            view_projection_rows: rows,
            inverse_view_rows: source_inverse_view_rows(rotation),
            game_time: native::shader_game_time(clock.milliseconds(&time) as f32 * 0.001),
            sun_position: sun.dir.extend(0.0),
            sun_diffuse: sun.diffuse_color,
            omni_lights: submissions.view(eye_native),
            camera_origin: eye_native,
            texture_mip_scale: 1.0,
            ..default()
        };
        fog.write_scene(
            &world,
            eye_native,
            bank,
            clock.milliseconds(&time),
            clock.is_changed() || world.is_changed(),
            &mut scene,
        );
        commands.entity(entity).insert(scene);
    }
}
fn camera_follow(
    clock: Res<Time<Virtual>>,
    session: Res<crate::session::SessionClock>,
    mut events: MessageReader<crate::actions::Rumble>,
    mut players: Query<
        (
            &Player,
            &Transform,
            &crate::player::PreviousEye,
            &crate::weapons::WeaponInventory,
            &crate::movement::MotionFeedback,
            &mut crate::actions::CameraShake,
        ),
        Without<GameCamera>,
    >,
    time: Res<Time<Fixed>>,
    mut camera: Query<(&mut Transform, &mut Projection), With<GameCamera>>,
    definition: Option<Res<GameDefinition>>,
    state: Res<State<GameState>>,
) {
    if !matches!(
        **state,
        GameState::StartingSession | GameState::Playing | GameState::Paused | GameState::GameOver
    ) {
        return;
    }
    let (
        Ok((player, body, previous, inventory, feedback, mut shake)),
        Some(definition),
        Ok((mut camera, mut projection)),
    ) = (players.single_mut(), definition, camera.single_mut())
    else {
        return;
    };
    let fraction = time.overstep_fraction();
    let base = previous.0.lerp(player.eye(body), fraction);
    let now = session.milliseconds(&clock) as f64 * 0.001;
    let (offset, angles) = feedback.camera(player, fraction);
    let translation = base + offset;
    let shake = shake.sample(translation, now, &mut events);
    camera.set_if_neq(Transform {
        translation,
        rotation: crate::movement::MotionFeedback::rotation(player, angles + shake),
        ..*camera
    });
    if **state == GameState::Playing
        && let Projection::Perspective(perspective) = &mut *projection
    {
        perspective.fov = inventory
            .definition(&definition.content.weapons)
            .map_or(BASE_FOV_DEGREES.to_radians(), |w| {
                inventory.ads_fov(BASE_FOV_DEGREES, w)
            });
    }
}

fn source_inverse_view_rows(rotation: Quat) -> [Vec4; 3] {
    [Vec3::X, Vec3::Y, -Vec3::Z].map(|axis| {
        let direction = rotation * axis;
        Vec3::new(direction.x, -direction.z, direction.y)
            .normalize()
            .extend(0.)
    })
}

#[cfg(all(test, feature = "renzora"))]
mod camera_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn play_keeps_one_aa_owner_after_scene_routing() {
        use bevy::{anti_alias::taa::TemporalAntiAliasing, render::camera::TemporalJitter};
        use renzora_antialiasing::{AntiAliasing, AntiAliasingMethod, AntiAliasingPlugin};
        use renzora_scene_api::EffectRouting;

        // Exercise alpha8's real PostUpdate router, including its fallback
        // to the first scene-wide source when the camera has no AA settings.
        for mode in ["sr", "rr", "native"] {
            let mut app = App::new();
            app.add_plugins(AntiAliasingPlugin);
            let world = app.world_mut();
            let camera = world
                .spawn((SceneCamera, DefaultCamera, Camera3d::default()))
                .id();
            if mode != "native" {
                world.entity_mut(camera).insert(AntiAliasing::default());
            }
            let game = world.run_system_once(runtime_camera).unwrap();
            assert_eq!(game, camera);
            world.entity_mut(game).insert((GameCamera, Msaa::Off));
            if mode == "sr" {
                world.entity_mut(game).insert(crate::upscale::Dlss::<
                    crate::upscale::DlssSuperResolutionFeature,
                >::default());
            } else if mode == "rr" {
                world
                    .entity_mut(game)
                    .insert(dlss::RayReconstruction::default());
            }
            let global = world
                .spawn(AntiAliasing {
                    method: AntiAliasingMethod::Msaa,
                    ..default()
                })
                .id();
            let other = world
                .spawn((Camera3d::default(), AntiAliasing::default()))
                .id();
            world.insert_resource(EffectRouting {
                routes: vec![(game, vec![game, global]), (other, vec![other])],
            });
            for _ in 0..2 {
                app.update();
                let world = app.world();
                assert!(world.get::<TemporalAntiAliasing>(other).is_some());
                assert!(world.get::<TemporalAntiAliasing>(game).is_none());
                assert_eq!(world.get::<Msaa>(game), Some(&Msaa::Off));
                assert_eq!(
                    world.get::<TemporalJitter>(game).is_some(),
                    mode != "native"
                );
                assert_eq!(
                    world.get::<crate::upscale::Dlss>(game).is_some(),
                    mode == "sr"
                );
                assert_eq!(
                    world.get::<dlss::RayReconstruction>(game).is_some(),
                    mode == "rr"
                );
            }
        }
    }

    #[test]
    fn conflicting_defaults_resolve_to_one_3d_game_view() {
        let mut world = World::new();
        let sprite = world.spawn((SceneCamera, DefaultCamera, Camera2d)).id();
        let ui = world.spawn((SceneCamera, DefaultCamera, UiViewCamera)).id();
        let other = world.spawn((SceneCamera, Camera3d::default())).id();
        let defaults = [0, 1].map(|_| {
            world
                .spawn((SceneCamera, DefaultCamera, Camera3d::default()))
                .id()
        });
        let game = world.run_system_once(runtime_camera).unwrap();
        assert!(defaults.contains(&game));
        assert_ne!(game, other);
        assert_eq!(
            world
                .query_filtered::<Entity, (With<DefaultCamera>, Without<UiViewCamera>)>()
                .single(&world)
                .unwrap(),
            game
        );
        assert!(world.get::<DefaultCamera>(ui).is_some());
        assert!(world.get::<Camera2d>(sprite).is_some());
        assert!(world.get::<Camera3d>(sprite).is_none());
    }

    #[test]
    fn missing_default_reuses_an_unhydrated_scene_camera_in_world_space() {
        let mut world = World::new();
        let parent = world.spawn(Transform::from_xyz(1., 2., 3.)).id();
        let scene = world.spawn((SceneCamera, ChildOf(parent))).id();
        assert_eq!(world.run_system_once(runtime_camera).unwrap(), scene);
        assert!(world.get::<DefaultCamera>(scene).is_some());
        assert!(world.get::<ChildOf>(scene).is_none());
        assert!(world.get::<Camera>(scene).unwrap().is_active);
    }

    #[test]
    fn a_2d_only_scene_gets_a_separate_runtime_camera() {
        let mut world = World::new();
        let sprite = world.spawn((SceneCamera, DefaultCamera, Camera2d)).id();
        let game = world.run_system_once(runtime_camera).unwrap();
        assert_ne!(sprite, game);
        assert!(world.get::<DefaultCamera>(sprite).is_none());
        assert!(world.get::<Camera2d>(sprite).is_some());
        assert!(world.get::<Camera2d>(game).is_none());
        assert!(world.get::<SceneCamera>(game).is_some());
        assert_eq!(world.run_system_once(runtime_camera).unwrap(), game);
    }
}

#[test]
fn fog_bank_preserves_the_last_power_or_override_transition() {
    let mut bank = FogBank::default();
    assert_eq!(bank.update(false, false, 8, 5), 1);
    assert_eq!(bank.update(true, false, 8, 5), 8);
    assert_eq!(bank.update(true, true, 8, 5), 5);
    assert_eq!(bank.update(true, false, 8, 5), 1);
    assert_eq!(bank.update(true, false, 8, 5), 1);
    assert_eq!(bank.update(false, false, 8, 5), 1);
    assert_eq!(bank.update(true, false, 8, 5), 8);
}
