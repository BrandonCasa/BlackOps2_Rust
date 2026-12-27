use super::{
    VolumeDefinition,
    support::{DamageTriggerState, EnvironmentOwner, ShootableEnvironment},
};
use crate::{GameState, assets::GameDefinition, gameplay::GameStep, player::Player};
use avian3d::prelude::*;
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

pub const TRIGGER_LAYER: u32 = 8;
#[derive(Deserialize, Clone)]
pub struct TriggerDefinition {
    pub id: String,
    pub position: [f32; 3],
    #[serde(default)]
    pub target_position: Option<[f32; 3]>,
    pub source: BTreeMap<String, String>,
    pub shape: TriggerShape,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "snake_case", tag = "kind")]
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
    fn field(&self, k: &str) -> &str {
        self.source.get(k).map_or("", String::as_str)
    }
    fn flags(&self) -> u32 {
        self.field("spawnflags").parse().unwrap_or_default()
    }
    fn ambient(&self) -> bool {
        matches!(
            self.field("targetname"),
            "ambient_package" | "sndCaptureZone" | "sndBG"
        )
    }
    pub fn removed_at_spawn(&self) -> bool {
        self.flags() & 128 != 0
            && !self.ambient()
            && matches!(self.field("classname"), "trigger_once" | "trigger_multiple")
    }
    pub fn transform(&self) -> Transform {
        let mut t = Transform::from_translation(self.position.into());
        if let TriggerShape::Brush { rotation, .. } = &self.shape {
            t.rotation = Quat::from_array(*rotation)
        }
        t
    }
    pub fn collider(&self) -> Option<Collider> {
        let mut parts = Vec::new();
        match &self.shape {
            TriggerShape::Cylinder { radius, height } => parts.push((
                Vec3::Y * height * 0.5,
                Quat::IDENTITY,
                Collider::cylinder(*radius, *height),
            )),
            TriggerShape::Brush {
                volumes,
                triangle_shapes,
                ..
            } => return super::brushes::compound(volumes, triangle_shapes),
            TriggerShape::Convex { volumes } => {
                for v in volumes {
                    let points: Vec<Vec3> = v.vertices.iter().map(|&p| p.into()).collect();
                    parts.push((
                        Vec3::from(v.position),
                        Quat::IDENTITY,
                        Collider::convex_hull(&points)?,
                    ));
                }
            }
        }
        (!parts.is_empty()).then(|| Collider::compound(parts))
    }
    fn volumes(&self) -> &[VolumeDefinition] {
        match &self.shape {
            TriggerShape::Convex { volumes } | TriggerShape::Brush { volumes, .. } => volumes,
            _ => &[],
        }
    }
    pub fn interior_points(&self) -> Vec<Vec3> {
        let t = self.transform();
        let mut result = Vec::new();
        for v in self.volumes() {
            let sum = v.vertices.iter().map(|&p| Vec3::from(p)).sum::<Vec3>();
            result.push(t.transform_point(Vec3::from(v.position) + sum / v.vertices.len() as f32));
        }
        match &self.shape {
            TriggerShape::Brush {
                triangle_shapes, ..
            } => {
                for mesh in triangle_shapes {
                    for tri in &mesh.indices {
                        let [a, b, c] = tri.map(|i| Vec3::from(mesh.vertices[i as usize]));
                        result.push(t.transform_point((a + b + c) / 3.));
                    }
                }
            }
            TriggerShape::Cylinder { height, .. } => {
                result.push(t.translation + Vec3::Y * height * 0.5)
            }
            _ => (),
        }
        result
    }
    pub fn outside_point(&self) -> Vec3 {
        let t = self.transform();
        let mut high = Vec3::splat(f32::NEG_INFINITY);
        for v in self.volumes() {
            for &p in &v.vertices {
                high = high.max(t.rotation * (Vec3::from(v.position) + Vec3::from(p)))
            }
        }
        match &self.shape {
            TriggerShape::Brush {
                triangle_shapes, ..
            } => {
                for mesh in triangle_shapes {
                    for &p in &mesh.vertices {
                        high = high.max(t.rotation * Vec3::from(p))
                    }
                }
            }
            TriggerShape::Cylinder { height, radius } => {
                high = Vec3::new(*radius, *height, *radius)
            }
            _ => (),
        }
        t.translation + high + Vec3::splat(0.1)
    }
    fn create(&self, commands: &mut Commands) -> Option<Entity> {
        if self.removed_at_spawn() {
            return None;
        }
        let mut e = commands.spawn((
            self.collider()?,
            self.transform(),
            MapTrigger(self.id.clone()),
            Sensor,
            TriggerState::from_definition(self),
            CollisionLayers::new(TRIGGER_LAYER, LayerMask::NONE),
            crate::gameplay::SessionEntity,
        ));
        if self.field("classname") == "trigger_damage" {
            e.insert(DamageTriggerState::from_source(&self.source));
        }
        Some(e.id())
    }
}

#[derive(Component)]
pub struct MapTrigger(pub String);
pub type TriggerSites<'w, 's> =
    Query<'w, 's, (Entity, &'static MapTrigger, &'static Transform), Without<Player>>;
#[derive(Component)]
#[relationship(relationship_target=OwnedTriggers)]
pub struct OwnedTrigger(pub Entity);
#[derive(Default, Component)]
#[relationship_target(relationship=OwnedTrigger,linked_spawn)]
pub struct OwnedTriggers(Vec<Entity>);
pub fn spawn_owned(
    commands: &mut Commands,
    definition: &TriggerDefinition,
    owner: Entity,
    category: EnvironmentOwner,
) -> Option<Entity> {
    let id = definition.create(commands)?;
    commands.entity(id).insert((OwnedTrigger(owner), category));
    Some(id)
}

pub(super) fn spawn(
    mut commands: Commands,
    game: Res<GameDefinition>,
    existing: Query<(), With<MapTrigger>>,
) {
    if !existing.is_empty() {
        return;
    }
    let env = &game.environment;
    for d in &env.triggers {
        if d.field("script_noteworthy") == "player_volume"
            || env
                .crafting_benches
                .iter()
                .any(|b| b.delete_source && b.source_trigger == d.id)
        {
            continue;
        }
        let Some(id) = d.create(&mut commands) else {
            continue;
        };
        let mut e = commands.entity(id);
        e.insert(Name::new(d.id.clone()));
        if let Some(o) = env.ownership.iter().find(|o| o.id == d.id) {
            e.insert(o.owner);
            if o.shootable {
                e.insert(ShootableEnvironment);
            }
        }
        if let Some(b) = super::hazards::boundary(d) {
            e.insert(b);
        }
    }
}

#[derive(Clone, Debug, Component)]
pub struct TriggerActor {
    pub contact_mask: u32,
    pub client_index: Option<u32>,
    pub team: Option<u8>,
    pub touch_callback: bool,
}

impl Default for TriggerActor {
    fn default() -> Self {
        Self {
            team: None,
            client_index: Some(0),
            touch_callback: false,
            contact_mask: 1 << 30,
        }
    }
}

impl TriggerActor {
    pub fn sentient() -> Self {
        Self {
            team: None,
            client_index: None,
            touch_callback: true,
            contact_mask: 7 << 18,
        }
    }
}

#[derive(Clone, Debug, Component)]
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

pub fn contact_contents(flags: u32) -> u32 {
    ((flags & 7) << 18) | ((flags & 16) >> 1) | ((!flags & 8) << 27)
}

impl TriggerState {
    pub fn from_definition(d: &TriggerDefinition) -> Self {
        let kind = d.field("classname");
        let mut f = d.flags();
        let automatic = matches!(
            kind,
            "trigger_multiple" | "trigger_once" | "trigger_box" | "trigger_radius"
        ) && !(f & 128 != 0 && d.ambient());
        let once = d.field("wait").parse::<f32>().is_ok_and(|w| w <= 0.);
        if automatic && (once || kind == "trigger_once") {
            f |= 64
        }
        if once && kind == "trigger_damage" {
            f |= 512
        }
        let contents = match kind {
            "trigger_box_use" => contact_contents(f) | 0x200000,
            "trigger_radius_use" | "trigger_use" | "trigger_use_touch" => 0x200000,
            "trigger_damage" => 0x405c0008,
            "trigger_lookat" => 0x20000000,
            "trigger_radius" | "trigger_box" if automatic => contact_contents(f) | 0x200000,
            _ if automatic => contact_contents(f),
            _ => 0,
        };
        Self {
            contents,
            automatic,
            spawnflags: f,
            enabled: !d.removed_at_spawn(),
            excluded_clients: default(),
            team: d.field("teamnum").parse().ok(),
            team_inverted: false,
            touch_callback: automatic,
            look_at: kind == "trigger_lookat",
            delete_on_activation: automatic && f & 64 != 0,
        }
    }
    pub fn accepts_player(&self, mode: i32) -> bool {
        self.accepts_actor(&default(), Some(mode))
    }
    pub fn accepts_contact(&self, a: &TriggerActor, mode: Option<i32>) -> bool {
        (a.touch_callback || self.touch_callback) && self.accepts_actor(a, mode)
    }
    pub fn accepts_actor(&self, a: &TriggerActor, mode: Option<i32>) -> bool {
        if !self.enabled
            || a.contact_mask & self.contents == 0
            || matches!(mode, Some(2..=6 | 10..))
        {
            return false;
        }
        if a.client_index
            .is_some_and(|i| self.excluded_clients.contains(&i))
        {
            return false;
        }
        match (a.team, self.team) {
            (Some(x), Some(y)) => (x == y) ^ self.team_inverted,
            _ => true,
        }
    }
}

#[derive(Debug, Clone, Copy, EntityEvent)]
pub struct TriggerActivated {
    #[event_target]
    pub trigger: Entity,
    pub activator: Entity,
}

#[derive(Debug, Clone, Copy, EntityEvent)]
pub struct TriggerTouched {
    #[event_target]
    pub trigger: Entity,
    pub activator: Entity,
}
type Entry = (TriggerActivated, bool);
#[derive(Default, Resource)]
pub struct TriggerQueue {
    batch: Vec<Entry>,
    overflow: Vec<Entry>,
    remove: BTreeSet<Entity>,
}

impl TriggerQueue {
    fn schedule(&mut self, event: Entry) {
        if self.batch.len() < 256 {
            self.batch.push(event)
        } else {
            self.overflow.push(event)
        }
    }
    pub fn push(&mut self, trigger: Entity, activator: Entity) {
        self.schedule((TriggerActivated { trigger, activator }, false))
    }
    pub fn push_once(&mut self, trigger: Entity, activator: Entity) {
        self.remove.insert(trigger);
        self.push(trigger, activator)
    }
    pub fn push_and_delete(&mut self, trigger: Entity, activator: Entity) {
        self.schedule((TriggerActivated { trigger, activator }, true))
    }
}

impl TriggerActivated {
    fn live(self, w: &World) -> bool {
        w.get_entity(self.trigger).is_ok() && w.get_entity(self.activator).is_ok()
    }
    fn send(self, w: &mut World, delete: bool) {
        if self.live(w) {
            w.trigger(self);
            if delete {
                w.commands().entity(self.trigger).try_despawn();
            }
        }
    }
}

fn overlaps(
    space: SpatialQuery,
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
    sites: Query<&TriggerState, Without<ColliderDisabled>>,
) -> Vec<(TriggerActivated, bool, bool)> {
    let mut events = vec![];
    for (activator, t, c, a, m) in &actors {
        let mask = SpatialQueryFilter::from_mask(TRIGGER_LAYER).with_excluded_entities([activator]);
        for trigger in space.shape_intersections(c, t.translation, t.rotation, &mask) {
            if let Ok(s) = sites.get(trigger)
                && s.accepts_contact(a, m.map(|v| v.0))
            {
                events.push((
                    TriggerActivated { trigger, activator },
                    s.automatic,
                    s.delete_on_activation,
                ));
            }
        }
    }
    events
}

pub(crate) fn contacts(w: &mut World) {
    for (event, auto, once) in w
        .run_system_cached(overlaps)
        .expect("Trigger overlap system failed")
    {
        if !event.live(w) {
            continue;
        }
        let TriggerActivated { trigger, activator } = event;
        w.trigger(TriggerTouched { trigger, activator });
        w.trigger(TriggerTouched {
            trigger: activator,
            activator: trigger,
        });
        if !auto {
            continue;
        }
        if w.resource::<TriggerQueue>().batch.len() < 256 {
            w.resource_mut::<TriggerQueue>().push(trigger, activator)
        } else {
            event.send(w, false);
            w.flush();
        }
        if once {
            w.resource_mut::<TriggerQueue>().remove.insert(trigger);
        }
    }
}

fn look(
    space: SpatialQuery,
    players: Query<(Entity, &Transform, &Player)>,
    sites: Query<(Entity, &Collider, &Transform, &TriggerState), Without<ColliderDisabled>>,
    mut queue: ResMut<TriggerQueue>,
) {
    const FAR: f32 = 15000. * 0.0254;
    for (id, t, p) in &players {
        let eye = t.translation + Vec3::Y * (p.eye_height - p.height * 0.5);
        let view = Quat::from_euler(EulerRot::YXZ, p.yaw, p.pitch, 0.);
        let ray = Dir3::new(view * Vec3::NEG_Z).expect("Player view direction is invalid");
        let mask = SpatialQueryFilter::from_mask(super::brushes::BRUSH_LAYER | 1u32)
            .with_excluded_entities([id]);
        let wall = space.cast_ray(eye, ray, FAR, true, &mask);
        let mut nearest = None;
        for (site, c, x, s) in &sites {
            if !s.enabled || s.contents & 0x2280e803 == 0 {
                continue;
            }
            if let Some((d, _)) = c.cast_ray(x.translation, x.rotation, eye, *ray, FAR, true)
                && nearest.is_none_or(|(best, _, _)| d.total_cmp(&best).is_lt())
            {
                nearest = Some((d, site, s.look_at));
            }
        }
        if let Some((d, site, true)) = nearest
            && wall.is_none_or(|h| d <= h.distance)
        {
            queue.push(site, id)
        }
    }
}

pub(super) fn dispatch(w: &mut World) {
    let TriggerQueue {
        mut batch,
        overflow,
        mut remove,
    } = std::mem::take(&mut *w.resource_mut::<TriggerQueue>());
    for (event, delete) in overflow {
        event.send(w, delete);
        w.flush()
    }
    loop {
        let mut seen = BTreeSet::new();
        let mut i = 0;
        while i < batch.len() {
            let (event, delete) = batch[i];
            if event.live(w) && !seen.insert(event.trigger) {
                i += 1;
                continue;
            }
            batch.swap_remove(i);
            event.send(w, delete);
        }
        w.flush();
        remove.append(&mut w.resource_mut::<TriggerQueue>().remove);
        while let Some(id) = remove.pop_first() {
            if w.get_entity(id).is_ok() {
                w.despawn(id);
            }
        }
        w.flush();
        if batch.is_empty() {
            return;
        }
    }
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<TriggerQueue>();
    app.register_required_components::<Player, TriggerActor>();
    app.register_required_components_with::<crate::enemies::Zombie, TriggerActor>(
        TriggerActor::sentient,
    );
    app.add_systems(
        FixedUpdate,
        (
            (contacts, look, dispatch)
                .chain()
                .after(crate::player::move_player)
                .before(crate::access::apply_flags)
                .in_set(GameStep::Movement),
            dispatch
                .after(super::support::observe_hits)
                .in_set(GameStep::Combat),
        )
            .run_if(in_state(GameState::Playing)),
    );
}

pub(crate) fn reset(w: &mut World) {
    w.insert_resource(TriggerQueue::default());
}

#[test]
fn ambient_rooms_spawn_as_passive_sensors_for_weather_and_reverb() {
    let game: GameDefinition =
        crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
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
    for (trigger, state) in world
        .query_filtered::<(&MapTrigger, &TriggerState), With<Sensor>>()
        .iter(world)
    {
        if rooms.remove(&trigger.0) {
            assert!(state.enabled);
            assert!(!state.automatic);
            assert!(!state.accepts_player(0));
        }
    }
    assert!(rooms.is_empty(), "missing ambient rooms: {rooms:?}");
}
