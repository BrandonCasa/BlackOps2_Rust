//! Draw the native level into Renzora's focused 3D viewport. The editor
//! still owns navigation, picking, authoring and the overlay cameras.
mod depth;

use super::{LevelPreview, has_export, uses_avian};
use crate::{
    GameState,
    assets::LaunchOptions,
    gameplay::SessionEntity,
    input::settings,
    rendering::{
        self, GameCamera, display::GameUiCamera, models::NativeModelsRoot, world::NativeWorldRoot,
    },
};
use bevy::{
    camera::{
        CameraOutputMode, CameraUpdateSystems, RenderTarget,
        visibility::{RenderLayers, VisibilitySystems},
    },
    prelude::*,
    render::{RenderApp, extract_component::ExtractComponent},
    transform::TransformSystems,
};
use renzora_project_api::CurrentProject;
use renzora_scene_api::{
    EditorCamera, EditorHidden, EditorLocked, HideInHierarchy, IsolatedCamera, Persistent,
    ViewportCamera, ViewportRedrawDemand,
};

const LEVEL_LAYER: RenderLayers = RenderLayers::layer(63);

pub(super) fn install(app: &mut App) {
    let (settings, _) = settings::SettingsStore::load(settings::local_path());
    app.insert_resource(settings)
        .init_state::<GameState>()
        .init_resource::<crate::environment::weather::Weather>()
        .init_resource::<crate::session::SessionClock>()
        .init_resource::<crate::session::SessionId>()
        .init_resource::<crate::cinematics::LoadingPlayback>()
        .init_resource::<crate::generators::Generators>()
        .init_resource::<crate::portals::Portals>()
        .init_asset::<rendering::animated_models::AnimatedModel>()
        .add_plugins((origins_dlss::DlssPlugin, rendering::WorldRenderingPlugin))
        .init_resource::<ViewportRedrawDemand>()
        .add_observer(isolate_collision_scene)
        .add_systems(PreUpdate, (level_changed, redraw_level))
        .add_systems(
            PostUpdate,
            (
                isolate_level.before(VisibilitySystems::CheckVisibility),
                sync_viewport
                    .before(CameraUpdateSystems)
                    .before(TransformSystems::Propagate),
            ),
        );
    app.sub_app_mut(RenderApp)
        .init_resource::<rendering::native_weapon_view::NativeWeaponOwners>();
    depth::install(app);
    super::map::install_editor(app);
    crate::assets::install_preview(app);
    crate::native_fx::install_preview(app);
}

// The editor can replace the active scene in Update, after level_changed
// and before mesh binding. Only populate the root that owns these draws.
#[derive(Component)]
pub(super) struct PreviewOwner;

fn level_changed(
    mut commands: Commands,
    project: Option<Res<CurrentProject>>,
    levels: Query<(Entity, Has<PreviewOwner>), With<LevelPreview>>,
    cameras: Query<
        (Entity, Option<&Projection>),
        (
            With<renzora_scene_api::DefaultCamera>,
            With<renzora_scene_api::SceneCamera>,
        ),
    >,
    loaded: Option<Res<LaunchOptions>>,
    roots: Query<
        Entity,
        Or<(
            With<crate::assets::MapRoot>,
            With<NativeModelsRoot>,
            With<NativeWorldRoot>,
            With<SessionEntity>,
        )>,
    >,
    mut state: ResMut<NextState<GameState>>,
) {
    // Two scenes in the same project may override different placements.
    // A tab switch can replace the marker without an empty frame in between.
    let current = levels.single().ok();
    // An active map is already identified by its level marker and export.
    // Avoid touching the filesystem again while it is open.
    let project = project.filter(|project| uses_avian(&project.config) && current.is_some());
    if let Some(loaded) = loaded {
        if matches!(current, Some((_, true)))
            && project.is_some_and(|p| p.path == loaded.asset_root)
        {
            return;
        }
        for root in &roots {
            commands.entity(root).try_despawn();
        }
        super::map::release_bindings(&mut commands);
        crate::assets::release_world(&mut commands);
        rendering::release_preview(&mut commands);
        crate::native_fx::release_preview(&mut commands);
        commands.remove_resource::<LaunchOptions>();
        commands.remove_resource::<crate::maps::MapId>();
        commands.remove_resource::<crate::assets::GameDefinition>();
        state.set(GameState::Loading);
    } else if let (Some(project), Some((root, _))) = (project, current) {
        let asset_root = project.path.clone();
        if has_export(&asset_root) {
            let map = match crate::maps::MapId::try_at(&asset_root) {
                Ok(map) => map,
                Err(reason) => {
                    error_once!("Cannot preview Origins map: {reason}");
                    return;
                }
            };
            // Alpha8 mirrors the default scene camera's lens onto its viewport
            // cameras. Let its projection controller own aspect and navigation.
            for (camera, lens) in &cameras {
                if lens.is_none()
                    || matches!(lens, Some(Projection::Perspective(p)) if p.fov == PerspectiveProjection::default().fov)
                {
                    commands.entity(camera).insert(Projection::Perspective(
                        PerspectiveProjection {
                            fov: rendering::BASE_FOV_DEGREES.to_radians(),
                            ..default()
                        },
                    ));
                }
            }
            commands.entity(root).insert(PreviewOwner);
            info!("Origins editor loading {}", asset_root.display());
            commands.insert_resource(map);
            commands.insert_resource(LaunchOptions { asset_root });
        }
    }
}

// The collision glTF arrives after MapRoot. Its CPU meshes are used for
// path validation and must never compete with authored meshes for picking.
fn isolate_collision_scene(
    event: On<bevy::world_serialization::WorldInstanceReady>,
    roots: Query<(), With<crate::assets::MapRoot>>,
    children: Query<&Children>,
    mut commands: Commands,
) {
    if roots.contains(event.entity) {
        for entity in children.iter_descendants(event.entity) {
            commands
                .entity(entity)
                .try_insert((HideInHierarchy, EditorLocked, LEVEL_LAYER));
        }
    }
}

// Generated entities must never be serialized as authored scene objects.
fn isolate_level(
    mut commands: Commands,
    roots: Query<
        Entity,
        Or<(
            Added<crate::assets::MapRoot>,
            Added<crate::assets::WorldCollider>,
            Added<NativeWorldRoot>,
            Added<NativeModelsRoot>,
            Added<SessionEntity>,
        )>,
    >,
    children: Query<&Children>,
) {
    for root in &roots {
        for entity in std::iter::once(root).chain(children.iter_descendants(root)) {
            commands
                .entity(entity)
                .try_insert((HideInHierarchy, EditorLocked, LEVEL_LAYER));
        }
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct LevelVisibility<'w, 's> {
    // A new tab can already have a level marker before it owns any draws.
    levels: Query<'w, 's, Entity, (With<LevelPreview>, With<PreviewOwner>)>,
    hierarchy: Query<
        'w,
        's,
        (
            Has<EditorHidden>,
            Option<&'static Visibility>,
            Option<&'static ChildOf>,
        ),
    >,
}

impl LevelVisibility<'_, '_> {
    // Sync runs before visibility propagation. Apply the same hierarchy
    // rules as Renzora's eye, which takes priority even over an explicitly
    // Visible child. Neither the scene camera nor the film is a child here.
    fn visible(&self) -> bool {
        let Ok(root) = self.levels.single() else {
            return false;
        };
        let mut current = Some(root);
        let mut inherited = Visibility::Inherited;
        while let Some(entity) = current {
            let Ok((hidden, visibility, parent)) = self.hierarchy.get(entity) else {
                return false;
            };
            if hidden {
                return false;
            }
            if inherited == Visibility::Inherited {
                inherited = visibility.copied().unwrap_or_default();
            }
            current = parent.map(ChildOf::parent);
        }
        inherited != Visibility::Hidden
    }
}

// The animated sky, water, particles and temporal lighting change even
// when no authored entity moves. The editor still gates hidden panels
// and pauses the viewport when the separate game window is running.
fn redraw_level(
    state: Res<State<GameState>>,
    levels: LevelVisibility,
    mut demand: ResMut<ViewportRedrawDemand>,
) {
    const REASON: &str = "Origins animated level";
    let visible = *state.get() == GameState::StartingSession && levels.visible();
    if visible && demand.continuous.is_none() {
        demand.continuous = Some(REASON);
    } else if !visible && demand.continuous == Some(REASON) {
        demand.continuous = None;
    }
}

#[derive(Component, Clone, Copy, ExtractComponent)]
#[extract_app(RenderApp)]
struct SavedOutput(ClearColorConfig, CameraOutputMode);

fn sync_viewport(
    mut commands: Commands,
    state: Res<State<GameState>>,
    map: Option<Res<crate::maps::MapId>>,
    levels: LevelVisibility,
    images: Res<Assets<Image>>,
    mut slots: Query<
        (
            Entity,
            Has<EditorCamera>,
            &Transform,
            &Projection,
            &RenderTarget,
            &mut Camera,
            Option<&SavedOutput>,
        ),
        With<ViewportCamera>,
    >,
    mut views: Query<
        (
            Entity,
            Has<GameCamera>,
            &mut Camera,
            &mut RenderTarget,
            &mut Transform,
            &mut Projection,
        ),
        (
            Without<ViewportCamera>,
            Or<(With<GameCamera>, With<GameUiCamera>)>,
        ),
    >,
) {
    let ready = *state.get() == GameState::StartingSession && levels.visible();
    let mut source = None;
    for (entity, focused, pose, projection, target, mut camera, output) in &mut slots {
        if ready
            && focused
            && camera.is_active
            && let Projection::Perspective(perspective) = projection
            && let Some(image) = target.as_image().and_then(|h| images.get(h))
            && image.size().min_element() >= 32
        {
            source = Some((pose, perspective.fov, target, image.size()));
            if output.is_none() {
                commands
                    .entity(entity)
                    .insert(SavedOutput(camera.clear_color, camera.output_mode));
                camera.clear_color = ClearColorConfig::Custom(Color::NONE);
                camera.output_mode = CameraOutputMode::Write {
                    blend_state: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    clear_color: ClearColorConfig::None,
                };
            }
        } else if let Some(output) = output {
            camera.clear_color = output.0;
            camera.output_mode = output.1;
            commands.entity(entity).remove::<SavedOutput>();
        }
    }
    for (entity, scene, mut camera, mut target, mut pose, mut projection) in &mut views {
        if camera.is_added() {
            commands.entity(entity).insert((
                HideInHierarchy,
                EditorLocked,
                IsolatedCamera,
                Persistent,
            ));
            if scene {
                commands.entity(entity).insert(LEVEL_LAYER);
            }
            camera.order = if scene { -4 } else { -3 };
        }
        if camera.is_active != source.is_some() {
            camera.is_active = source.is_some();
        }
        let Some((transform, fov, image, size)) = source else {
            // Both cameras persist between tabs. Let old viewport images drop.
            if target.as_image().is_some() {
                *target = RenderTarget::None { size: UVec2::ONE };
            }
            continue;
        };
        // Alpha8's camera_system watches projection and image events, but
        // switching to an existing target does not emit an image event.
        // Refresh both cameras before extraction, even if the FOV is unchanged.
        if target.as_image() != image.as_image() {
            *target = image.clone();
            projection.set_changed();
        } else if camera.physical_target_size() != Some(size) {
            projection.set_changed();
        }
        if scene {
            pose.set_if_neq(*transform);
            // A map change can reuse the same camera, target and FOV.
            let far =
                rendering::culling::cull_distance(map.as_deref().copied().unwrap_or_default())
                    * crate::assets::SOURCE_UNIT_METERS;
            if matches!(projection.as_ref(), Projection::Perspective(p) if p.fov != fov || p.far != far)
                && let Projection::Perspective(p) = projection.as_mut()
            {
                p.fov = fov;
                p.far = far;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focused_camera_drives_the_level_and_film_without_taking_over_the_window() {
        let mut app = App::new();
        app.insert_resource(State::new(GameState::StartingSession))
            .init_resource::<Assets<Image>>()
            .init_resource::<bevy::render::texture::ManualTextureViews>()
            .add_message::<bevy::window::WindowResized>()
            .add_message::<bevy::window::WindowCreated>()
            .add_message::<bevy::window::WindowScaleFactorChanged>()
            .add_message::<AssetEvent<Image>>()
            .add_systems(
                PostUpdate,
                (sync_viewport, bevy::render::camera::camera_system).chain(),
            );
        let world = app.world_mut();
        let level = world
            .spawn((LevelPreview, PreviewOwner, Visibility::Inherited))
            .id();
        let scene = world.spawn((Camera3d::default(), GameCamera)).id();
        let film = world.spawn((Camera2d, GameUiCamera)).id();
        let mut slots = Vec::new();
        for slot in 0..2 {
            let image = world
                .resource_mut::<Assets<Image>>()
                .add(Image::new_target_texture(
                    800 + slot as u32 * 37,
                    600 + slot as u32 * 9,
                    bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
                    None,
                ));
            let pose = Transform::from_xyz(10. * slot as f32, 1., 3.);
            let camera = world
                .spawn((
                    Camera3d::default(),
                    ViewportCamera(slot),
                    pose,
                    RenderTarget::Image(image.clone().into()),
                ))
                .id();
            slots.push((camera, image, pose));
        }
        app.update();
        assert!(!app.world().get::<Camera>(scene).unwrap().is_active);
        for (slot, image, pose) in &slots {
            app.world_mut().entity_mut(*slot).insert(EditorCamera);
            app.update();
            let world = app.world();
            for entity in [film, scene] {
                assert!(world.get::<Camera>(entity).unwrap().is_active);
                assert_eq!(
                    world.get::<Camera>(entity).unwrap().physical_target_size(),
                    Some(world.resource::<Assets<Image>>().get(image).unwrap().size())
                );
                assert!(world.get::<HideInHierarchy>(entity).is_some());
                assert_eq!(
                    world.get::<RenderTarget>(entity).unwrap().as_image(),
                    Some(image)
                );
            }
            assert_eq!(world.get::<Transform>(scene), Some(pose));
            assert!(world.get::<SavedOutput>(*slot).is_some());
            app.world_mut().entity_mut(*slot).remove::<EditorCamera>();
        }
        app.world_mut().entity_mut(slots[1].0).insert(EditorCamera);
        let parent = app.world_mut().spawn(EditorHidden).id();
        app.world_mut()
            .entity_mut(level)
            .insert((ChildOf(parent), Visibility::Visible));
        app.update();
        assert!(!app.world().get::<Camera>(scene).unwrap().is_active);
        app.world_mut().entity_mut(parent).remove::<EditorHidden>();
        app.update();
        assert!(app.world().get::<Camera>(scene).unwrap().is_active);
        for map in [crate::maps::MapId::DieRise, crate::maps::MapId::Origins] {
            app.insert_resource(map);
            app.update();
            let Projection::Perspective(p) = app.world().get::<Projection>(scene).unwrap() else {
                panic!("Native level preview needs a perspective projection");
            };
            assert_eq!(
                p.far,
                rendering::culling::cull_distance(map) * crate::assets::SOURCE_UNIT_METERS
            );
        }
        app.world_mut().entity_mut(level).insert(Visibility::Hidden);
        app.update();
        for entity in [film, scene] {
            assert!(!app.world().get::<Camera>(entity).unwrap().is_active);
            assert!(
                app.world()
                    .get::<RenderTarget>(entity)
                    .unwrap()
                    .as_image()
                    .is_none()
            );
        }
        app.world_mut()
            .entity_mut(level)
            .remove::<PreviewOwner>()
            .insert(Visibility::Inherited);
        app.update();
        assert!(!app.world().get::<Camera>(scene).unwrap().is_active);
        for (slot, _, _) in slots {
            assert!(app.world().get::<SavedOutput>(slot).is_none());
            assert!(matches!(
                app.world().get::<Camera>(slot).unwrap().clear_color,
                ClearColorConfig::Default
            ));
        }
    }

    #[test]
    fn generated_effects_stay_out_of_the_authored_scene() {
        let mut app = App::new();
        app.add_systems(PostUpdate, isolate_level);
        let world = app.world_mut();
        let emitter = world.spawn(SessionEntity).id();
        let particle = world.spawn(ChildOf(emitter)).id();
        let authored = world.spawn(Transform::default()).id();
        app.update();
        for entity in [emitter, particle] {
            assert!(app.world().get::<HideInHierarchy>(entity).is_some());
            assert_eq!(app.world().get::<RenderLayers>(entity), Some(&LEVEL_LAYER));
        }
        assert!(app.world().get::<HideInHierarchy>(authored).is_none());
    }
}
