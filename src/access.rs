use crate::{
    GameState,
    assets::GameDefinition,
    audio::SoundSource,
    environment::VolumeDefinition,
    gameplay::{GameStep, SessionEntity},
    origins::content::{ContentCatalog, ContentId, ZoneId},
    player::Player,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::collections::BTreeSet;

#[derive(Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct AccessDefinition {
    pub doors: Vec<DoorDefinition>,
    pub volumes: Vec<ZoneVolumeDefinition>,
    pub spawns: Vec<SpawnDefinition>,
    pub spawners: Vec<ActorSpawnerDefinition>,
    pub entrances: Vec<SpawnEntranceDefinition>,
    pub flag_links: Vec<ZoneFlagLinkDefinition>,
    pub trigger_activations: Vec<TriggerActivationDefinition>,
}
#[derive(Clone, serde::Deserialize)]
pub struct ZoneFlagLinkDefinition {
    pub flag: String,
    pub connections: Vec<ContentId>,
}
#[derive(Clone, serde::Deserialize)]
pub struct TriggerActivationDefinition {
    pub trigger: String,
    pub flags: Vec<String>,
    pub contents: u32,
}
#[derive(Component, Default)]
pub struct TriggerClientMode(pub i32);

pub(crate) fn synchronize_client_modes(
    mut players: Query<(&crate::life::Vitality, &mut TriggerClientMode), With<Player>>,
) {
    for (life, mut mode) in &mut players {
        mode.0 = match life.state() {
            crate::life::LifeState::Standing => 0,
            crate::life::LifeState::Downed => 7,
            _ => 10,
        };
    }
}
#[derive(Message)]
pub struct ZoneFlagSet(pub String);
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct NewZoneActive(pub ZoneId);
#[derive(Clone, serde::Deserialize)]
pub struct ZoneVolumeDefinition {
    pub zone: ZoneId,
    pub volume: VolumeDefinition,
}
#[derive(Clone, serde::Deserialize)]
pub struct SpawnDefinition {
    pub id: String,
    pub zone: ZoneId,
    pub position: [f32; 3],
    pub rising: bool,
    #[serde(default)]
    pub falling: bool,
    #[serde(default)]
    pub find_flesh: bool,
    #[serde(default)]
    pub yaw: f32,
    #[serde(default)]
    pub desired_origin: Option<[f32; 3]>,
}
#[derive(Clone, serde::Deserialize)]
pub struct ActorSpawnerDefinition {
    pub id: String,
    pub archetype: String,
    pub position: [f32; 3],
    pub yaw: f32,
    pub desired_origin: Option<[f32; 3]>,
}
#[derive(Clone, serde::Deserialize)]
pub struct SpawnEntranceDefinition {
    pub node: ContentId,
    pub position: [f32; 3],
}
#[derive(Clone, serde::Deserialize)]
pub struct DoorDefinition {
    pub connection: ContentId,
    pub connections: Vec<ContentId>,
    pub debris: bool,
    pub seconds: f32,
    #[serde(default)]
    pub props: Vec<DoorVisual>,
    pub blocks: Vec<VolumeDefinition>,
    pub sound: Option<ContentId>,
}
#[derive(Clone, serde::Deserialize)]
pub struct DoorVisual {
    pub presentation: ContentId,
    pub position: [f32; 3],
    pub yaw: f32,
    pub offset: [f32; 3],
}
#[derive(Resource, Default)]
pub struct ZoneAccess {
    pub open: BTreeSet<ContentId>,
    pub reachable: BTreeSet<ZoneId>,
    pub activated: BTreeSet<ZoneId>,
    pub purchases: u32,
    pub flags: BTreeSet<String>,
    pub occupied: BTreeSet<ZoneId>,
    pub active: BTreeSet<ZoneId>,
}
impl ZoneAccess {
    pub(crate) fn initial(content: &ContentCatalog) -> Self {
        let mut access = Self::default();
        access.open.extend(
            content
                .zone_connections
                .iter()
                .filter(|connection| connection.initially_open)
                .map(|connection| connection.id.clone()),
        );
        access.refresh(content);
        access
    }

    pub fn opened(&self, id: &ContentId) -> bool {
        self.open.contains(id)
    }
    pub(crate) fn set_flag(
        &mut self,
        content: &ContentCatalog,
        definition: &AccessDefinition,
        flag: &str,
    ) -> bool {
        if !self.flags.insert(flag.to_owned()) {
            return false;
        }
        let mut changed = false;
        for link in definition
            .flag_links
            .iter()
            .filter(|link| link.flag == flag)
        {
            for connection in &link.connections {
                changed |= self.open.insert(connection.clone());
            }
        }
        if changed {
            self.refresh(content);
        }
        true
    }
    pub fn refresh(&mut self, content: &ContentCatalog) {
        self.reachable = content
            .zones
            .iter()
            .filter(|z| z.initially_open)
            .map(|z| z.id.clone())
            .chain(self.activated.iter().cloned())
            .collect();
        loop {
            let before = self.reachable.len();
            for c in &content.zone_connections {
                if !self.open.contains(&c.id) {
                    continue;
                }
                if self.reachable.contains(&c.from) {
                    self.reachable.insert(c.to.clone());
                }
                if self.reachable.contains(&c.to) {
                    self.reachable.insert(c.from.clone());
                }
            }
            if self.reachable.len() == before {
                break;
            }
        }
    }
    pub fn unlock(&mut self, definition: &GameDefinition, id: &ContentId) -> bool {
        if self.opened(id) {
            return false;
        }
        let Some(door) = definition.access.doors.iter().find(|d| d.connection == *id) else {
            return false;
        };
        // A leaf with no linked connections still opens its own blocker.
        self.open.insert(id.clone());
        self.open
            .extend(door.connections.iter().filter(|link| *link != id).cloned());
        self.purchases += 1;
        self.refresh(&definition.content);
        true
    }
}

impl DoorDefinition {
    pub(crate) fn blockers(
        &self,
    ) -> impl Iterator<Item = (DoorBlocker, RigidBody, Collider, Transform)> {
        self.blocks.iter().filter_map(|volume| {
            Some((
                DoorBlocker(self.connection.clone()),
                RigidBody::Static,
                volume.collider()?,
                volume.transform(),
            ))
        })
    }

    pub(crate) fn models(
        &self,
        game: &GameDefinition,
        server: &AssetServer,
    ) -> impl Iterator<Item = (DoorProp, WorldAssetRoot, Transform, Visibility)> {
        let sound = self
            .sound
            .as_ref()
            .and_then(|id| game.audio.bindings.get(&id.0));
        self.props.iter().filter_map(move |part| {
            let scene = game
                .content
                .presentation(&part.presentation)?
                .scene
                .as_ref()?;
            let start = Transform::from_translation(Vec3::from_array(part.position))
                .with_rotation(Quat::from_rotation_y(part.yaw));
            let mut end = start;
            end.translation += Vec3::from_array(part.offset);
            Some((
                DoorProp::new(self, start, end, 0., sound.cloned()),
                WorldAssetRoot(server.load(scene.clone())),
                start,
                Visibility::Inherited,
            ))
        })
    }
}

#[derive(Component)]
pub struct DoorBlocker(pub ContentId);
#[derive(Component)]
pub(crate) struct DoorProp {
    connection: ContentId,
    start: Transform,
    end: Transform,
    motion: crate::maps::Motion,
    age: f32,
    debris: bool,
    sound: Option<String>,
}

impl DoorProp {
    pub(crate) fn new(
        door: &DoorDefinition,
        start: Transform,
        end: Transform,
        delay: f32,
        sound: Option<String>,
    ) -> Self {
        Self {
            connection: door.connection.clone(),
            start,
            end,
            motion: crate::maps::Motion::door(door.seconds, start.translation != end.translation),
            age: -delay,
            debris: door.debris,
            sound: sound.or_else(|| door.debris.then(|| "zmb_whoosh".into())),
        }
    }
}
#[derive(Resource, Default)]
pub struct CurrentZone(pub Option<ZoneId>);

#[derive(Resource)]
pub(crate) struct ZoneScan {
    timer: Timer,
    cursor: usize,
    choke: usize,
    previous: Option<ZoneId>,
    occupied: BTreeSet<ZoneId>,
    active: BTreeSet<ZoneId>,
}
impl Default for ZoneScan {
    fn default() -> Self {
        Self {
            timer: Timer::from_seconds(0., TimerMode::Once),
            cursor: 0,
            choke: 0,
            previous: None,
            occupied: BTreeSet::new(),
            active: BTreeSet::new(),
        }
    }
}
impl ZoneScan {
    fn update(
        &mut self,
        delta: std::time::Duration,
        content: &ContentCatalog,
        contacts: &[usize],
        access: &mut ZoneAccess,
    ) -> (Vec<NewZoneActive>, bool) {
        self.timer.tick(delta);
        if !self.timer.is_finished() {
            return (Vec::new(), false);
        }
        if self.cursor == 0 {
            self.occupied.clear();
            self.active.clear();
        }
        let mut events = Vec::new();
        while let Some(zone) = content.zones.get(self.cursor) {
            let index = self.cursor;
            self.cursor += 1;
            if !access.reachable.contains(&zone.id) {
                continue;
            }
            if contacts.contains(&index) {
                self.occupied.insert(zone.id.clone());
                self.active.insert(zone.id.clone());
                if self.previous.as_ref() != Some(&zone.id) {
                    events.push(NewZoneActive(zone.id.clone()));
                    self.previous = Some(zone.id.clone());
                }
                for connection in &content.zone_connections {
                    if !access.open.contains(&connection.id) {
                        continue;
                    }
                    let adjacent = if connection.from == zone.id {
                        Some(&connection.to)
                    } else if connection.to == zone.id {
                        Some(&connection.from)
                    } else {
                        None
                    };
                    if let Some(adjacent) = adjacent
                        && access.reachable.contains(adjacent)
                    {
                        self.active.insert(adjacent.clone());
                    }
                }
            }
            self.choke += 1;
            if self.choke == 3 {
                self.choke = 0;
                self.timer = Timer::new(std::time::Duration::from_millis(50), TimerMode::Once);
                return (events, false);
            }
        }
        if self.active.is_empty()
            && let Some(initial) = content.zones.iter().find(|zone| zone.initially_open)
        {
            self.active.insert(initial.id.clone());
            self.occupied.insert(initial.id.clone());
        }
        let changed = access.active != self.active || access.occupied != self.occupied;
        if changed {
            std::mem::swap(&mut access.active, &mut self.active);
            std::mem::swap(&mut access.occupied, &mut self.occupied);
        }
        self.cursor = 0;
        self.timer = Timer::from_seconds(1., TimerMode::Once);
        (events, changed)
    }
}

fn scan_zones(
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    query: SpatialQuery,
    players: Query<(&Transform, &Collider, &crate::life::Vitality), With<Player>>,
    volumes: Query<&ZoneSensor, Without<Player>>,
    mut zone: ResMut<CurrentZone>,
    mut contacts: Local<Vec<usize>>,
    mut scan: ResMut<ZoneScan>,
    mut access: ResMut<ZoneAccess>,
    mut active: MessageWriter<NewZoneActive>,
) {
    // Collect indices into the source table. Several convex volumes can
    // belong to one zone, and source order wins overlaps.
    contacts.clear();
    if let Ok((pose, shape, life)) = players.single()
        && occupies_zone(life)
    {
        query.shape_intersections_callback(
            shape,
            pose.translation,
            pose.rotation,
            &SpatialQueryFilter::from_mask(ZONE_SENSOR_LAYER),
            |e| {
                if let Ok(sensor) = volumes.get(e)
                    && let Some(index) = game
                        .content
                        .zones
                        .iter()
                        .position(|zone| zone.id == sensor.zone)
                {
                    contacts.push(index);
                }
                true
            },
        );
    }
    let candidate = contacts
        .iter()
        .copied()
        .filter(|&index| access.reachable.contains(&game.content.zones[index].id))
        .min()
        .map(|index| &game.content.zones[index].id);
    if zone.0.as_ref() != candidate {
        zone.0 = candidate.cloned();
    }
    let (events, changed) = scan.update(
        time.delta(),
        &game.content,
        &contacts,
        access.bypass_change_detection(),
    );
    active.write_batch(events);
    if changed {
        access.set_changed();
    }
}

fn occupies_zone(life: &crate::life::Vitality) -> bool {
    matches!(
        life.state(),
        crate::life::LifeState::Standing | crate::life::LifeState::Downed
    )
}
fn clear_removed_player_contacts(
    players: Query<&crate::life::Vitality, With<Player>>,
    mut zone: ResMut<CurrentZone>,
) {
    if zone.0.is_some() && !players.iter().any(occupies_zone) {
        zone.0 = None;
    }
}
pub(crate) const ZONE_SENSOR_LAYER: u32 = 2048;
#[derive(Component)]
pub(crate) struct ZoneSensor {
    pub(crate) zone: ZoneId,
}
pub struct AccessPlugin;
impl Plugin for AccessPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::session::SessionTeardown,
            (
                crate::session::reset::<CurrentZone>,
                crate::session::reset::<ZoneScan>,
                crate::session::clear::<NewZoneActive>,
                crate::session::clear::<ZoneFlagSet>,
            ),
        );
        app.init_resource::<ZoneAccess>()
            .register_required_components::<Player, TriggerClientMode>()
            .add_message::<ZoneFlagSet>()
            .add_message::<NewZoneActive>()
            .add_observer(activate_triggers)
            .init_resource::<CurrentZone>()
            .init_resource::<ZoneScan>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                (
                    assemble.before(crate::navigation::reset),
                    crate::maps::doors::assemble,
                )
                    .in_set(crate::session::SessionSetup::World),
            )
            .add_systems(
                Update,
                (synchronize_client_modes, clear_removed_player_contacts),
            )
            .add_systems(
                FixedUpdate,
                synchronize_client_modes
                    .in_set(GameStep::Movement)
                    .after(crate::player::move_player)
                    .before(crate::environment::triggers::contacts)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                synchronize_client_modes
                    .after(GameStep::PlayerLife)
                    .before(GameStep::Rewards)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                (apply_flags, scan_zones)
                    .chain()
                    .in_set(GameStep::Movement)
                    .after(crate::player::move_player)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                opening
                    .in_set(GameStep::Interactions)
                    .after(crate::interactions::interact)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}
fn activate_triggers(
    event: On<crate::environment::triggers::TriggerActivated>,
    mut commands: Commands,
    game: Res<GameDefinition>,
    mut access: ResMut<ZoneAccess>,
    mut triggers: Query<(
        &crate::environment::triggers::MapTrigger,
        &mut crate::environment::triggers::TriggerState,
    )>,
    mut flags: MessageWriter<ZoneFlagSet>,
) {
    let Ok((trigger, mut state)) = triggers.get_mut(event.trigger) else {
        return;
    };
    if !state.enabled {
        return;
    }
    let Some(activation) = game
        .access
        .trigger_activations
        .iter()
        .find(|activation| activation.trigger == trigger.0)
    else {
        return;
    };
    state.enabled = false;
    for flag in &activation.flags {
        access.set_flag(&game.content, &game.access, flag);
        flags.write(ZoneFlagSet(flag.clone()));
    }
    commands.entity(event.trigger).try_despawn();
}
pub(crate) fn apply_flags(
    mut flags: MessageReader<ZoneFlagSet>,
    game: Res<GameDefinition>,
    mut access: ResMut<ZoneAccess>,
) {
    for ZoneFlagSet(flag) in flags.read() {
        access.set_flag(&game.content, &game.access, flag);
    }
}
fn assemble(
    mut commands: Commands,
    definition: Res<GameDefinition>,
    server: Res<AssetServer>,
    players: Query<(), With<Player>>,
    mut access: ResMut<ZoneAccess>,
    volumes: Query<(), With<ZoneSensor>>,
    mut zone: ResMut<CurrentZone>,
    mut scan: ResMut<ZoneScan>,
) {
    if !players.is_empty() {
        return;
    }
    zone.0 = None;
    *scan = default();
    if volumes.is_empty() {
        for v in &definition.access.volumes {
            if let Some(shape) = v.volume.collider() {
                commands.spawn((
                    SessionEntity,
                    ZoneSensor {
                        zone: v.zone.clone(),
                    },
                    RigidBody::Static,
                    shape,
                    Sensor,
                    CollisionLayers::new(ZONE_SENSOR_LAYER, LayerMask::NONE),
                    v.volume.transform(),
                ));
            }
        }
    }
    *access = ZoneAccess::initial(&definition.content);
    if definition
        .access
        .flag_links
        .iter()
        .any(|link| link.flag == "always_on")
    {
        access.flags.insert("always_on".into());
    }
    for door in &definition.access.doors {
        for body in door.blockers() {
            commands.spawn((SessionEntity, body));
        }
        if !door.debris && definition.map == crate::maps::MapId::Origins {
            for model in door.models(&definition, &server) {
                commands.spawn((SessionEntity, model));
            }
        }
    }
}
pub(crate) fn opening(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    access: Res<ZoneAccess>,
    blockers: Query<(Entity, &DoorBlocker)>,
    mut props: Query<(Entity, &mut DoorProp, &mut Transform)>,
) {
    for (entity, block) in &blockers {
        if access.opened(&block.0) {
            commands.entity(entity).despawn();
        }
    }
    for (entity, mut prop, mut transform) in &mut props {
        if !access.opened(&prop.connection) {
            continue;
        }
        prop.age += time.delta_secs();
        if prop.age < 0. {
            continue;
        }
        if let Some(alias) = prop.sound.take() {
            crate::audio::emit(&mut commands, alias, SoundSource::attached(entity));
        }
        let t = prop.motion.sample(prop.age);
        transform.translation = prop.start.translation.lerp(prop.end.translation, t);
        transform.rotation = prop.start.rotation.slerp(prop.end.rotation, t);
        if prop.debris {
            let shake = (std::f32::consts::TAU * 4. * t).sin() * (1. - t);
            transform.rotate_local_z(shake * 5_f32.to_radians());
        }
        if t >= 1. {
            if prop.debris {
                crate::native_fx::emit(
                    &mut commands,
                    "misc/fx_zombie_couch_effect",
                    Transform::from_translation(prop.end.translation),
                );
                crate::audio::emit(
                    &mut commands,
                    "zmb_couch_slam",
                    SoundSource::World(prop.end.translation),
                );
                commands.entity(entity).despawn();
            } else {
                commands.entity(entity).remove::<DoorProp>();
            }
        }
    }
}

#[test]
fn unlocked_door_releases_collision_then_completes_one_animation() {
    use bevy::ecs::system::RunSystemOnce;

    let door = DoorDefinition {
        connection: ContentId("test.door".into()),
        connections: Vec::new(),
        debris: false,
        seconds: 1.,
        props: Vec::new(),
        blocks: Vec::new(),
        sound: None,
    };
    let start = Transform::IDENTITY;
    let end = Transform::from_xyz(4., 0., 0.);
    let mut world = World::new();
    world.init_resource::<ZoneAccess>();
    let mut step = Time::<Fixed>::from_hz(60.);
    step.advance_by(std::time::Duration::from_millis(500));
    world.insert_resource(step);
    let blocker = world.spawn(DoorBlocker(door.connection.clone())).id();
    let leaf = world
        .spawn((
            DoorProp::new(&door, start, end, 0., Some("door_open".into())),
            start,
        ))
        .id();
    world.run_system_once(opening).unwrap();
    assert!(world.get::<DoorBlocker>(blocker).is_some());
    assert_eq!(world.get::<Transform>(leaf), Some(&start));

    let mut game = crate::test_support::GAME.clone();
    game.access.doors = vec![door.clone()];
    let mut access = world.resource_mut::<ZoneAccess>();
    assert!(!access.unlock(&game, &ContentId("unknown".into())));
    assert!(access.unlock(&game, &door.connection));
    assert!(!access.unlock(&game, &door.connection));
    assert_eq!(access.purchases, 1);
    world.run_system_once(opening).unwrap();
    assert!(world.get::<DoorBlocker>(blocker).is_none());
    assert!((world.get::<Transform>(leaf).unwrap().translation.x - 2.).abs() < 0.0001);
    world.run_system_once(opening).unwrap();
    assert_eq!(world.get::<Transform>(leaf), Some(&end));
    assert!(world.get::<DoorProp>(leaf).is_none());
    world.run_system_once(opening).unwrap();
    assert_eq!(world.get::<Transform>(leaf), Some(&end));
    assert_eq!(
        world
            .query::<&crate::audio::SoundRequest>()
            .iter(&world)
            .count(),
        1
    );
}

#[test]
fn overlapping_zone_sensors_prefer_the_first_reachable_zone_and_clear_on_death() {
    use crate::{
        life::{PlayerLethalPolicy, Vitality},
        test_support::{GAME, fixed_physics_app, standing_player},
    };
    let mut app = fixed_physics_app();
    let mut game = GAME.clone();
    game.content.zones.truncate(2);
    let ids: Vec<_> = game.content.zones.iter().map(|z| z.id.clone()).collect();
    let mut access = ZoneAccess::default();
    access.reachable.extend(ids.iter().cloned());
    app.insert_resource(game)
        .insert_resource(access)
        .init_resource::<CurrentZone>()
        .init_resource::<ZoneScan>()
        .add_message::<NewZoneActive>()
        .add_systems(Update, scan_zones);
    for i in [1, 0, 1] {
        app.world_mut().spawn((
            RigidBody::Static,
            ZoneSensor {
                zone: ids[i].clone(),
            },
            Sensor,
            Collider::cuboid(2., 2., 2.),
            CollisionLayers::new(ZONE_SENSOR_LAYER, LayerMask::NONE),
            Transform::IDENTITY,
        ));
    }
    let player = app
        .world_mut()
        .spawn((
            standing_player(1.8, 1.6),
            Collider::sphere(0.5),
            Transform::IDENTITY,
            Vitality::human(100, 100, 1, PlayerLethalPolicy::SoloOrLastEligiblePlayer).unwrap(),
        ))
        .id();
    app.update();
    app.update();
    assert_eq!(
        app.world().resource::<CurrentZone>().0.as_ref(),
        Some(&ids[0])
    );
    app.world_mut()
        .resource_mut::<ZoneAccess>()
        .reachable
        .remove(&ids[0]);
    app.update();
    assert_eq!(
        app.world().resource::<CurrentZone>().0.as_ref(),
        Some(&ids[1])
    );
    app.world_mut()
        .get_mut::<Vitality>(player)
        .unwrap()
        .kill_human()
        .unwrap();
    app.update();
    assert!(app.world().resource::<CurrentZone>().0.is_none());
}
