use super::VolumeDefinition;
use crate::{assets::GameDefinition, player::Player};
use avian3d::prelude::*;
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

pub const TRIGGER_LAYER: u32 = 8;

#[derive(Clone, Deserialize)]
pub struct TriggerDefinition {
    pub id: String,
    pub position: [f32; 3],
    #[serde(default)]
    pub target_position: Option<[f32; 3]>,
    pub source: BTreeMap<String, String>,
    pub shape: TriggerShape,
}

#[derive(Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TriggerShape {
    Convex {
        volumes: Vec<VolumeDefinition>,
    },
    Cylinder {
        radius: f32,
        height: f32,
    },
    Brush {
        rotation: [f32; 4],
        volumes: Vec<VolumeDefinition>,
        triangle_shapes: Vec<super::brushes::TriangleShape>,
    },
}

impl TriggerDefinition {
    fn audio_sensor(&self) -> bool {
        self.source.get("targetname").is_some_and(|name| {
            matches!(
                name.as_str(),
                "sndBG" | "sndCaptureZone" | "ambient_package"
            )
        })
    }

    pub fn removed_at_spawn(&self) -> bool {
        self.source
            .get("classname")
            .is_some_and(|class| matches!(class.as_str(), "trigger_multiple" | "trigger_once"))
            && self
                .source
                .get("spawnflags")
                .and_then(|flags| flags.parse::<u32>().ok())
                .is_some_and(|flags| flags & 0x80 != 0)
            && !self.audio_sensor()
    }
    /// Map triggers must stay on the trigger layer. A default-layer
    /// collider would stop the bullet before it reached later targets.
    pub(crate) fn spawn<'a>(&self, commands: &'a mut Commands) -> Option<EntityCommands<'a>> {
        if self.removed_at_spawn() {
            return None;
        }
        let mut entity = commands.spawn((
            MapTrigger(self.id.clone()),
            crate::gameplay::SessionEntity,
            self.collider()?,
            Sensor,
            CollisionLayers::new(TRIGGER_LAYER, LayerMask::NONE),
            self.transform(),
            TriggerState::from_definition(self),
        ));
        if let Some(sensor) = SoundSensor::from_trigger(self) {
            entity.insert(sensor);
        }
        if let Some(volume) = crate::panzer::FlameVolume::from_trigger(self) {
            entity.insert(volume);
        }
        if self
            .source
            .get("classname")
            .is_some_and(|class| class == "trigger_damage")
        {
            entity.insert(super::support::DamageTriggerState::from_source(
                &self.source,
            ));
        }
        Some(entity)
    }

    pub fn collider(&self) -> Option<Collider> {
        match &self.shape {
            TriggerShape::Brush {
                volumes,
                triangle_shapes,
                ..
            } => super::brushes::compound(volumes, triangle_shapes),
            TriggerShape::Convex { volumes } => super::brushes::compound(volumes, &[]),
            TriggerShape::Cylinder { radius, height }
                if !radius.is_finite() || !height.is_finite() || *radius <= 0. || *height <= 0. =>
            {
                None
            }
            TriggerShape::Cylinder { radius, height } => Some(Collider::compound(vec![(
                Vec3::Y * height * 0.5,
                Quat::IDENTITY,
                Collider::cylinder(*radius, *height),
            )])),
        }
    }
    pub fn transform(&self) -> Transform {
        let rotation = match &self.shape {
            TriggerShape::Brush { rotation, .. } => Quat::from_array(*rotation),
            _ => Quat::IDENTITY,
        };
        Transform::from_translation(Vec3::from_array(self.position)).with_rotation(rotation)
    }
    pub fn interior_points(&self) -> Vec<Vec3> {
        let origin = Vec3::from_array(self.position);
        match &self.shape {
            TriggerShape::Brush {
                volumes,
                triangle_shapes,
                ..
            } => {
                let pose = self.transform();
                volumes
                    .iter()
                    .filter_map(volume_center)
                    .map(|center| pose.transform_point(center))
                    .chain(triangle_shapes.iter().flat_map(|shape| {
                        shape.indices.iter().filter_map(move |&indices| {
                            let [a, b, c] = shape.face(indices)?;
                            Some(pose.transform_point((a + b + c) / 3.))
                        })
                    }))
                    .collect()
            }
            TriggerShape::Convex { volumes } => volumes
                .iter()
                .filter_map(volume_center)
                .map(|center| origin + center)
                .collect(),
            TriggerShape::Cylinder { height, .. } => vec![origin + Vec3::Y * height * 0.5],
        }
    }
    pub fn outside_point(&self) -> Vec3 {
        let max =
            match &self.shape {
                TriggerShape::Brush {
                    volumes,
                    triangle_shapes,
                    ..
                } => {
                    let rotation = self.transform().rotation;
                    volumes
                        .iter()
                        .flat_map(|volume| {
                            volume
                                .vertices
                                .iter()
                                .map(move |vertex| rotation * (volume.position + *vertex))
                        })
                        .chain(triangle_shapes.iter().flat_map(|shape| {
                            shape.vertices.iter().map(|vertex| rotation * *vertex)
                        }))
                        .reduce(Vec3::max)
                        .unwrap_or_default()
                }
                TriggerShape::Convex { volumes } => volumes
                    .iter()
                    .flat_map(|v| v.vertices.iter().map(|p| v.position + *p))
                    .reduce(Vec3::max)
                    .unwrap_or_default(),
                TriggerShape::Cylinder { radius, height } => Vec3::new(*radius, *height, *radius),
            };
        Vec3::from_array(self.position) + max + Vec3::splat(0.1)
    }
}

fn volume_center(volume: &VolumeDefinition) -> Option<Vec3> {
    let vertices = &volume.vertices;
    (!vertices.is_empty())
        .then(|| volume.position + vertices.iter().sum::<Vec3>() / vertices.len() as f32)
}

#[derive(Component)]
pub struct MapTrigger(pub String);

pub(crate) type ActiveVolumes<'w, 's> = Query<'w, 's, (&'static MapTrigger, &'static TriggerState)>;

pub(crate) fn active_target(
    game: &GameDefinition,
    volumes: &ActiveVolumes,
    entity: Entity,
    name: &str,
) -> bool {
    volumes.get(entity).is_ok_and(|(volume, state)| {
        state.enabled
            && game
                .environment
                .trigger(&volume.0)
                .and_then(|trigger| trigger.source.get("targetname"))
                .is_some_and(|target| target == name)
    })
}

pub(crate) fn in_volume(
    game: &GameDefinition,
    volumes: &ActiveVolumes,
    spatial: &SpatialQuery,
    shape: &Collider,
    position: Vec3,
    rotation: Quat,
    name: &str,
) -> bool {
    super::any_overlap(
        spatial,
        shape,
        position,
        rotation,
        &SpatialQueryFilter::from_mask(TRIGGER_LAYER),
        |e| active_target(game, volumes, e, name),
    )
}

/// Parse passive audio sensors once, when their source trigger is spawned.
#[derive(Component)]
pub(crate) enum SoundSensor {
    Room(AmbientRoom),
    Capture,
    Background(String),
}

pub(crate) struct AmbientRoom {
    pub name: Option<String>,
    pub priority: u32,
    pub indoor: bool,
}

impl SoundSensor {
    pub(super) fn from_trigger(trigger: &TriggerDefinition) -> Option<Self> {
        let source = &trigger.source;
        match source.get("targetname")?.as_str() {
            "ambient_package" => Some(Self::Room(AmbientRoom {
                name: source.get("script_ambientroom").cloned(),
                priority: source
                    .get("script_ambientpriority")
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(99),
                indoor: source
                    .get("script_noteworthy")
                    .is_some_and(|s| s == "indoor"),
            })),
            "sndCaptureZone" => Some(Self::Capture),
            "sndBG" => Some(Self::Background(source.get("script_sound")?.clone())),
            _ => None,
        }
    }

    pub(super) fn room(&self) -> Option<&AmbientRoom> {
        match self {
            Self::Room(room) => Some(room),
            _ => None,
        }
    }
}

/// Share one ordered overlap scan between weather, room tone and scripted music.
#[derive(Resource, Default)]
pub(crate) struct ListenerContacts(pub Vec<Entity>);

impl ListenerContacts {
    pub(crate) fn rooms<'a>(
        &'a self,
        sensors: &'a Query<&SoundSensor>,
    ) -> impl Iterator<Item = &'a AmbientRoom> {
        self.0.iter().filter_map(|&id| sensors.get(id).ok()?.room())
    }
}

pub(crate) fn scan_listener(
    mut contacts: ResMut<ListenerContacts>,
    player: Query<(&Transform, &Collider), With<Player>>,
    spatial: SpatialQuery,
    sensors: Query<(), With<SoundSensor>>,
) {
    contacts.0.clear();
    let Ok((pose, collider)) = player.single() else {
        return;
    };
    spatial.shape_intersections_callback(
        collider,
        pose.translation,
        pose.rotation,
        &SpatialQueryFilter::from_mask(TRIGGER_LAYER),
        |entity| {
            if sensors.contains(entity) {
                contacts.0.push(entity);
            }
            true
        },
    );
}

pub(super) fn spawn(
    mut commands: Commands,
    game: Res<GameDefinition>,
    existing: Query<(), With<MapTrigger>>,
) {
    if !existing.is_empty() {
        return;
    }
    let mut ids = TriggerEntities::default();
    for trigger in &game.environment.triggers {
        if trigger
            .source
            .get("script_noteworthy")
            .is_some_and(|n| n == "player_volume")
        {
            continue;
        }
        if game
            .environment
            .crafting_benches
            .iter()
            .any(|bench| bench.source_trigger == trigger.id && bench.delete_source)
        {
            continue;
        }
        if let Some(mut entity) = trigger.spawn(&mut commands) {
            ids.0.entry(trigger.id.clone()).or_insert(entity.id());
            entity.insert(Name::new(trigger.id.clone()));
            if let Some(owner) = game
                .environment
                .ownership
                .iter()
                .find(|o| o.id == trigger.id)
            {
                entity.insert(owner.owner);
                if owner.shootable {
                    entity.insert(super::support::ShootableEnvironment);
                }
            }
            if let Some(boundary) = super::hazards::boundary(trigger) {
                entity.insert(boundary);
            }
        }
    }
    commands.insert_resource(ids);
}

/// Authored IDs are stable within one session. Consumers still query the
/// entity, since individual triggers can be consumed or detached from the map.
#[derive(Resource, Default)]
pub(crate) struct TriggerEntities(std::collections::HashMap<String, Entity>);

impl TriggerEntities {
    pub fn get(&self, id: &str) -> Option<Entity> {
        self.0.get(id).copied()
    }
}

#[test]
fn ambient_rooms_spawn_as_passive_sensors_for_weather_and_reverb() {
    let game = crate::test_support::GAME.clone();
    let mut rooms: BTreeSet<_> = game
        .environment
        .triggers
        .iter()
        .filter(|t| {
            t.source
                .get("targetname")
                .is_some_and(|n| n == "ambient_package")
        })
        .map(|t| t.id.clone())
        .collect();
    assert!(!rooms.is_empty());
    let mut app = App::new();
    app.insert_resource(game).add_systems(Startup, spawn);
    app.update();
    let world = app.world_mut();
    for (trigger, state, room) in world
        .query_filtered::<(&MapTrigger, &TriggerState, Option<&SoundSensor>), With<Sensor>>()
        .iter(world)
    {
        if rooms.remove(&trigger.0) {
            assert!(matches!(room, Some(SoundSensor::Room(_))));
            assert!(state.enabled);
            assert!(!state.automatic);
            assert!(!state.accepts_player(0));
        }
    }
    assert!(rooms.is_empty(), "missing ambient rooms: {rooms:?}");
}

pub(crate) type TriggerSites<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static MapTrigger,
        &'static Collider,
        &'static Transform,
        &'static TriggerState,
    ),
>;

#[derive(Component, Clone, Debug)]
pub struct TriggerActor {
    pub contact_mask: u32,
    pub client_index: Option<u32>,
    pub team: Option<u8>,
    pub touch_callback: bool,
}
impl Default for TriggerActor {
    fn default() -> Self {
        Self {
            contact_mask: 0x40000000,
            client_index: Some(0),
            team: None,
            touch_callback: false,
        }
    }
}
impl TriggerActor {
    pub fn sentient() -> Self {
        Self {
            contact_mask: 0x001c0000,
            client_index: None,
            team: None,
            touch_callback: true,
        }
    }
}

#[derive(Component, Clone, Debug)]
pub struct TriggerState {
    pub enabled: bool,
    pub contents: u32,
    pub spawnflags: u32,
    pub excluded_clients: BTreeSet<u32>,
    pub team: Option<u8>,
    pub team_inverted: bool,
    pub automatic: bool,
    pub touch_callback: bool,
    pub look_at: bool,
    pub delete_on_activation: bool,
}
impl TriggerState {
    pub fn from_definition(definition: &TriggerDefinition) -> Self {
        let class = definition
            .source
            .get("classname")
            .map(String::as_str)
            .unwrap_or("");
        let mut spawnflags = definition
            .source
            .get("spawnflags")
            .and_then(|flags| flags.parse::<u32>().ok())
            .unwrap_or(0);
        let client_sensor = spawnflags & 0x80 != 0 && definition.audio_sensor();
        let automatic = !client_sensor
            && matches!(
                class,
                "trigger_multiple" | "trigger_once" | "trigger_box" | "trigger_radius"
            );
        if automatic
            && (class == "trigger_once"
                || definition
                    .source
                    .get("wait")
                    .and_then(|wait| wait.parse::<f32>().ok())
                    .is_some_and(|wait| wait <= 0.))
        {
            spawnflags |= 0x40;
        }
        if class == "trigger_damage"
            && definition
                .source
                .get("wait")
                .and_then(|wait| wait.parse::<f32>().ok())
                .is_some_and(|wait| wait <= 0.)
        {
            spawnflags |= 0x200;
        }
        let contents = if automatic {
            contact_contents(spawnflags)
                | if matches!(class, "trigger_box" | "trigger_radius") {
                    0x200000
                } else {
                    0
                }
        } else if class == "trigger_box_use" {
            contact_contents(spawnflags) | 0x200000
        } else if matches!(
            class,
            "trigger_use" | "trigger_use_touch" | "trigger_radius_use"
        ) {
            0x200000
        } else if class == "trigger_lookat" {
            0x20000000
        } else if class == "trigger_damage" {
            0x405c0008
        } else {
            0
        };
        Self {
            enabled: !definition.removed_at_spawn(),
            contents,
            spawnflags,
            excluded_clients: BTreeSet::new(),
            team: definition
                .source
                .get("teamnum")
                .and_then(|team| team.parse::<u8>().ok()),
            team_inverted: false,
            automatic,
            touch_callback: automatic,
            look_at: class == "trigger_lookat",
            delete_on_activation: automatic && spawnflags & 0x40 != 0,
        }
    }
    pub(crate) fn accepts_use(&self, mode: i32) -> bool {
        self.accepts_actor(
            &TriggerActor {
                contact_mask: 0x200000,
                ..default()
            },
            Some(mode),
        )
    }
    pub fn accepts_player(&self, mode: i32) -> bool {
        self.accepts_actor(&TriggerActor::default(), Some(mode))
    }
    pub fn accepts_contact(&self, actor: &TriggerActor, mode: Option<i32>) -> bool {
        (self.touch_callback || actor.touch_callback) && self.accepts_actor(actor, mode)
    }
    pub fn accepts_actor(&self, actor: &TriggerActor, mode: Option<i32>) -> bool {
        self.enabled
            && self.contents & actor.contact_mask != 0
            && mode.is_none_or(|mode| mode < 2 || matches!(mode, 7..=9))
            && actor
                .client_index
                .is_none_or(|client| !self.excluded_clients.contains(&client))
            && actor
                .team
                .zip(self.team)
                .is_none_or(|(actor, trigger)| (actor == trigger) != self.team_inverted)
    }
}

pub fn contact_contents(flags: u32) -> u32 {
    (if flags & 8 == 0 { 0x40000000 } else { 0 })
        | (if flags & 1 != 0 { 0x40000 } else { 0 })
        | (if flags & 2 != 0 { 0x80000 } else { 0 })
        | (if flags & 4 != 0 { 0x100000 } else { 0 })
        | (if flags & 16 != 0 { 8 } else { 0 })
}

#[derive(Component)]
#[relationship(relationship_target = OwnedTriggers)]
pub struct OwnedTrigger(pub Entity);

#[derive(Component, Default)]
#[relationship_target(relationship = OwnedTrigger, linked_spawn)]
pub struct OwnedTriggers(Vec<Entity>);

pub fn spawn_owned(
    commands: &mut Commands,
    definition: &TriggerDefinition,
    owner: Entity,
    category: super::support::EnvironmentOwner,
) -> Option<Entity> {
    let mut entity = definition.spawn(commands)?;
    entity.insert((OwnedTrigger(owner), category));
    Some(entity.id())
}

#[derive(EntityEvent, Clone, Copy, Debug)]
pub struct TriggerActivated {
    #[event_target]
    pub trigger: Entity,
    pub activator: Entity,
}
#[derive(EntityEvent, Clone, Copy, Debug)]
pub struct TriggerTouched {
    #[event_target]
    pub trigger: Entity,
    pub activator: Entity,
}
#[derive(Clone, Copy)]
struct PendingTrigger {
    trigger: Entity,
    activator: Entity,
    delete: bool,
}
#[derive(Resource, Default)]
pub struct TriggerQueue {
    pending: Vec<PendingTrigger>,
    immediate: Vec<PendingTrigger>,
    deletions: BTreeSet<Entity>,
}
impl TriggerQueue {
    pub fn push(&mut self, trigger: Entity, activator: Entity) {
        self.enqueue(trigger, activator, false, false);
    }
    pub fn push_once(&mut self, trigger: Entity, activator: Entity) {
        self.enqueue(trigger, activator, true, false);
    }
    pub fn push_and_delete(&mut self, trigger: Entity, activator: Entity) {
        self.enqueue(trigger, activator, false, true);
    }
    fn enqueue(&mut self, trigger: Entity, activator: Entity, wait_delete: bool, delete: bool) {
        let event = PendingTrigger {
            trigger,
            activator,
            delete,
        };
        if wait_delete {
            self.deletions.insert(trigger);
        }
        if self.pending.len() == 256 {
            self.immediate.push(event);
        } else {
            self.pending.push(event);
        }
    }
}

#[derive(Clone, Copy)]
struct CollectedContact {
    pending: PendingTrigger,
    automatic: bool,
    delete_at_resume: bool,
}

fn overlapping_contacts(
    spatial: SpatialQuery,
    actors: Query<
        (
            Entity,
            &Transform,
            &Collider,
            &TriggerActor,
            Option<&crate::access::TriggerClientMode>,
        ),
        Without<ColliderDisabled>,
    >,
    triggers: Query<&TriggerState, Without<ColliderDisabled>>,
) -> Vec<CollectedContact> {
    let mut contacts = Vec::new();
    let filter = SpatialQueryFilter::from_mask(TRIGGER_LAYER);
    for (activator, pose, shape, actor, mode) in &actors {
        spatial.shape_intersections_callback(
            shape,
            pose.translation,
            pose.rotation,
            &filter,
            |trigger| {
                if trigger != activator
                    && let Ok(state) = triggers.get(trigger)
                    && state.accepts_contact(actor, mode.map(|mode| mode.0))
                {
                    contacts.push(CollectedContact {
                        pending: PendingTrigger {
                            trigger,
                            activator,
                            delete: false,
                        },
                        automatic: state.automatic,
                        delete_at_resume: state.delete_on_activation,
                    });
                }
                true
            },
        );
    }
    contacts
}

fn process_contact(world: &mut World, contact: CollectedContact) {
    let pending = contact.pending;
    if world.get_entity(pending.trigger).is_err() || world.get_entity(pending.activator).is_err() {
        return;
    }
    world.trigger(TriggerTouched {
        trigger: pending.trigger,
        activator: pending.activator,
    });
    world.trigger(TriggerTouched {
        trigger: pending.activator,
        activator: pending.trigger,
    });
    if !contact.automatic {
        return;
    }
    if world.resource::<TriggerQueue>().pending.len() == 256 {
        deliver(world, pending);
        world.flush();
    } else {
        world.resource_mut::<TriggerQueue>().pending.push(pending);
    }
    if contact.delete_at_resume {
        world
            .resource_mut::<TriggerQueue>()
            .deletions
            .insert(pending.trigger);
    }
}

pub(crate) fn contacts(world: &mut World) {
    let contacts = world
        .run_system_cached(overlapping_contacts)
        .expect("Trigger overlap system failed");
    for contact in contacts {
        process_contact(world, contact);
    }
}

const LOOK_MASK: u32 = 0x2280e803;
const LOOK_RANGE: f32 = 15000. * 0.0254;

fn first_look_target<'a>(
    origin: Vec3,
    direction: Dir3,
    candidates: impl Iterator<Item = (Entity, &'a Collider, &'a Transform, &'a TriggerState)>,
) -> Option<(Entity, f32)> {
    let (entity, distance, look_at) = candidates
        .filter_map(|(entity, shape, pose, state)| {
            if !state.enabled || state.contents & LOOK_MASK == 0 {
                return None;
            }
            shape
                .cast_ray(
                    pose.translation,
                    pose.rotation,
                    origin,
                    *direction,
                    LOOK_RANGE,
                    true,
                )
                .map(|(distance, _)| (entity, distance, state.look_at))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    look_at.then_some((entity, distance))
}

fn look(
    spatial: SpatialQuery,
    players: Query<(Entity, &Transform, &Player)>,
    triggers: Query<(Entity, &Collider, &Transform, &TriggerState), Without<ColliderDisabled>>,
    mut queue: ResMut<TriggerQueue>,
) {
    for (activator, pose, player) in &players {
        let eye = pose.translation + Vec3::Y * (player.eye_height - player.height * 0.5);
        let direction =
            Dir3::new(Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.) * Vec3::NEG_Z)
                .expect("Player view direction is invalid");
        let Some((trigger, distance)) = first_look_target(eye, direction, triggers.iter()) else {
            continue;
        };
        let blocker = spatial.cast_ray_predicate(
            eye,
            direction,
            distance,
            true,
            &SpatialQueryFilter::from_mask(1u32 | super::brushes::BRUSH_LAYER),
            &|entity| entity != activator,
        );
        if blocker.is_none_or(|hit| distance <= hit.distance) {
            queue.push(trigger, activator);
        }
    }
}

fn deliver(world: &mut World, pending: PendingTrigger) {
    if world.get_entity(pending.trigger).is_err() || world.get_entity(pending.activator).is_err() {
        return;
    }
    world.trigger(TriggerActivated {
        trigger: pending.trigger,
        activator: pending.activator,
    });
    if pending.delete {
        world.commands().entity(pending.trigger).try_despawn();
    }
}

pub(super) fn dispatch(world: &mut World) {
    let mut queue = std::mem::take(&mut *world.resource_mut::<TriggerQueue>());
    for pending in queue.immediate.drain(..) {
        deliver(world, pending);
        world.flush();
    }
    loop {
        let mut delivered = BTreeSet::new();
        let mut index = 0;
        while index < queue.pending.len() {
            let pending = queue.pending[index];
            if world.get_entity(pending.trigger).is_err()
                || world.get_entity(pending.activator).is_err()
            {
                queue.pending.swap_remove(index);
            } else if delivered.insert(pending.trigger) {
                queue.pending.swap_remove(index);
                deliver(world, pending);
            } else {
                index += 1;
            }
        }
        world.flush();
        queue.deletions.extend(std::mem::take(
            &mut world.resource_mut::<TriggerQueue>().deletions,
        ));
        for entity in std::mem::take(&mut queue.deletions) {
            if world.get_entity(entity).is_ok() {
                world.despawn(entity);
            }
        }
        world.flush();
        if queue.pending.is_empty() {
            break;
        }
    }
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<TriggerEntities>()
        .init_resource::<ListenerContacts>()
        .add_systems(
            FixedUpdate,
            scan_listener
                .after(crate::gameplay::GameStep::Rounds)
                .run_if(in_state(crate::GameState::Playing)),
        )
        .init_resource::<TriggerQueue>()
        .register_required_components::<Player, TriggerActor>()
        .register_required_components_with::<crate::enemies::Zombie, TriggerActor>(
            TriggerActor::sentient,
        )
        .add_systems(
            FixedUpdate,
            (contacts, look, dispatch)
                .chain()
                .in_set(crate::gameplay::GameStep::Movement)
                .after(crate::player::move_player)
                .before(crate::access::apply_flags)
                .run_if(in_state(crate::GameState::Playing)),
        )
        .add_systems(
            FixedUpdate,
            dispatch
                .in_set(crate::gameplay::GameStep::Combat)
                .after(super::support::observe_hits)
                .run_if(in_state(crate::GameState::Playing)),
        );
}

pub(crate) fn reset(world: &mut World) {
    world.insert_resource(TriggerQueue::default());
    world.insert_resource(TriggerEntities::default());
}

#[test]
fn authored_trigger_samples_agree_with_their_physics_shapes() {
    for trigger in &crate::test_support::GAME.environment.triggers {
        let shape = trigger
            .collider()
            .unwrap_or_else(|| panic!("no collider for {}", trigger.id));
        let pose = trigger.transform();
        let samples = trigger.interior_points();
        assert!(!samples.is_empty(), "{}", trigger.id);
        for point in samples {
            assert!(
                shape.contains_point(pose.translation, pose.rotation, point),
                "missed {} at {point}",
                trigger.id
            );
        }
        assert!(
            !shape.contains_point(pose.translation, pose.rotation, trigger.outside_point()),
            "{}",
            trigger.id
        );
    }
}

#[test]
fn malformed_faces_are_rejected_before_physics_and_debug_sampling() {
    let mut trigger = crate::test_support::GAME.environment.triggers[0].clone();
    trigger.position = [0.; 3];
    for indices in [[0, 1, u32::MAX], [1, 1, 2]] {
        trigger.shape = TriggerShape::Brush {
            rotation: Quat::IDENTITY.to_array(),
            volumes: Vec::new(),
            triangle_shapes: vec![super::brushes::TriangleShape {
                id: "broken".into(),
                contents: 1,
                surface_flags: 0,
                vertices: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
                indices: vec![indices],
            }],
        };
        assert!(trigger.collider().is_none());
        assert!(trigger.interior_points().is_empty());
    }
    for radius in [-1., 0., f32::NAN] {
        trigger.shape = TriggerShape::Cylinder { radius, height: 1. };
        assert!(trigger.collider().is_none());
    }
}

#[test]
fn named_interactions_require_a_live_enabled_trigger_in_the_current_session() {
    use crate::{
        interactions::{InteractionSearch, TriggerSearch},
        test_support::{GAME, fixed_physics_app},
    };
    use bevy::ecs::system::RunSystemOnce;

    let mut app = fixed_physics_app();
    app.init_resource::<InteractionSearch>()
        .insert_resource(GAME.clone())
        .add_systems(Startup, spawn);
    app.update();
    app.update();
    let world = app.world_mut();
    let id = &GAME
        .environment
        .triggers
        .iter()
        .find(|trigger| {
            trigger
                .source
                .get("classname")
                .is_some_and(|name| name == "trigger_use")
        })
        .unwrap()
        .id;
    let target = world.resource::<TriggerEntities>().get(id).unwrap();
    let pose = world.get::<Transform>(target).unwrap();
    let center = world
        .get::<Collider>(target)
        .unwrap()
        .aabb(pose.translation, pose.rotation, 0.)
        .center();
    world.resource_mut::<InteractionSearch>().eye = center;
    let score = |world: &mut World, mode| {
        world
            .run_system_once(move |search: TriggerSearch| search.center(id, mode).map(|(e, _)| e))
            .unwrap()
    };

    assert_eq!(score(world, 0), Some(target));
    assert_eq!(score(world, 7), None);
    world.get_mut::<TriggerState>(target).unwrap().enabled = false;
    assert_eq!(score(world, 0), None);
    world.get_mut::<TriggerState>(target).unwrap().enabled = true;
    world.despawn(target);
    assert_eq!(score(world, 0), None);
    reset(world);
    assert!(world.resource::<TriggerEntities>().get(id).is_none());
}
