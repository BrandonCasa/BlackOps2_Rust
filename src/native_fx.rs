mod cloud;
mod combat;
pub(crate) mod decal;
mod geometry;
mod impact;
mod light_mixer;
pub(crate) mod lighting;
mod map;
mod material;
pub(crate) mod shooting;
mod visuals;
use crate::rendering::native_effect::{
    EffectSource, NativeCloudObject, NativeEffectDraw, NativeEffectGeometry, NativeEffectMaterial,
    NativeEffectProgram, NativeEffectTransform, NativeOutdoorMap,
};
use crate::{GameState, assets::GameDefinition, gameplay::SessionEntity};
use bevy::{ecs::entity::EntityHashSet, math::Affine2, prelude::*};
pub(crate) use map::Exploders;
use serde::Deserialize;
use std::collections::BTreeMap;
#[derive(Clone, Copy, Deserialize)]
struct Range {
    base: f32,
    amplitude: f32,
}
impl Range {
    fn sample(self, random: f32) -> f32 {
        self.base + self.amplitude * random
    }
}
#[derive(Clone, Deserialize)]
struct VectorRange {
    base: [f32; 3],
    amplitude: [f32; 3],
}
impl VectorRange {
    fn sample(&self, seed: u64, catalog: &Catalog) -> Vec3 {
        native(std::array::from_fn(|i| {
            self.base[i] + self.amplitude[i] * channel(catalog, seed, i as i32 - 6)
        }))
    }
}
#[derive(Clone, Deserialize)]
struct VelocityFrame {
    total_delta: VectorRange,
    velocity: VectorRange,
}
impl VelocityFrame {
    fn motion(&self, next: &Self, t: f32, seed: u64, catalog: &Catalog) -> (Vec3, Vec3) {
        let velocity = self.velocity.sample(seed, catalog);
        let change = next.velocity.sample(seed, catalog) - velocity;
        (
            self.total_delta.sample(seed, catalog) + velocity * t + change * (0.5 * t * t),
            velocity + change * t,
        )
    }
}
#[derive(Clone, Deserialize)]
struct VelocitySample {
    local: VelocityFrame,
    world: VelocityFrame,
}
#[derive(Clone, Deserialize)]
struct VisualState {
    color_rgba8: [f32; 4],
    rotation_total: f32,
    size: [f32; 2],
    scale: f32,
}
#[derive(Clone, Deserialize)]
struct VisualSample {
    base: VisualState,
    amplitude: VisualState,
}
#[derive(Clone, Deserialize)]
struct Atlas {
    behavior: u32,
    column_bits: u32,
    row_bits: u32,
    fps: u32,
    index: u32,
    loop_count: u32,
    entry_count_and_range: u32,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(untagged)]
enum Spawn {
    Once { count: Range },
    Loop { count: u32, interval_ms: u32 },
}
#[derive(Clone, Deserialize)]
struct Visual {
    material: Option<String>,
    model: Option<String>,
    effect: Option<String>,
    sound: Option<String>,
    decal_materials: Option<[String; 2]>,
}
#[derive(Clone, Deserialize)]
struct TrailVertex {
    normal: [f32; 2],
    position: [f32; 2],
    texcoord: f32,
}
#[derive(Clone, Deserialize)]
struct Trail {
    vertices: Vec<TrailVertex>,
    indices: Vec<u32>,
    split_distance: f32,
    repeat_distance: f32,
    scroll_ms: f32,
}
#[derive(Clone, Copy, Deserialize)]
struct BillboardTrim {
    bottom_width: f32,
    top_width: f32,
}
impl BillboardTrim {
    fn widths(self) -> [f32; 2] {
        // Geometry indexes this pair by texture V. The top edge is V=0,
        // independent of how the sprite is turned in the world.
        [self.top_width, self.bottom_width]
    }
}
#[derive(Clone, Deserialize)]
struct Element {
    #[serde(rename = "type")]
    kind: u8,
    flags: i32,
    spawn: Spawn,
    delay_ms: Range,
    spawn_range: Range,
    fade_in_range: Range,
    fade_out_range: Range,
    life_ms: Range,
    origin: [Range; 3],
    angles: [Range; 3],
    angular_velocity: [Range; 3],
    #[serde(default)]
    rotation_axis: u32,
    initial_rotation: Range,
    gravity: Range,
    reflection: Range,
    offset_radius: Range,
    offset_height: Range,
    atlas: Atlas,
    velocity_samples: Vec<VelocitySample>,
    visual_samples: Vec<VisualSample>,
    visuals: Vec<Option<Visual>>,
    effect_attached: Option<String>,
    effect_emitted: Option<String>,
    effect_on_death: Option<String>,
    effect_on_impact: Option<String>,
    spawn_sound: Option<String>,
    emit_distance: Range,
    emit_distance_variance: Range,
    billboard_pivot: [f32; 2],
    billboard_trim: Option<BillboardTrim>,
    lighting_fraction: i8,
    alpha_fade_ms: u16,
    trail: Option<Trail>,
    cloud_density: Option<Range>,
}
impl Element {
    // A short one-shot can begin and end between samples. Show its first
    // sample once, without replaying old map particles or loop backlogs.
    fn sample_age(&self, age: f32, life: f32, delta: f32) -> Option<f32> {
        if age < life
            || self.kind > 9
            || self.effect_on_impact.is_some()
            || self.effect_on_death.is_some()
            || self.effect_emitted.is_some()
        {
            return Some(age);
        }
        (age < delta
            && life > 0.
            && matches!(self.spawn, Spawn::Once { .. })
            && matches!(self.kind, 0..=4 | 8))
        .then_some(0.)
    }

    fn follows_emitter(&self) -> bool {
        self.flags & 0xc0 == 0x80
    }

    // The continuous GPU flare loops emit a sprite per millisecond. Their
    // lifetime gives the size of a fixed stack attached to the emitter.
    fn continuous_flare(&self) -> bool {
        self.flags & 0x10000 != 0
            && matches!(self.spawn, Spawn::Loop { interval_ms: 1, count } if count == i32::MAX as u32)
    }
}
#[derive(Deserialize)]
struct SourceEffect {
    flags: u16,
    elements: Vec<Element>,
    looping_count: usize,
    looping_life_ms: f32,
    non_looping_life_ms: f32,
}
#[derive(Deserialize)]
struct SourceMaterial {}
#[derive(Resource, Deserialize)]
pub(crate) struct Catalog {
    effects: BTreeMap<String, SourceEffect>,
    materials: BTreeMap<String, SourceMaterial>,
    #[serde(default = "shooting::origins_tracers")]
    tracers: BTreeMap<String, shooting::TracerDefinition>,
    random_table: Vec<f32>,
    map_effects: Vec<map::MapEffect>,
    #[serde(flatten)]
    impacts: impact::ImpactEffects,
}
impl Catalog {
    pub(crate) fn contains(&self, name: &str) -> bool {
        self.effects.contains_key(name)
    }
}

#[derive(Component, Default)]
struct Emitter {
    name: String,
    elapsed: f32,
    retire_at: Option<f32>,
    next: Vec<f32>,
    counts: Vec<u32>,
    limits: Vec<u32>,
    seed: u64,
    start_ms: Option<u32>,
    previous: Option<Transform>,
    lighting: Vec3,
    trail_points: Vec<Option<Vec3>>,
    trail_distance: Vec<f32>,
    loop_models: Vec<(usize, Entity)>,
}
impl Emitter {
    fn advance(&mut self, delta: f32) {
        // An event starts now. Only a scheduled map effect or a moving trail
        // already has history on the frame it first reaches the renderer.
        if self.start_ms.is_some() || self.previous.is_some() {
            self.elapsed += delta;
        }
    }
}

#[derive(Component)]
struct Owned(Entity);
#[derive(Component)]
enum AttachedSource {
    Moving(Entity),
    Particle(Entity),
    FinalFrame,
}
#[derive(Component)]
#[relationship(relationship_target = EffectChildren)]
struct EffectParent(Entity);
#[derive(Component, Default)]
#[relationship_target(relationship = EffectParent)]
struct EffectChildren(Vec<Entity>);
#[derive(Component, Clone)]
struct Stopped;
// Extraction transfers the packed vertices to the render world.
struct Flare {
    first: u8,
    count: u8,
    alpha: u8,
}
#[derive(Component)]
struct Particle {
    element: usize,
    initial: Transform,
    age: f32,
    life: f32,
    random: f32,
    seed: u64,
    trail_start: Option<Vec3>,
    rotation: f32,
    atlas_start: u32,
    emitted_at: Vec3,
    emit_step: f32,
    collision_offset: Vec3,
    collision_velocity: Vec3,
    resting: bool,
    cloud: Option<cloud::State>,
    flare: Option<Flare>,
    visible: bool,
    launcher_haze: bool,
}
pub(crate) struct NativeFxPlugin;
impl Plugin for NativeFxPlugin {
    fn build(&self, app: &mut App) {
        shooting::install(app);
        combat::install(app);
        app.add_systems(
            OnEnter(GameState::Loading),
            load_catalog.after(crate::assets::begin_load),
        );
        install_map_effects(app, GameState::Playing);
    }
}

#[cfg(feature = "renzora")]
pub(crate) fn install_preview(app: &mut App) {
    app.add_systems(
        Update,
        load_catalog.run_if(resource_added::<crate::assets::LaunchOptions>),
    );
    install_map_effects(app, GameState::StartingSession);
}

#[cfg(feature = "renzora")]
pub(crate) fn release_preview(commands: &mut Commands) {
    commands.remove_resource::<light_mixer::Lights>();
    commands.remove_resource::<Catalog>();
    commands.remove_resource::<decal::Materials>();
    commands.remove_resource::<material::Materials>();
    commands.remove_resource::<cloud::Geometry>();
}

fn install_map_effects(app: &mut App, active: GameState) {
    app.init_resource::<Exploders>().add_systems(
        OnEnter(GameState::StartingSession),
        (
            crate::session::reset::<Exploders>.in_set(crate::session::SessionSetup::Prepare),
            map::spawn.in_set(crate::session::SessionSetup::World),
        ),
    );
    let effects = (
        light_mixer::update
            .run_if(resource_exists::<light_mixer::Lights>)
            .run_if(resource_exists::<lighting::Source>),
        map::activate,
        spawn,
        animate,
        decal::fade,
    )
        .chain()
        .run_if(in_state(active));
    #[cfg(feature = "renzora")]
    let effects = if active == GameState::StartingSession {
        effects.run_if(preview_camera_ready)
    } else {
        effects
    };
    app.add_systems(Update, effects);
    app.add_systems(
        PostUpdate,
        object_constants
            .after(bevy::camera::visibility::VisibilitySystems::MarkNewlyHiddenEntitiesInvisible)
            .after(bevy::camera::CameraUpdateSystems),
    );
}

// The editor can open a hidden map or an orthographic tab. Directional
// sprites need the native camera constants, first written in PostUpdate.
#[cfg(feature = "renzora")]
fn preview_camera_ready(
    cameras: Query<
        &Camera,
        (
            With<crate::rendering::GameCamera>,
            With<crate::rendering::native::NativeWorldScene>,
        ),
    >,
) -> bool {
    cameras.iter().any(|camera| camera.is_active)
}

#[cfg(all(test, feature = "renzora"))]
#[test]
fn preview_waits_for_native_camera_constants() {
    use bevy::ecs::system::RunSystemOnce;

    let mut world = World::new();
    world.spawn((Camera3d::default(), crate::rendering::GameCamera));
    assert!(!world.run_system_once(preview_camera_ready).unwrap());
}

fn load_catalog(
    mut commands: Commands,
    options: Res<crate::assets::LaunchOptions>,
    map: Res<crate::maps::MapId>,
    server: Res<AssetServer>,
    mut shaders: ResMut<Assets<Shader>>,
    mut materials: ResMut<Assets<NativeEffectMaterial>>,
    mut geometries: ResMut<Assets<NativeEffectGeometry>>,
) {
    let catalog: Catalog = crate::origins::read(&options.asset_root.join("fx_catalog.json"));
    if *map != crate::maps::MapId::Origins {
        commands.insert_resource(light_mixer::Lights::load(&options.asset_root));
    } else {
        commands.remove_resource::<light_mixer::Lights>();
    }
    catalog.impacts.validate();
    commands.insert_resource(decal::Materials::load(&options.asset_root, &catalog));
    commands.insert_resource(material::Materials::load(
        &options.asset_root,
        *map,
        catalog.materials.keys(),
        &server,
        &mut shaders,
        &mut materials,
    ));
    commands.insert_resource(catalog);
    commands.insert_resource(cloud::geometry(&mut geometries));
}

/// Stopping an effect leaves existing particles alive until expiry.
pub(crate) fn stop(commands: &mut Commands, entity: Entity) {
    commands.queue(move |world: &mut World| {
        if let Ok(mut effect) = world.get_entity_mut(entity)
            && effect.contains::<Emitter>()
        {
            effect.insert_recursive::<EffectChildren>(Stopped);
        }
    });
}

fn emit_child(
    commands: &mut Commands,
    name: impl Into<String>,
    pose: Transform,
    parent: Entity,
) -> Entity {
    commands
        .spawn((
            emitter_bundle(name.into(), pose, None),
            EffectParent(parent),
        ))
        .id()
}

pub(crate) fn emit(
    commands: &mut Commands,
    name: impl Into<String>,
    transform: Transform,
) -> Entity {
    commands
        .spawn(emitter_bundle(name.into(), transform, None))
        .id()
}

pub(crate) fn whos_who(commands: &mut Commands, position: Vec3, appearing: bool) {
    emit(
        commands,
        "weapon/quantum_bomb/fx_player_position_effect",
        Transform::from_translation(position),
    );
    crate::audio::emit(
        commands,
        if appearing {
            "evt_ww_appear"
        } else {
            "evt_ww_disappear"
        },
        crate::audio::SoundSource::World(position),
    );
}

fn emitter_bundle(mut name: String, pose: Transform, previous: Option<Transform>) -> impl Bundle {
    let prefix = name.len() - name.trim_start_matches(',').len();
    name.drain(..prefix);
    (
        SessionEntity,
        pose,
        Visibility::default(),
        Emitter {
            name,
            previous,
            ..default()
        },
    )
}

pub(crate) fn attach(
    commands: &mut Commands,
    name: impl Into<String>,
    owner: Entity,
    offset: Transform,
) -> Entity {
    commands
        .spawn((emitter_bundle(name.into(), offset, None), ChildOf(owner)))
        .id()
}

pub(crate) fn follow(
    commands: &mut Commands,
    name: &str,
    owner: Entity,
    origin: Transform,
) -> Entity {
    commands
        .spawn((
            emitter_bundle(name.to_owned(), origin, Some(origin)),
            AttachedSource::Moving(owner),
        ))
        .id()
}

pub(crate) fn finish_trail(commands: &mut Commands, entity: Entity, pose: Transform) {
    commands
        .entity(entity)
        .try_insert((pose, AttachedSource::FinalFrame));
}

fn native(v: [f32; 3]) -> Vec3 {
    Vec3::new(v[0], v[2], -v[1]) * 0.0254
}
fn oriented_rotation([pitch, yaw, roll]: [f32; 3]) -> Quat {
    Quat::from_rotation_y(yaw) * Quat::from_rotation_z(-pitch) * Quat::from_rotation_x(roll)
}
fn channel(catalog: &Catalog, seed: u64, offset: i32) -> f32 {
    catalog.random_table[(seed as i32 + 6 + offset) as usize]
}
fn integer_range(range: Range, catalog: &Catalog, seed: u64, offset: i32) -> f32 {
    let bits = channel(catalog, seed, offset).to_bits() & 0xffff;
    range.base + ((bits * (range.amplitude as u32 + 1)) >> 16) as f32
}

fn spawn(
    mut commands: Commands,
    time: Res<Time>,
    catalog: Res<Catalog>,
    mixer: Option<Res<crate::audio::Mixer>>,
    server: Res<AssetServer>,
    (materials, native_materials): (Res<material::Materials>, Res<Assets<NativeEffectMaterial>>),
    cloud_geometry: Res<cloud::Geometry>,
    outdoor: Option<Res<NativeOutdoorMap>>,
    (models, lighting, map, weather, cameras, fixtures): (
        Res<crate::rendering::model_lighting::ModelLightingSource>,
        Res<lighting::Source>,
        Res<crate::maps::MapId>,
        Option<Res<crate::environment::weather::Weather>>,
        Query<&GlobalTransform, With<crate::rendering::GameCamera>>,
        Query<(&GlobalTransform, &crate::rendering::hybrid::Fixture)>,
    ),
    mut geometries: ResMut<Assets<NativeEffectGeometry>>,
    mut decals: (
        Option<Res<decal::World>>,
        ResMut<decal::Materials>,
        ResMut<Assets<crate::rendering::native::NativeWorldMaterial>>,
        ResMut<Assets<crate::rendering::native::NativeWorldGeometry>>,
        Query<&GlobalTransform>,
    ),
    mut emitters: Query<(
        Entity,
        &mut Emitter,
        &Transform,
        Has<ChildOf>,
        Has<Stopped>,
        Option<&AttachedSource>,
        Has<shooting::ViewmodelFx>,
    )>,
    transforms: (bevy::transform::helper::TransformHelper, Query<&Transform>),
    particles: Query<&Owned>,
    mut occupied: Local<EntityHashSet>,
    mut births: Local<Vec<f32>>,
) {
    // Preview has no game mixer to consume sound requests from looping FX.
    let audio = mixer.is_some();
    let weather = weather
        .as_deref()
        .filter(|_| *map == crate::maps::MapId::Origins);
    occupied.clear();
    occupied.extend(particles.iter().map(|owner| owner.0));
    let eye = cameras.iter().next().map(GlobalTransform::translation);
    for (entity, mut emitter, local, parented, stopped, source, viewmodel) in &mut emitters {
        if stopped {
            if !occupied.contains(&entity) {
                commands.entity(entity).despawn();
            }
            continue;
        }
        if let Some(retire_at) = emitter.retire_at {
            emitter.elapsed += time.delta_secs();
            if emitter.elapsed >= retire_at && !occupied.contains(&entity) {
                commands.entity(entity).despawn();
            } else if parented && let Ok(pose) = transforms.0.compute_global_transform(entity) {
                emitter.previous = Some(pose.compute_transform());
            }
            continue;
        }
        let Some(effect) = catalog.effects.get(&emitter.name) else {
            panic!(
                "{}",
                format!(
                    "Required source effect definition missing: {}",
                    emitter.name
                ),
            );
        };
        // Transform propagation has yet to run for attached effects.
        let final_frame = matches!(source, Some(AttachedSource::FinalFrame));
        let parent = match source {
            Some(AttachedSource::Moving(owner) | AttachedSource::Particle(owner)) => {
                let Ok(owner) = transforms.1.get(*owner) else {
                    stop(&mut commands, entity);
                    continue;
                };
                let mut pose = local.with_translation(owner.translation);
                if matches!(source, Some(AttachedSource::Moving(_))) {
                    pose.rotation = owner.rotation;
                }
                pose
            }
            None if parented => transforms
                .0
                .compute_global_transform(entity)
                .expect("source FX transform hierarchy")
                .compute_transform(),
            _ => *local,
        };
        emitter.advance(time.delta_secs());
        if emitter.next.is_empty() {
            let traced_beam = emitter.name == "maps/zombie_tomb/fx_tomb_light_md"
                && fixtures
                    .iter()
                    .any(|(pose, fixture)| fixture.matches_beam(pose, parent.translation));
            if effect.flags & 1 != 0 {
                emitter.lighting = lighting.sample(&models, weather, parent.translation);
            }
            let start = time.elapsed_secs() - emitter.elapsed.min(0.);
            let start_ms = *emitter
                .start_ms
                .get_or_insert_with(|| (start * 1000.) as u32);
            emitter.seed = u64::from(
                (((start_ms.wrapping_mul(0x343fd).wrapping_add(0x269ec3)) >> 17) * 479) >> 15,
            );
            let start = emitter.previous.map(|pose| pose.translation);
            for e in &effect.elements {
                let delay = integer_range(e.delay_ms, &catalog, emitter.seed, 12) * 0.001;
                let limit = match e.spawn {
                    _ if traced_beam
                        && e.visuals
                            .iter()
                            .flatten()
                            .any(|v| v.material.as_deref() == Some("gfx_fxt_light_ray_spot")) =>
                    {
                        0
                    }
                    Spawn::Loop { count, .. } => count,
                    Spawn::Once { count } => {
                        integer_range(count, &catalog, emitter.seed, 13).max(0.) as u32
                    }
                };
                emitter.next.push(delay);
                emitter.counts.push(0);
                emitter.limits.push(limit);
                emitter.trail_points.push(start);
                emitter.trail_distance.push(0.);
            }
        }
        let camera_distance =
            eye.map(|eye| eye.distance_squared(parent.translation) / (0.0254 * 0.0254));
        for (i, e) in effect.elements.iter().enumerate() {
            // Near-camera refraction can sample outside the scene texture.
            if emitter
                .name
                .starts_with("maps/zombie_tomb/fx_tomb_perk_one_inch_punch")
                && camera_distance.is_some_and(|d| d < 64. * 64.)
                && e.visuals.iter().flatten().any(|v| {
                    v.material
                        .as_deref()
                        .is_some_and(|name| name.contains("fx_distortion"))
                })
            {
                emitter.counts[i] = emitter.limits[i];
                continue;
            }
            if emitter.elapsed < emitter.next[i] {
                continue;
            }
            let flare = e.continuous_flare();
            if !flare && e.kind != 5 && emitter.counts[i] >= emitter.limits[i] {
                continue;
            }
            let visible =
                camera_distance.is_none_or(|distance| in_spawn_range(e.spawn_range, distance));
            births.clear();
            if flare {
                if !visible || emitter.counts[i] != 0 {
                    continue;
                }
                emitter.counts[i] = 1;
                births.push(emitter.elapsed);
            } else {
                schedule_element(
                    &mut emitter,
                    effect,
                    e,
                    i,
                    parent,
                    time.delta_secs(),
                    &catalog,
                    final_frame,
                    &mut births,
                );
            }
            if !visible
                && e.effect_attached.is_none()
                && e.effect_emitted.is_none()
                && e.effect_on_death.is_none()
                && e.effect_on_impact.is_none()
                && e.kind != 12
            {
                continue;
            }
            let prior_count = emitter.counts[i] - births.len() as u32;
            for (birth_index, &born) in births.iter().enumerate() {
                let particle_seed = ((emitter.seed & 0xffff)
                    + (u64::from(prior_count + birth_index as u32) & 255) * 0x128
                    + (born * 1000.) as u64)
                    % 479;
                let life = integer_range(e.life_ms, &catalog, particle_seed, 11) * 0.001;
                let Some(age) = e.sample_age(emitter.elapsed - born, life, time.delta_secs())
                else {
                    continue;
                };
                let r = channel(&catalog, particle_seed, 17);
                let mut pose = parent;
                if e.kind == 5 {
                    if let Some(previous) = emitter.previous {
                        let phase = ((born - (emitter.elapsed - time.delta_secs()))
                            / time.delta_secs().max(f32::EPSILON))
                        .clamp(0., 1.);
                        pose.translation = previous.translation.lerp(parent.translation, phase);
                        pose.rotation = previous.rotation.slerp(parent.rotation, phase);
                    }
                }
                let mut position = native(std::array::from_fn(|axis| {
                    e.origin[axis].sample(channel(&catalog, particle_seed, axis as i32))
                }));
                match e.flags & 0x30 {
                    0 => {}
                    0x10 => {
                        let z = channel(&catalog, particle_seed, 4) * 2. - 1.;
                        let angle = channel(&catalog, particle_seed, 3) * std::f32::consts::TAU;
                        let radial = (1. - z * z).sqrt();
                        position += native([radial * angle.cos(), radial * angle.sin(), z])
                            * e.offset_radius.sample(channel(&catalog, particle_seed, 5));
                    }
                    _ => {
                        let radius = e.offset_radius.sample(channel(&catalog, particle_seed, 5));
                        let angle = channel(&catalog, particle_seed, 3) * std::f32::consts::TAU;
                        position += native([
                            radius * angle.cos(),
                            radius * angle.sin(),
                            e.offset_height.sample(channel(&catalog, particle_seed, 4)),
                        ]);
                    }
                }
                if viewmodel {
                    position *= parent.scale;
                }
                pose.translation += if e.flags & 2 != 0 {
                    parent.rotation * position
                } else {
                    position
                };
                let angles: [f32; 3] = std::array::from_fn(|axis| {
                    e.angles[axis].sample(channel(&catalog, particle_seed, 6 + axis as i32))
                });
                pose.rotation *= if e.kind == 7 && e.rotation_axis == 0xe000_0000 {
                    // Source Z maps to engine Y.
                    Quat::from_rotation_y(angles[2])
                } else if matches!(e.kind, 1 | 2) {
                    oriented_rotation(angles)
                } else {
                    Quat::from_euler(EulerRot::YXZ, -angles[1], angles[0], -angles[2])
                };
                if audio && let Some(alias) = &e.spawn_sound {
                    crate::audio::emit(
                        &mut commands,
                        alias.trim_start_matches(','),
                        crate::audio::SoundSource::World(pose.translation),
                    );
                }
                let visual = e
                    .visuals
                    .get(
                        (((channel(&catalog, particle_seed, 15).to_bits() & 0xffff) as u64
                            * e.visuals.len() as u64)
                            >> 16) as usize,
                    )
                    .and_then(Option::as_ref);
                if e.kind == 12 {
                    if let Some(name) = visual.and_then(|v| v.effect.as_ref()) {
                        let child = emit_child(&mut commands, name, pose, entity);
                        let age = emitter.elapsed - born - time.delta_secs();
                        let start_ms = emitter
                            .start_ms
                            .unwrap()
                            .wrapping_add((born * 1000.) as u32);
                        commands
                            .entity(child)
                            .entry::<Emitter>()
                            .and_modify(move |mut emitter| {
                                emitter.elapsed = age;
                                emitter.start_ms = Some(start_ms);
                            });
                    } else {
                        panic!(
                            "{}",
                            format!("Source runner has no effect: {}", emitter.name),
                        );
                    }
                    continue;
                }
                if e.kind == 10 {
                    if audio && let Some(alias) = visual.and_then(|v| v.sound.as_ref()) {
                        crate::audio::emit(
                            &mut commands,
                            alias.trim_start_matches(','),
                            crate::audio::SoundSource::World(pose.translation),
                        );
                    }
                    continue;
                }
                // Empty model rows can carry child events without submitting a
                // draw. Purely empty rows still consume their birth and sound.
                if e.kind == 7
                    && e.visuals.is_empty()
                    && e.effect_attached.is_none()
                    && e.effect_emitted.is_none()
                    && e.effect_on_death.is_none()
                    && e.effect_on_impact.is_none()
                {
                    continue;
                }
                let existing = emitter
                    .loop_models
                    .iter()
                    .find(|(index, _)| *index == i)
                    .map(|&(_, model)| model)
                    .filter(|&model| particles.contains(model));
                let particle_entity = existing.unwrap_or_else(|| {
                    commands
                        .spawn((SessionEntity, Owned(entity), pose, Visibility::default()))
                        .id()
                });
                occupied.insert(entity);
                let mut particle = Particle {
                    element: i,
                    initial: pose,
                    // Newly born particles also advance this frame.
                    age: age - time.delta_secs(),
                    life,
                    random: r,
                    rotation: e
                        .initial_rotation
                        .sample(channel(&catalog, particle_seed, 18)),
                    seed: particle_seed,
                    trail_start: None,
                    atlas_start: e.atlas.index,
                    emitted_at: pose.translation,
                    emit_step: (e.emit_distance.sample(channel(&catalog, particle_seed, 14))
                        + e.emit_distance_variance
                            .sample(channel(&catalog, particle_seed, 14)))
                        * 0.0254,
                    cloud: None,
                    flare: None,
                    visible,
                    launcher_haze: false,
                    collision_offset: Vec3::ZERO,
                    collision_velocity: Vec3::ZERO,
                    resting: false,
                };
                if !e.visuals.is_empty() && !matches!(e.kind, 6..=9) {
                    let entries = e.atlas.entry_count_and_range & 0x1ff;
                    particle.atlas_start = match e.atlas.behavior & 3 {
                        0 => e.atlas.index,
                        1 => {
                            (((channel(&catalog, particle_seed, 16).to_bits() & 0xffff) as u64
                                * u64::from(entries))
                                >> 16) as u32
                        }
                        2 => (prior_count + birth_index as u32) & (entries - 1),
                        _ => 0,
                    };
                }
                if e.kind == 8 {
                    commands
                        .entity(particle_entity)
                        .insert(crate::rendering::native_light::FxOmniLight::default());
                } else if e.kind == 9 {
                    panic!(
                        "Original FX {} element {i}: native FX light submission (005b7af0/005b7c80) and receiver shading are required before rendering type {}",
                        emitter.name, e.kind
                    );
                } else if e.kind == 7 && !e.visuals.is_empty() {
                    let Some(model) = visual.and_then(|v| v.model.as_ref()) else {
                        panic!(
                            "{}",
                            format!("Source model effect has no model: {}", emitter.name),
                        );
                    };
                    if !visible {
                        commands.entity(particle_entity).insert(Visibility::Hidden);
                    }
                    if existing.is_none() {
                        visuals::model(&mut commands, &server, particle_entity, model)
                            .unwrap_or_else(|error| panic!("{error}"));
                        // Asynchronous model setup can outlast the interval between births.
                        if e.visuals.len() == 1
                            && e.life_ms.amplitude == 0.
                            && e.effect_attached.is_none()
                            && e.effect_emitted.is_none()
                            && e.effect_on_death.is_none()
                            && e.effect_on_impact.is_none()
                            && matches!(e.spawn, Spawn::Loop { interval_ms, count }
                                if count > 1 && interval_ms as f32 == e.life_ms.base)
                        {
                            emitter.loop_models.retain(|(index, _)| *index != i);
                            emitter.loop_models.push((i, particle_entity));
                        }
                    }
                } else if !e.visuals.is_empty() {
                    let name = visual.and_then(|v| {
                        if e.kind == 11 {
                            v.decal_materials.as_ref().map(|pair| &pair[1])
                        } else {
                            v.material.as_ref()
                        }
                    });
                    let Some(name) = name else {
                        panic!(
                            "{}",
                            format!(
                                "Source effect type {} has no visual: {}",
                                e.kind, emitter.name
                            ),
                        );
                    };
                    if e.kind == 11 {
                        let (color, size, _, _) = self::visual(
                            e.visual_samples
                                .first()
                                .expect("Original mark visual sample"),
                            r,
                            particle_seed,
                            &catalog,
                        );
                        decal::spawn_world(
                            &mut commands,
                            particle_entity,
                            pose,
                            size.x,
                            particle.rotation,
                            color,
                            f32::from(e.alpha_fade_ms) * 0.001,
                            name,
                            decals.0.as_deref().expect("Original world decal receivers"),
                            &mut decals.1,
                            &server,
                            &mut decals.2,
                            &mut decals.3,
                            &decals.4,
                        );
                    } else {
                        let handle = materials.get(name).unwrap_or_else(|error| {
                            panic!("Original FX {} element {i}: {error}", emitter.name)
                        });
                        let native_material = native_materials
                            .get(&handle)
                            .expect("FX material was inserted during loading");
                        particle.launcher_haze = viewmodel
                            && e.kind == 0
                            && native_material.program.distortion()
                            && matches!(
                                emitter.name.as_str(),
                                "weapon/muzzleflashes/fx_at4_flash_world"
                                    | "weapon/muzzleflashes_zmb_ug/fx_zmb_muz_usrpg_3p"
                            );
                        if e.kind == 6 {
                            assert!(
                                !native_material.program.cloud_outdoor() || outdoor.is_some(),
                                "Original outdoor particle clouds require the world's outdoorImage and outdoorLookupMatrix"
                            );
                            assert!(
                                native_material.program.cloud(),
                                "Original cloud element requires its selected PARTICLECLOUD program"
                            );
                            particle.cloud = Some(cloud::State {
                                program: native_material.program,
                                size: Vec2::ZERO,
                                velocity: Vec3::ZERO,
                                color: [0.; 4],
                            });
                            let (first_index, index_count) =
                                cloud_range(e, &catalog, particle_seed);
                            commands.entity(particle_entity).insert((
                                bevy::camera::primitives::Aabb::from_min_max(
                                    Vec3::splat(-1.),
                                    Vec3::ONE,
                                ),
                                NativeEffectDraw {
                                    viewmodel: viewmodel && e.follows_emitter(),
                                    geometry: EffectSource::Mesh(cloud_geometry.0.clone()),
                                    material: handle,
                                    first_index,
                                    index_count,
                                    sort_center: pose.translation,
                                },
                            ));
                        } else {
                            assert!(
                                matches!(
                                    native_material.program,
                                    NativeEffectProgram::Source { .. }
                                ) || matches!(
                                    native_material.program,
                                    NativeEffectProgram::Zfeather
                                        | NativeEffectProgram::ZfeatherDissolve
                                        | NativeEffectProgram::SimpleFog
                                        | NativeEffectProgram::SimpleFogDissolve
                                        | NativeEffectProgram::Additive
                                        | NativeEffectProgram::AdditiveFeather
                                        | NativeEffectProgram::LocalAdditiveFeather
                                        | NativeEffectProgram::OutdoorFeather
                                        | NativeEffectProgram::OutdoorFogFeather
                                        | NativeEffectProgram::SimpleFeather
                                        | NativeEffectProgram::EyeFeather
                                        | NativeEffectProgram::EyeAdditive
                                        | NativeEffectProgram::SimpleAdditive
                                        | NativeEffectProgram::EyeLocalAdditive
                                        | NativeEffectProgram::EyeLocalFeather
                                        | NativeEffectProgram::FogLocalFeather
                                        | NativeEffectProgram::EyeFogFeather
                                ),
                                "Original sprite element requires its selected packed particle program"
                            );
                            if native_material.program.outdoor() {
                                assert!(
                                    outdoor.is_some(),
                                    "Original outdoor-feather FX requires the world's outdoorImage and outdoorLookupMatrix"
                                );
                            }
                            if e.kind == 5 {
                                if e.trail.is_none() {
                                    panic!(
                                        "{}",
                                        format!(
                                            "Required source trail geometry missing: {}",
                                            emitter.name
                                        ),
                                    );
                                };
                                let start = emitter.trail_points[i].unwrap_or(pose.translation);
                                emitter.trail_points[i] = Some(pose.translation);
                                particle.trail_start = Some(start);
                            }
                            // Out-of-range particles can still drive child effects.
                            if visible {
                                let (geometry, bounds, index_count) = if native_material
                                    .program
                                    .superflare()
                                {
                                    assert!(e.flags & 0x10000 != 0, "Missing flare sprite data");
                                    commands
                                        .entity(particle_entity)
                                        .insert(bevy::camera::visibility::NoFrustumCulling);
                                    let (first, count) = match e.spawn {
                                        _ if e.continuous_flare() => (0, e.life_ms.base as u8),
                                        Spawn::Loop { interval_ms, .. } if interval_ms > 0 => {
                                            let total = (e.life_ms.base as u32)
                                                .div_ceil(interval_ms)
                                                .max(1);
                                            (((prior_count + birth_index as u32) % total) as u8, 1)
                                        }
                                        _ => (0, 1),
                                    };
                                    let start = emitter.start_ms.expect("Flare start time") as i32;
                                    particle.flare = Some(Flare {
                                        first,
                                        count,
                                        alpha: 255,
                                    });
                                    let (mesh, bounds, count) = geometry::flare(
                                        first,
                                        count,
                                        emitter.seed as u8,
                                        start as f32 * 0.001,
                                        255,
                                    );
                                    (EffectSource::Mesh(geometries.add(mesh)), bounds, count)
                                } else {
                                    let (vertices, bounds) = geometry::quad(
                                        pose,
                                        pose.rotation * Vec3::Z,
                                        [127, 127, 127, 255],
                                        Affine2::IDENTITY,
                                        e.billboard_trim
                                            .expect("billboard source trim is required")
                                            .widths(),
                                    );
                                    (EffectSource::Sprite(vertices), bounds, 6)
                                };
                                commands.entity(particle_entity).insert((
                                    bounds,
                                    NativeEffectDraw {
                                        viewmodel: viewmodel && e.follows_emitter(),
                                        geometry,
                                        material: handle,
                                        first_index: 0,
                                        index_count,
                                        sort_center: pose.translation,
                                    },
                                ));
                            }
                        }
                    }
                }
                if e.follows_emitter() {
                    particle.initial.translation -= parent.translation;
                    // Keep socket-relative offsets and directions through turns.
                    if parented {
                        let inverse = parent.rotation.inverse();
                        particle.initial.translation = inverse * particle.initial.translation;
                        particle.initial.rotation = inverse * particle.initial.rotation;
                    }
                    if e.effect_emitted.is_some()
                        && let Some(previous) = emitter.previous
                    {
                        let offset = particle.initial.translation;
                        particle.emitted_at = previous.translation
                            + if parented {
                                previous.rotation * offset
                            } else {
                                offset
                            };
                    }
                }
                commands.entity(particle_entity).insert(particle);
                if let Some(child) = &e.effect_attached {
                    let attached = emit_child(&mut commands, child, pose, entity);
                    commands
                        .entity(attached)
                        .insert(AttachedSource::Particle(particle_entity));
                }
            }
        }
        emitter.previous = Some(parent);
        if final_frame {
            emitter.retire_at = Some(0.);
            continue;
        }
        let finished = effect.elements.iter().enumerate().all(|(i, element)| {
            if element.kind == 5 && i < effect.looping_count && effect.looping_life_ms > 0. {
                return emitter.elapsed >= effect.looping_life_ms * 0.001;
            }
            emitter.counts[i] >= emitter.limits[i]
                || (i < effect.looping_count
                    && effect.looping_life_ms > 0.
                    && emitter.next[i] > effect.looping_life_ms * 0.001)
        });
        if finished {
            let retire_at = effect.non_looping_life_ms * 0.001;
            if emitter.elapsed >= retire_at && !occupied.contains(&entity) {
                commands.entity(entity).despawn();
            } else {
                emitter.retire_at = Some(retire_at);
            }
        }
    }
}
fn schedule_element(
    emitter: &mut Emitter,
    effect: &SourceEffect,
    element: &Element,
    index: usize,
    current: Transform,
    delta: f32,
    catalog: &Catalog,
    final_frame: bool,
    births: &mut Vec<f32>,
) {
    if element.kind == 5 {
        let Some(trail) = &element.trail else {
            return;
        };
        let Some(previous) = emitter.previous else {
            births.push(emitter.elapsed);
            emitter.counts[index] += 1;
            return;
        };
        let distance = previous.translation.distance(current.translation);
        let step = trail.split_distance * 0.0254;
        if step <= 0. || distance <= 0. {
            return;
        }
        let from = emitter.trail_distance[index];
        let to = from + distance;
        let mut crossing = (from / step).floor() * step + step;
        while crossing <= to {
            births.push(emitter.elapsed - delta + delta * (crossing - from) / distance);
            crossing += step;
        }
        if final_frame && to - (crossing - step) > f32::EPSILON {
            births.push(emitter.elapsed);
        }
        emitter.counts[index] += births.len() as u32;
        emitter.trail_distance[index] = to;
        return;
    }
    let gap = emitter.elapsed - emitter.next[index];
    if gap > 0.128
        && let Spawn::Loop { interval_ms, .. } = element.spawn
        && interval_ms > 0
    {
        let life = max_element_life(element, false, catalog, gap * 1000., &mut Vec::new()) * 0.001;
        let cutoff = emitter.elapsed - life - 0.001;
        let step = interval_ms as f32 * 0.001;
        let skip = ((cutoff - emitter.next[index]) / step).ceil().max(0.) as u32;
        let skip = skip.min(emitter.limits[index] - emitter.counts[index]);
        emitter.counts[index] += skip;
        emitter.next[index] += skip as f32 * step;
    }
    while emitter.next[index] <= emitter.elapsed && emitter.counts[index] < emitter.limits[index] {
        if index < effect.looping_count
            && effect.looping_life_ms > 0.
            && emitter.next[index] > effect.looping_life_ms * 0.001
        {
            break;
        }
        births.push(emitter.next[index]);
        emitter.counts[index] += 1;
        emitter.next[index] += match element.spawn {
            Spawn::Loop { interval_ms, .. } => interval_ms as f32 * 0.001,
            _ => 0.,
        };
        if matches!(element.spawn, Spawn::Loop { interval_ms: 0, .. }) {
            break;
        }
    }
}

fn in_spawn_range(range: Range, distance_squared: f32) -> bool {
    range.amplitude == 0.
        || (range.base * range.base <= distance_squared
            && distance_squared <= (range.base + range.amplitude).powi(2))
}

fn max_element_life(
    element: &Element,
    include_loops: bool,
    catalog: &Catalog,
    cap: f32,
    stack: &mut Vec<String>,
) -> f32 {
    if element.kind == 5 {
        return cap;
    }
    let mut life = element.delay_ms.base
        + element.delay_ms.amplitude
        + element.life_ms.base
        + element.life_ms.amplitude;
    if include_loops && let Spawn::Loop { count, interval_ms } = element.spawn {
        life += count.saturating_sub(1) as f32 * interval_ms as f32;
    }
    if life >= cap {
        return cap;
    }
    let own_life = life;
    let children = element
        .visuals
        .iter()
        .flatten()
        .filter_map(|v| v.effect.as_ref())
        .map(|name| (name, 0.))
        .chain(
            [
                &element.effect_on_impact,
                &element.effect_on_death,
                &element.effect_emitted,
                &element.effect_attached,
            ]
            .into_iter()
            .flatten()
            .map(|name| (name, own_life)),
        );
    for (name, offset) in children {
        if stack.contains(name) {
            return cap;
        }
        stack.push(name.clone());
        for child in &catalog.effects[name.trim_start_matches(',')].elements {
            life = life.max(offset + max_element_life(child, true, catalog, cap, stack));
            if life >= cap {
                stack.pop();
                return cap;
            }
        }
        stack.pop();
    }
    life
}
fn indices(length: usize, age: f32) -> (usize, usize, f32) {
    let f = age.clamp(0., 1.) * length.saturating_sub(1) as f32;
    let a = f.floor() as usize;
    (a, (a + 1).min(length.saturating_sub(1)), f.fract())
}

fn cloud_range(element: &Element, catalog: &Catalog, seed: u64) -> (u32, u32) {
    let count = integer_range(
        element
            .cloud_density
            .expect("original cloud density is required"),
        catalog,
        seed,
        23,
    )
    .clamp(1., 1024.) as u32;
    let selection = channel(catalog, seed, 23).to_bits() & 0xffff;
    let start = ((1025 - count) * selection) >> 16;
    let distribution = if element.flags & (1 << 22) != 0 {
        1024
    } else {
        0
    };
    ((start + distribution) * 6, count * 6)
}

fn distance_fade(element: &Element, distance: f32) -> f32 {
    let falling = |range: Range| (1. - (distance - range.base) / range.amplitude).clamp(0., 1.);
    let first = if element.fade_in_range.amplitude == 0. {
        1.
    } else {
        falling(element.fade_in_range)
    };
    let second = if element.fade_out_range.amplitude == 0. {
        1.
    } else {
        1. - falling(element.fade_out_range)
    };
    first.min(second)
}

fn launcher_refraction(mut color: [f32; 4], depth: f32, radius: f32) -> [f32; 4] {
    // The distortion shader uses red and green for the two UV offsets.
    // Fading alpha instead would overlay a second, fully displaced image.
    if radius > 0. && depth < radius {
        let scale = (depth.max(0.) / radius).powi(2);
        color[0] *= scale;
        color[1] *= scale;
    }
    color
}

fn visual(s: &VisualSample, r: f32, seed: u64, catalog: &Catalog) -> ([f32; 4], Vec2, f32, f32) {
    (
        std::array::from_fn(|i| {
            s.base.color_rgba8[i] + r * (s.amplitude.color_rgba8[i] - s.base.color_rgba8[i])
        }),
        Vec2::from_array(std::array::from_fn(|i| {
            s.base.size[i] + channel(catalog, seed, 20 + i as i32) * s.amplitude.size[i]
        })),
        s.base.rotation_total + channel(catalog, seed, 19) * s.amplitude.rotation_total,
        s.base.scale + channel(catalog, seed, 22) * s.amplitude.scale,
    )
}
fn atlas_transform(atlas: &Atlas, start: u32, age: f32, life: f32) -> Result<Affine2, String> {
    let entries = atlas.entry_count_and_range & 0x1ff;
    if entries == 1 {
        return Ok(Affine2::IDENTITY);
    }
    let range = if atlas.behavior & 3 == 3 {
        atlas.entry_count_and_range >> 9
    } else {
        entries
    };
    let advance = if atlas.behavior & 4 != 0 {
        (age / life * range as f32) as u32
    } else {
        atlas.fps * (age * 1000.) as u32 / 1000
    };
    let mut frame = start + advance;
    if atlas.behavior & 8 != 0 && frame >= atlas.loop_count * range {
        frame = range - 1;
    }
    if atlas.behavior & 3 == 3 {
        frame = frame + atlas.index - (frame / range) * range;
    }
    frame &= entries - 1;
    let columns = 1u32 << atlas.column_bits;
    let rows = 1u32 << atlas.row_bits;
    Ok(Affine2::from_scale_angle_translation(
        Vec2::new(1. / columns as f32, 1. / rows as f32),
        0.,
        Vec2::new(
            (frame & (columns - 1)) as f32 / columns as f32,
            (frame >> atlas.column_bits) as f32 / rows as f32,
        ),
    ))
}
// Distance-based emitters (including Ray Gun rings) measure travel in the
// contact frame. A turning deck must not keep producing rings after impact.
fn trail_emissions(
    start: Vec3,
    mut end: Transform,
    spacing: f32,
    frame: Option<&shooting::MountedShot>,
) -> impl Iterator<Item = Transform> {
    assert!(
        spacing > 0.,
        "Source emitted effect has invalid distance interval"
    );
    if let Some(frame) = frame {
        end.translation = frame.fixed_point(end.translation);
        end.rotation = frame.rotation().inverse() * end.rotation;
    }
    let path = end.translation - start;
    let distance = path.length();
    let count = (distance / spacing) as u32;
    let step = path * (spacing / distance.max(spacing));
    (1..=count).map(move |i| end.with_translation(start + step * i as f32))
}

fn animate(
    mut commands: Commands,
    time: Res<Time>,
    catalog: Res<Catalog>,
    map: Res<crate::maps::MapId>,
    mut geometries: ResMut<Assets<NativeEffectGeometry>>,
    collision: avian3d::prelude::SpatialQuery,
    world_contents: Query<&crate::assets::WorldContents>,
    emitters: Query<(
        &Emitter,
        Has<Stopped>,
        Has<ChildOf>,
        Option<&shooting::MountedShot>,
    )>,
    cameras: Query<
        (&Transform, &crate::rendering::native::NativeWorldScene),
        (With<crate::rendering::GameCamera>, Without<Particle>),
    >,
    mut particles: Query<(
        Entity,
        &Owned,
        &mut Particle,
        &mut Transform,
        Option<&mut NativeEffectDraw>,
        Option<&mut bevy::camera::primitives::Aabb>,
        Option<&mut crate::rendering::native_light::FxOmniLight>,
    )>,
) {
    let view = cameras.iter().next();
    let exposure = view.map_or(1., |(_, scene)| scene.hdr_control0.x);
    let camera = view.map(|(pose, _)| *pose);
    for (entity, owner, mut p, mut transform, draw, bounds, light) in &mut particles {
        let Ok((emitter, stopped, parented, frame)) = emitters.get(owner.0) else {
            commands.entity(entity).try_despawn();
            continue;
        };
        let e = &catalog.effects[&emitter.name].elements[p.element];
        if e.continuous_flare() && !stopped && emitter.retire_at.is_none() {
            p.age = 0.;
        } else {
            p.age += time.delta_secs();
        }
        if p.age >= p.life {
            if let Some(child) = &e.effect_on_death {
                emit_child(&mut commands, child, *transform, owner.0);
            }
            commands.entity(entity).try_despawn();
            continue;
        }
        if e.kind == 11 {
            continue;
        }
        let normalized = p.age / p.life;
        let mut initial = p.initial;
        if let Some(frame) = frame {
            initial.translation = if e.follows_emitter() {
                frame.rotation() * initial.translation
            } else {
                frame.point(initial.translation)
            };
            initial.rotation = frame.rotation() * initial.rotation;
        } else if parented
            && e.follows_emitter()
            && let Some(parent) = emitter.previous
        {
            initial.translation = parent.rotation * initial.translation;
            initial.rotation = parent.rotation * initial.rotation;
        }
        let mut displacement = Vec3::ZERO;
        let mut direction = Vec3::ZERO;
        if !e.velocity_samples.is_empty() {
            let (a, b, t) = indices(e.velocity_samples.len(), normalized);
            let a = &e.velocity_samples[a];
            let b = &e.velocity_samples[b];
            // Velocity tables already include the interval scale.
            let step = p.life * 1000.;
            let (local_delta, local_velocity) = a.local.motion(&b.local, t, p.seed, &catalog);
            let (world_delta, world_velocity) = a.world.motion(&b.world, t, p.seed, &catalog);
            displacement = (initial.rotation * local_delta + world_delta) * step;
            direction = initial.rotation * local_velocity + world_velocity;
        }
        let mut pose = *transform;
        let previous_position = pose.translation;
        if e.follows_emitter() {
            let Some(parent) = emitter.previous else {
                continue;
            };
            let origin = frame.map_or(parent.translation, |f| f.point(parent.translation));
            displacement = displacement * p.initial.scale + origin;
        }
        pose.translation = initial.translation + displacement;
        let gravity = e.gravity.sample(channel(&catalog, p.seed, 9)) * 20.32;
        pose.translation.y -= gravity * p.age * p.age * 0.5;
        let uncollided_position = pose.translation;
        let collision_velocity = p.collision_velocity;
        p.collision_offset += collision_velocity * time.delta_secs();
        pose.translation += p.collision_offset;
        if p.resting {
            pose.translation = previous_position;
        }
        if e.flags & 0x200 != 0 && !p.resting {
            let travel = pose.translation - previous_position;
            if let Ok(ray) = Dir3::new(travel) {
                let mask = if e.flags & 0x4000 != 0 {
                    0x2c11
                } else {
                    0x2811
                };
                let filter = avian3d::prelude::SpatialQueryFilter::default();
                if let Some(hit) = collision.cast_ray_predicate(
                    previous_position,
                    ray,
                    travel.length(),
                    true,
                    &filter,
                    &|target| {
                        world_contents
                            .get(target)
                            .is_ok_and(|contents| contents.0 & mask != 0)
                    },
                ) {
                    let mut impact = pose;
                    impact.translation = previous_position + *ray * hit.distance;
                    let velocity_scale =
                        1000. * e.velocity_samples.len().saturating_sub(1).max(1) as f32;
                    let base_velocity = direction * velocity_scale - Vec3::Y * (gravity * p.age);
                    let incoming = base_velocity + p.collision_velocity;
                    if (e.flags & 0x400 != 0
                        || incoming.length_squared() > crate::assets::SOURCE_UNIT_METERS.powi(2))
                        && let Some(child) = &e.effect_on_impact
                    {
                        // Sprite poses face the camera, including invisible carriers
                        // such as the Sliquifier's falling drops. Project child marks
                        // from the collision normal just like direct weapon impacts.
                        if *map != crate::maps::MapId::Origins
                            && catalog.effects[child.trim_start_matches(',')]
                                .elements
                                .iter()
                                .any(|element| element.kind == 11)
                        {
                            impact = catalog.explosion_pose(impact.translation, hit.normal);
                        }
                        emit_child(&mut commands, child, impact, owner.0);
                    }
                    if e.flags & 0x400 != 0 {
                        if let Some(child) = &e.effect_on_death {
                            emit_child(&mut commands, child, impact, owner.0);
                        }
                        commands.entity(entity).try_despawn();
                        continue;
                    }
                    let reflected = incoming.reflect(hit.normal)
                        * e.reflection.sample(channel(&catalog, p.seed, 10));
                    let remaining = time.delta_secs() * (1. - hit.distance / travel.length());
                    pose.translation =
                        impact.translation + hit.normal * 0.001 + reflected * remaining;
                    p.collision_offset = pose.translation - uncollided_position;
                    p.collision_velocity = reflected - base_velocity;
                    p.resting = hit.normal.y > 0.7
                        && reflected.length_squared() <= crate::assets::SOURCE_UNIT_METERS.powi(2);
                }
            }
        }
        if let Some(child) = &e.effect_emitted {
            // Invisible drivers carry a source basis. Their prior frame's
            // billboard rotation and size do not belong to the child effects.
            let end = if e.visuals.is_empty() && e.follows_emitter() {
                initial.with_translation(pose.translation)
            } else {
                pose
            };
            for emitted in trail_emissions(p.emitted_at, end, p.emit_step, frame) {
                p.emitted_at = emitted.translation;
                let emitted = emit_child(&mut commands, child, emitted, owner.0);
                if let Some(frame) = frame {
                    commands.entity(emitted).insert(*frame);
                }
            }
        }
        let (mut color, mut size, mut rotation, mut scale) = ([255.; 4], Vec2::ONE, p.rotation, 1.);
        if !e.visual_samples.is_empty() {
            let (a, b, t) = indices(e.visual_samples.len(), normalized);
            let a = visual(&e.visual_samples[a], p.random, p.seed, &catalog);
            let b = visual(&e.visual_samples[b], p.random, p.seed, &catalog);
            color = std::array::from_fn(|i| a.0[i] + (b.0[i] - a.0[i]) * t);
            size = a.1.lerp(b.1, t);
            rotation += (a.2 + (b.2 - a.2) * t) * p.life * 1000.;
            scale = a.3 + (b.3 - a.3) * t;
        }
        if let Some(mut light) = light {
            transform.set_if_neq(pose);
            let fade = camera.map_or(1., |camera| {
                distance_fade(e, camera.translation.distance(pose.translation) / 0.0254)
            });
            color[3] *= fade;
            *light = crate::rendering::native_light::FxOmniLight::evaluate(
                if p.visible && fade > 0.015686275 {
                    size.x
                } else {
                    0.
                },
                color,
                e.flags & 0x800 != 0,
            );
            continue;
        }
        pose.scale = p.initial.scale * Vec3::new(size.x.abs() * 0.0508, size.y.abs() * 0.0508, 1.);
        let angular: [f32; 3] = std::array::from_fn(|i| {
            e.angular_velocity[i].sample(channel(&catalog, p.seed, i as i32 - 3)) * p.age * 1000.
        });
        if e.kind == 3 {
            pose.rotation = Quat::IDENTITY;
            pose.scale = Vec3::ONE;
        } else if e.kind == 6 {
            pose.rotation = initial.rotation
                * Quat::from_euler(EulerRot::YXZ, -angular[1], angular[0], -angular[2]);
        } else if matches!(e.kind, 1 | 2) {
            // Both oriented and rotated sprites face source +X. Our quads face +Z.
            pose.rotation = initial.rotation
                * oriented_rotation(angular)
                * Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)
                * Quat::from_rotation_z(rotation);
        } else if e.kind == 7 {
            pose.rotation = initial.rotation
                * Quat::from_euler(
                    EulerRot::YXZ,
                    -angular[1],
                    angular[0],
                    -angular[2] + rotation,
                );
        } else if let Some(camera) = camera {
            let facing = if e.kind == 4 {
                geometry::line_rotation(direction, camera.translation - pose.translation)
                    .unwrap_or(camera.rotation)
            } else {
                camera.rotation
            };
            pose.rotation = facing * Quat::from_rotation_z(rotation);
        }
        if matches!(e.kind, 0..=2 | 4) && e.flags & 0x200000 != 0 {
            let pivot = pose.rotation
                * Vec3::new(
                    e.billboard_pivot[0] * size.x * 0.0254,
                    -e.billboard_pivot[1] * size.y * 0.0254,
                    0.,
                );
            pose.translation += pivot;
        }
        if e.kind == 5 {
            pose.rotation = initial.rotation;
            pose.scale = p.initial.scale;
        }
        if e.kind == 7 {
            pose.scale = p.initial.scale * scale;
        } else if e.kind == 6 && draw.is_some() {
            pose.scale = p.initial.scale * (scale * 0.0254);
        }
        transform.set_if_neq(pose);
        let Some(mut draw) = draw else {
            continue;
        };
        if e.kind == 6 {
            let seed = p.seed;
            let age = p.age;
            let state = p
                .cloud
                .as_mut()
                .expect("cloud source program validated at birth");
            state.size = size;
            state.velocity =
                direction * (1000. * e.velocity_samples.len().saturating_sub(1).max(1) as f32);
            state.velocity.y -= e.gravity.sample(channel(&catalog, seed, 9)) * age * 20.32;
            state.color = color;
            let fade = camera.map_or(1., |camera| {
                distance_fade(e, camera.translation.distance(pose.translation) / 0.0254)
            });
            state.color[3] *= fade;
            let (first_index, index_count) = cloud_range(e, &catalog, seed);
            draw.first_index = first_index;
            let alpha = state.color[3].clamp(0., 255.) as u8;
            let threshold = if e.flags & 0x40000 != 0 { 0 } else { 6 };
            draw.index_count =
                if !p.visible || scale == 0. || fade <= 0.015686275 || alpha <= threshold {
                    0
                } else {
                    index_count
                };
            draw.sort_center = pose.translation;
            if let Some(mut bounds) = bounds {
                let extent = if scale == 0. {
                    1.
                } else {
                    1. + size.abs().max_element() / scale.abs()
                };
                *bounds = bevy::camera::primitives::Aabb::from_min_max(
                    Vec3::splat(-extent),
                    Vec3::splat(extent),
                );
            }
            continue;
        }
        let mut uv = match atlas_transform(&e.atlas, p.atlas_start, p.age, p.life) {
            Ok(uv) => uv,
            Err(error) => {
                panic!("{}", error);
            }
        };
        if let Some(trail) = &e.trail {
            if trail.scroll_ms != 0. {
                uv.translation.x -= p.age * 1000. / trail.scroll_ms;
            }
        }
        color[3] *= camera.map_or(1., |camera| {
            distance_fade(e, camera.translation.distance(pose.translation) / 0.0254)
        });
        if p.launcher_haze
            && let Some(camera) = camera
        {
            let depth = (pose.translation - camera.translation).dot(*camera.forward());
            let radius = 0.5 * pose.scale.truncate().abs().max_element();
            color = launcher_refraction(color, depth, radius);
        }
        let color = lighting::pack(color, e.lighting_fraction as u8, emitter.lighting, exposure);
        if let Some(flare) = &mut p.flare {
            draw.sort_center = pose.translation;
            draw.index_count = if color[3] == 0 {
                0
            } else {
                u32::from(flare.count) * 6
            };
            if color[3] > 0 && flare.alpha != color[3] {
                flare.alpha = color[3];
                let start = emitter.start_ms.expect("Flare start time") as i32;
                let (mesh, _, _) = geometry::flare(
                    flare.first,
                    flare.count,
                    emitter.seed as u8,
                    start as f32 * 0.001,
                    flare.alpha,
                );
                draw.geometry.set_mesh(&mut geometries, mesh);
            }
            continue;
        }
        let (updated_bounds, index_count) = if e.kind == 5 {
            let start = p.trail_start.expect("trail start recorded at birth");
            geometry::trail(
                e.trail.as_ref().expect("trail source validated at birth"),
                initial,
                frame.map_or(start, |f| f.point(start)),
                camera.map_or(initial.translation, |camera| camera.translation),
                size,
                rotation,
                color,
                uv,
            )
            .map(|(mesh, bounds, count)| {
                draw.geometry.set_mesh(&mut geometries, mesh);
                (bounds, count)
            })
        } else {
            let sprite = if e.kind == 3 {
                let camera = camera.expect("original directional sprite requires the game camera");
                let size = if e.flags & 0x8000 != 0 {
                    size * p.initial.scale.truncate()
                } else {
                    size
                };
                geometry::directional(
                    pose.translation,
                    camera.translation,
                    direction,
                    size,
                    rotation,
                    color,
                    uv,
                    e.billboard_trim
                        .expect("billboard source trim is required")
                        .widths(),
                    if e.flags & 0x200000 != 0 {
                        Vec2::from_array(e.billboard_pivot)
                    } else {
                        Vec2::ZERO
                    },
                )
            } else {
                Ok(geometry::quad(
                    pose,
                    pose.rotation * Vec3::Z,
                    color,
                    uv,
                    e.billboard_trim
                        .expect("billboard source trim is required")
                        .widths(),
                ))
            };
            sprite.map(|(vertices, bounds)| {
                draw.geometry = EffectSource::Sprite(vertices);
                (bounds, 6)
            })
        }
        .unwrap_or_else(|error| {
            panic!(
                "Original FX {} element {}: {error}",
                emitter.name, p.element
            )
        });
        draw.index_count = index_count;
        draw.sort_center = pose.translation;
        if let Some(mut bounds) = bounds {
            *bounds = updated_bounds;
        }
    }
}

fn object_constants(
    mut commands: Commands,
    materials: Res<Assets<NativeEffectMaterial>>,
    cameras: Query<Ref<GlobalTransform>, With<crate::rendering::GameCamera>>,
    mut particles: Query<
        (
            Entity,
            Ref<GlobalTransform>,
            Ref<ViewVisibility>,
            Option<&Particle>,
            &NativeEffectDraw,
            Option<&mut NativeEffectTransform>,
            Option<&mut NativeCloudObject>,
        ),
        With<NativeEffectDraw>,
    >,
    mut previous_eye: Local<Option<Vec3>>,
    outdoor: Option<Res<NativeOutdoorMap>>,
) {
    let Ok(camera) = cameras.single() else {
        return;
    };
    let eye = camera.translation();
    let eye_changed = *previous_eye != Some(eye);
    *previous_eye = Some(eye);
    let source_from_bevy = crate::rendering::world::source_frame().inverse();
    let to_eye = source_from_bevy * Mat4::from_translation(-eye);
    for (entity, transform, visible, particle, draw, constants, cloud_constants) in &mut particles {
        if !visible.get() {
            continue;
        }
        if let Some(state) = particle.and_then(|particle| particle.cloud.as_ref()) {
            let updated = cloud::constants(&transform, &camera, outdoor.as_deref(), state);
            if let Some(mut constants) = cloud_constants {
                *constants = updated;
            } else {
                commands.entity(entity).insert(updated);
            }
            continue;
        }
        let needs_outdoor = materials
            .get(&draw.material)
            .expect("particle owns its native material")
            .program
            .outdoor();
        if !eye_changed
            && !visible.is_changed()
            && !(needs_outdoor && camera.is_changed())
            && !transform.is_changed()
            && !(needs_outdoor && outdoor.as_ref().is_some_and(|map| map.is_changed()))
            && constants.is_some()
        {
            continue;
        }
        let input_world = Mat4::from_translation(transform.translation())
            * crate::rendering::world::source_frame();
        let matrix = to_eye * input_world;
        let outdoor_matrix = if needs_outdoor {
            let map = outdoor
                .as_ref()
                .expect("outdoor-feather source inputs are required");
            let lookup = Mat4::from_cols_array_2d(&map.lookup_rows.map(|row| row.to_array()));
            let bias =
                source_from_bevy.transform_vector3(camera.rotation() * Vec3::Z * (32. * 0.0254));
            lookup * Mat4::from_translation(bias) * source_from_bevy * input_world
        } else {
            Mat4::ZERO
        };
        let updated = NativeEffectTransform {
            world_rows: std::array::from_fn(|i| matrix.row(i)),
            outdoor_rows: std::array::from_fn(|i| outdoor_matrix.row(i)),
        };
        if let Some(mut constants) = constants {
            *constants = updated;
        } else {
            commands.entity(entity).insert(updated);
        }
    }
}

#[cfg(test)]
mod timing_tests {
    use super::*;

    #[test]
    fn launcher_heat_scales_only_the_near_camera_uv_offsets() {
        let color = [80., 40., 255., 24.];
        assert_eq!(launcher_refraction(color, 25., 50.), [20., 10., 255., 24.]);
        assert_eq!(launcher_refraction(color, 90., 50.), color);
        assert_eq!(launcher_refraction(color, -25., 75.), [0., 0., 255., 24.]);
        assert_eq!(launcher_refraction(color, 0., 0.), color);
    }

    #[test]
    fn the_first_sample_is_now_unless_the_effect_has_history() {
        for delta in [1. / 120., 1. / 60., 1. / 30., 0.1] {
            let mut shot = Emitter::default();
            shot.advance(delta);
            assert_eq!(shot.elapsed, 0.);
            shot.start_ms = Some(0);
            shot.advance(delta);
            assert_eq!(shot.elapsed, delta);

            let mut map = Emitter {
                elapsed: -0.5,
                start_ms: Some(500),
                ..default()
            };
            map.advance(delta);
            assert_eq!(map.elapsed, delta - 0.5);
            let mut trail = Emitter {
                previous: Some(Transform::IDENTITY),
                ..default()
            };
            trail.advance(delta);
            assert_eq!(trail.elapsed, delta);
        }
    }

    #[test]
    fn short_flashes_sample_once_when_a_frame_crosses_their_entire_lifetime() {
        let catalog: Catalog =
            crate::origins::read(std::path::Path::new("gameplay/origins/fx_catalog.json"));
        let flash = &catalog.effects["weapon/muzzleflashes/fx_muz_lg_gas_flash_1p"];
        for delta in [1. / 120., 1. / 60., 1. / 30., 0.1] {
            for e in &flash.elements {
                let life = e.life_ms.base * 0.001;
                for delay in 0..=e.delay_ms.amplitude as u32 {
                    let born = (e.delay_ms.base + delay as f32) * 0.001;
                    let first = if born == 0. { 0. } else { delta };
                    let age = e.sample_age(first - born, life, delta).unwrap();
                    assert!((0. ..life).contains(&age));
                    assert_eq!(e.sample_age(1., life, delta), None);
                }
            }
        }
        let trail = &catalog.effects["maps/zombie_tomb/fx_tomb_beacon_trail"];
        let line = trail.elements.iter().find(|e| e.kind == 5).unwrap();
        let mut emitter = Emitter {
            previous: Some(Transform::IDENTITY),
            next: vec![0.],
            counts: vec![0],
            trail_distance: vec![0.],
            ..default()
        };
        emitter.advance(0.1);
        let mut births = Vec::new();
        schedule_element(
            &mut emitter,
            trail,
            line,
            0,
            Transform::from_xyz(1., 0., 0.),
            0.1,
            &catalog,
            true,
            &mut births,
        );
        assert_eq!(births, [0.1]);
    }
}
