use super::{
    solids,
    triggers::{MapTrigger, TriggerActor, TriggerQueue, TriggerState},
};
use crate::{
    damage::{DamageQueue, Impact, ImpactSource},
    origins::{DamageCategory, WeaponDefinition, WeaponId},
    session::SessionId,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Component, Clone, Copy, Eq, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvironmentOwner {
    Boundary,
    Movement,
    Access,
    Ambience,
    Robot,
    Enemy,
    Vehicle,
    Quest,
    Crafting,
    Native,
    Deferred,
}

#[derive(Deserialize, Clone)]
pub struct OwnershipDefinition {
    pub id: String,
    pub owner: EnvironmentOwner,
    pub shootable: bool,
}

#[derive(Component)]
pub struct ShootableEnvironment;
pub type ShootableTargets<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Collider,
        &'static GlobalTransform,
        &'static EnvironmentOwner,
        Option<&'static TriggerState>,
        Option<&'static crate::robots::FootTarget>,
    ),
    (
        With<ShootableEnvironment>,
        Without<MapTrigger>,
        Without<ColliderDisabled>,
    ),
>;
pub type DamageTriggerTargets<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Collider,
        &'static Transform,
        &'static TriggerState,
        &'static DamageTriggerState,
    ),
    (With<DamageTriggerState>, Without<ColliderDisabled>),
>;

pub fn cast(
    targets: &ShootableTargets,
    spatial: &SpatialQuery,
    shooter: Entity,
    origin: Vec3,
    direction: Dir3,
    range: f32,
) -> Option<(Entity, f32)> {
    let mut best = None;
    for (id, c, g, _, s, foot) in targets {
        if s.is_some_and(|v| !v.enabled) {
            continue;
        }
        let t = g.compute_transform();
        if let Some((d, _)) = c.cast_ray(t.translation, t.rotation, origin, *direction, range, true)
            && best.is_none_or(|(_, prior, _)| d.total_cmp(&prior).is_lt())
        {
            best = Some((id, d, foot.map(|f| f.0)));
        }
    }
    let (id, d, sole) = best?;
    let filter = solids([shooter].into_iter().chain(sole));
    let wall = spatial.cast_ray(origin, direction, range, true, &filter);
    wall.is_none_or(|w| w.distance + 0.01 >= d)
        .then_some((id, d))
}

#[derive(Clone, Message)]
pub struct EnvironmentalHit {
    pub target: Entity,
    pub attacker: Entity,
    pub weapon: WeaponId,
    pub category: DamageCategory,
    pub native_mod: Option<u8>,
    pub amount: u32,
    pub point: Vec3,
    pub direction: Vec3,
}

pub fn weapon_damage_mod(weapon: Option<&WeaponDefinition>, melee: bool) -> Option<u8> {
    if melee {
        return Some(7);
    }
    let m = &weapon?.mechanics;
    use crate::origins::content::WeaponDelivery;
    match m.weapon_class.as_deref() {
        _ if m.delivery == WeaponDelivery::Projectile => Some(5),
        Some("pistol") => Some(1),
        Some("mg" | "smg" | "rifle" | "spread" | "sniper") => Some(2),
        _ => None,
    }
}

#[derive(Default, Component)]
pub struct DamageTriggerState {
    pub brush: bool,
    min: u32,
    total: u32,
    received: u32,
}

impl DamageTriggerState {
    pub fn from_source(s: &BTreeMap<String, String>) -> Self {
        let number = |key: &str| s.get(key).and_then(|x| x.parse().ok()).unwrap_or_default();
        Self {
            brush: s.get("model").is_some_and(|m| m.starts_with('*')),
            min: number("threshold"),
            total: number("accumulate"),
            received: 0,
        }
    }
    fn hit(&mut self, n: u32) -> bool {
        if n < self.min {
            return false;
        }
        self.received = n.saturating_add(self.received);
        let fire = self.received >= self.total;
        if fire {
            self.received = 0
        }
        fire
    }
}

impl TriggerState {
    pub fn accepts_damage_mod(&self, native_mod: Option<u8>) -> bool {
        let forbidden = match native_mod {
            None => 0x13f,
            Some(1) => 1,
            Some(2) => 2,
            Some(3 | 5) => 12,
            Some(4 | 6) => 28,
            Some(7) => 32,
            Some(15) => 8,
            Some(0 | 10..=14) => 256,
            _ => 0,
        };
        self.enabled && self.spawnflags & forbidden == 0
    }
}

pub fn clip_shot(
    spatial: &SpatialQuery,
    attacker: Entity,
    origin: Vec3,
    direction: Dir3,
    range: f32,
    actor: impl Fn(Entity) -> bool,
) -> f32 {
    let wall =
        spatial.cast_ray_predicate(origin, direction, range, true, &solids([attacker]), &|e| {
            !actor(e)
        });
    range.min(wall.map_or(range, |w| w.distance))
}

pub fn trace_damage(
    targets: &DamageTriggerTargets,
    spatial: Option<&SpatialQuery>,
    hits: &mut MessageWriter<EnvironmentalHit>,
    attacker: Entity,
    weapon: &WeaponId,
    category: DamageCategory,
    native_mod: Option<u8>,
    amount: u32,
    origin: Vec3,
    direction: Dir3,
    range: f32,
) {
    let mut limit = range;
    if let Some(q) = spatial
        && let Some(h) = q.cast_ray(origin, direction, range, true, &solids([attacker]))
    {
        limit = limit.min(h.distance);
    }
    for (target, c, t, s, _) in targets {
        if s.enabled
            && s.contents & 0x400000 != 0
            && let Some((d, _)) =
                c.cast_ray(t.translation, t.rotation, origin, *direction, limit, true)
        {
            hits.write(EnvironmentalHit {
                point: origin + *direction * d,
                direction: *direction,
                amount,
                native_mod,
                category,
                weapon: weapon.clone(),
                target,
                attacker,
            });
        }
    }
}

pub fn use_candidate(
    target: Entity,
    shape: &Collider,
    pose: &Transform,
    state: &TriggerState,
    spatial: &SpatialQuery,
    excluded: impl IntoIterator<Item = Entity>,
    client_mode: i32,
    eye: Vec3,
    forward: Vec3,
    require_look_at: bool,
    use_radius: f32,
) -> Option<f32> {
    let client = TriggerActor {
        contact_mask: 0x200000,
        ..default()
    };
    if client_mode == 7 || !state.accepts_actor(&client, Some(client_mode)) {
        return None;
    }
    let b = shape.aabb(pose.translation, pose.rotation, 0.);
    let v = (b.min + b.max) * 0.5 - eye;
    let d = v.length();
    if d > use_radius {
        return None;
    }
    let Ok(ray) = Dir3::new(v) else {
        return Some(use_score(d, 1.));
    };
    let dot = forward.dot(*ray);
    if require_look_at && dot < 0.76 {
        return None;
    }
    let filter = solids(excluded.into_iter().chain([target]));
    spatial
        .cast_ray(eye, ray, d, true, &filter)
        .is_none()
        .then_some(use_score(d, dot))
}

pub(crate) fn use_score(distance: f32, alignment: f32) -> f32 {
    256. * (1. - alignment) + distance / 0.0254
}

#[derive(Component, Debug, Clone)]
pub enum DamageEmitter {
    Robot(String),
    Vehicle(String),
}

impl DamageEmitter {
    pub fn source(&self) -> ImpactSource {
        match self {
            Self::Vehicle(v) => ImpactSource::Vehicle(v.to_owned()),
            Self::Robot(r) => ImpactSource::Robot(r.to_owned()),
        }
    }
    pub fn matches(&self, source: &ImpactSource) -> bool {
        match (self, source) {
            (Self::Vehicle(x), ImpactSource::Vehicle(y))
            | (Self::Robot(x), ImpactSource::Robot(y)) => x == y,
            _ => false,
        }
    }
}

#[derive(Component)]
pub struct DamageContact {
    pub(crate) session: SessionId,
    pub amount: u32,
}

#[derive(Default, Serialize, Resource)]
pub struct EnvironmentEvidence {
    pub hits: Vec<serde_json::Value>,
    pub contacts: u32,
}

pub struct SupportPlugin;
impl Plugin for SupportPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EnvironmentEvidence>()
            .add_message::<EnvironmentalHit>();
        let record = observe_hits
            .after(crate::equipment::resolve_blasts)
            .after(crate::projectiles::flight)
            .after(crate::gameplay::combat);
        app.add_systems(
            FixedUpdate,
            (crush, record)
                .run_if(in_state(crate::GameState::Playing))
                .in_set(crate::gameplay::GameStep::Combat),
        );
    }
}

fn crush(
    session: Res<SessionId>,
    space: SpatialQuery,
    hazards: Query<(
        Entity,
        &DamageEmitter,
        &DamageContact,
        &Collider,
        &GlobalTransform,
    )>,
    alive: Query<(), With<crate::life::Vitality>>,
    mut q: ResMut<DamageQueue>,
    mut log: ResMut<EnvironmentEvidence>,
) {
    for (attacker, src, hit, c, g) in &hazards {
        if *session != hit.session {
            continue;
        }
        let filter = SpatialQueryFilter::default().with_excluded_entities([attacker]);
        let t = g.compute_transform();
        for target in space.shape_intersections(c, t.translation, t.rotation, &filter) {
            if !alive.contains(target) {
                continue;
            }
            log.contacts += 1;
            q.0.push(Impact {
                attacker,
                target,
                source: src.source(),
                amount: hit.amount,
                point: None,
                region: crate::weapons::HitRegion::Torso,
                category: DamageCategory::Crush,
            });
        }
    }
}

pub(super) fn observe_hits(
    mut events: MessageReader<EnvironmentalHit>,
    owners: Query<&EnvironmentOwner>,
    mut sites: Query<(&TriggerState, &mut DamageTriggerState)>,
    mut q: ResMut<TriggerQueue>,
    mut log: ResMut<EnvironmentEvidence>,
) {
    for h in events.read() {
        let (a, b) = (h.target, h.attacker);
        if let Ok((s, mut counter)) = sites.get_mut(a)
            && s.accepts_damage_mod(h.native_mod)
            && counter.hit(h.amount)
        {
            if s.spawnflags & 512 == 0 {
                q.push(a, b)
            } else {
                q.push_once(a, b)
            }
        }
        if log.hits.len() >= 128 {
            log.hits.remove(0);
        }
        log.hits.push(serde_json::json!({"owner":owners.get(a).ok(),"point":h.point.to_array(),
                    "amount":h.amount,"weapon":h.weapon.0,"target":a.to_bits(),"attacker":b.to_bits()}));
    }
}

#[test]
fn shot_passes_a_missed_movement_hull_but_stops_at_a_hitbox_or_wall() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        PhysicsPlugins::new(PostUpdate),
        bevy::asset::AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
    ))
    .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f32(1. / 64.),
    ));
    app.finish();
    let shooter = app.world_mut().spawn_empty().id();
    let hull = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::capsule(0.4, 1.),
            Transform::from_xyz(2., 0., 0.),
        ))
        .id();
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(0.5, 3., 3.),
        Transform::from_xyz(5., 0., 0.),
    ));
    app.update();
    app.update();
    app.world_mut()
        .run_system_once(move |query: SpatialQuery| {
            let ray = |hit, ignore_hull| {
                clip_shot(&query, shooter, Vec3::ZERO, Dir3::X, hit, |e| {
                    ignore_hull && e == hull
                })
            };
            // A switch at three metres is reachable only through the gap.
            assert!((ray(8., false) - 1.6).abs() < 0.001);
            assert!((ray(8., true) - 4.75).abs() < 0.001);
            assert!((ray(1.85, true) - 1.85).abs() < 0.001);
        })
        .unwrap();
}
