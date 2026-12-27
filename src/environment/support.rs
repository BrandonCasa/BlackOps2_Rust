use crate::{
    GameState,
    damage::{DamageQueue, Impact, ImpactSource},
    gameplay::GameStep,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Component, Debug, Deserialize, Serialize, PartialEq, Eq)]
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

#[derive(Clone, Deserialize)]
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
        Option<&'static super::triggers::TriggerState>,
        Option<&'static crate::robots::FootTarget>,
    ),
    (
        With<ShootableEnvironment>,
        Without<super::triggers::MapTrigger>,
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
        &'static super::triggers::TriggerState,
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
    let candidate = targets
        .iter()
        .filter_map(|(e, shape, pose, _, state, foot)| {
            if state.is_some_and(|state| !state.enabled) {
                return None;
            }
            let transform = pose.compute_transform();
            shape
                .cast_ray(
                    transform.translation,
                    transform.rotation,
                    origin,
                    direction.as_vec3(),
                    range,
                    true,
                )
                .map(|(d, _)| (e, d, foot.map(|foot| foot.0)))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    // The sole's movement collider surrounds its damage target.
    let blocker = spatial.cast_ray(
        origin,
        direction,
        range,
        true,
        &super::solids(std::iter::once(shooter).chain(candidate.2)),
    );
    if blocker.is_some_and(|b| b.distance + 0.01 < candidate.1) {
        None
    } else {
        Some((candidate.0, candidate.1))
    }
}

#[derive(Message, Clone)]
pub struct EnvironmentalHit {
    pub target: Entity,
    pub attacker: Entity,
    pub weapon: crate::origins::WeaponId,
    pub category: crate::origins::DamageCategory,
    pub native_mod: Option<u8>,
    pub amount: u32,
    pub point: Vec3,
    pub direction: Vec3,
}

pub fn weapon_damage_mod(
    weapon: Option<&crate::origins::WeaponDefinition>,
    melee: bool,
) -> Option<u8> {
    if melee {
        return Some(7);
    }
    let weapon = weapon?;
    if weapon.mechanics.delivery == crate::origins::content::WeaponDelivery::Projectile {
        return Some(5);
    }
    match weapon.mechanics.weapon_class.as_deref()? {
        "pistol" => Some(1),
        "rifle" | "sniper" | "mg" | "smg" | "spread" => Some(2),
        _ => None,
    }
}

#[derive(Component, Default)]
pub struct DamageTriggerState {
    pub brush: bool,
    threshold: u32,
    accumulate: u32,
    damage: u32,
}
impl DamageTriggerState {
    pub fn from_source(source: &std::collections::BTreeMap<String, String>) -> Self {
        Self {
            brush: source
                .get("model")
                .is_some_and(|model| model.starts_with('*')),
            threshold: source
                .get("threshold")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            accumulate: source
                .get("accumulate")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            damage: 0,
        }
    }
    fn hit(&mut self, amount: u32) -> bool {
        if amount < self.threshold {
            return false;
        }
        self.damage = self.damage.saturating_add(amount);
        if self.accumulate > self.damage {
            return false;
        }
        self.damage = 0;
        true
    }
}
impl super::triggers::TriggerState {
    pub fn accepts_damage_mod(&self, native_mod: Option<u8>) -> bool {
        if !self.enabled {
            return false;
        }
        let flags = self.spawnflags;
        let Some(kind) = native_mod else {
            return flags & 0x13f == 0;
        };
        !(flags & 1 != 0 && kind == 1
            || flags & 2 != 0 && kind == 2
            || flags & 4 != 0 && (3..=6).contains(&kind)
            || flags & 8 != 0 && ((3..=6).contains(&kind) || kind == 15)
            || flags & 0x10 != 0 && matches!(kind, 4 | 6)
            || flags & 0x20 != 0 && kind == 7
            || flags & 0x100 != 0 && (kind == 0 || (10..=14).contains(&kind)))
    }
}

/// Clip a resolved actor trace against level geometry. Actor hitboxes have
/// already supplied the distance limit, so the movement hull cannot shorten
/// a clear shot past a shoulder or between an actor's legs.
pub fn clip_shot(
    spatial: &SpatialQuery,
    attacker: Entity,
    origin: Vec3,
    direction: Dir3,
    range: f32,
    actor: impl Fn(Entity) -> bool,
) -> f32 {
    spatial
        .cast_ray_predicate(
            origin,
            direction,
            range,
            true,
            &super::solids([attacker]),
            &|target| !actor(target),
        )
        .map_or(range, |hit| hit.distance.min(range))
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

pub fn trace_damage(
    targets: &DamageTriggerTargets,
    spatial: Option<&SpatialQuery>,
    hits: &mut MessageWriter<EnvironmentalHit>,
    attacker: Entity,
    weapon: &crate::origins::WeaponId,
    category: crate::origins::DamageCategory,
    native_mod: Option<u8>,
    amount: u32,
    origin: Vec3,
    direction: Dir3,
    range: f32,
) {
    // Legacy traces without a confirmed world distance still need the cast.
    let range = spatial
        .and_then(|query| {
            query.cast_ray(origin, direction, range, true, &super::solids([attacker]))
        })
        .map_or(range, |hit| hit.distance.min(range));
    for (target, shape, pose, state, _) in targets {
        if !state.enabled || state.contents & 0x400000 == 0 {
            continue;
        }
        let transform = pose;
        if let Some((distance, _)) = shape.cast_ray(
            transform.translation,
            transform.rotation,
            origin,
            *direction,
            range,
            true,
        ) {
            hits.write(EnvironmentalHit {
                target,
                attacker,
                weapon: weapon.clone(),
                category,
                native_mod,
                amount,
                point: origin + *direction * distance,
                direction: *direction,
            });
        }
    }
}

pub enum UseAim {
    Center,
    LookAt,
    Door,
}

pub fn use_candidate(
    target: Entity,
    shape: &Collider,
    pose: &Transform,
    state: &super::triggers::TriggerState,
    spatial: &SpatialQuery,
    excluded: impl IntoIterator<Item = Entity>,
    client_mode: i32,
    eye: Vec3,
    forward: Vec3,
    aim: UseAim,
    use_radius: f32,
) -> Option<f32> {
    let actor = super::triggers::TriggerActor {
        contact_mask: 0x200000,
        ..default()
    };
    if client_mode == 7 || !state.accepts_actor(&actor, Some(client_mode)) {
        return None;
    }
    let bounds = shape.aabb(pose.translation, pose.rotation, 0.);
    let mut point = bounds.center();
    if matches!(aim, UseAim::Door) {
        point.y = eye.y.clamp(bounds.min.y, bounds.max.y);
    }
    let delta = point - eye;
    let distance = delta.length();
    if distance > use_radius {
        return None;
    }
    let direction = Dir3::new(delta).ok();
    let alignment = direction.map_or(1., |direction| forward.dot(*direction));
    if matches!(aim, UseAim::LookAt) && alignment < 0.76 {
        return None;
    }
    if let Some(direction) = direction
        && spatial
            .cast_ray(
                eye,
                direction,
                distance,
                true,
                &super::solids(excluded.into_iter().chain([target])),
            )
            .is_some()
    {
        return None;
    }
    Some(use_score(distance, alignment))
}

pub(crate) fn use_score(distance: f32, alignment: f32) -> f32 {
    distance / 0.0254 + (1. - alignment) * 256.
}

#[derive(Clone, Component, Debug)]
pub enum DamageEmitter {
    Robot(String),
    Vehicle(String),
}
impl DamageEmitter {
    pub fn source(&self) -> ImpactSource {
        match self {
            Self::Robot(id) => ImpactSource::Robot(id.clone()),
            Self::Vehicle(id) => ImpactSource::Vehicle(id.clone()),
        }
    }
    pub fn matches(&self, source: &ImpactSource) -> bool {
        matches!((self, source), (Self::Robot(a), ImpactSource::Robot(b)) | (Self::Vehicle(a), ImpactSource::Vehicle(b)) if a == b)
    }
}

#[derive(Component)]
pub struct DamageContact {
    pub(crate) session: crate::session::SessionId,
    pub amount: u32,
}

#[derive(Resource, Default, Serialize)]
pub struct EnvironmentEvidence {
    pub hits: Vec<serde_json::Value>,
    pub contacts: u32,
}

pub struct SupportPlugin;
impl Plugin for SupportPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<EnvironmentalHit>()
            .init_resource::<EnvironmentEvidence>()
            .add_systems(
                FixedUpdate,
                (
                    contacts,
                    observe_hits
                        .after(crate::gameplay::combat)
                        .after(crate::projectiles::flight)
                        .after(crate::equipment::resolve_blasts),
                )
                    .in_set(GameStep::Combat)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn contacts(
    session: Res<crate::session::SessionId>,
    spatial: SpatialQuery,
    emitters: Query<(
        Entity,
        &DamageEmitter,
        &DamageContact,
        &Collider,
        &GlobalTransform,
    )>,
    targets: Query<(), With<crate::life::Vitality>>,
    mut damage: ResMut<DamageQueue>,
    mut evidence: ResMut<EnvironmentEvidence>,
) {
    for (owner, emitter, contact, shape, pose) in &emitters {
        if contact.session != *session {
            continue;
        }
        let pose = pose.compute_transform();
        for target in spatial.shape_intersections(
            shape,
            pose.translation,
            pose.rotation,
            &SpatialQueryFilter::default().with_excluded_entities([owner]),
        ) {
            if targets.contains(target) {
                damage.0.push(Impact {
                    point: None,
                    attacker: owner,
                    target,
                    source: emitter.source(),
                    category: crate::origins::DamageCategory::Crush,
                    region: crate::weapons::HitRegion::Torso,
                    amount: contact.amount,
                });
                evidence.contacts += 1;
            }
        }
    }
}

pub(super) fn observe_hits(
    mut hits: MessageReader<EnvironmentalHit>,
    owners: Query<&EnvironmentOwner>,
    mut triggers: Query<(&super::triggers::TriggerState, &mut DamageTriggerState)>,
    mut queue: ResMut<super::triggers::TriggerQueue>,
    mut evidence: ResMut<EnvironmentEvidence>,
) {
    for hit in hits.read() {
        if let Ok((trigger, mut damage)) = triggers.get_mut(hit.target)
            && trigger.accepts_damage_mod(hit.native_mod)
            && damage.hit(hit.amount)
        {
            if trigger.spawnflags & 0x200 != 0 {
                queue.push_once(hit.target, hit.attacker);
            } else {
                queue.push(hit.target, hit.attacker);
            }
        }
        if evidence.hits.len() >= 128 {
            evidence.hits.remove(0);
        }
        evidence.hits.push(serde_json::json!({"target":hit.target.to_bits(),"attacker":hit.attacker.to_bits(),"weapon":hit.weapon.0,"amount":hit.amount,"point":hit.point.to_array(),"owner":owners.get(hit.target).ok()}));
    }
}
